//! Writing targets into the configuration file.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use offbox_client::config::{Config, Defaults};
use offbox_client::edit::{EditError, NewTarget, add_target, remove_target};
use offbox_shell::Shell;

fn defaults() -> Defaults {
    Defaults { ssh_program: "ssh".to_string() }
}

fn parse(text: &str) -> Config {
    Config::parse(text, &defaults()).unwrap_or_else(|error| panic!("{error}:\n{text}"))
}

fn build() -> NewTarget {
    NewTarget {
        name: "build".to_string(),
        ssh: "build-server".to_string(),
        local: r"Z:\".to_string(),
        remote: r"D:\src".to_string(),
        shell: None,
        remote_bin: None,
    }
}

const EXISTING: &str = "# my notes\n\
[logs]\n\
keep = 3 # few are enough\n\
\n\
[targets.old]\n\
ssh = \"old-server\" # the old one\n\
\n\
[[targets.old.mounts]]\n\
local = \"/mnt/old\"\n\
remote = \"/srv/old\"\n";

#[test]
fn a_target_added_to_an_empty_file_works() {
    let text = add_target("", &build(), &defaults()).unwrap();
    let config = parse(&text);
    let target = config.target("build").unwrap();
    assert_eq!(target.mounts.to_remote(r"Z:\proj").unwrap().path, r"D:\src\proj");
    assert!(target.connect.contains(&"build-server".to_string()), "{:?}", target.connect);
    assert_eq!(target.shell, None);
}

#[test]
fn what_is_in_the_file_already_stays_as_it_was() {
    let text = add_target(EXISTING, &build(), &defaults()).unwrap();
    assert!(text.starts_with(EXISTING), "{text}");
    let config = parse(&text);
    assert_eq!(config.kept_logs, 3);
    let names: Vec<&str> = config.targets.iter().map(|target| target.name.as_str()).collect();
    assert_eq!(names, ["build", "old"]);
}

#[test]
fn the_shell_and_the_remote_program_are_written_when_given() {
    let new = NewTarget {
        shell: Some("powershell".to_string()),
        remote_bin: Some(r"C:\tools\offbox.exe".to_string()),
        ..build()
    };
    let config = parse(&add_target("", &new, &defaults()).unwrap());
    let target = config.target("build").unwrap();
    assert_eq!(target.shell, Some(Shell::PowerShell { program: "powershell".to_string() }));
    assert!(target.connect.contains(&r"C:\tools\offbox.exe".to_string()), "{:?}", target.connect);
}

#[test]
fn a_name_that_is_taken_is_refused() {
    let text = add_target("", &build(), &defaults()).unwrap();
    assert!(matches!(add_target(&text, &build(), &defaults()), Err(EditError::Exists(name)) if name == "build"));
}

#[test]
fn a_target_that_would_not_work_is_refused() {
    let fish = NewTarget { shell: Some("fish".to_string()), ..build() };
    let error = add_target("", &fish, &defaults()).unwrap_err();
    assert!(matches!(error, EditError::Invalid(_)), "{error:?}");
    assert!(error.to_string().contains("unknown shell 'fish'"), "{error}");

    let relative = NewTarget { local: "src".to_string(), ..build() };
    assert!(matches!(add_target("", &relative, &defaults()), Err(EditError::Invalid(_))));
}

#[test]
fn text_that_is_not_toml_is_refused() {
    assert!(matches!(add_target("[targets.x", &build(), &defaults()), Err(EditError::Syntax(_))));
    assert!(matches!(remove_target("[targets.x", "x"), Err(EditError::Syntax(_))));
}

#[test]
fn removing_a_target_keeps_the_others_and_the_comments_outside_it() {
    let both = add_target(EXISTING, &build(), &defaults()).unwrap();
    let text = remove_target(&both, "old").unwrap();
    assert!(text.starts_with("# my notes\n[logs]\nkeep = 3 # few are enough\n"), "{text}");
    assert!(!text.contains("old-server"), "{text}");
    let config = parse(&text);
    let names: Vec<&str> = config.targets.iter().map(|target| target.name.as_str()).collect();
    assert_eq!(names, ["build"]);
}

#[test]
fn removing_an_unknown_target_names_the_known_ones() {
    match remove_target(EXISTING, "nope") {
        Err(EditError::UnknownTarget { name, known }) => {
            assert_eq!(name, "nope");
            assert_eq!(known, ["old"]);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn removing_the_last_target_leaves_a_file_that_shares_nothing() {
    let text = remove_target(EXISTING, "old").unwrap();
    let config = parse(&text);
    assert!(config.targets.is_empty());
    assert_eq!(config.kept_logs, 3);
}

#[test]
fn every_failure_has_a_fixed_reason() {
    let invalid = add_target("", &NewTarget { shell: Some("fish".to_string()), ..build() }, &defaults()).unwrap_err();
    let cases = [
        (add_target("[x", &build(), &defaults()).unwrap_err(), "config_invalid"),
        (
            add_target(EXISTING, &NewTarget { name: "old".to_string(), ..build() }, &defaults()).unwrap_err(),
            "target_exists",
        ),
        (invalid, "config_invalid"),
        (remove_target(EXISTING, "nope").unwrap_err(), "unknown_target"),
    ];
    for (error, reason) in cases {
        assert_eq!(error.reason(), reason, "{error:?}");
    }
}
