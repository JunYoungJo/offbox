//! Starts a process and supervises everything it starts.
//!
//! A [`Tree`] is one root process plus all of its descendants. The operating system keeps
//! them together: a process group in its own session on Unix, a Job Object on Windows. That
//! is what makes it possible to end the whole tree, not only the root.
//!
//! This is the only crate that calls the operating system's process control functions, and
//! the only one that contains `unsafe` code.

mod resolve;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

use std::io;
use std::path::PathBuf;
use std::process::{ChildStderr, ChildStdin, ChildStdout};
use std::time::Duration;

#[cfg(unix)]
use unix as sys;
#[cfg(windows)]
use windows as sys;

/// What to start and how to connect it.
#[derive(Debug, Clone)]
pub struct Spec {
    /// A program name to look up on `PATH`, or a path.
    pub program: String,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
    /// Added to, and overriding, the environment of this process.
    pub env: Vec<(String, String)>,
    pub stdin: Input,
    pub stdout: Output,
    pub stderr: Output,
    /// End the root when this process ends, however it ends.
    ///
    /// Windows always does this, through the Job Object. Linux does it when asked, and counts
    /// the end of the thread that called [`Tree::spawn`] as the end of this process. Other
    /// Unix systems have no such mechanism and ignore the flag.
    pub die_with_parent: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// The process reads end-of-file immediately.
    Null,
    Piped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Output {
    Piped,
    /// The process writes where this process writes.
    Inherit,
}

/// The ends of the pipes requested in the [`Spec`].
#[derive(Debug)]
pub struct Pipes {
    pub stdin: Option<ChildStdin>,
    pub stdout: Option<ChildStdout>,
    pub stderr: Option<ChildStderr>,
}

/// How the root process ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    /// The exit code. On Windows this is the full unsigned 32-bit value.
    Code(i64),
    /// The number of the signal that ended the process (Unix).
    Signal(i32),
}

#[derive(Debug, thiserror::Error)]
pub enum SpawnError {
    #[error("program '{0}' was not found")]
    NotFound(String),
    #[error("cannot start '{program}': {source}")]
    Io { program: String, source: io::Error },
}

/// A running root process and all of its descendants.
///
/// Dropping a tree that was not [finished](Tree::finish) kills it.
#[derive(Debug)]
pub struct Tree {
    inner: sys::Tree,
}

impl Spec {
    /// No stdin, piped stdout and stderr, the environment and working directory of this
    /// process.
    pub fn new(program: impl Into<String>, args: impl IntoIterator<Item = impl Into<String>>) -> Spec {
        Spec {
            program: program.into(),
            args: args.into_iter().map(Into::into).collect(),
            cwd: None,
            env: Vec::new(),
            stdin: Input::Null,
            stdout: Output::Piped,
            stderr: Output::Piped,
            die_with_parent: false,
        }
    }
}

impl Tree {
    /// Starts the root process. No descendant can exist outside the tree: the root is placed
    /// in its group or job before it runs any code.
    pub fn spawn(spec: &Spec) -> Result<(Tree, Pipes), SpawnError> {
        let (inner, pipes) = sys::Tree::spawn(spec)?;
        Ok((Tree { inner }, pipes))
    }

    /// The process id of the root.
    pub fn pid(&self) -> u32 {
        self.inner.pid()
    }

    /// Blocks until the root process has exited. Its descendants may still be running.
    pub fn wait_root(&self) -> io::Result<()> {
        self.inner.wait_root()
    }

    /// Ends the tree. On Unix the tree is first asked to stop and gets `grace` to do so
    /// before it is killed; Windows has no way to ask and kills at once.
    ///
    /// Does nothing after [`Tree::finish`].
    pub fn terminate(&self, grace: Duration) {
        self.inner.terminate(grace);
    }

    /// Waits for the root to exit, kills whatever is left of the tree, and returns how the
    /// root ended. May be called more than once.
    pub fn finish(&self) -> io::Result<Exit> {
        self.inner.finish()
    }
}
