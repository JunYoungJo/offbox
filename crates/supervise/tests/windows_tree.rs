//! Process trees on Windows: exit status, output, and ending the whole tree.

#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Read;
use std::time::{Duration, Instant};

use offbox_supervise::{Exit, SpawnError, Spec, Tree};

fn cmd(script: &str) -> Spec {
    Spec::new("cmd", ["/d", "/c", script])
}

#[test]
fn the_exit_code_of_the_root_is_reported() {
    let (tree, _pipes) = Tree::spawn(&cmd("exit 7")).unwrap();
    assert_eq!(tree.finish().unwrap(), Exit::Code(7));
}

#[test]
fn stdout_and_stderr_are_separate_pipes() {
    let (tree, mut pipes) = Tree::spawn(&cmd("echo out& echo err 1>&2")).unwrap();
    let (mut out, mut err) = (String::new(), String::new());
    pipes.stdout.take().unwrap().read_to_string(&mut out).unwrap();
    pipes.stderr.take().unwrap().read_to_string(&mut err).unwrap();
    assert_eq!((out.trim(), err.trim()), ("out", "err"));
    assert_eq!(tree.finish().unwrap(), Exit::Code(0));
}

#[test]
fn a_batch_file_name_without_its_extension_is_found_on_path() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("offbox-probe.cmd"), "@echo off\r\necho %~1\r\nexit /b 4\r\n").unwrap();
    let mut spec = Spec::new("offbox-probe", ["a b"]);
    let path = std::env::var("PATH").unwrap_or_default();
    spec.env = vec![("PATH".to_string(), format!("{};{path}", dir.path().display()))];
    let (tree, mut pipes) = Tree::spawn(&spec).unwrap();
    let mut out = String::new();
    pipes.stdout.take().unwrap().read_to_string(&mut out).unwrap();
    assert_eq!(out.trim(), "a b");
    assert_eq!(tree.finish().unwrap(), Exit::Code(4));
}

#[test]
fn a_missing_program_is_reported_as_not_found() {
    let result = Tree::spawn(&Spec::new("offbox-no-such-program", Vec::<String>::new()));
    assert!(matches!(result, Err(SpawnError::NotFound(_))));
}

#[test]
fn terminate_ends_the_whole_tree() {
    // cmd starts ping and waits for it; both are in the job.
    let (tree, mut pipes) = Tree::spawn(&cmd("ping -n 300 127.0.0.1")).unwrap();
    let started = Instant::now();
    tree.terminate(Duration::from_secs(1));
    tree.finish().unwrap();
    // The pipe ends only when every process holding it is gone.
    let mut out = Vec::new();
    pipes.stdout.take().unwrap().read_to_end(&mut out).unwrap();
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn dropping_a_running_tree_kills_it() {
    let (tree, mut pipes) = Tree::spawn(&cmd("ping -n 300 127.0.0.1")).unwrap();
    let started = Instant::now();
    drop(tree);
    let mut out = Vec::new();
    pipes.stdout.take().unwrap().read_to_end(&mut out).unwrap();
    assert!(started.elapsed() < Duration::from_secs(10));
}
