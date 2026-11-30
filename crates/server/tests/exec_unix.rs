//! Running a command through a session, on Unix.

#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::time::{Duration, Instant};

use common::Client;
use offbox_protocol::{ClientMessage, ExitStatus, ProbeRequest, ServerMessage};
use offbox_server::{End, Options};
use offbox_testkit::{is_running, wait_until_gone};

/// A script whose root waits for a background process and prints that process's id first.
const PRINT_PID_AND_WAIT: &str = "sleep 300 & echo $!; wait";

fn start() -> Client {
    Client::start(Options::default())
}

fn background_pid(client: &mut Client) -> u32 {
    client.read_stdout_line().trim().parse().unwrap()
}

#[test]
fn output_and_the_exit_code_are_reported() {
    let mut client = start();
    let finished = client.run_sh("echo out; echo err >&2; exit 7");
    assert_eq!(finished.stdout, b"out\n");
    assert_eq!(finished.stderr, b"err\n");
    assert_eq!(finished.status, ExitStatus::Code(7));
    assert_eq!(client.recv(), None, "nothing follows the exit");
    assert_eq!(client.end(), End::Finished);
}

#[test]
fn a_command_ended_by_a_signal_reports_the_signal() {
    let mut client = start();
    assert_eq!(client.run_sh("kill -KILL $$").status, ExitStatus::Signal(9));
}

#[test]
fn the_command_runs_in_the_requested_folder_with_the_requested_environment() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path().canonicalize().unwrap();
    let mut client = start();
    client.exec(
        &cwd.to_string_lossy(),
        "sh",
        &["-c", "pwd -P; echo \"$OFFBOX_TEST_VALUE\""],
        &[("OFFBOX_TEST_VALUE", "a b")],
    );
    client.expect_started();
    let (stdout, _, status) = client.until_exit();
    assert_eq!(String::from_utf8(stdout).unwrap(), format!("{}\na b\n", cwd.display()));
    assert_eq!(status, ExitStatus::Code(0));
}

#[test]
fn arguments_reach_the_program_unchanged() {
    let mut client = start();
    client.exec("/", "printf", &["%s|", "a b", "it's", "\"q\"", "", "$HOME"], &[]);
    client.expect_started();
    let (stdout, _, _) = client.until_exit();
    assert_eq!(stdout, b"a b|it's|\"q\"||$HOME|");
}

#[test]
fn the_command_reads_an_empty_stdin() {
    let mut client = start();
    assert_eq!(client.run_sh("cat; echo done").stdout, b"done\n");
}

#[test]
fn large_output_arrives_complete_and_in_order() {
    let mut client = start();
    let finished = client.run_sh("i=0; while [ $i -lt 20000 ]; do echo \"line $i\"; i=$((i+1)); done");
    let text = String::from_utf8(finished.stdout).unwrap();
    let mut expected = String::new();
    for i in 0..20000 {
        expected.push_str(&format!("line {i}\n"));
    }
    assert_eq!(text.len(), expected.len());
    assert!(text == expected);
}

#[test]
fn probes_may_come_before_the_command() {
    let mut client = start();
    client.send(ClientMessage::Probe(ProbeRequest::Stat { path: "/".to_string() }));
    assert!(matches!(client.recv(), Some(ServerMessage::ProbeResult(_))));
    assert_eq!(client.run_sh("exit 0").status, ExitStatus::Code(0));
}

#[test]
fn cancel_ends_the_whole_tree_and_reports_how_the_root_ended() {
    let mut client = start();
    client.sh(PRINT_PID_AND_WAIT);
    client.expect_started();
    let background = background_pid(&mut client);

    client.send(ClientMessage::Cancel);
    let (_, _, status) = client.until_exit();
    assert_eq!(status, ExitStatus::Signal(15));
    wait_until_gone(background);
    assert_eq!(client.end(), End::Finished);
}

#[test]
fn a_client_that_goes_away_takes_the_tree_with_it() {
    let mut client = start();
    client.sh(PRINT_PID_AND_WAIT);
    let root = client.expect_started();
    let background = background_pid(&mut client);

    client.hang_up();
    assert_eq!(client.end(), End::ClientGone);
    wait_until_gone(root);
    wait_until_gone(background);
}

#[test]
fn a_client_that_falls_silent_takes_the_tree_with_it() {
    let options = Options { heartbeat_timeout: Duration::from_millis(300), ..Options::default() };
    let mut client = Client::start(options);
    client.sh(PRINT_PID_AND_WAIT);
    client.expect_started();
    let background = background_pid(&mut client);

    let started = Instant::now();
    assert_eq!(client.end(), End::ClientGone);
    assert!(started.elapsed() < Duration::from_secs(5));
    wait_until_gone(background);
}

#[test]
fn pings_keep_the_command_running() {
    let options = Options { heartbeat_timeout: Duration::from_millis(400), ..Options::default() };
    let mut client = Client::start(options);
    client.sh(PRINT_PID_AND_WAIT);
    client.expect_started();
    let background = background_pid(&mut client);

    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(100));
        client.send(ClientMessage::Ping);
    }
    assert!(is_running(background));
    client.send(ClientMessage::Cancel);
    client.until_exit();
}

#[test]
fn a_process_left_behind_by_the_root_does_not_delay_the_exit() {
    let mut client = start();
    client.sh("sleep 300 & echo $!");
    client.expect_started();
    let background = background_pid(&mut client);

    let started = Instant::now();
    let (_, _, status) = client.until_exit();
    assert_eq!(status, ExitStatus::Code(0));
    assert!(started.elapsed() < Duration::from_secs(5));
    wait_until_gone(background);
}

#[test]
fn a_tree_that_ignores_cancel_is_killed_after_the_grace_period() {
    let options = Options { grace: Duration::from_millis(300), ..Options::default() };
    let mut client = Client::start(options);
    client.sh("trap '' TERM; echo ready; sleep 300");
    client.expect_started();
    assert_eq!(client.read_stdout_line(), "ready\n");

    client.send(ClientMessage::Cancel);
    let (_, _, status) = client.until_exit();
    assert_eq!(status, ExitStatus::Signal(9));
}
