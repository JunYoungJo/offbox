//! Framing: one kind byte, a little-endian `u32` payload length, the payload.
//!
//! Control messages carry JSON, so a newer version can add fields without breaking an older
//! reader. Output data and the check pattern are raw bytes.

use std::borrow::Cow;
use std::io::{self, Read, Write};

use serde::{Deserialize, Serialize};

use crate::message::{ClientMessage, ServerMessage};

/// Largest payload either side accepts.
pub const MAX_FRAME: usize = 1 << 20;

const HEADER_LEN: usize = 5;

/// Kinds sent by the client have the high bit clear, kinds sent by `serve` have it set, so
/// neither side can mistake its own echo for the other side's message.
mod kind {
    pub const CLIENT_HELLO: u8 = 0x01;
    pub const CLIENT_CHECK: u8 = 0x02;
    pub const EXEC: u8 = 0x03;
    pub const PROBE: u8 = 0x04;
    pub const PING: u8 = 0x05;
    pub const CANCEL: u8 = 0x06;

    pub const SERVER_HELLO: u8 = 0x81;
    pub const SERVER_CHECK: u8 = 0x82;
    pub const STARTED: u8 = 0x83;
    pub const STDOUT: u8 = 0x84;
    pub const STDERR: u8 = 0x85;
    pub const EXITED: u8 = 0x86;
    pub const PROBE_RESULT: u8 = 0x87;
    pub const ERROR: u8 = 0x88;
}

#[derive(Debug, thiserror::Error)]
pub enum FrameError {
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("the stream ended in the middle of a message")]
    Truncated,
    #[error("a message of {0} bytes is over the limit of {MAX_FRAME} bytes")]
    TooLarge(usize),
    #[error("unknown message kind {0:#04x}")]
    UnknownKind(u8),
    #[error("malformed {what} message: {source}")]
    Malformed { what: &'static str, source: serde_json::Error },
}

#[derive(Serialize, Deserialize)]
struct Started {
    pid: u32,
}

/// Writes one message and flushes, so the other side sees it without delay.
pub fn write_client<W: Write>(writer: &mut W, message: &ClientMessage) -> Result<(), FrameError> {
    let (kind, payload): (u8, Cow<'_, [u8]>) = match message {
        ClientMessage::Hello(hello) => (kind::CLIENT_HELLO, to_json("hello", hello)?),
        ClientMessage::Check(bytes) => (kind::CLIENT_CHECK, Cow::Borrowed(bytes)),
        ClientMessage::Exec(request) => (kind::EXEC, to_json("exec", request)?),
        ClientMessage::Probe(request) => (kind::PROBE, to_json("probe", request)?),
        ClientMessage::Ping => (kind::PING, Cow::Borrowed(&[])),
        ClientMessage::Cancel => (kind::CANCEL, Cow::Borrowed(&[])),
    };
    write_frame(writer, kind, &payload)
}

/// Reads one message. `None` means the stream ended between messages.
pub fn read_client<R: Read>(reader: &mut R) -> Result<Option<ClientMessage>, FrameError> {
    let Some((kind, payload)) = read_frame(reader)? else { return Ok(None) };
    let message = match kind {
        kind::CLIENT_HELLO => ClientMessage::Hello(from_json("hello", &payload)?),
        kind::CLIENT_CHECK => ClientMessage::Check(payload),
        kind::EXEC => ClientMessage::Exec(from_json("exec", &payload)?),
        kind::PROBE => ClientMessage::Probe(from_json("probe", &payload)?),
        kind::PING => ClientMessage::Ping,
        kind::CANCEL => ClientMessage::Cancel,
        other => return Err(FrameError::UnknownKind(other)),
    };
    Ok(Some(message))
}

/// Writes one message and flushes, so the other side sees it without delay.
pub fn write_server<W: Write>(writer: &mut W, message: &ServerMessage) -> Result<(), FrameError> {
    let (kind, payload): (u8, Cow<'_, [u8]>) = match message {
        ServerMessage::Hello(hello) => (kind::SERVER_HELLO, to_json("hello", hello)?),
        ServerMessage::Check(bytes) => (kind::SERVER_CHECK, Cow::Borrowed(bytes)),
        ServerMessage::Started { pid } => (kind::STARTED, to_json("started", &Started { pid: *pid })?),
        ServerMessage::Stdout(bytes) => (kind::STDOUT, Cow::Borrowed(bytes)),
        ServerMessage::Stderr(bytes) => (kind::STDERR, Cow::Borrowed(bytes)),
        ServerMessage::Exited(status) => (kind::EXITED, to_json("exited", status)?),
        ServerMessage::ProbeResult(result) => (kind::PROBE_RESULT, to_json("probe result", result)?),
        ServerMessage::Error(error) => (kind::ERROR, to_json("error", error)?),
    };
    write_frame(writer, kind, &payload)
}

/// Reads one message. `None` means the stream ended between messages.
pub fn read_server<R: Read>(reader: &mut R) -> Result<Option<ServerMessage>, FrameError> {
    let Some((kind, payload)) = read_frame(reader)? else { return Ok(None) };
    let message = match kind {
        kind::SERVER_HELLO => ServerMessage::Hello(from_json("hello", &payload)?),
        kind::SERVER_CHECK => ServerMessage::Check(payload),
        kind::STARTED => ServerMessage::Started { pid: from_json::<Started>("started", &payload)?.pid },
        kind::STDOUT => ServerMessage::Stdout(payload),
        kind::STDERR => ServerMessage::Stderr(payload),
        kind::EXITED => ServerMessage::Exited(from_json("exited", &payload)?),
        kind::PROBE_RESULT => ServerMessage::ProbeResult(from_json("probe result", &payload)?),
        kind::ERROR => ServerMessage::Error(from_json("error", &payload)?),
        other => return Err(FrameError::UnknownKind(other)),
    };
    Ok(Some(message))
}

fn to_json<T: Serialize>(what: &'static str, value: &T) -> Result<Cow<'static, [u8]>, FrameError> {
    serde_json::to_vec(value).map(Cow::Owned).map_err(|source| FrameError::Malformed { what, source })
}

fn from_json<'a, T: Deserialize<'a>>(what: &'static str, payload: &'a [u8]) -> Result<T, FrameError> {
    serde_json::from_slice(payload).map_err(|source| FrameError::Malformed { what, source })
}

fn write_frame<W: Write>(writer: &mut W, kind: u8, payload: &[u8]) -> Result<(), FrameError> {
    let length = u32::try_from(payload.len()).ok().filter(|_| payload.len() <= MAX_FRAME);
    let Some(length) = length else { return Err(FrameError::TooLarge(payload.len())) };
    // One buffer and one write: a frame is never interleaved with another writer's output.
    let mut frame = Vec::with_capacity(HEADER_LEN + payload.len());
    frame.push(kind);
    frame.extend_from_slice(&length.to_le_bytes());
    frame.extend_from_slice(payload);
    writer.write_all(&frame)?;
    writer.flush()?;
    Ok(())
}

fn read_frame<R: Read>(reader: &mut R) -> Result<Option<(u8, Vec<u8>)>, FrameError> {
    let mut header = [0u8; HEADER_LEN];
    match read_full(reader, &mut header)? {
        0 => return Ok(None),
        HEADER_LEN => {}
        _ => return Err(FrameError::Truncated),
    }
    let declared = u32::from_le_bytes([header[1], header[2], header[3], header[4]]);
    let length = usize::try_from(declared).unwrap_or(usize::MAX);
    if length > MAX_FRAME {
        return Err(FrameError::TooLarge(length));
    }
    let mut payload = vec![0u8; length];
    if read_full(reader, &mut payload)? != length {
        return Err(FrameError::Truncated);
    }
    Ok(Some((header[0], payload)))
}

/// Reads until `buffer` is full or the stream ends. Returns how many bytes were read.
fn read_full<R: Read>(reader: &mut R, buffer: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buffer.len() {
        match reader.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(count) => filled += count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(filled)
}
