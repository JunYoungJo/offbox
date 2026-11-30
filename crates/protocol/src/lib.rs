//! The protocol between the local client and the remote `serve` process.
//!
//! The two sides talk over one byte stream in each direction: the standard input and output
//! of `serve`, carried by whatever started it (ssh, a container runtime, a local pipe).
//!
//! 1. `serve` writes the [marker](preamble::MARKER), then `Hello` and `Check`.
//! 2. The client skips anything before the marker, then sends its own `Hello` and `Check`.
//! 3. The client sends any number of `Probe` requests and at most one `Exec`.
//! 4. After `Exec`, `serve` sends `Started`, output frames and finally `Exited`.
//!
//! This crate only defines the messages and their encoding. It performs no I/O of its own
//! beyond the `Read` and `Write` values it is given.

#![forbid(unsafe_code)]

mod frame;
mod message;
pub mod preamble;

pub use frame::{FrameError, MAX_FRAME, read_client, read_server, write_client, write_server};
pub use message::{
    ClientHello, ClientMessage, ErrorKind, ExecRequest, ExitStatus, Os, ProbeRequest, ProbeResult, RemoteError,
    ServerHello, ServerMessage, check_pattern,
};

/// Both sides must use the same number. It changes whenever a message changes meaning.
pub const PROTOCOL_VERSION: u32 = 1;
