//! What an agent relies on: a fixed reason for every failure, a probe that tells whether a
//! folder is shared, the skill texts, and a log even where the usual place cannot be written.

#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::Path;
use std::process::{Command, Output, Stdio};

use common::{BIN, World, stderr, stdout, summary};

/// The reason in the `offbox: error[<reason>]: ...` line.
fn reason(output: &Output) -> String {
    stderr(output)
        .lines()
        .find_map(|line| line.strip_prefix("offbox: error[")?.split_once("]: ").map(|(reason, _)| reason.to_string()))
        .unwrap_or_else(|| panic!("no error line in: {}", stderr(output)))
}

fn failed_with(output: &Output, expected: &str) {
    assert_eq!(output.status.code(), Some(125), "{}", stderr(output));
    assert_eq!(reason(output), expected, "{}", stderr(output));
}

#[test]
fn a_folder_that_is_not_shared_is_not_mounted() {
    let world = World::new();
    failed_with(&world.run(&["run", "-C", "/", "true"]), "not_mounted");
}

#[test]
fn wrong_command_lines_are_usage() {
    let world = World::new();
    failed_with(&world.run(&["run"]), "usage");
    failed_with(&world.run(&["no-such-command"]), "usage");
    failed_with(&world.run(&["run", "-c", "echo x", "extra"]), "usage");
}

#[test]
fn a_missing_or_broken_configuration_file_has_its_own_reasons() {
    let world = World::new();
    world.write_config("[targets.broken");
    failed_with(&world.run(&["run", "true"]), "config_invalid");

    std::fs::remove_file(&world.config).unwrap();
    failed_with(&world.run(&["run", "true"]), "config_missing");
}

#[test]
fn target_choices_have_their_own_reasons() {
    let world = World::new();
    failed_with(&world.run(&["run", "-t", "nope", "true"]), "unknown_target");

    world.write_config(&format!("{}{}", world.target("here", &world.link), world.target("there", &world.link)));
    failed_with(&world.run(&["run", "true"]), "ambiguous_target");
}

#[test]
fn a_missing_remote_folder_and_a_missing_connect_program_have_their_own_reasons() {
    let world = World::new();
    world.write_config(&world.target("here", &world.root.join("nowhere")));
    failed_with(&world.run(&["run", "true"]), "remote_folder_missing");

    world.write_config(&world.target_connecting_with("['offbox-no-such-program']"));
    failed_with(&world.run(&["run", "true"]), "connect_program_missing");
}

#[test]
fn a_remote_side_without_offbox_is_no_serve() {
    let world = World::new();
    world.write_config(&world.target_connecting_with("['sh', '-c', 'exit 127']"));
    failed_with(&world.run(&["run", "true"]), "no_serve");
}

#[test]
fn a_connection_that_cannot_be_made_is_not_blamed_on_a_missing_offbox() {
    let world = World::new();
    let blocked = "['sh', '-c', 'echo \"ssh: connect to host build port 22: Operation not permitted\" >&2; exit 255']";
    world.write_config(&world.target_connecting_with(blocked));
    let output = world.run(&["run", "true"]);
    failed_with(&output, "connect_failed");
    let message = stderr(&output);
    assert!(message.contains("network access"), "{message}");
    assert!(!message.contains("Is offbox installed"), "{message}");
}

#[test]
fn the_log_goes_to_the_temporary_folder_when_the_usual_place_cannot_be_written() {
    let world = World::new();
    let temporary = world.root.join("tmp");
    std::fs::create_dir(&temporary).unwrap();
    // A folder cannot be created below a regular file.
    let unusable = world.config.join("logs");
    let output = world
        .offbox()
        .env("OFFBOX_LOG_DIR", &unusable)
        .env("TMPDIR", &temporary)
        .args(["run", "-c", "echo x"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let line = summary(&output);
    let log = line.split_once("; log: ").map(|(_, path)| path.to_string()).unwrap_or_else(|| panic!("{line}"));
    assert!(Path::new(&log).starts_with(&temporary), "{log}");
    assert_eq!(std::fs::read_to_string(&log).unwrap(), "x\n");
    assert!(!stderr(&output).contains("warning"), "{}", stderr(&output));
}

#[test]
fn where_tells_a_shared_folder_from_one_that_is_not() {
    let world = World::new();
    std::fs::create_dir(world.real.join("sub")).unwrap();

    let shared = world.run(&["where", "-C", "sub"]);
    assert_eq!(shared.status.code(), Some(0), "{}", stderr(&shared));
    let text = stdout(&shared);
    assert!(text.contains("shared: yes\n"), "{text}");
    assert!(text.contains("target: here\n"), "{text}");
    assert!(text.contains(&format!("remote: {}\n", world.link("sub"))), "{text}");
    assert!(text.contains("shell: sh\n"), "{text}");

    let not_shared = world.run(&["where", "-C", "/"]);
    assert_eq!(not_shared.status.code(), Some(1), "{}", stderr(&not_shared));
    assert!(stdout(&not_shared).starts_with("shared: no\n"), "{}", stdout(&not_shared));
    assert!(stderr(&not_shared).is_empty(), "not being shared is an answer, not an error");
}

#[test]
fn where_does_not_connect() {
    let world = World::new();
    world.write_config(&world.target_connecting_with("['offbox-no-such-program']"));
    assert_eq!(world.run(&["where"]).status.code(), Some(0));
}

#[test]
fn where_can_answer_as_json() {
    let world = World::new();
    let shared: serde_json::Value = serde_json::from_str(&stdout(&world.run(&["where", "--json"]))).unwrap();
    let expected = serde_json::json!({
        "shared": true,
        "target": "here",
        "remote": world.link.display().to_string(),
        "shell": "sh",
    });
    assert_eq!(shared, expected);

    let outside = world.run(&["where", "-C", "/", "--json"]);
    assert_eq!(outside.status.code(), Some(1));
    let not_shared: serde_json::Value = serde_json::from_str(&stdout(&outside)).unwrap();
    assert_eq!(not_shared["shared"], false);
    assert_eq!(not_shared["path"], "/");
    assert_eq!(not_shared["local_roots"][0], world.real.display().to_string());
}

#[test]
fn the_guides_are_served_by_the_program() {
    let world = World::new();
    let list = world.run(&["skills", "list"]);
    assert_eq!(list.status.code(), Some(0), "{}", stderr(&list));
    let names: Vec<String> =
        stdout(&list).lines().filter_map(|line| line.split_whitespace().next().map(str::to_string)).collect();
    assert!(names.contains(&"use".to_string()) && names.contains(&"setup".to_string()), "{names:?}");

    for name in &names {
        let guide = world.run(&["skills", "get", name]);
        assert_eq!(guide.status.code(), Some(0), "{name}: {}", stderr(&guide));
        assert!(stdout(&guide).starts_with("# "), "{name} must start with a heading");
    }

    let use_guide = stdout(&world.run(&["skills", "get", "use"]));
    for needed in ["offbox where", "offbox run", "error[", "connect_failed", "not_mounted"] {
        assert!(use_guide.contains(needed), "the use guide must mention {needed}");
    }
}

#[test]
fn every_reference_named_in_a_guide_can_be_fetched() {
    let world = World::new();
    let setup = stdout(&world.run(&["skills", "get", "setup"]));
    let references: Vec<&str> = setup
        .split("--ref ")
        .skip(1)
        .filter_map(|rest| rest.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).next())
        .collect();
    assert!(!references.is_empty(), "the setup guide names its references");
    for reference in references {
        let fetched = world.run(&["skills", "get", "setup", "--ref", reference]);
        assert_eq!(fetched.status.code(), Some(0), "{reference}: {}", stderr(&fetched));
        assert!(stdout(&fetched).starts_with("# "), "{reference}");
    }
}

#[test]
fn an_unknown_guide_or_reference_is_an_error_that_lists_what_exists() {
    let world = World::new();
    let guide = world.run(&["skills", "get", "nope"]);
    failed_with(&guide, "unknown_skill");
    assert!(stderr(&guide).contains("use"), "{}", stderr(&guide));
    failed_with(&world.run(&["skills", "get", "setup", "--ref", "nope"]), "unknown_skill");
}

/// `offbox` run in `dir` with `home` as the home folder.
fn offbox_in(dir: &Path, home: &Path, args: &[&str]) -> Output {
    Command::new(BIN).current_dir(dir).env("HOME", home).args(args).stdin(Stdio::null()).output().unwrap()
}

#[test]
fn the_skill_is_installed_for_claude_code_and_for_other_agents() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir(&home).unwrap();

    let installed = offbox_in(dir.path(), &home, &["skills", "install"]);
    assert_eq!(installed.status.code(), Some(0), "{}", stderr(&installed));
    for agent_folder in [".claude", ".agents"] {
        let skill = home.join(agent_folder).join("skills").join("offbox").join("SKILL.md");
        let text = std::fs::read_to_string(&skill).unwrap_or_else(|_| panic!("{} is missing", skill.display()));
        assert!(text.starts_with("---\nname: offbox\ndescription: "), "{text}");
        assert!(text.contains("offbox skills get use"), "{text}");
        assert!(text.lines().count() <= 60, "the installed skill is a short pointer, not the guide");
        let description = text.lines().nth(2).unwrap().trim_start_matches("description: ");
        assert!(description.len() <= 1024 && description.contains("offbox"), "{description}");
    }

    let again = offbox_in(dir.path(), &home, &["skills", "install"]);
    assert_eq!(again.status.code(), Some(0), "installing twice changes nothing: {}", stderr(&again));
}

#[test]
fn the_skill_can_be_installed_into_a_project() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let project = dir.path().join("project");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&project).unwrap();

    let installed = offbox_in(&project, &home, &["skills", "install", "--project"]);
    assert_eq!(installed.status.code(), Some(0), "{}", stderr(&installed));
    assert!(project.join(".claude/skills/offbox/SKILL.md").is_file());
    assert!(project.join(".agents/skills/offbox/SKILL.md").is_file());
    assert!(!home.join(".claude").exists(), "a project install leaves the home folder alone");
}

#[test]
fn a_skill_file_written_by_someone_else_is_never_replaced_without_force() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let foreign = home.join(".claude/skills/offbox/SKILL.md");
    std::fs::create_dir_all(foreign.parent().unwrap()).unwrap();
    std::fs::write(&foreign, "---\nname: offbox\ndescription: my own notes\n---\nmine\n").unwrap();

    let refused = offbox_in(dir.path(), &home, &["skills", "install"]);
    failed_with(&refused, "skill_conflict");
    assert!(std::fs::read_to_string(&foreign).unwrap().ends_with("mine\n"));
    assert!(!home.join(".agents").exists(), "nothing is written when any place conflicts");

    let forced = offbox_in(dir.path(), &home, &["skills", "install", "--force"]);
    assert_eq!(forced.status.code(), Some(0), "{}", stderr(&forced));
    assert!(std::fs::read_to_string(&foreign).unwrap().contains("offbox skills get use"));
}

#[test]
fn an_installed_skill_with_other_line_endings_or_an_older_text_is_ours() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir(&home).unwrap();
    assert_eq!(offbox_in(dir.path(), &home, &["skills", "install"]).status.code(), Some(0));

    let skill = home.join(".claude/skills/offbox/SKILL.md");
    let current = std::fs::read_to_string(&skill).unwrap();
    std::fs::write(&skill, current.replace('\n', "\r\n")).unwrap();
    assert_eq!(
        offbox_in(dir.path(), &home, &["skills", "install"]).status.code(),
        Some(0),
        "line endings are not a conflict"
    );

    std::fs::write(&skill, format!("{current}\nan older sentence\n")).unwrap();
    assert_eq!(
        offbox_in(dir.path(), &home, &["skills", "install"]).status.code(),
        Some(0),
        "our own older text is replaced"
    );
    assert_eq!(std::fs::read_to_string(&skill).unwrap(), current);
}

#[test]
fn uninstall_removes_only_what_offbox_installed() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir(&home).unwrap();
    assert_eq!(offbox_in(dir.path(), &home, &["skills", "install"]).status.code(), Some(0));
    let foreign = home.join(".agents/skills/offbox/SKILL.md");
    std::fs::write(&foreign, "---\nname: offbox\ndescription: my own notes\n---\nmine\n").unwrap();

    let removed = offbox_in(dir.path(), &home, &["skills", "uninstall"]);
    assert_eq!(removed.status.code(), Some(0), "{}", stderr(&removed));
    assert!(!home.join(".claude/skills/offbox").exists());
    assert!(foreign.is_file(), "a file offbox did not write stays");
}
