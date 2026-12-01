//! The whole program on Unix: the real `offbox` binary as the client, and the same binary
//! started through the target's connect command as the remote side.
//!
//! The "remote machine" is this machine. The mount maps a real folder to a symbolic link that
//! points at it, so the two sides see the same folder under different paths, as they do
//! across a network share.

#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::io::Write;
use std::process::{Command, Stdio};

use common::{BIN, World, start_long_running, stderr, stdout, summary};
use offbox_testkit::wait_until_gone;

#[test]
fn words_reach_the_program_unchanged() {
    let world = World::new();
    let output = world.run(&["run", "printf", "%s|", "a b", "it's", "", "$HOME", "-n"]);
    assert_eq!(stdout(&output), "a b|it's||$HOME|-n|");
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn a_script_runs_in_the_targets_shell() {
    let world = World::new();
    let output = world.run(&["run", "-c", "echo out; echo err >&2; exit 7"]);
    assert_eq!(stdout(&output), "out\n");
    assert!(stderr(&output).starts_with("err\n"), "{}", stderr(&output));
    assert_eq!(output.status.code(), Some(7));
    assert!(summary(&output).starts_with("offbox: exit 7 after "), "{}", summary(&output));
}

#[test]
fn the_exit_code_of_the_command_is_passed_through() {
    let world = World::new();
    for code in [0, 1, 42, 125, 255] {
        let output = world.run(&["run", "-c", &format!("exit {code}")]);
        assert_eq!(output.status.code(), Some(code));
        assert!(summary(&output).starts_with(&format!("offbox: exit {code} after ")));
    }
}

#[test]
fn the_command_runs_in_the_remote_folder_that_matches_the_current_folder() {
    let world = World::new();
    std::fs::create_dir(world.real.join("sub")).unwrap();
    let output = world.offbox().current_dir(world.real.join("sub")).args(["run", "-c", "pwd -P"]).output().unwrap();
    assert_eq!(stdout(&output), format!("{}\n", world.real("sub")));
}

#[test]
fn dash_c_names_the_folder_to_run_in() {
    let world = World::new();
    std::fs::create_dir(world.real.join("sub")).unwrap();
    let output =
        world.offbox().current_dir("/").args(["run", "-C", &world.real("sub"), "-c", "pwd -P"]).output().unwrap();
    assert_eq!(stdout(&output), format!("{}\n", world.real("sub")));

    let relative = world.offbox().args(["run", "-C", "sub", "-c", "pwd -P"]).output().unwrap();
    assert_eq!(stdout(&relative), format!("{}\n", world.real("sub")));
}

#[test]
fn local_paths_in_the_command_become_remote_paths() {
    let world = World::new();
    let script = format!("printf %s {} > seen-script.txt", world.real("x"));
    assert_eq!(world.run(&["run", "-c", &script]).status.code(), Some(0));
    assert_eq!(std::fs::read_to_string(world.real.join("seen-script.txt")).unwrap(), world.link("x"));

    let output = world.run(&["run", "sh", "-c", "printf %s \"$1\" > seen-words.txt", "sh", &world.real("y")]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(std::fs::read_to_string(world.real.join("seen-words.txt")).unwrap(), world.link("y"));
}

#[test]
fn remote_paths_in_the_output_become_local_paths() {
    let world = World::new();
    let script = format!("echo '{}:1: error'; echo '{}' >&2", world.link("sub/a.c"), world.link("b.c"));
    let output = world.run(&["run", "-c", &script]);
    assert_eq!(stdout(&output), format!("{}:1: error\n", world.real("sub/a.c")));
    assert!(stderr(&output).starts_with(&format!("{}\n", world.real("b.c"))), "{}", stderr(&output));
}

#[test]
fn no_path_rewrite_leaves_both_directions_alone() {
    let world = World::new();
    let script = format!("echo {}; printf %s {} > raw.txt", world.link("a"), world.real("x"));
    let output = world.run(&["run", "--no-path-rewrite", "-c", &script]);
    assert_eq!(stdout(&output), format!("{}\n", world.link("a")));
    assert_eq!(std::fs::read_to_string(world.real.join("raw.txt")).unwrap(), world.real("x"));
}

#[test]
fn the_environment_of_the_target_is_set() {
    let world = World::new();
    world.write_config(&format!("{}[targets.here.env]\nOFFBOX_E2E = \"v a l\"\n", world.target("here", &world.link)));
    let output = world.run(&["run", "-c", "echo \"$OFFBOX_E2E\""]);
    assert_eq!(stdout(&output), "v a l\n");
}

#[test]
fn the_full_output_is_saved_to_a_log_named_in_the_summary() {
    let world = World::new();
    let output = world.run(&["run", "-c", &format!("echo out {}; echo err >&2", world.link("f"))]);
    let logs = world.log_files();
    assert_eq!(logs.len(), 1);
    let log = std::fs::read_to_string(&logs[0]).unwrap();
    assert!(log.contains(&format!("out {}\n", world.real("f"))), "{log}");
    assert!(log.contains("err\n"), "{log}");
    assert!(summary(&output).ends_with(&format!("; log: {}", logs[0].display())), "{}", summary(&output));
}

#[test]
fn no_log_writes_no_log() {
    let world = World::new();
    let output = world.run(&["run", "--no-log", "-c", "echo x"]);
    assert_eq!(stdout(&output), "x\n");
    assert!(world.log_files().is_empty());
    assert!(summary(&output).starts_with("offbox: exit 0 after "), "{}", summary(&output));
    assert!(!summary(&output).contains("log:"), "{}", summary(&output));
}

#[test]
fn old_logs_are_removed() {
    let world = World::new();
    world.write_config(&format!("[logs]\nkeep = 2\n\n{}", world.target("here", &world.link)));
    for _ in 0..4 {
        world.run(&["run", "-c", "echo x"]);
    }
    assert_eq!(world.log_files().len(), 2);
}

#[test]
fn a_command_killed_by_a_signal_gives_128_plus_the_signal() {
    let world = World::new();
    let output = world.run(&["run", "-c", "kill -KILL $$"]);
    assert_eq!(output.status.code(), Some(137));
    assert!(summary(&output).starts_with("offbox: killed by signal 9 (SIGKILL) after "), "{}", summary(&output));
}

#[test]
fn a_program_that_does_not_exist_gives_the_shells_not_found_code() {
    let world = World::new();
    let output = world.run(&["run", "offbox-no-such-program"]);
    assert_eq!(output.status.code(), Some(127));
    assert!(summary(&output).starts_with("offbox: exit 127 after "), "{}", summary(&output));
}

#[test]
fn large_output_arrives_complete() {
    let world = World::new();
    let output = world.run(&["run", "-c", "i=0; while [ $i -lt 20000 ]; do echo \"line $i\"; i=$((i+1)); done"]);
    let text = stdout(&output);
    assert_eq!(text.lines().count(), 20000);
    assert_eq!(text.lines().last(), Some("line 19999"));
}

#[test]
fn a_script_can_come_from_standard_input() {
    let world = World::new();
    let mut client = world
        .offbox()
        .args(["run", "--script-file", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    client.stdin.take().unwrap().write_all(b"echo from stdin\nexit 4\n").unwrap();
    let output = client.wait_with_output().unwrap();
    assert_eq!(stdout(&output), "from stdin\n");
    assert_eq!(output.status.code(), Some(4));
}

#[test]
fn a_script_can_come_from_a_local_file() {
    let world = World::new();
    let script = world.root.join("build.sh");
    std::fs::write(&script, "echo from file\n").unwrap();
    let output = world.run(&["run", "--script-file", &script.to_string_lossy()]);
    assert_eq!(stdout(&output), "from file\n");
}

#[test]
fn a_folder_outside_every_mount_is_an_error() {
    let world = World::new();
    let output = world.run(&["run", "-C", "/", "true"]);
    assert_eq!(output.status.code(), Some(125));
    let message = stderr(&output);
    assert!(message.starts_with("offbox: error[not_mounted]: '/' is not inside a mounted folder"), "{message}");
    assert!(message.contains(&world.real.display().to_string()), "{message}");
    assert!(!message.contains("offbox: exit"), "{message}");
}

#[test]
fn a_remote_folder_that_does_not_exist_is_an_error() {
    let world = World::new();
    world.write_config(&world.target("here", &world.root.join("nowhere")));
    let output = world.run(&["run", "true"]);
    assert_eq!(output.status.code(), Some(125));
    assert!(stderr(&output).contains("does not exist on the remote machine"), "{}", stderr(&output));
}

#[test]
fn a_connect_program_that_does_not_exist_is_an_error() {
    let world = World::new();
    world.write_config(&world.target_connecting_with("['offbox-no-such-program']"));
    let output = world.run(&["run", "true"]);
    assert_eq!(output.status.code(), Some(125));
    assert!(stderr(&output).contains("'offbox-no-such-program' was not found on this machine"), "{}", stderr(&output));
}

#[test]
fn a_remote_side_without_offbox_is_an_error_that_shows_what_it_printed() {
    let world = World::new();
    world.write_config(&world.target_connecting_with("['sh', '-c', 'echo oops: no offbox here; exit 127']"));
    let output = world.run(&["run", "true"]);
    assert_eq!(output.status.code(), Some(125));
    let message = stderr(&output);
    assert!(message.contains("offbox serve did not start on the remote side"), "{message}");
    assert!(message.contains("oops: no offbox here"), "{message}");
    assert!(message.contains("exited with code 127"), "{message}");
}

#[test]
fn output_before_serve_starts_is_ignored() {
    let world = World::new();
    world.write_config(&world.target_connecting_with(&format!("['sh', '-c', 'echo welcome; exec \"{BIN}\" serve']")));
    let output = world.run(&["run", "-c", "echo ok"]);
    assert_eq!(stdout(&output), "ok\n");
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn the_same_root_in_two_targets_needs_a_target_name() {
    let world = World::new();
    world.write_config(&format!("{}{}", world.target("here", &world.link), world.target("there", &world.link)));
    let output = world.run(&["run", "-c", "echo x"]);
    assert_eq!(output.status.code(), Some(125));
    assert!(stderr(&output).contains("choose one with -t <TARGET>"), "{}", stderr(&output));

    let chosen = world.run(&["run", "-t", "there", "-c", "echo x"]);
    assert_eq!(stdout(&chosen), "x\n");
}

#[test]
fn killing_the_client_ends_the_remote_process_tree() {
    let world = World::new();
    let (mut client, background) = start_long_running(&world);
    client.kill().unwrap();
    client.wait().unwrap();
    wait_until_gone(background);
}

#[test]
fn a_termination_request_cancels_the_command() {
    let world = World::new();
    let (client, background) = start_long_running(&world);
    Command::new("kill").args(["-TERM", &client.id().to_string()]).status().unwrap();
    let output = client.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(130));
    assert!(summary(&output).starts_with("offbox: cancelled after "), "{}", summary(&output));
    wait_until_gone(background);
}

#[test]
fn doctor_reports_a_working_target() {
    let world = World::new();
    let output = world.run(&["doctor"]);
    let report = stdout(&output);
    assert_eq!(output.status.code(), Some(0), "{report}");
    assert!(report.lines().all(|line| line.starts_with("ok ")), "{report}");
    assert!(report.contains("are the same folder"), "{report}");
    assert!(report.contains("passes exit codes on"), "{report}");
    let leftovers: Vec<_> = std::fs::read_dir(&world.real).unwrap().collect();
    assert!(leftovers.is_empty(), "doctor must remove its test file");
}

#[test]
fn doctor_fails_when_the_two_roots_are_different_folders() {
    let world = World::new();
    let other = world.root.join("other");
    std::fs::create_dir(&other).unwrap();
    world.write_config(&world.target("here", &other));
    let output = world.run(&["doctor"]);
    let report = stdout(&output);
    assert_eq!(output.status.code(), Some(1), "{report}");
    assert!(
        report.lines().any(|line| line.starts_with("FAIL[not_same_folder] ") && line.contains("not the same folder")),
        "{report}"
    );
    assert!(std::fs::read_dir(&other).unwrap().next().is_none(), "doctor must remove its test file");
}

#[test]
fn doctor_fails_when_the_remote_side_does_not_answer() {
    let world = World::new();
    world.write_config(&world.target_connecting_with("['sh', '-c', 'exit 3']"));
    let output = world.run(&["doctor"]);
    let report = stdout(&output);
    assert_eq!(output.status.code(), Some(1), "{report}");
    assert!(
        report.lines().any(|line| line.starts_with("FAIL[no_serve] ") && line.contains("offbox serve did not start")),
        "{report}"
    );
}

#[test]
fn doctor_fails_when_the_local_root_is_missing() {
    let world = World::new();
    let missing = world.root.join("not-connected");
    world.write_config(
        &world.target("here", &world.link).replace(&world.real.display().to_string(), &missing.display().to_string()),
    );
    let output = world.run(&["doctor"]);
    let report = stdout(&output);
    assert_eq!(output.status.code(), Some(1), "{report}");
    assert!(report.lines().any(|line| line.starts_with("FAIL[local_root_missing] ")), "{report}");
}

#[test]
fn doctor_can_answer_as_json() {
    let world = World::new();
    let output = world.run(&["doctor", "--json"]);
    assert_eq!(output.status.code(), Some(0), "{}", stdout(&output));
    let answer: serde_json::Value = serde_json::from_str(&stdout(&output)).unwrap();
    let findings = answer["findings"].as_array().unwrap();
    assert!(!findings.is_empty());
    for finding in findings {
        assert_eq!(finding["target"], "here", "{finding}");
        assert_eq!(finding["level"], "ok", "{finding}");
        assert_eq!(finding["reason"], serde_json::Value::Null, "{finding}");
    }

    let other = world.root.join("other");
    std::fs::create_dir(&other).unwrap();
    world.write_config(&world.target("here", &other));
    let failing = world.run(&["doctor", "--json"]);
    assert_eq!(failing.status.code(), Some(1), "{}", stdout(&failing));
    let answer: serde_json::Value = serde_json::from_str(&stdout(&failing)).unwrap();
    let reasons: Vec<&str> =
        answer["findings"].as_array().unwrap().iter().filter_map(|f| f["reason"].as_str()).collect();
    assert_eq!(reasons, ["not_same_folder"]);
}

#[test]
fn path_converts_in_both_directions() {
    let world = World::new();
    let to_remote = world.run(&["path", &world.real("sub/x")]);
    assert_eq!(stdout(&to_remote), format!("{}\n", world.link("sub/x")));

    let relative = world.run(&["path", "sub/x"]);
    assert_eq!(stdout(&relative), format!("{}\n", world.link("sub/x")));

    let to_local = world.run(&["path", "--to-local", &world.link("sub/x")]);
    assert_eq!(stdout(&to_local), format!("{}\n", world.real("sub/x")));

    let outside = world.run(&["path", "/etc/hosts"]);
    assert_eq!(outside.status.code(), Some(125));
}

#[test]
fn wrong_usage_gives_125_and_help_gives_0() {
    let world = World::new();
    assert_eq!(world.run(&["run"]).status.code(), Some(125));
    assert_eq!(world.run(&["no-such-command"]).status.code(), Some(125));
    assert_eq!(world.run(&["run", "-c", "echo x", "extra"]).status.code(), Some(125));
    assert_eq!(world.run(&[]).status.code(), Some(125));

    let help = world.run(&["--help"]);
    assert_eq!(help.status.code(), Some(0));
    assert!(stdout(&help).contains("offbox run"), "{}", stdout(&help));
    assert_eq!(world.run(&["--version"]).status.code(), Some(0));
}

#[test]
fn a_missing_configuration_file_is_an_error_that_names_the_file() {
    let world = World::new();
    std::fs::remove_file(&world.config).unwrap();
    let output = world.run(&["run", "true"]);
    assert_eq!(output.status.code(), Some(125));
    assert!(stderr(&output).contains(&world.config.display().to_string()), "{}", stderr(&output));
}
