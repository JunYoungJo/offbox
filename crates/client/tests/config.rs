//! Reading the configuration file.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use offbox_client::config::{Config, ConfigError, DEFAULT_KEPT_LOGS, Defaults, Target, config_path};
use offbox_shell::Shell;

fn defaults() -> Defaults {
    Defaults { ssh_program: "ssh".to_string() }
}

fn parse(text: &str) -> Result<Config, ConfigError> {
    Config::parse(text, &defaults())
}

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|word| (*word).to_string()).collect()
}

/// The message of the error that parsing `text` gives.
fn problem(text: &str) -> String {
    parse(text).unwrap_err().to_string()
}

const FULL: &str = r#"
[logs]
keep = 7

[targets.build]
ssh = "build-server"
remote_bin = 'C:\tools\offbox.exe'
shell = "powershell"

[targets.build.env]
MSBUILDDISABLENODEREUSE = "1"

[[targets.build.mounts]]
local = 'Z:\'
remote = 'D:\src'

[[targets.build.mounts]]
local = 'Y:\'
remote = 'D:\build'

[targets.sandbox]
connect = ["docker", "exec", "-i", "dev", "offbox", "serve"]
shell = { name = "bash", program = "/usr/local/bin/bash", login = true }

[[targets.sandbox.mounts]]
local = "/Users/me/work/proj"
remote = "/workspace"
"#;

const MINIMAL: &str = r#"
[targets.box]
ssh = "me@host"

[[targets.box.mounts]]
local = "/mnt/src"
remote = "/srv/src"
"#;

#[test]
fn a_full_file_is_read() {
    let config = parse(FULL).unwrap();
    assert_eq!(config.kept_logs, 7);
    let names: Vec<&str> = config.targets.iter().map(|target| target.name.as_str()).collect();
    assert_eq!(names, ["build", "sandbox"]);

    let build = config.target("build").unwrap();
    assert_eq!(build.shell, Some(Shell::PowerShell { program: "powershell".to_string() }));
    assert_eq!(build.env.get("MSBUILDDISABLENODEREUSE").map(String::as_str), Some("1"));
    assert_eq!(build.mounts.to_remote(r"Z:\proj").unwrap().path, r"D:\src\proj");
    assert_eq!(build.mounts.to_remote(r"Y:\out").unwrap().path, r"D:\build\out");

    let sandbox = config.target("sandbox").unwrap();
    assert_eq!(sandbox.connect, words(&["docker", "exec", "-i", "dev", "offbox", "serve"]));
    assert_eq!(sandbox.shell, Some(Shell::Posix { program: "/usr/local/bin/bash".to_string(), login: true }));
}

#[test]
fn an_ssh_target_becomes_a_connect_command() {
    let config = parse(FULL).unwrap();
    assert_eq!(
        config.target("build").unwrap().connect,
        words(&[
            "ssh",
            "-T",
            "-o",
            "BatchMode=yes",
            "-o",
            "ConnectTimeout=10",
            "-o",
            "ServerAliveInterval=15",
            "-o",
            "ServerAliveCountMax=3",
            "build-server",
            r"C:\tools\offbox.exe",
            "serve",
        ])
    );
}

#[test]
fn what_the_file_leaves_out_gets_its_default() {
    let config = parse(MINIMAL).unwrap();
    assert_eq!(config.kept_logs, DEFAULT_KEPT_LOGS);
    let target = config.target("box").unwrap();
    assert_eq!(target.shell, None);
    assert!(target.env.is_empty());
    assert_eq!(target.connect[target.connect.len() - 3..], words(&["me@host", "offbox", "serve"]));
}

#[test]
fn the_ssh_program_comes_from_the_file_or_from_the_machine() {
    let machine = Defaults { ssh_program: r"C:\Windows\System32\OpenSSH\ssh.exe".to_string() };
    let from_machine = Config::parse(MINIMAL, &machine).unwrap();
    assert_eq!(from_machine.targets[0].connect[0], r"C:\Windows\System32\OpenSSH\ssh.exe");

    let with_program = MINIMAL.replace("ssh = \"me@host\"", "ssh = \"me@host\"\nssh_program = \"/opt/bin/ssh\"");
    let from_file = Config::parse(&with_program, &machine).unwrap();
    assert_eq!(from_file.targets[0].connect[0], "/opt/bin/ssh");
}

#[test]
fn a_shell_can_be_given_by_name_alone() {
    let text = MINIMAL.replace("ssh = \"me@host\"", "ssh = \"me@host\"\nshell = \"zsh\"");
    let config = parse(&text).unwrap();
    assert_eq!(config.targets[0].shell, Some(Shell::Posix { program: "zsh".to_string(), login: false }));
}

#[test]
fn unknown_keys_are_errors() {
    assert!(problem(&format!("colour = true\n{MINIMAL}")).contains("colour"));
    assert!(problem(&MINIMAL.replace("ssh = ", "sssh = ")).contains("sssh"));
    assert!(problem(&MINIMAL.replace("remote = ", "remotee = ")).contains("remotee"));
}

#[test]
fn text_that_is_not_toml_is_an_error() {
    assert!(matches!(parse("[targets.box"), Err(ConfigError::Syntax(_))));
}

#[test]
fn a_file_without_targets_shares_nothing() {
    assert!(parse("").unwrap().targets.is_empty());
    assert!(parse("[logs]\nkeep = 3\n").unwrap().targets.is_empty());
}

#[test]
fn a_host_alone_makes_a_target_without_folders_for_checking_the_connection() {
    let target = Target::ssh_only("me@host", None, &defaults()).unwrap();
    let config = parse(MINIMAL).unwrap();
    assert_eq!(target.connect, config.target("box").unwrap().connect);
    assert!(target.mounts.mounts().is_empty());

    let elsewhere = Target::ssh_only("me@host", Some(r"D:\tools\offbox.exe"), &defaults()).unwrap();
    assert_eq!(elsewhere.connect[elsewhere.connect.len() - 2..], words(&[r"D:\tools\offbox.exe", "serve"]));

    let error = Target::ssh_only("-oProxyCommand=evil", None, &defaults()).unwrap_err();
    assert!(error.to_string().contains("must not start with '-'"), "{error}");
}

#[test]
fn a_target_needs_exactly_one_way_to_connect() {
    let both = MINIMAL.replace("ssh = \"me@host\"", "ssh = \"me@host\"\nconnect = [\"x\"]");
    assert_eq!(problem(&both), "target 'box': give either ssh or connect, not both");

    let neither = MINIMAL.replace("ssh = \"me@host\"", "");
    assert_eq!(problem(&neither), "target 'box': give ssh (a host to reach with ssh) or connect (a command)");

    let empty = MINIMAL.replace("ssh = \"me@host\"", "connect = []");
    assert_eq!(problem(&empty), "target 'box': connect must name a program");
}

#[test]
fn ssh_settings_do_not_apply_to_a_connect_command() {
    let text = MINIMAL.replace("ssh = \"me@host\"", "connect = [\"x\"]\nremote_bin = \"/opt/offbox\"");
    assert_eq!(problem(&text), "target 'box': remote_bin and ssh_program only apply together with ssh");
}

#[test]
fn an_ssh_host_cannot_look_like_an_option() {
    let text = MINIMAL.replace("me@host", "-oProxyCommand=evil");
    assert_eq!(problem(&text), "target 'box': the ssh host '-oProxyCommand=evil' must not start with '-'");
}

#[test]
fn a_target_needs_a_mount() {
    let text = "[targets.box]\nssh = \"host\"\n";
    assert_eq!(problem(text), "target 'box': define at least one mount ([[targets.box.mounts]])");
}

#[test]
fn a_bad_mount_is_reported_with_its_position() {
    let relative = MINIMAL.replace("/mnt/src", "mnt/src");
    assert_eq!(problem(&relative), "target 'box': mount 1: local root: 'mnt/src' is not an absolute path");

    let twice = format!("{MINIMAL}\n[[targets.box.mounts]]\nlocal = \"/mnt/src/\"\nremote = \"/srv/other\"\n");
    assert_eq!(problem(&twice), "target 'box': the local root '/mnt/src' is used by more than one mount");
}

#[test]
fn a_shell_must_be_one_that_is_supported() {
    let unknown = MINIMAL.replace("ssh = \"me@host\"", "ssh = \"me@host\"\nshell = \"fish\"");
    assert_eq!(
        problem(&unknown),
        "target 'box': unknown shell 'fish'; supported: sh, bash, zsh, dash, ksh, powershell, pwsh"
    );

    let login = MINIMAL.replace("ssh = \"me@host\"", "ssh = \"me@host\"\nshell = { name = \"pwsh\", login = true }");
    assert_eq!(problem(&login), "target 'box': login only applies to sh-like shells, not to pwsh");
}

#[test]
fn a_missing_file_is_reported_with_its_path() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let error = Config::load(&path, &defaults()).unwrap_err();
    assert!(matches!(&error, ConfigError::Read { path: reported, .. } if *reported == path));
    assert!(error.to_string().contains("config.toml"));

    std::fs::write(&path, MINIMAL).unwrap();
    assert_eq!(Config::load(&path, &defaults()).unwrap().targets.len(), 1);
}

fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
    move |name| pairs.iter().find(|(key, _)| *key == name).map(|(_, value)| (*value).to_string())
}

#[test]
fn the_file_named_in_the_environment_wins() {
    let vars = [("OFFBOX_CONFIG", "/tmp/custom.toml"), ("HOME", "/home/me"), ("APPDATA", r"C:\Roaming")];
    assert_eq!(config_path(env(&vars), false), Some(PathBuf::from("/tmp/custom.toml")));
    assert_eq!(config_path(env(&vars), true), Some(PathBuf::from("/tmp/custom.toml")));
}

#[test]
fn unix_uses_the_xdg_folder_or_dot_config() {
    let xdg = [("XDG_CONFIG_HOME", "/xdg"), ("HOME", "/home/me")];
    assert_eq!(config_path(env(&xdg), false), Some(PathBuf::from("/xdg").join("offbox").join("config.toml")));

    let home = [("HOME", "/home/me")];
    let expected = PathBuf::from("/home/me").join(".config").join("offbox").join("config.toml");
    assert_eq!(config_path(env(&home), false), Some(expected));

    assert_eq!(config_path(env(&[]), false), None);
}

#[test]
fn windows_uses_the_roaming_application_data_folder() {
    let vars = [("APPDATA", r"C:\Users\me\AppData\Roaming"), ("HOME", "/home/me")];
    let expected = PathBuf::from(r"C:\Users\me\AppData\Roaming").join("offbox").join("config.toml");
    assert_eq!(config_path(env(&vars), true), Some(expected));
    assert_eq!(config_path(env(&[]), true), None);
}
