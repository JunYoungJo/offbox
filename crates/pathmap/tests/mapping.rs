//! Whole-path conversion between the local and the remote view of a mount.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use offbox_pathmap::{Mount, MountError, MountTable};

fn table(pairs: &[(&str, &str)]) -> MountTable {
    MountTable::new(pairs.iter().map(|(local, remote)| Mount::new(local, remote).unwrap()).collect()).unwrap()
}

fn to_remote(table: &MountTable, path: &str) -> Option<String> {
    table.to_remote(path).map(|mapped| mapped.path)
}

fn to_local(table: &MountTable, path: &str) -> Option<String> {
    table.to_local(path).map(|mapped| mapped.path)
}

#[test]
fn drive_mounts_map_to_a_windows_remote() {
    let t = table(&[(r"Z:\", r"D:\src"), (r"Y:\", r"D:\build")]);
    assert_eq!(to_remote(&t, r"Z:\").as_deref(), Some(r"D:\src"));
    assert_eq!(to_remote(&t, "Z:").as_deref(), Some(r"D:\src"));
    assert_eq!(to_remote(&t, r"z:\proj\Applications").as_deref(), Some(r"D:\src\proj\Applications"));
    assert_eq!(to_remote(&t, r"Z:\proj\").as_deref(), Some(r"D:\src\proj"));
    assert_eq!(to_remote(&t, "Z:/worktrees/proj/A").as_deref(), Some(r"D:\src\worktrees\proj\A"));
    assert_eq!(to_remote(&t, r"Y:\proj").as_deref(), Some(r"D:\build\proj"));
}

#[test]
fn paths_outside_every_mount_are_not_mapped() {
    let t = table(&[(r"Z:\", r"D:\src")]);
    assert_eq!(to_remote(&t, r"C:\work"), None);
    assert_eq!(to_remote(&t, "Z:relative"), None);
    assert_eq!(to_remote(&t, r"relative\dir"), None);
    assert_eq!(to_remote(&t, ""), None);
    assert_eq!(to_remote(&t, "/usr/bin"), None);
}

#[test]
fn verbatim_windows_paths_are_the_same_paths() {
    let drive = table(&[(r"Z:\", r"D:\src")]);
    assert_eq!(to_remote(&drive, r"\\?\Z:\proj").as_deref(), Some(r"D:\src\proj"));

    let share = table(&[(r"\\nas\share", "/srv/share")]);
    assert_eq!(to_remote(&share, r"\\?\UNC\nas\share\proj").as_deref(), Some("/srv/share/proj"));
}

#[test]
fn git_bash_drive_paths_are_drive_paths_on_a_windows_local_side() {
    let t = table(&[(r"Z:\", r"D:\src")]);
    assert_eq!(to_remote(&t, "/z/worktrees/proj").as_deref(), Some(r"D:\src\worktrees\proj"));
    assert_eq!(to_remote(&t, "/z").as_deref(), Some(r"D:\src"));
    assert_eq!(to_remote(&t, "/z/").as_deref(), Some(r"D:\src"));
    assert_eq!(to_remote(&t, "/zz/x"), None);
}

#[test]
fn share_mounts_match_without_case_and_with_either_separator() {
    let t = table(&[(r"\\nas\share\dir", "/srv/dir")]);
    assert_eq!(to_remote(&t, r"\\NAS\Share\dir\a").as_deref(), Some("/srv/dir/a"));
    assert_eq!(to_remote(&t, "//nas/share/dir/a").as_deref(), Some("/srv/dir/a"));
    assert_eq!(to_remote(&t, r"\\nas\other\dir\a"), None);
}

#[test]
fn a_posix_local_side_maps_to_a_windows_remote() {
    let t = table(&[("/Volumes/src", r"D:\src")]);
    assert_eq!(to_remote(&t, "/Volumes/src/proj/a").as_deref(), Some(r"D:\src\proj\a"));
    assert_eq!(to_remote(&t, "/Volumes/src").as_deref(), Some(r"D:\src"));
    assert_eq!(to_remote(&t, "/Volumes/src/").as_deref(), Some(r"D:\src"));
}

#[test]
fn posix_roots_are_case_sensitive_and_match_whole_components() {
    let t = table(&[("/Volumes/src", r"D:\src")]);
    assert_eq!(to_remote(&t, "/volumes/src/x"), None);
    assert_eq!(to_remote(&t, "/Volumes/srcfoo"), None);
}

#[test]
fn dot_components_are_resolved_before_matching() {
    let t = table(&[("/Volumes/src", r"D:\src")]);
    assert_eq!(to_remote(&t, "/Volumes/src/a/../b/./c").as_deref(), Some(r"D:\src\b\c"));
    assert_eq!(to_remote(&t, "/Volumes/src/../other"), None);
}

#[test]
fn a_windows_local_side_maps_to_a_posix_remote() {
    let t = table(&[(r"Z:\", "/srv/src")]);
    assert_eq!(to_remote(&t, r"Z:\proj\sub").as_deref(), Some("/srv/src/proj/sub"));
    assert_eq!(to_remote(&t, r"Z:\").as_deref(), Some("/srv/src"));
}

#[test]
fn a_bare_drive_can_be_a_remote_root() {
    let t = table(&[("/mnt/d", r"D:\")]);
    assert_eq!(to_remote(&t, "/mnt/d").as_deref(), Some(r"D:\"));
    assert_eq!(to_remote(&t, "/mnt/d/x").as_deref(), Some(r"D:\x"));
}

#[test]
fn remote_paths_map_back_to_local_paths() {
    let windows = table(&[(r"Z:\", r"D:\src")]);
    assert_eq!(to_local(&windows, r"D:\src\proj").as_deref(), Some(r"Z:\proj"));
    assert_eq!(to_local(&windows, "d:/SRC/proj").as_deref(), Some(r"Z:\proj"));
    assert_eq!(to_local(&windows, r"D:\src").as_deref(), Some(r"Z:\"));
    assert_eq!(to_local(&windows, r"D:\other"), None);

    let posix = table(&[("/Volumes/src", r"D:\src")]);
    assert_eq!(to_local(&posix, r"D:\src\proj\a").as_deref(), Some("/Volumes/src/proj/a"));
}

#[test]
fn the_deepest_matching_root_wins() {
    let t = table(&[("/w", "/r1"), ("/w/sub", "/r2")]);
    let deep = t.to_remote("/w/sub/x").unwrap();
    assert_eq!((deep.path.as_str(), deep.depth), ("/r2/x", 2));
    let shallow = t.to_remote("/w/x").unwrap();
    assert_eq!((shallow.path.as_str(), shallow.depth), ("/r1/x", 1));
}

#[test]
fn roots_are_shown_in_their_normal_form() {
    let mount = Mount::new("z:/", "D:/src/").unwrap();
    assert_eq!(mount.local_root(), r"Z:\");
    assert_eq!(mount.remote_root(), r"D:\src");
}

#[test]
fn a_mount_needs_two_absolute_roots() {
    assert!(matches!(Mount::new("relative", "/srv"), Err(MountError::Local(_))));
    assert!(matches!(Mount::new("/srv", r"relative\dir"), Err(MountError::Remote(_))));
    assert!(matches!(Mount::new("/srv", "D:relative"), Err(MountError::Remote(_))));
}

#[test]
fn the_posix_root_cannot_be_a_mount_root() {
    assert_eq!(Mount::new("/", "/srv"), Err(MountError::PosixRoot));
    assert_eq!(Mount::new("/srv", "/"), Err(MountError::PosixRoot));
}

#[test]
fn a_table_rejects_roots_used_twice() {
    let same_local = vec![Mount::new(r"Z:\", "/a").unwrap(), Mount::new("z:/", "/b").unwrap()];
    assert_eq!(MountTable::new(same_local), Err(MountError::DuplicateLocal(r"Z:\".to_string())));

    let same_remote = vec![Mount::new("/a", "/srv/x").unwrap(), Mount::new("/b", "/srv/x/").unwrap()];
    assert_eq!(MountTable::new(same_remote), Err(MountError::DuplicateRemote("/srv/x".to_string())));
}
