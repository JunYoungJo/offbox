//! The marker that starts the stream from `serve`.
//!
//! Whatever starts `serve` may print before it does: a login shell that echoes from its
//! startup files, for example. The client skips everything up to the marker.

use std::io::{self, Read, Write};

/// The first bytes `serve` writes.
pub const MARKER: &[u8; 16] = b"\x1e\x1eoffbox-serve\x1e\x1e";

/// How many bytes may come before the marker.
pub const NOISE_LIMIT: usize = 64 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum PreambleError {
    #[error("{0}")]
    Io(#[from] io::Error),
    /// The stream ended, or more than [`NOISE_LIMIT`] bytes arrived, without the marker.
    #[error("the remote side did not start offbox serve")]
    NoMarker { received: Vec<u8> },
}

pub fn write_marker<W: Write>(writer: &mut W) -> io::Result<()> {
    writer.write_all(MARKER)?;
    writer.flush()
}

/// Reads up to and including the marker. Returns the bytes that came before it.
///
/// Reads one byte at a time so that nothing after the marker is consumed; give it a buffered
/// reader.
pub fn read_marker<R: Read>(reader: &mut R) -> Result<Vec<u8>, PreambleError> {
    let mut received = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        if received.ends_with(MARKER) {
            received.truncate(received.len() - MARKER.len());
            return Ok(received);
        }
        if received.len() >= NOISE_LIMIT + MARKER.len() {
            return Err(PreambleError::NoMarker { received });
        }
        match reader.read(&mut byte) {
            Ok(0) => return Err(PreambleError::NoMarker { received }),
            Ok(_) => received.push(byte[0]),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error.into()),
        }
    }
}
