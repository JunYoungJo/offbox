//! sh and compatible shells.

use crate::{Invocation, ShellError};

/// Linux refuses a single argument longer than 128 KiB. Stay below it.
const SCRIPT_LIMIT: usize = 120_000;

/// The shell code that runs its positional parameters as a command.
///
/// The words travel as separate arguments of the shell, not as text, so the shell never
/// parses them: there is nothing to quote and nothing that can be quoted wrongly. The shell
/// still looks the program up, so `PATH` from a login shell and shell functions apply.
const RUN_PARAMETERS: &str = r#""$0" "$@""#;

pub(crate) fn words(program: &str, login: bool, words: &[String]) -> Invocation {
    let mut args = base_args(login);
    args.push(RUN_PARAMETERS.to_string());
    args.extend_from_slice(words);
    Invocation { program: program.to_string(), args }
}

pub(crate) fn script(program: &str, login: bool, text: &str) -> Result<Invocation, ShellError> {
    if text.len() > SCRIPT_LIMIT {
        return Err(ShellError::TooLong { shell: program.to_string(), actual: text.len(), limit: SCRIPT_LIMIT });
    }
    let mut args = base_args(login);
    args.push(text.to_string());
    Ok(Invocation { program: program.to_string(), args })
}

fn base_args(login: bool) -> Vec<String> {
    let mut args = Vec::new();
    if login {
        args.push("-l".to_string());
    }
    args.push("-c".to_string());
    args
}
