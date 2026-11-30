//! Finding the file to start for a program name on Windows.
//!
//! `CreateProcess` only adds `.exe` to a bare name, so `npm` would not find `npm.cmd`. A
//! shell would, by trying each extension in `PATHEXT` in each folder of `PATH`. The same
//! search is done here, because words are started without a shell.
//!
//! The search itself is plain string work and is kept free of Windows calls so that it can
//! be tested on any system.

/// The paths to try, in order, for `program`.
///
/// - `cwd` is the working directory of the new process, used for a relative path.
/// - `path_dirs` are the folders of `PATH`, `extensions` the entries of `PATHEXT`.
///
/// The current folder is not searched for a bare name: only a name with a path in it
/// (`.\tool`, `sub\tool`) refers to a file there.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn candidates(program: &str, cwd: Option<&str>, path_dirs: &[String], extensions: &[String]) -> Vec<String> {
    let file_name = program.rsplit(SEPARATORS).next().unwrap_or(program);
    let has_extension = file_name.rfind('.').is_some_and(|dot| dot > 0);
    let suffixes: Vec<&str> = if has_extension { vec![""] } else { extensions.iter().map(String::as_str).collect() };

    let names_a_location = program.contains(SEPARATORS) || program.contains(':');
    let bases: Vec<String> = if names_a_location {
        match cwd {
            Some(cwd) if !is_rooted(program) => vec![join(cwd, program)],
            _ => vec![program.to_string()],
        }
    } else {
        path_dirs.iter().filter(|dir| !dir.is_empty()).map(|dir| join(dir, program)).collect()
    };
    bases.iter().flat_map(|base| suffixes.iter().map(move |suffix| format!("{base}{suffix}"))).collect()
}

#[cfg_attr(not(windows), allow(dead_code))]
const SEPARATORS: [char; 2] = ['\\', '/'];

/// Whether `path` says where it starts: a drive, a share, or the root of the current drive.
#[cfg_attr(not(windows), allow(dead_code))]
fn is_rooted(path: &str) -> bool {
    path.starts_with(SEPARATORS) || path.as_bytes().get(1) == Some(&b':')
}

#[cfg_attr(not(windows), allow(dead_code))]
fn join(dir: &str, name: &str) -> String {
    if dir.ends_with(SEPARATORS) { format!("{dir}{name}") } else { format!("{dir}\\{name}") }
}

#[cfg(test)]
mod tests {
    use super::candidates;

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_string()).collect()
    }

    fn pathext() -> Vec<String> {
        list(&[".COM", ".EXE", ".BAT", ".CMD"])
    }

    #[test]
    fn a_bare_name_is_tried_with_each_extension_in_each_path_folder() {
        let found = candidates("npm", Some(r"D:\proj"), &list(&[r"C:\node", r"C:\tools\"]), &pathext());
        assert_eq!(
            found,
            list(&[
                r"C:\node\npm.COM",
                r"C:\node\npm.EXE",
                r"C:\node\npm.BAT",
                r"C:\node\npm.CMD",
                r"C:\tools\npm.COM",
                r"C:\tools\npm.EXE",
                r"C:\tools\npm.BAT",
                r"C:\tools\npm.CMD",
            ])
        );
    }

    #[test]
    fn a_name_with_an_extension_is_tried_as_it_is() {
        let found = candidates("build.cmd", None, &list(&[r"C:\a", r"C:\b"]), &pathext());
        assert_eq!(found, list(&[r"C:\a\build.cmd", r"C:\b\build.cmd"]));
    }

    #[test]
    fn a_relative_path_is_looked_up_in_the_working_directory_only() {
        let found = candidates(r".\tools\gen", Some(r"D:\proj"), &list(&[r"C:\a"]), &list(&[".EXE", ".CMD"]));
        assert_eq!(found, list(&[r"D:\proj\.\tools\gen.EXE", r"D:\proj\.\tools\gen.CMD"]));

        let forward = candidates("tools/gen.exe", Some(r"D:\proj\"), &list(&[r"C:\a"]), &pathext());
        assert_eq!(forward, list(&[r"D:\proj\tools/gen.exe"]));
    }

    #[test]
    fn an_absolute_path_is_used_as_it_is() {
        let drive = candidates(r"C:\tools\gen.exe", Some(r"D:\proj"), &list(&[r"C:\a"]), &pathext());
        assert_eq!(drive, list(&[r"C:\tools\gen.exe"]));

        let share = candidates(r"\\nas\bin\gen", Some(r"D:\proj"), &[], &list(&[".EXE"]));
        assert_eq!(share, list(&[r"\\nas\bin\gen.EXE"]));
    }

    #[test]
    fn a_dot_in_a_folder_name_is_not_an_extension() {
        let found = candidates(r"C:\tools.d\gen", None, &[], &list(&[".EXE"]));
        assert_eq!(found, list(&[r"C:\tools.d\gen.EXE"]));
    }

    #[test]
    fn a_relative_path_without_a_working_directory_is_left_relative() {
        let found = candidates(r"sub\gen.exe", None, &list(&[r"C:\a"]), &pathext());
        assert_eq!(found, list(&[r"sub\gen.exe"]));
    }

    #[test]
    fn empty_path_folders_are_skipped() {
        let found = candidates("git.exe", None, &list(&["", r"C:\git"]), &pathext());
        assert_eq!(found, list(&[r"C:\git\git.exe"]));
    }
}
