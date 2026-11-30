//! Mounts and whole-path conversion.

use crate::path::{AbsPath, Flavor, PathError};

/// Why a mount or a set of mounts is not usable.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MountError {
    #[error("local root: {0}")]
    Local(PathError),
    #[error("remote root: {0}")]
    Remote(PathError),
    #[error("'/' cannot be a mount root: every absolute path would belong to it")]
    PosixRoot,
    #[error("the local root '{0}' is used by more than one mount")]
    DuplicateLocal(String),
    #[error("the remote root '{0}' is used by more than one mount")]
    DuplicateRemote(String),
}

/// One folder seen from both machines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mount {
    pub(crate) local: AbsPath,
    pub(crate) remote: AbsPath,
}

/// The result of converting a whole path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mapped {
    /// The path on the other machine, in that machine's format.
    pub path: String,
    /// How many components the matched root has. A deeper root is a more specific match.
    pub depth: usize,
}

/// The mounts of one target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MountTable {
    pub(crate) mounts: Vec<Mount>,
}

impl Mount {
    /// Builds a mount from the two roots as written in a configuration file.
    ///
    /// The format of each root is taken from how it is written: `D:\src` and `\\nas\share` are
    /// Windows paths, `/srv/src` is a POSIX path.
    pub fn new(local: &str, remote: &str) -> Result<Mount, MountError> {
        let local = AbsPath::detect(local).map_err(MountError::Local)?;
        let remote = AbsPath::detect(remote).map_err(MountError::Remote)?;
        if local.is_posix_root() || remote.is_posix_root() {
            return Err(MountError::PosixRoot);
        }
        Ok(Mount { local, remote })
    }

    pub fn local_root(&self) -> String {
        self.local.render()
    }

    pub fn remote_root(&self) -> String {
        self.remote.render()
    }

    pub fn local_flavor(&self) -> Flavor {
        self.local.flavor()
    }

    pub fn remote_flavor(&self) -> Flavor {
        self.remote.flavor()
    }
}

impl MountTable {
    /// Checks that no root is used twice; a root used twice would make conversion ambiguous.
    pub fn new(mounts: Vec<Mount>) -> Result<MountTable, MountError> {
        for (index, mount) in mounts.iter().enumerate() {
            for earlier in &mounts[..index] {
                if earlier.local.same_path(&mount.local) {
                    return Err(MountError::DuplicateLocal(mount.local_root()));
                }
                if earlier.remote.same_path(&mount.remote) {
                    return Err(MountError::DuplicateRemote(mount.remote_root()));
                }
            }
        }
        Ok(MountTable { mounts })
    }

    pub fn mounts(&self) -> &[Mount] {
        &self.mounts
    }

    /// Converts a local absolute path to the remote path of the same file.
    ///
    /// On a Windows local side the path may also be written the way Git Bash shows drives.
    pub fn to_remote(&self, local_path: &str) -> Option<Mapped> {
        convert(local_path, self.mounts.iter().map(|mount| (&mount.local, &mount.remote)), true)
    }

    /// Converts a remote absolute path to the local path of the same file.
    pub fn to_local(&self, remote_path: &str) -> Option<Mapped> {
        convert(remote_path, self.mounts.iter().map(|mount| (&mount.remote, &mount.local)), false)
    }
}

fn convert<'a>(
    text: &str,
    pairs: impl Iterator<Item = (&'a AbsPath, &'a AbsPath)>,
    allow_msys: bool,
) -> Option<Mapped> {
    let mut best: Option<Mapped> = None;
    for (from, to) in pairs {
        let Ok(path) = AbsPath::parse(text, from.flavor(), allow_msys) else { continue };
        let Some(rest) = path.strip_root(from) else { continue };
        let depth = from.components.len();
        if best.as_ref().is_none_or(|current| depth > current.depth) {
            best = Some(Mapped { path: to.join(rest).render(), depth });
        }
    }
    best
}
