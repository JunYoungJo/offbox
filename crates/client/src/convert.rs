//! Converting single paths between the two machines.

use crate::config::Config;
use crate::error::ClientError;
use crate::select::{select, select_remote};

/// The remote path of a local file or folder. A relative path is taken from the current
/// folder.
pub fn to_remote(config: &Config, target: Option<&str>, local_path: &str) -> Result<String, ClientError> {
    Ok(select(config, &spellings(Some(local_path))?, target)?.remote_path)
}

/// The local path of a remote file or folder.
pub fn to_local(config: &Config, target: Option<&str>, remote_path: &str) -> Result<String, ClientError> {
    Ok(select_remote(config, remote_path, target)?.1)
}

/// Where commands started in a local folder would run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    pub target: String,
    pub remote_path: String,
    /// The program of the shell set for the target; `None` when the remote system decides.
    pub shell: Option<String>,
}

/// Finds the target and remote folder for a local folder (the current one for `None`) from
/// the configuration alone, without connecting.
pub fn locate(config: &Config, target: Option<&str>, dir: Option<&str>) -> Result<Location, ClientError> {
    let selection = select(config, &spellings(dir)?, target)?;
    Ok(Location {
        target: selection.target.name.clone(),
        remote_path: selection.remote_path,
        shell: selection.target.shell.as_ref().map(|shell| shell.program().to_string()),
    })
}

/// The ways a local path may be written, in the order they are tried against the mounts: as
/// given, made absolute, and with symbolic links resolved. `None` stands for the current
/// folder.
///
/// The path as given comes first because it is what the user sees: a mapped drive or a
/// folder reached through a link is matched under that name, not under what it resolves to.
pub(crate) fn spellings(path: Option<&str>) -> Result<Vec<String>, ClientError> {
    let cwd = std::env::current_dir().map_err(ClientError::CurrentDir)?;
    let absolute = match path {
        Some(given) => cwd.join(given),
        None => cwd,
    };
    let candidates = [
        path.map(str::to_string),
        absolute.to_str().map(str::to_string),
        absolute.canonicalize().ok().and_then(|resolved| resolved.to_str().map(str::to_string)),
    ];
    let mut spellings: Vec<String> = Vec::new();
    for candidate in candidates.into_iter().flatten() {
        if !spellings.contains(&candidate) {
            spellings.push(candidate);
        }
    }
    Ok(spellings)
}
