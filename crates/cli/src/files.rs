//! Reading and writing the user's files: instruction files, skill files and the
//! configuration file.

use std::io;
use std::path::Path;

/// The text of `path`, or `None` when there is no such file.
pub(crate) fn read_if_present(path: &Path) -> io::Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Writes `text` through a temporary file that then replaces the file, so that a file is
/// never left half written. A file reached through a link is written where the link points,
/// so the link stays.
pub(crate) fn write_file(path: &Path, text: &str) -> io::Result<()> {
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let temporary = path.with_extension("offbox-tmp");
    std::fs::write(&temporary, text)?;
    std::fs::rename(&temporary, &path).inspect_err(|_| {
        let _ = std::fs::remove_file(&temporary);
    })
}
