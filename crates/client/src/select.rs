//! Which target, and which remote folder, belongs to a local folder.

use std::cmp::Ordering;

use offbox_pathmap::{Mapped, Mount, MountTable};

use crate::config::{Config, Target};

/// The target a folder belongs to and the same folder on the remote side.
#[derive(Debug, Clone)]
pub struct Selection<'a> {
    pub target: &'a Target,
    pub remote_path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SelectError {
    #[error("there is no target named '{name}'; the configured targets are: {}", .known.join(", "))]
    UnknownTarget { name: String, known: Vec<String> },
    #[error(
        "'{path}' is not inside a mounted folder; the local roots are: {}. cd into one of them or pass -C <DIR>",
        .roots.join(", ")
    )]
    NotMounted { path: String, roots: Vec<String> },
    #[error("'{path}' belongs to more than one target ({}); choose one with -t <TARGET>", .targets.join(", "))]
    Ambiguous { path: String, targets: Vec<String> },
}

/// Finds the target for a local path.
///
/// `spellings` are different ways of writing the same path, tried in order: as the user gave
/// it, made absolute, with symbolic links resolved. The first spelling that lies under a
/// local root decides. Among several roots the deepest wins.
pub fn select<'a>(
    config: &'a Config,
    spellings: &[String],
    target: Option<&str>,
) -> Result<Selection<'a>, SelectError> {
    let targets = eligible(config, target)?;
    for spelling in spellings {
        if let Some((target, remote_path)) = deepest(&targets, spelling, MountTable::to_remote)? {
            return Ok(Selection { target, remote_path });
        }
    }
    Err(SelectError::NotMounted {
        path: spellings.first().cloned().unwrap_or_default(),
        roots: roots(&targets, Mount::local_root),
    })
}

/// Finds the target for a remote path and converts the path to its local form.
pub fn select_remote<'a>(
    config: &'a Config,
    remote_path: &str,
    target: Option<&str>,
) -> Result<(&'a Target, String), SelectError> {
    let targets = eligible(config, target)?;
    deepest(&targets, remote_path, MountTable::to_local)?.ok_or_else(|| SelectError::NotMounted {
        path: remote_path.to_string(),
        roots: roots(&targets, Mount::remote_root),
    })
}

/// The targets that may be chosen: the named one, or all.
pub(crate) fn eligible<'a>(config: &'a Config, name: Option<&str>) -> Result<Vec<&'a Target>, SelectError> {
    match name {
        None => Ok(config.targets.iter().collect()),
        Some(name) => match config.target(name) {
            Some(target) => Ok(vec![target]),
            None => Err(SelectError::UnknownTarget {
                name: name.to_string(),
                known: config.targets.iter().map(|target| target.name.clone()).collect(),
            }),
        },
    }
}

/// The target whose mounts convert `path` through the deepest root, with the converted path.
/// `None` when no target has a mount for it.
fn deepest<'a>(
    targets: &[&'a Target],
    path: &str,
    convert: fn(&MountTable, &str) -> Option<Mapped>,
) -> Result<Option<(&'a Target, String)>, SelectError> {
    let mut best: Vec<(&Target, Mapped)> = Vec::new();
    for target in targets {
        let Some(mapped) = convert(&target.mounts, path) else { continue };
        match best.first().map(|(_, current)| mapped.depth.cmp(&current.depth)) {
            Some(Ordering::Less) => {}
            Some(Ordering::Equal) => best.push((target, mapped)),
            Some(Ordering::Greater) | None => best = vec![(target, mapped)],
        }
    }
    if best.len() > 1 {
        return Err(SelectError::Ambiguous {
            path: path.to_string(),
            targets: best.iter().map(|(target, _)| target.name.clone()).collect(),
        });
    }
    Ok(best.pop().map(|(target, mapped)| (target, mapped.path)))
}

fn roots(targets: &[&Target], root: fn(&Mount) -> String) -> Vec<String> {
    targets.iter().flat_map(|target| target.mounts.mounts().iter().map(root)).collect()
}
