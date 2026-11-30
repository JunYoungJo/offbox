//! The skill that tells an agent when to use offbox, and the guides the skill points to.
//!
//! What gets installed into an agent's skill folder is a short file that does not change
//! between versions. The guides themselves are kept in this program and printed on request,
//! so an agent always reads the guide of the version it is about to run.

use std::io;
use std::path::{Path, PathBuf};

/// The file installed as `SKILL.md`.
const STUB: &str = include_str!("../skills/stub.md");

/// A line that only a file written by offbox contains.
const MARKER: &str = "<!-- offbox:skill -->";

/// A guide and the references it names.
pub(crate) struct Guide {
    pub(crate) name: &'static str,
    pub(crate) summary: &'static str,
    text: &'static str,
    references: &'static [(&'static str, &'static str)],
}

pub(crate) const GUIDES: &[Guide] = &[
    Guide {
        name: "use",
        summary: "Running commands through offbox and acting on the result",
        text: include_str!("../skills/use.md"),
        references: &[],
    },
    Guide {
        name: "setup",
        summary: "Setting offbox up for a new pair of machines",
        text: include_str!("../skills/setup.md"),
        references: &[
            ("sharing", include_str!("../skills/setup-sharing.md")),
            ("install", include_str!("../skills/setup-install.md")),
            ("sandbox", include_str!("../skills/setup-sandbox.md")),
        ],
    },
];

/// The text of a guide, or of one of its references. The error names what exists.
pub(crate) fn get(name: &str, reference: Option<&str>) -> Result<&'static str, String> {
    let Some(guide) = GUIDES.iter().find(|guide| guide.name == name) else {
        let names: Vec<&str> = GUIDES.iter().map(|guide| guide.name).collect();
        return Err(format!("there is no guide named '{name}'; the guides are: {}", names.join(", ")));
    };
    let Some(reference) = reference else { return Ok(guide.text) };
    match guide.references.iter().find(|(known, _)| *known == reference) {
        Some((_, text)) => Ok(text),
        None if guide.references.is_empty() => Err(format!("the guide '{name}' has no references")),
        None => {
            let names: Vec<&str> = guide.references.iter().map(|(known, _)| *known).collect();
            Err(format!("the guide '{name}' has no reference '{reference}'; it has: {}", names.join(", ")))
        }
    }
}

/// The folders agents read skills from, below `base`: Claude Code's, and the one shared by
/// Codex and other agents.
pub(crate) fn skill_files(base: &Path) -> [PathBuf; 2] {
    [".claude", ".agents"].map(|agent| base.join(agent).join("skills").join("offbox").join("SKILL.md"))
}

/// What installing would do to one file.
#[derive(Debug, PartialEq, Eq)]
enum Plan {
    Write,
    /// The file already has the text.
    Keep,
    /// The file has other text that offbox did not write.
    Conflict,
}

fn plan(path: &Path) -> io::Result<Plan> {
    let existing = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Plan::Write),
        Err(error) => return Err(error),
    };
    // A checkout or an editor may have changed the line endings; that is still our text.
    let existing = existing.replace("\r\n", "\n");
    Ok(if existing == STUB {
        Plan::Keep
    } else if existing.contains(MARKER) {
        Plan::Write
    } else {
        Plan::Conflict
    })
}

/// Writes the skill to every file in `files`. Nothing is written when any of them holds text
/// that offbox did not write, unless `force` is set. Returns one line per file.
pub(crate) fn install(files: &[PathBuf], force: bool) -> Result<Vec<String>, InstallError> {
    let mut plans = Vec::new();
    for file in files {
        let plan = plan(file).map_err(|source| InstallError::Io { path: file.clone(), source })?;
        if plan == Plan::Conflict && !force {
            return Err(InstallError::Conflict { path: file.clone() });
        }
        plans.push((file, plan));
    }
    let mut report = Vec::new();
    for (file, plan) in plans {
        if plan == Plan::Keep {
            report.push(format!("unchanged {}", file.display()));
            continue;
        }
        write_stub(file).map_err(|source| InstallError::Io { path: file.clone(), source })?;
        report.push(format!("installed {}", file.display()));
    }
    Ok(report)
}

/// Removes the skill from every file in `files` that offbox wrote. Returns one line per file.
pub(crate) fn uninstall(files: &[PathBuf]) -> Result<Vec<String>, InstallError> {
    let mut report = Vec::new();
    for file in files {
        let failed = |source| InstallError::Io { path: file.clone(), source };
        match plan(file).map_err(failed)? {
            Plan::Conflict => report.push(format!("kept      {} (not written by offbox)", file.display())),
            Plan::Write if !file.exists() => report.push(format!("absent    {}", file.display())),
            Plan::Write | Plan::Keep => {
                std::fs::remove_file(file).map_err(failed)?;
                // The folder was made for this one file; leave it if anything else is in it.
                if let Some(folder) = file.parent() {
                    let _ = std::fs::remove_dir(folder);
                }
                report.push(format!("removed   {}", file.display()));
            }
        }
    }
    Ok(report)
}

fn write_stub(file: &Path) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(file, STUB)
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum InstallError {
    #[error(
        "{path} already exists and was not written by offbox; nothing was changed. \
         Move it away, or run again with --force to replace it"
    )]
    Conflict { path: PathBuf },
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
}

#[cfg(test)]
mod tests {
    use super::{GUIDES, MARKER, STUB};

    #[test]
    fn the_installed_skill_carries_the_marker_that_identifies_it() {
        assert!(STUB.contains(MARKER));
    }

    #[test]
    fn the_skill_texts_use_unix_line_endings() {
        assert!(!STUB.contains('\r'));
        for guide in GUIDES {
            assert!(!guide.text.contains('\r'), "{}", guide.name);
        }
    }

    #[test]
    fn guides_stay_short_enough_to_read_whole() {
        for guide in GUIDES {
            assert!(guide.text.lines().count() <= 150, "{} is {} lines", guide.name, guide.text.lines().count());
        }
    }
}
