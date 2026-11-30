//! Runs the built invocations with a real `sh` to check what the program receives.

#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::process::{Command, Output};

use offbox_shell::{Invocation, Shell};
use proptest::prelude::*;

fn sh() -> Shell {
    Shell::Posix { program: "sh".to_string(), login: false }
}

fn run(invocation: &Invocation) -> Output {
    Command::new(&invocation.program).args(&invocation.args).output().unwrap()
}

/// Runs `printf '%s\0' args...` through the shell and returns what printf received.
fn echo_arguments(args: &[String]) -> Vec<String> {
    let mut command = vec!["printf".to_string(), "%s\\0".to_string()];
    command.extend_from_slice(args);
    let output = run(&sh().words(&command).unwrap());
    assert!(output.status.success(), "{output:?}");
    let mut received: Vec<String> =
        output.stdout.split(|byte| *byte == 0).map(|part| String::from_utf8(part.to_vec()).unwrap()).collect();
    received.pop(); // the piece after the final NUL
    received
}

#[test]
fn arguments_with_shell_syntax_arrive_unchanged() {
    let args: Vec<String> =
        ["a b", "it's", "\"q\"", "$HOME", "`id`", "back\\slash", "", "*", "-n", "a;b|c&d", "한글", "new\nline"]
            .iter()
            .map(|arg| (*arg).to_string())
            .collect();
    assert_eq!(echo_arguments(&args), args);
}

#[test]
fn the_exit_code_of_the_program_is_the_exit_code_of_the_invocation() {
    let command: Vec<String> = ["sh", "-c", "exit 7"].iter().map(|word| (*word).to_string()).collect();
    assert_eq!(run(&sh().words(&command).unwrap()).status.code(), Some(7));
}

#[test]
fn a_script_runs_as_shell_code() {
    let output = run(&sh().script("echo \"$((1 + 2))\"; exit 3").unwrap());
    assert_eq!(output.stdout, b"3\n");
    assert_eq!(output.status.code(), Some(3));
}

#[test]
fn a_program_that_does_not_exist_gives_the_shells_not_found_code() {
    let command = vec!["offbox-no-such-program".to_string()];
    assert_eq!(run(&sh().words(&command).unwrap()).status.code(), Some(127));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn any_arguments_arrive_unchanged(args in prop::collection::vec("[^\\x00]{0,16}", 1..6)) {
        prop_assert_eq!(echo_arguments(&args), args);
    }
}
