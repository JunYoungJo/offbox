//! What `offbox install` writes for agents and `offbox uninstall` removes again: the skill, and
//! a short rule in the agents' instruction files that has them ask `offbox where` before they
//! build. Only text that offbox wrote is ever replaced or removed; the agents' permission
//! settings and hooks are left to the user.

use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};

use crate::files::{read_if_present, write_file};
use crate::skills::{MARKER, STUB};

/// The rule, from its start line to its end line.
const RULE: &str = include_str!("../skills/rule.md");
const RULE_START: &str = "<!-- offbox:rule:start -->";
const RULE_END: &str = "<!-- offbox:rule:end -->";

/// The files written for one place: the home folder, or a project.
pub(crate) struct Places {
    skills: [PathBuf; 2],
    rules: [PathBuf; 2],
}

impl Places {
    /// What Claude Code and Codex read from the home folder. `codex_home` is Codex's folder
    /// when CODEX_HOME moves it away from `~/.codex`.
    pub(crate) fn home(home: &Path, codex_home: Option<PathBuf>) -> Places {
        let codex = codex_home.unwrap_or_else(|| home.join(".codex"));
        Places { skills: skill_files(home), rules: [home.join(".claude").join("CLAUDE.md"), codex.join("AGENTS.md")] }
    }

    /// A project's skill folders and the instruction files at its top.
    pub(crate) fn project(project: &Path) -> Places {
        Places { skills: skill_files(project), rules: [project.join("CLAUDE.md"), project.join("AGENTS.md")] }
    }
}

/// The skill folders below `base`: Claude Code's, and the one shared by Codex and other agents.
fn skill_files(base: &Path) -> [PathBuf; 2] {
    [".claude", ".agents"].map(|agent| base.join(agent).join("skills").join("offbox").join("SKILL.md"))
}

/// Writes the skill and the rule to every file of `places`. Nothing is written when a skill
/// file holds text that offbox did not write (unless `force` is set), or when an instruction
/// file has broken rule markers. Returns one line per file.
pub(crate) fn install(places: &Places, force: bool) -> Result<Vec<String>, InstallError> {
    let mut skills = Vec::new();
    for file in &places.skills {
        let plan = plan_skill(file).map_err(|source| InstallError::Io { path: file.clone(), source })?;
        if plan == SkillPlan::Conflict && !force {
            return Err(InstallError::Conflict { path: file.clone() });
        }
        skills.push((file, plan));
    }
    let mut rules = Vec::new();
    for file in &places.rules {
        let text = read_if_present(file).map_err(|source| InstallError::Io { path: file.clone(), source })?;
        let updated = with_rule(&text.unwrap_or_default())
            .map_err(|BrokenMarkers| InstallError::BrokenRule { path: file.clone() })?;
        rules.push((file, updated));
    }

    let mut report = Vec::new();
    for (file, plan) in skills {
        if plan == SkillPlan::Keep {
            report.push(format!("unchanged {}", file.display()));
            continue;
        }
        write_file(file, STUB).map_err(|source| InstallError::Io { path: file.clone(), source })?;
        report.push(format!("installed {}", file.display()));
    }
    for (file, updated) in rules {
        let Some(text) = updated else {
            report.push(format!("unchanged {}", file.display()));
            continue;
        };
        write_file(file, &text).map_err(|source| InstallError::Io { path: file.clone(), source })?;
        report.push(format!("installed {}", file.display()));
    }
    Ok(report)
}

/// Removes the skill files and the rules that offbox wrote. Returns one line per file.
pub(crate) fn uninstall(places: &Places) -> Result<Vec<String>, InstallError> {
    let mut report = Vec::new();
    for file in &places.skills {
        let failed = |source| InstallError::Io { path: file.clone(), source };
        match plan_skill(file).map_err(failed)? {
            SkillPlan::Conflict => report.push(format!("kept      {} (not written by offbox)", file.display())),
            SkillPlan::Write if !file.exists() => report.push(format!("absent    {}", file.display())),
            SkillPlan::Write | SkillPlan::Keep => {
                std::fs::remove_file(file).map_err(failed)?;
                // The folder was made for this one file; leave it if anything else is in it.
                if let Some(folder) = file.parent() {
                    let _ = std::fs::remove_dir(folder);
                }
                report.push(format!("removed   {}", file.display()));
            }
        }
    }
    for file in &places.rules {
        let failed = |source| InstallError::Io { path: file.clone(), source };
        let Some(text) = read_if_present(file).map_err(failed)? else {
            report.push(format!("absent    {}", file.display()));
            continue;
        };
        match without_rule(&text) {
            Err(BrokenMarkers) => {
                report.push(format!("kept      {} (its offbox rule markers are broken)", file.display()));
            }
            Ok(None) => report.push(format!("absent    {}", file.display())),
            Ok(Some(rest)) => {
                if rest.trim().is_empty() {
                    std::fs::remove_file(file).map_err(failed)?;
                } else {
                    write_file(file, &rest).map_err(failed)?;
                }
                report.push(format!("removed   {}", file.display()));
            }
        }
    }
    Ok(report)
}

/// What installing would do to one skill file.
#[derive(Debug, PartialEq, Eq)]
enum SkillPlan {
    Write,
    /// The file already has the text.
    Keep,
    /// The file has other text that offbox did not write.
    Conflict,
}

fn plan_skill(path: &Path) -> io::Result<SkillPlan> {
    let Some(existing) = read_if_present(path)? else { return Ok(SkillPlan::Write) };
    // A checkout or an editor may have changed the line endings; that is still our text.
    let existing = existing.replace("\r\n", "\n");
    Ok(if existing == STUB {
        SkillPlan::Keep
    } else if existing.contains(MARKER) {
        SkillPlan::Write
    } else {
        SkillPlan::Conflict
    })
}

/// The rule markers are in a file, but not as one start line followed by one end line.
#[derive(Debug, PartialEq, Eq)]
struct BrokenMarkers;

/// Where offbox's rule is in `text`, from the start of its first line to the end of its last.
fn rule_range(text: &str) -> Result<Option<Range<usize>>, BrokenMarkers> {
    match (text.matches(RULE_START).count(), text.matches(RULE_END).count()) {
        (0, 0) => Ok(None),
        (1, 1) => {
            let start = text.find(RULE_START).ok_or(BrokenMarkers)?;
            let end = text.find(RULE_END).ok_or(BrokenMarkers)?;
            if end < start { Err(BrokenMarkers) } else { Ok(Some(start..end + RULE_END.len())) }
        }
        _ => Err(BrokenMarkers),
    }
}

/// The line ending `text` already uses, so that one file does not get two kinds.
fn line_ending(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

/// `text` with the current rule in it, or `None` when it has that rule already. An older rule
/// is replaced where it is; otherwise the rule is added at the end.
fn with_rule(text: &str) -> Result<Option<String>, BrokenMarkers> {
    let eol = line_ending(text);
    let current = RULE.trim_end();
    let rule = current.replace('\n', eol);
    match rule_range(text)? {
        Some(range) if text[range.clone()].replace("\r\n", "\n") == current => Ok(None),
        Some(range) => {
            let mut updated = text.to_string();
            updated.replace_range(range, &rule);
            Ok(Some(updated))
        }
        None if text.trim().is_empty() => Ok(Some(format!("{rule}{eol}"))),
        None => Ok(Some(format!("{}{eol}{eol}{rule}{eol}", text.trim_end()))),
    }
}

/// `text` without offbox's rule, or `None` when it has none.
fn without_rule(text: &str) -> Result<Option<String>, BrokenMarkers> {
    let Some(range) = rule_range(text)? else { return Ok(None) };
    let eol = line_ending(text);
    let before = text[..range.start].trim_end_matches(['\r', '\n']);
    let after = text[range.end..].trim_start_matches(['\r', '\n']);
    Ok(Some(match (before.is_empty(), after.is_empty()) {
        (true, _) => after.to_string(),
        (false, true) => format!("{before}{eol}"),
        (false, false) => format!("{before}{eol}{eol}{after}"),
    }))
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum InstallError {
    #[error(
        "{path} already exists and was not written by offbox; nothing was changed. \
         Move it away, or run again with --force to replace it"
    )]
    Conflict { path: PathBuf },
    #[error(
        "{path} has offbox's rule lines, but not as one '<!-- offbox:rule:start -->' line followed by \
         one '<!-- offbox:rule:end -->' line; nothing was changed. Remove those lines and what is \
         between them, then run again"
    )]
    BrokenRule { path: PathBuf },
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::{BrokenMarkers, RULE, RULE_END, RULE_START, with_rule, without_rule};

    #[test]
    fn the_rule_is_one_marked_block_that_sends_agents_to_offbox_where() {
        assert!(RULE.starts_with(RULE_START), "{RULE}");
        assert!(RULE.trim_end().ends_with(RULE_END), "{RULE}");
        assert!(!RULE.contains('\r'));
        assert!(RULE.contains("offbox where") && RULE.contains("offbox run"), "{RULE}");
    }

    #[test]
    fn the_rule_alone_makes_an_empty_file() {
        assert_eq!(with_rule("").unwrap().unwrap(), RULE);
    }

    #[test]
    fn the_rule_goes_after_what_is_there_and_comes_out_again_without_a_trace() {
        for text in ["# Mine\n\n- keep this\n", "# Mine\r\n\r\n- keep this\r\n"] {
            let with = with_rule(text).unwrap().unwrap();
            assert!(with.starts_with(text), "{with:?}");
            assert_eq!(with_rule(&with).unwrap(), None, "a second install changes nothing");
            assert_eq!(without_rule(&with).unwrap().unwrap(), text);
        }
    }

    #[test]
    fn an_older_rule_is_replaced_where_it_is() {
        let text = format!("# Before\n\n{RULE_START}\nolder\n{RULE_END}\n\n# After\n");
        let updated = with_rule(&text).unwrap().unwrap();
        assert_eq!(updated, format!("# Before\n\n{}\n\n# After\n", RULE.trim_end()));
    }

    #[test]
    fn removing_a_rule_between_other_text_keeps_one_blank_line() {
        let text = format!("# Before\n\n{}\n\n# After\n", RULE.trim_end());
        assert_eq!(without_rule(&text).unwrap().unwrap(), "# Before\n\n# After\n");
    }

    #[test]
    fn a_file_without_the_rule_has_nothing_to_remove() {
        assert_eq!(without_rule("# Mine\n").unwrap(), None);
    }

    #[test]
    fn markers_that_are_not_one_start_followed_by_one_end_are_broken() {
        let broken = [
            format!("{RULE_START}\n"),
            format!("{RULE_END}\n"),
            format!("{RULE_END}\n{RULE_START}\n"),
            format!("{RULE_START}\n{RULE_END}\n{RULE_START}\n{RULE_END}\n"),
        ];
        for text in &broken {
            assert_eq!(with_rule(text), Err(BrokenMarkers), "{text}");
            assert_eq!(without_rule(text), Err(BrokenMarkers), "{text}");
        }
    }
}
