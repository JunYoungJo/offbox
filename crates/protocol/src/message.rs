//! The messages each side sends.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Sent by the local client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientMessage {
    Hello(ClientHello),
    /// Every byte value once, so the receiver can tell whether the stream alters bytes.
    Check(Vec<u8>),
    Exec(ExecRequest),
    Probe(ProbeRequest),
    /// Sent at a fixed interval. `serve` ends the command when these stop arriving.
    Ping,
    /// Ends the running command and its process tree.
    Cancel,
}

/// Sent by the remote `serve` process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerMessage {
    Hello(ServerHello),
    /// See [`ClientMessage::Check`].
    Check(Vec<u8>),
    Started {
        pid: u32,
    },
    Stdout(Vec<u8>),
    Stderr(Vec<u8>),
    /// The command ended. Nothing follows this message.
    Exited(ExitStatus),
    ProbeResult(ProbeResult),
    /// The request could not be carried out. Nothing follows this message.
    Error(RemoteError),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientHello {
    pub protocol: u32,
    /// The program version, shown in messages about a protocol mismatch.
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerHello {
    pub protocol: u32,
    pub version: String,
    pub os: Os,
    pub arch: String,
}

/// The operating system `serve` runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Os {
    Windows,
    Linux,
    Macos,
    #[serde(other)]
    Other,
}

/// Run one program. `serve` knows nothing about shells: the client names the exact program
/// and arguments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecRequest {
    /// Working directory, in the remote machine's path format.
    pub cwd: String,
    /// A program name to look up on the remote `PATH`, or a path.
    pub program: String,
    pub args: Vec<String>,
    /// Added to, and overriding, the environment `serve` itself runs with.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

/// Small file system checks used by `offbox doctor`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ProbeRequest {
    /// What is at this path. Answered with `Dir`, `File` or `Missing`.
    Stat { path: String },
    /// Create a file that does not exist yet. Answered with `Done` or `Failed`.
    WriteFile { path: String, content: String },
    /// Answered with `Done` or `Failed`.
    RemoveFile { path: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum ProbeResult {
    Dir,
    File,
    Missing,
    Done,
    Failed { message: String },
}

/// How the command ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExitStatus {
    /// The exit code. On Windows this is the full unsigned 32-bit value.
    Code(i64),
    /// The number of the signal that ended the process (Unix).
    Signal(i32),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteError {
    pub kind: ErrorKind,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    /// The two sides speak different protocol versions.
    VersionMismatch,
    /// The stream between the two sides changes bytes.
    ChannelNotClean,
    /// A message arrived that is not allowed at that point.
    BadRequest,
    /// The working directory does not exist on the remote machine.
    CwdNotFound,
    /// The program was not found on the remote machine.
    ProgramNotFound,
    /// The program was found but could not be started.
    SpawnFailed,
    Internal,
    /// A kind added by a newer version.
    #[serde(other)]
    Unknown,
}

/// The payload of a `Check` message: every byte value once, in order.
pub fn check_pattern() -> Vec<u8> {
    (0..=u8::MAX).collect()
}
