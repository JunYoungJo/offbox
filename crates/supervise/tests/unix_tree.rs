//! Process trees on Unix: exit status, output, and ending the whole tree.

#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead, BufReader, Read};
use std::time::{Duration, Instant};

use offbox_supervise::{Exit, Pipes, SpawnError, Spec, Tree};
use offbox_testkit::{is_running, wait_until_gone};

fn sh(script: &str) -> (Tree, Pipes) {
    Tree::spawn(&Spec::new("sh", ["-c", script])).unwrap()
}

/// Reads the first line of the output: the tests print the pid of a background process.
fn read_pid(reader: &mut impl BufRead) -> u32 {
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    line.trim().parse().unwrap()
}

#[test]
fn the_exit_code_of_the_root_is_reported() {
    let (tree, _pipes) = sh("exit 7");
    assert_eq!(tree.finish().unwrap(), Exit::Code(7));
}

#[test]
fn a_root_ended_by_a_signal_reports_the_signal() {
    let (tree, _pipes) = sh("kill -KILL $$");
    assert_eq!(tree.finish().unwrap(), Exit::Signal(9));
}

#[test]
fn finish_can_be_called_again() {
    let (tree, _pipes) = sh("exit 3");
    assert_eq!(tree.finish().unwrap(), Exit::Code(3));
    assert_eq!(tree.finish().unwrap(), Exit::Code(3));
}

#[test]
fn stdout_and_stderr_are_separate_pipes() {
    let (tree, mut pipes) = sh("echo out; echo err >&2");
    let (mut out, mut err) = (String::new(), String::new());
    pipes.stdout.take().unwrap().read_to_string(&mut out).unwrap();
    pipes.stderr.take().unwrap().read_to_string(&mut err).unwrap();
    assert_eq!((out.as_str(), err.as_str()), ("out\n", "err\n"));
    assert_eq!(tree.finish().unwrap(), Exit::Code(0));
}

#[test]
fn stdin_is_empty_unless_a_pipe_is_asked_for() {
    let (tree, mut pipes) = sh("cat; echo done");
    let mut out = String::new();
    pipes.stdout.take().unwrap().read_to_string(&mut out).unwrap();
    assert_eq!(out, "done\n");
    assert_eq!(tree.finish().unwrap(), Exit::Code(0));
}

#[test]
fn the_working_directory_and_environment_are_applied() {
    let dir = tempfile::tempdir().unwrap();
    let mut spec = Spec::new("sh", ["-c", "pwd -P; echo \"$OFFBOX_TEST_VALUE\""]);
    spec.cwd = Some(dir.path().to_path_buf());
    spec.env = vec![("OFFBOX_TEST_VALUE".to_string(), "a b".to_string())];
    let (tree, mut pipes) = Tree::spawn(&spec).unwrap();
    let mut out = String::new();
    pipes.stdout.take().unwrap().read_to_string(&mut out).unwrap();
    let expected = format!("{}\na b\n", dir.path().canonicalize().unwrap().display());
    assert_eq!(out, expected);
    assert_eq!(tree.finish().unwrap(), Exit::Code(0));
}

#[test]
fn a_missing_program_is_reported_as_not_found() {
    let result = Tree::spawn(&Spec::new("offbox-no-such-program", Vec::<String>::new()));
    assert!(matches!(result, Err(SpawnError::NotFound(name)) if name == "offbox-no-such-program"));
}

#[test]
fn terminate_ends_the_descendants_too() {
    let (tree, mut pipes) = sh("sleep 300 & echo $!; wait");
    let background = read_pid(&mut BufReader::new(pipes.stdout.take().unwrap()));
    assert!(is_running(background));

    tree.terminate(Duration::from_secs(2));
    tree.finish().unwrap();
    wait_until_gone(background);
}

#[test]
fn terminate_lets_the_root_clean_up_first() {
    let (tree, mut pipes) = sh("trap 'echo bye; exit 5' TERM; echo ready; sleep 300 & wait");
    let mut stdout = BufReader::new(pipes.stdout.take().unwrap());
    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();
    assert_eq!(line, "ready\n");

    tree.terminate(Duration::from_secs(5));
    assert_eq!(tree.finish().unwrap(), Exit::Code(5));
    let mut rest = String::new();
    stdout.read_to_string(&mut rest).unwrap();
    assert_eq!(rest, "bye\n");
}

#[test]
fn a_tree_that_ignores_the_request_is_killed_after_the_grace_period() {
    let (tree, mut pipes) = sh("trap '' TERM; echo ready; sleep 300");
    let mut line = String::new();
    BufReader::new(pipes.stdout.take().unwrap()).read_line(&mut line).unwrap();

    let started = Instant::now();
    tree.terminate(Duration::from_millis(300));
    assert_eq!(tree.finish().unwrap(), Exit::Signal(9));
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn finish_does_not_wait_for_a_descendant_that_outlives_the_root() {
    let (tree, mut pipes) = sh("sleep 300 & echo $!");
    let mut stdout = BufReader::new(pipes.stdout.take().unwrap());
    let background = read_pid(&mut stdout);

    let started = Instant::now();
    tree.wait_root().unwrap();
    assert!(is_running(background), "the descendant is still part of the tree until finish");
    assert_eq!(tree.finish().unwrap(), Exit::Code(0));
    assert!(started.elapsed() < Duration::from_secs(5));

    // The descendant held the output pipe open; once it is gone the pipe ends.
    let mut rest = String::new();
    stdout.read_to_string(&mut rest).unwrap();
    wait_until_gone(background);
}

#[test]
fn terminate_after_finish_does_nothing() {
    let (tree, _pipes) = sh("exit 0");
    tree.finish().unwrap();
    tree.terminate(Duration::from_secs(1));
    assert_eq!(tree.finish().unwrap(), Exit::Code(0));
}

#[test]
fn dropping_a_running_tree_kills_it() {
    let (tree, mut pipes) = sh("sleep 300 & echo $!; wait");
    let background = read_pid(&mut BufReader::new(pipes.stdout.take().unwrap()));
    let root = tree.pid();
    drop(tree);
    wait_until_gone(root);
    wait_until_gone(background);
}

#[test]
fn the_root_can_be_waited_for_from_another_thread() {
    let (tree, _pipes) = sh("sleep 300");
    let tree = std::sync::Arc::new(tree);
    let waiter = {
        let tree = tree.clone();
        std::thread::spawn(move || tree.wait_root())
    };
    std::thread::sleep(Duration::from_millis(100));
    tree.terminate(Duration::from_secs(2));
    waiter.join().unwrap().unwrap();
    assert_eq!(tree.finish().unwrap(), Exit::Signal(15));
}
