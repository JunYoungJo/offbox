//! The program and arguments built for each shell and command form.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use base64::Engine;
use offbox_shell::{Invocation, Shell, ShellError};

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|word| (*word).to_string()).collect()
}

fn sh() -> Shell {
    Shell::Posix { program: "sh".to_string(), login: false }
}

fn powershell() -> Shell {
    Shell::PowerShell { program: "powershell".to_string() }
}

/// The script inside a PowerShell `-EncodedCommand` argument.
fn decode_encoded_command(invocation: &Invocation) -> String {
    let encoded = invocation.args.last().unwrap();
    let bytes = base64::engine::general_purpose::STANDARD.decode(encoded).unwrap();
    let units: Vec<u16> = bytes.chunks(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
    String::from_utf16(&units).unwrap()
}

#[test]
fn shells_are_named_as_in_a_configuration_file() {
    for name in ["sh", "bash", "zsh", "dash", "ksh"] {
        assert_eq!(Shell::from_name(name), Some(Shell::Posix { program: name.to_string(), login: false }));
    }
    for name in ["powershell", "pwsh"] {
        assert_eq!(Shell::from_name(name), Some(Shell::PowerShell { program: name.to_string() }));
    }
    assert_eq!(Shell::from_name("fish"), None);
}

#[test]
fn the_default_shell_follows_the_remote_operating_system() {
    assert_eq!(Shell::default_for(true), powershell());
    assert_eq!(Shell::default_for(false), sh());
}

#[test]
fn posix_words_are_passed_as_positional_parameters_not_as_text() {
    let invocation = sh().words(&words(&["printf", "a b", "it's", ""])).unwrap();
    assert_eq!(invocation.program, "sh");
    assert_eq!(invocation.args, words(&["-c", r#""$0" "$@""#, "printf", "a b", "it's", ""]));
}

#[test]
fn a_posix_login_shell_gets_the_login_flag() {
    let shell = Shell::Posix { program: "bash".to_string(), login: true };
    assert_eq!(shell.words(&words(&["cargo", "build"])).unwrap().args[0], "-l");
    assert_eq!(shell.script("cargo build").unwrap().args, words(&["-l", "-c", "cargo build"]));
}

#[test]
fn a_posix_script_is_the_argument_of_dash_c() {
    let invocation = sh().script("make -j8 && ctest").unwrap();
    assert_eq!(invocation, Invocation { program: "sh".to_string(), args: words(&["-c", "make -j8 && ctest"]) });
}

#[test]
fn powershell_words_start_the_program_directly() {
    let invocation = powershell().words(&words(&["cmake", "--build", "a \"b\"", r"dir\"])).unwrap();
    assert_eq!(invocation, Invocation { program: "cmake".to_string(), args: words(&["--build", "a \"b\"", r"dir\"]) });
}

#[test]
fn a_powershell_script_is_sent_as_an_encoded_command() {
    let invocation = powershell().script("Write-Output '병합됨 \"q\"'").unwrap();
    assert_eq!(invocation.program, "powershell");
    assert_eq!(invocation.args[..4], words(&["-NoLogo", "-NoProfile", "-NonInteractive", "-EncodedCommand"]));
    assert_eq!(invocation.args.len(), 5);
    assert!(invocation.args[4].is_ascii());

    let script = decode_encoded_command(&invocation);
    assert!(script.contains("\nWrite-Output '병합됨 \"q\"'\n"), "{script}");
}

#[test]
fn a_powershell_script_ends_by_passing_on_the_last_exit_code() {
    let script = decode_encoded_command(&powershell().script("cmake --version").unwrap());
    let body = script.find("\ncmake --version\n").unwrap();
    let exit = script
        .find("if ($offboxSucceeded) { exit 0 } elseif ($offboxCode) { exit $offboxCode } else { exit 1 }")
        .unwrap();
    assert!(body < exit);
    assert!(script.contains("$offboxSucceeded = $?; $offboxCode = $LASTEXITCODE"));
}

#[test]
fn a_powershell_script_asks_for_utf8_output_first() {
    let script = decode_encoded_command(&powershell().script("git status").unwrap());
    let encoding = script.find("[Console]::OutputEncoding").unwrap();
    assert!(encoding < script.find("git status").unwrap());
}

#[test]
fn pwsh_uses_its_own_program() {
    let shell = Shell::PowerShell { program: "pwsh".to_string() };
    assert_eq!(shell.script("exit 3").unwrap().program, "pwsh");
}

#[test]
fn a_command_needs_a_program() {
    assert_eq!(sh().words(&[]), Err(ShellError::NoProgram));
    assert_eq!(powershell().words(&[]), Err(ShellError::NoProgram));
}

#[test]
fn a_nul_character_is_refused_instead_of_being_cut_off() {
    assert_eq!(sh().words(&words(&["echo", "a\0b"])), Err(ShellError::Nul));
    assert_eq!(powershell().words(&words(&["echo", "a\0b"])), Err(ShellError::Nul));
    assert_eq!(sh().script("echo a\0b"), Err(ShellError::Nul));
    assert_eq!(powershell().script("echo a\0b"), Err(ShellError::Nul));
}

#[test]
fn a_script_over_the_shells_limit_is_refused() {
    let long_posix = "x".repeat(200_000);
    assert!(matches!(sh().script(&long_posix), Err(ShellError::TooLong { .. })));

    let long_powershell = "x".repeat(12_000);
    assert!(matches!(powershell().script(&long_powershell), Err(ShellError::TooLong { .. })));
    assert!(powershell().script(&"x".repeat(8_000)).is_ok());
}
