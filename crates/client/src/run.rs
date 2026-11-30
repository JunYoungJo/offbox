//! Running one command on the target that belongs to a local folder.

use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use offbox_pathmap::{Direction, Rewriter};
pub use offbox_protocol::ExitStatus;
use offbox_protocol::{ExecRequest, Os};
use offbox_shell::{Invocation, Shell, ShellError};

use crate::cancel::Cancel;
use crate::config::Config;
use crate::connect::Connection;
use crate::convert::spellings;
use crate::error::ClientError;
use crate::logs;
use crate::output::Sink;
use crate::select::select;

/// The command to run, in one of its two forms.
#[derive(Debug, Clone)]
pub enum CommandLine {
    /// A program and its arguments, passed on exactly as given.
    Words(Vec<String>),
    /// Code in the language of the target's shell.
    Script(String),
}

#[derive(Debug, Clone)]
pub struct RunRequest {
    /// The folder to run in; the current folder when `None`.
    pub dir: Option<String>,
    /// Restricts the choice to this target.
    pub target: Option<String>,
    pub command: CommandLine,
    /// Convert local paths in the command and remote paths in the output.
    pub rewrite_paths: bool,
    /// Folders to write the log file to, tried in this order; no log when empty. A second
    /// folder matters where the first cannot be written, as inside an agent's sandbox.
    pub log_dirs: Vec<PathBuf>,
}

/// How a command that was started ended.
#[derive(Debug, Clone)]
pub struct RunReport {
    pub status: ExitStatus,
    /// The command ended because this side asked it to.
    pub cancelled: bool,
    pub elapsed: Duration,
    pub log: Option<PathBuf>,
    /// Things that went wrong without affecting the command.
    pub warnings: Vec<String>,
}

/// Runs the command and writes its output to `stdout` and `stderr`.
///
/// An `Err` means the command did not run to its end; `Ok` carries the command's own result,
/// whatever that is.
pub fn run(
    config: &Config,
    request: &RunRequest,
    cancel: &Cancel,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Result<RunReport, ClientError> {
    let started = Instant::now();
    let selection = select(config, &spellings(request.dir.as_deref())?, request.target.as_deref())?;
    let target = selection.target;

    // The remote operating system decides the default shell, so connect first.
    let connection = Connection::open(target)?;
    let shell = match &target.shell {
        Some(shell) => shell.clone(),
        None => Shell::default_for(connection.greeting.hello.os == Os::Windows),
    };
    let to_remote = request.rewrite_paths.then(|| Rewriter::new(&target.mounts, Direction::LocalToRemote));
    let invocation = invocation(&shell, &request.command, to_remote.as_ref())?;

    let mut warnings = Vec::new();
    let (log, log_path) = open_log(&request.log_dirs, config.kept_logs, &mut warnings);
    let to_local = request.rewrite_paths.then(|| Arc::new(Rewriter::new(&target.mounts, Direction::RemoteToLocal)));
    let mut sink = Sink::new(stdout, stderr, to_local, log);

    let exec = ExecRequest {
        cwd: selection.remote_path,
        program: invocation.program,
        args: invocation.args,
        env: target.env.clone(),
    };
    let status = connection.exec(exec, &mut sink, cancel)?;
    if sink.log_failed() {
        warnings.push("the log file is incomplete: writing to it failed".to_string());
    }
    Ok(RunReport { status, cancelled: cancel.is_cancelled(), elapsed: started.elapsed(), log: log_path, warnings })
}

/// What the remote side has to start for this command. Local paths are converted first, word
/// by word or in the whole script.
fn invocation(shell: &Shell, command: &CommandLine, to_remote: Option<&Rewriter>) -> Result<Invocation, ShellError> {
    let convert = |text: &str| match to_remote {
        Some(rewriter) => rewriter.rewrite_str(text),
        None => text.to_string(),
    };
    match command {
        CommandLine::Words(words) => shell.words(&words.iter().map(|word| convert(word)).collect::<Vec<_>>()),
        CommandLine::Script(text) => shell.script(&convert(text)),
    }
}

/// Creates the log file in the first folder that can be written, and removes old ones there.
/// A log that cannot be created anywhere is a warning, not a reason to refuse the command.
fn open_log(dirs: &[PathBuf], keep: usize, warnings: &mut Vec<String>) -> (Option<Box<dyn Write>>, Option<PathBuf>) {
    let mut refusals = Vec::new();
    for dir in dirs {
        match logs::create(dir) {
            Ok((file, path)) => {
                logs::prune(dir, keep);
                return (Some(Box::new(BufWriter::new(file))), Some(path));
            }
            Err(error) => refusals.push(format!("{}: {error}", dir.display())),
        }
    }
    if !refusals.is_empty() {
        warnings.push(format!("no log is kept: cannot create a file in {}", refusals.join("; nor in ")));
    }
    (None, None)
}
