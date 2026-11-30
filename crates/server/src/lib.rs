//! The remote side: `offbox serve`.
//!
//! One session serves one client over a pair of byte streams. It answers file system probes,
//! runs at most one command under supervision, relays the command's output and reports how
//! it ended. Whatever happens to the client or the connection, the command's process tree
//! does not outlive the session.
//!
//! The session knows nothing about shells or path mapping: it starts exactly the program it
//! is told to start.

#![forbid(unsafe_code)]

mod probe;
mod session;

use std::io::{Read, Write};
use std::time::Duration;

/// Timing of a session.
#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// The command is ended when nothing arrives from the client for this long.
    pub heartbeat_timeout: Duration,
    /// How long a tree that was asked to stop may take before it is killed (Unix).
    pub grace: Duration,
    /// How long output is still collected after the root process exited, before processes it
    /// left behind are killed.
    pub drain: Duration,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            heartbeat_timeout: Duration::from_secs(20),
            grace: Duration::from_secs(3),
            drain: Duration::from_millis(250),
        }
    }
}

/// How a session ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// The client's requests were carried out and answered.
    Finished,
    /// The client closed the connection or fell silent; a running command was ended.
    ClientGone,
    /// A request was refused; the client was told why.
    Refused,
}

/// Serves one client. `input` carries the client's messages, `output` the answers.
pub fn serve<R, W>(input: R, output: W, options: Options) -> End
where
    R: Read + Send + 'static,
    W: Write + Send + 'static,
{
    session::run(input, output, options)
}
