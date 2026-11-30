//! Rewriting paths inside text: command text going to the remote, output coming back.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::borrow::Cow;

use offbox_pathmap::{Direction, Mount, MountTable, Rewriter};

fn rewriter(pairs: &[(&str, &str)], direction: Direction) -> Rewriter {
    let mounts = pairs.iter().map(|(local, remote)| Mount::new(local, remote).unwrap()).collect();
    Rewriter::new(&MountTable::new(mounts).unwrap(), direction)
}

/// Asserts each `(input, expected)` pair.
fn check(rewriter: &Rewriter, cases: &[(&str, &str)]) {
    for (input, expected) in cases {
        assert_eq!(rewriter.rewrite_str(input), *expected, "input: {input}");
    }
}

fn unchanged(rewriter: &Rewriter, inputs: &[&str]) {
    for input in inputs {
        assert_eq!(rewriter.rewrite_str(input), *input, "input: {input}");
    }
}

const WINDOWS_BOTH: &[(&str, &str)] = &[(r"Z:\", r"D:\src"), (r"Y:\", r"D:\build")];
const POSIX_LOCAL_WINDOWS_REMOTE: &[(&str, &str)] = &[("/Volumes/src", r"D:\src")];
const WINDOWS_LOCAL_POSIX_REMOTE: &[(&str, &str)] = &[(r"Z:\", "/srv/src")];
const POSIX_BOTH: &[(&str, &str)] = &[("/Users/me/work/proj", "/workspace")];

#[test]
fn output_from_a_windows_remote_shows_windows_local_paths() {
    let r = rewriter(WINDOWS_BOTH, Direction::RemoteToLocal);
    check(
        &r,
        &[
            (r"D:\src\proj\a.cpp(12): error C2065", r"Z:\proj\a.cpp(12): error C2065"),
            ("d:/build/proj/debug", "Y:/proj/debug"),
            (r"D:\build", r"Y:\"),
            (r#""D:\src""#, r#""Z:\""#),
            (r"D:\src D:\src", r"Z:\ Z:\"),
            (r"D:\src>", r"Z:\>"),
            ("병합됨 D:\\src\\proj", "병합됨 Z:\\proj"),
        ],
    );
}

#[test]
fn a_root_only_matches_as_a_whole_path_prefix() {
    let r = rewriter(WINDOWS_BOTH, Direction::RemoteToLocal);
    unchanged(&r, &[r"D:\srcfoo D:\src.bak D:\src-x", r"XD:\src\a", r"C:\Tools\x", r"D:\src~"]);
}

#[test]
fn command_text_from_a_windows_local_side_gets_windows_remote_paths() {
    let r = rewriter(WINDOWS_BOTH, Direction::LocalToRemote);
    check(
        &r,
        &[
            (r"Test-Path Z:\proj\a.txt", r"Test-Path D:\src\proj\a.txt"),
            ("ls Y:/proj", "ls D:/build/proj"),
            (r"'Z:\a';Y:\b", r"'D:\src\a';D:\build\b"),
            ("한글 Z:\\경로", "한글 D:\\src\\경로"),
        ],
    );
    unchanged(&r, &[r"AZ:\a", "Z: alone", r"C:\keep"]);
}

#[test]
fn git_bash_drive_paths_in_command_text_are_local_paths() {
    let r = rewriter(WINDOWS_BOTH, Direction::LocalToRemote);
    check(&r, &[("ls /z/proj/sub", r"ls D:\src\proj\sub"), ("ls /Y/out", r"ls D:\build\out")]);
    unchanged(&r, &["ls /z", "ls /zed/x", "cl /Zi /c a.cpp"]);

    let below_a_drive = rewriter(&[(r"C:\work", r"D:\w")], Direction::LocalToRemote);
    check(&below_a_drive, &[("cd /c/work/x", r"cd D:\w\x")]);
    unchanged(&below_a_drive, &["cmd /c dir", "cmd /c/other"]);
}

#[test]
fn git_bash_drive_paths_are_not_looked_for_in_remote_output() {
    let r = rewriter(WINDOWS_BOTH, Direction::RemoteToLocal);
    unchanged(&r, &["/d/src/proj"]);
}

#[test]
fn output_from_a_windows_remote_shows_posix_local_paths() {
    let r = rewriter(POSIX_LOCAL_WINDOWS_REMOTE, Direction::RemoteToLocal);
    check(
        &r,
        &[
            (r"D:\src\proj\a.cpp(12): error", "/Volumes/src/proj/a.cpp(12): error"),
            (r"D:\src\a.cpp:12:5: note: x\y", r"/Volumes/src/a.cpp:12:5: note: x\y"),
            ("D:/src/proj/a.cpp", "/Volumes/src/proj/a.cpp"),
            (r"D:\src", "/Volumes/src"),
            (r"in D:\src\proj\sub.", "in /Volumes/src/proj/sub."),
        ],
    );
}

#[test]
fn separators_are_converted_only_up_to_the_first_space() {
    let r = rewriter(POSIX_LOCAL_WINDOWS_REMOTE, Direction::RemoteToLocal);
    check(&r, &[(r"D:\src\my dir\a.cpp", r"/Volumes/src/my dir\a.cpp")]);
}

#[test]
fn command_text_from_a_posix_local_side_gets_windows_remote_paths() {
    let r = rewriter(POSIX_LOCAL_WINDOWS_REMOTE, Direction::LocalToRemote);
    check(
        &r,
        &[
            ("type /Volumes/src/proj/a.txt", r"type D:\src\proj\a.txt"),
            ("--out=/Volumes/src/out", r"--out=D:\src\out"),
            ("-I /Volumes/src/include", r"-I D:\src\include"),
            ("'/Volumes/src/a b'", r"'D:\src\a b'"),
        ],
    );
    unchanged(&r, &["/Volumes/srcs/x", "/Volumes/src.bak"]);
}

#[test]
fn an_absolute_path_glued_to_an_option_is_not_rewritten() {
    let r = rewriter(POSIX_LOCAL_WINDOWS_REMOTE, Direction::LocalToRemote);
    unchanged(&r, &["-I/Volumes/src/include"]);
}

#[test]
fn output_from_a_posix_remote_shows_windows_local_paths() {
    let r = rewriter(WINDOWS_LOCAL_POSIX_REMOTE, Direction::RemoteToLocal);
    check(
        &r,
        &[
            ("/srv/src/proj/a.c:12:5: error", r"Z:\proj\a.c:12:5: error"),
            ("/srv/src", r"Z:\"),
            ("cd /srv/src && ls", r"cd Z:\ && ls"),
            ("PATH=/usr/bin:/srv/src/bin", r"PATH=/usr/bin:Z:\bin"),
            ("/srv//src/x", r"Z:\x"),
        ],
    );
}

#[test]
fn urls_and_longer_paths_are_left_alone() {
    let r = rewriter(WINDOWS_LOCAL_POSIX_REMOTE, Direction::RemoteToLocal);
    unchanged(
        &r,
        &[
            "http://srv/src/x",
            "https://example.com/srv/src/a",
            "//srv/src/x",
            "../srv/src/x",
            "~/srv/src",
            "vendor/srv/src/x",
            "see /srv/src.",
            "/srv/src~",
            "/srv/srcs",
        ],
    );
}

#[test]
fn command_text_from_a_windows_local_side_gets_posix_remote_paths() {
    let r = rewriter(WINDOWS_LOCAL_POSIX_REMOTE, Direction::LocalToRemote);
    check(
        &r,
        &[
            (r"cat Z:\proj\a.txt", "cat /srv/src/proj/a.txt"),
            ("cat Z:/proj/a.txt", "cat /srv/src/proj/a.txt"),
            ("cat /z/proj/a.txt", "cat /srv/src/proj/a.txt"),
        ],
    );
}

#[test]
fn posix_to_posix_replaces_only_the_root() {
    let out = rewriter(POSIX_BOTH, Direction::RemoteToLocal);
    check(
        &out,
        &[("/workspace/src/main.rs:3:1", "/Users/me/work/proj/src/main.rs:3:1"), ("/workspace", "/Users/me/work/proj")],
    );
    unchanged(&out, &["/workspaces/x"]);

    let input = rewriter(POSIX_BOTH, Direction::LocalToRemote);
    check(&input, &[("ls /Users/me/work/proj/src", "ls /workspace/src")]);
}

#[test]
fn share_roots_are_matched_and_written() {
    let pairs = &[(r"\\nas\share\dev", r"D:\dev")];
    check(&rewriter(pairs, Direction::LocalToRemote), &[(r"dir \\nas\share\dev\proj", r"dir D:\dev\proj")]);
    check(
        &rewriter(pairs, Direction::RemoteToLocal),
        &[(r"D:\dev\proj\a.c", r"\\nas\share\dev\proj\a.c"), ("D:/dev/proj", "//nas/share/dev/proj")],
    );
}

#[test]
fn doubled_backslashes_keep_their_doubling() {
    let out = rewriter(WINDOWS_BOTH, Direction::RemoteToLocal);
    check(&out, &[(r#""file":"D:\\src\\proj\\a.cpp""#, r#""file":"Z:\\proj\\a.cpp""#)]);

    let input = rewriter(WINDOWS_BOTH, Direction::LocalToRemote);
    check(&input, &[(r#""dir":"Y:\\out""#, r#""dir":"D:\\build\\out""#)]);
}

#[test]
fn the_longest_root_is_tried_first() {
    let r = rewriter(&[("/w", "/r"), ("/w/sub", "/other")], Direction::LocalToRemote);
    check(&r, &[("/w/sub/x /w/y", "/other/x /r/y")]);
}

#[test]
fn bytes_outside_a_match_are_never_changed() {
    let r = rewriter(WINDOWS_BOTH, Direction::RemoteToLocal);
    assert_eq!(r.rewrite(b"\xff D:\\src\\a \xfe").as_ref(), b"\xff Z:\\a \xfe");
}

#[test]
fn text_without_a_root_is_returned_as_is() {
    let r = rewriter(WINDOWS_BOTH, Direction::RemoteToLocal);
    assert!(matches!(r.rewrite(b"no paths here"), Cow::Borrowed(_)));
}
