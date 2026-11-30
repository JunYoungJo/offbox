//! How a command is handed to the shell of a target.
//!
//! A command comes in one of two forms:
//!
//! - words: a program and its arguments, which must arrive exactly as given;
//! - a script: text in the language of the target's shell.
//!
//! This crate turns either form into the program and arguments the remote side starts. It
//! builds strings only; it never starts a process.

#![forbid(unsafe_code)]

mod posix;
mod powershell;

/// The program and arguments the remote side starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invocation {
    pub program: String,
    pub args: Vec<String>,
}

/// The shell of a target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shell {
    /// sh, bash, zsh and other shells that take `-c`.
    Posix {
        program: String,
        /// Start it as a login shell, so that it reads the profile files that set up `PATH`.
        login: bool,
    },
    /// Windows PowerShell (`powershell`) or PowerShell 7 (`pwsh`).
    PowerShell { program: String },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ShellError {
    #[error("no program was given")]
    NoProgram,
    #[error("the command contains a NUL character, which cannot be passed to a program")]
    Nul,
    #[error(
        "the script is too long for {shell}: {actual} characters after encoding, the limit is {limit}; \
         save it as a file in the shared folder and run that file"
    )]
    TooLong { shell: String, actual: usize, limit: usize },
}

impl Shell {
    /// The shell named in a configuration file: `sh`, `bash`, `zsh`, `dash`, `ksh`,
    /// `powershell` or `pwsh`.
    pub fn from_name(name: &str) -> Option<Shell> {
        match name {
            "sh" | "bash" | "zsh" | "dash" | "ksh" => Some(Shell::Posix { program: name.to_string(), login: false }),
            "powershell" | "pwsh" => Some(Shell::PowerShell { program: name.to_string() }),
            _ => None,
        }
    }

    /// The shell used when the configuration names none.
    pub fn default_for(remote_is_windows: bool) -> Shell {
        if remote_is_windows {
            Shell::PowerShell { program: "powershell".to_string() }
        } else {
            Shell::Posix { program: "sh".to_string(), login: false }
        }
    }

    /// The program that runs this shell.
    pub fn program(&self) -> &str {
        match self {
            Shell::Posix { program, .. } | Shell::PowerShell { program } => program,
        }
    }

    /// Runs the program `words[0]` with the remaining words as its arguments, unchanged.
    pub fn words(&self, words: &[String]) -> Result<Invocation, ShellError> {
        if words.is_empty() {
            return Err(ShellError::NoProgram);
        }
        if words.iter().any(|word| word.contains('\0')) {
            return Err(ShellError::Nul);
        }
        Ok(match self {
            Shell::Posix { program, login } => posix::words(program, *login, words),
            Shell::PowerShell { .. } => powershell::words(words),
        })
    }

    /// Runs `text` as code of this shell. The exit code of the last command becomes the
    /// exit code of the invocation.
    pub fn script(&self, text: &str) -> Result<Invocation, ShellError> {
        if text.contains('\0') {
            return Err(ShellError::Nul);
        }
        match self {
            Shell::Posix { program, login } => posix::script(program, *login, text),
            Shell::PowerShell { program } => powershell::script(program, text),
        }
    }
}
