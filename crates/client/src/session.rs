//! The client's half of the protocol, over any pair of streams.

use std::io::{Read, Write};

use offbox_protocol::preamble::{PreambleError, read_marker};
use offbox_protocol::{
    ClientHello, ClientMessage, ExitStatus, FrameError, PROTOCOL_VERSION, ProbeRequest, ProbeResult, ServerHello,
    ServerMessage, check_pattern, read_server, write_client,
};

use crate::error::ClientError;
use crate::output::Sink;

/// What the remote side said about itself.
#[derive(Debug)]
pub(crate) struct Greeting {
    pub(crate) hello: ServerHello,
    /// Bytes that arrived before `serve` started: output of a login script, usually.
    pub(crate) noise: Vec<u8>,
}

/// Why the greeting failed. The caller turns it into a message that names the target.
#[derive(Debug)]
pub(crate) enum GreetError {
    /// `serve` never started. `received` is what arrived instead.
    NoServe {
        received: Vec<u8>,
    },
    VersionMismatch {
        hello: ServerHello,
    },
    /// The test bytes sent by the remote side arrived altered.
    NotClean,
    Other(ClientError),
}

/// Reads the remote side's greeting, checks it, and sends the client's own.
pub(crate) fn greet<R: Read, W: Write>(reader: &mut R, writer: &mut W) -> Result<Greeting, GreetError> {
    let noise = match read_marker(reader) {
        Ok(noise) => noise,
        Err(PreambleError::NoMarker { received }) => return Err(GreetError::NoServe { received }),
        Err(PreambleError::Io(_)) => return Err(GreetError::Other(ClientError::ConnectionLost)),
    };
    let hello = match next_greeting(reader)? {
        ServerMessage::Hello(hello) => hello,
        ServerMessage::Error(error) => return Err(GreetError::Other(error.into())),
        other => return Err(unexpected(&other, "instead of its hello").into()),
    };
    if hello.protocol != PROTOCOL_VERSION {
        return Err(GreetError::VersionMismatch { hello });
    }
    match next_greeting(reader)? {
        ServerMessage::Check(bytes) if bytes == check_pattern() => {}
        ServerMessage::Check(_) => return Err(GreetError::NotClean),
        ServerMessage::Error(error) => return Err(GreetError::Other(error.into())),
        other => return Err(unexpected(&other, "instead of its test bytes").into()),
    }
    let own = ClientHello { protocol: PROTOCOL_VERSION, version: env!("CARGO_PKG_VERSION").to_string() };
    send(writer, &ClientMessage::Hello(own))?;
    send(writer, &ClientMessage::Check(check_pattern()))?;
    Ok(Greeting { hello, noise })
}

/// Sends one probe and reads its result.
pub(crate) fn probe<R: Read, W: Write>(
    reader: &mut R,
    writer: &mut W,
    request: ProbeRequest,
) -> Result<ProbeResult, ClientError> {
    send(writer, &ClientMessage::Probe(request))?;
    match next(reader)? {
        ServerMessage::ProbeResult(result) => Ok(result),
        ServerMessage::Error(error) => Err(error.into()),
        other => Err(unexpected(&other, "instead of a probe result")),
    }
}

/// Relays the output of the running command to `sink` until the command has ended.
pub(crate) fn relay<R: Read>(reader: &mut R, sink: &mut Sink<'_>) -> Result<ExitStatus, ClientError> {
    let result = relay_until_exit(reader, sink);
    // Whatever happened, show the last line even if it did not end with a newline.
    let flushed = sink.finish().map_err(ClientError::Output);
    let status = result?;
    flushed?;
    Ok(status)
}

fn relay_until_exit<R: Read>(reader: &mut R, sink: &mut Sink<'_>) -> Result<ExitStatus, ClientError> {
    loop {
        match next(reader)? {
            ServerMessage::Started { .. } => {}
            ServerMessage::Stdout(bytes) => sink.stdout(&bytes).map_err(ClientError::Output)?,
            ServerMessage::Stderr(bytes) => sink.stderr(&bytes).map_err(ClientError::Output)?,
            ServerMessage::Exited(status) => return Ok(status),
            ServerMessage::Error(error) => return Err(error.into()),
            other => return Err(unexpected(&other, "while a command was running")),
        }
    }
}

pub(crate) fn send<W: Write>(writer: &mut W, message: &ClientMessage) -> Result<(), ClientError> {
    // The only thing that can go wrong when writing a well-formed message is the stream.
    write_client(writer, message).map_err(|_| ClientError::ConnectionLost)
}

fn next<R: Read>(reader: &mut R) -> Result<ServerMessage, ClientError> {
    match read_server(reader) {
        Ok(Some(message)) => Ok(message),
        Ok(None) | Err(FrameError::Io(_) | FrameError::Truncated) => Err(ClientError::ConnectionLost),
        Err(error) => Err(ClientError::Protocol(error.to_string())),
    }
}

/// Like [`next`], for the greeting: until the test bytes have been compared, a message that
/// cannot be decoded most likely means the connection altered it.
fn next_greeting<R: Read>(reader: &mut R) -> Result<ServerMessage, GreetError> {
    match next(reader) {
        Ok(message) => Ok(message),
        Err(ClientError::Protocol(_)) => Err(GreetError::NotClean),
        Err(error) => Err(GreetError::Other(error)),
    }
}

fn unexpected(message: &ServerMessage, context: &str) -> ClientError {
    let name = match message {
        ServerMessage::Hello(_) => "a hello",
        ServerMessage::Check(_) => "test bytes",
        ServerMessage::Started { .. } => "a start notice",
        ServerMessage::Stdout(_) | ServerMessage::Stderr(_) => "output",
        ServerMessage::Exited(_) => "an exit notice",
        ServerMessage::ProbeResult(_) => "a probe result",
        ServerMessage::Error(_) => "an error",
    };
    ClientError::Protocol(format!("{name} {context}"))
}

impl From<ClientError> for GreetError {
    fn from(error: ClientError) -> GreetError {
        GreetError::Other(error)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::io::Cursor;

    use offbox_protocol::preamble::write_marker;
    use offbox_protocol::{
        ClientMessage, ErrorKind, ExitStatus, Os, PROTOCOL_VERSION, ProbeRequest, ProbeResult, RemoteError,
        ServerHello, ServerMessage, check_pattern, read_client, write_server,
    };

    use super::{GreetError, greet, probe, relay};
    use crate::error::ClientError;
    use crate::output::Sink;

    fn hello(protocol: u32) -> ServerMessage {
        ServerMessage::Hello(ServerHello {
            protocol,
            version: "1.2.3".to_string(),
            os: Os::Linux,
            arch: "x86_64".to_string(),
        })
    }

    /// The bytes a remote side sends: optional noise, the marker, then the messages.
    fn remote(noise: &[u8], messages: &[ServerMessage]) -> Cursor<Vec<u8>> {
        let mut bytes = noise.to_vec();
        write_marker(&mut bytes).unwrap();
        for message in messages {
            write_server(&mut bytes, message).unwrap();
        }
        Cursor::new(bytes)
    }

    fn stream(messages: &[ServerMessage]) -> Cursor<Vec<u8>> {
        let mut bytes = Vec::new();
        for message in messages {
            write_server(&mut bytes, message).unwrap();
        }
        Cursor::new(bytes)
    }

    #[test]
    fn the_greeting_returns_the_remote_hello_and_sends_the_clients_own() {
        let mut reader = remote(b"", &[hello(PROTOCOL_VERSION), ServerMessage::Check(check_pattern())]);
        let mut written = Vec::new();
        let greeting = greet(&mut reader, &mut written).unwrap();
        assert_eq!(greeting.hello.version, "1.2.3");
        assert!(greeting.noise.is_empty());

        let mut sent = Cursor::new(written);
        let Some(ClientMessage::Hello(client)) = read_client(&mut sent).unwrap() else { panic!("expected a hello") };
        assert_eq!(client.protocol, PROTOCOL_VERSION);
        assert_eq!(read_client(&mut sent).unwrap(), Some(ClientMessage::Check(check_pattern())));
        assert_eq!(read_client(&mut sent).unwrap(), None);
    }

    #[test]
    fn output_before_the_marker_is_kept_as_noise() {
        let mut reader =
            remote(b"Last login: today\n", &[hello(PROTOCOL_VERSION), ServerMessage::Check(check_pattern())]);
        let greeting = greet(&mut reader, &mut Vec::new()).unwrap();
        assert_eq!(greeting.noise, b"Last login: today\n");
    }

    #[test]
    fn a_remote_side_that_never_starts_serve_is_reported_with_what_it_printed() {
        let mut reader = Cursor::new(b"sh: offbox: command not found\n".to_vec());
        match greet(&mut reader, &mut Vec::new()) {
            Err(GreetError::NoServe { received }) => assert_eq!(received, b"sh: offbox: command not found\n"),
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn another_protocol_version_is_refused_before_anything_is_sent() {
        let mut reader = remote(b"", &[hello(PROTOCOL_VERSION + 1), ServerMessage::Check(check_pattern())]);
        let mut written = Vec::new();
        assert!(matches!(greet(&mut reader, &mut written), Err(GreetError::VersionMismatch { .. })));
        assert!(written.is_empty());
    }

    #[test]
    fn altered_test_bytes_mean_the_connection_is_not_clean() {
        let mut altered = check_pattern();
        altered[10] = b'?';
        let mut reader = remote(b"", &[hello(PROTOCOL_VERSION), ServerMessage::Check(altered)]);
        assert!(matches!(greet(&mut reader, &mut Vec::new()), Err(GreetError::NotClean)));
    }

    #[test]
    fn a_stream_that_ends_during_the_greeting_is_a_lost_connection() {
        let mut reader = remote(b"", &[hello(PROTOCOL_VERSION)]);
        let result = greet(&mut reader, &mut Vec::new());
        assert!(matches!(result, Err(GreetError::Other(ClientError::ConnectionLost))), "{result:?}");
    }

    #[test]
    fn a_probe_sends_the_request_and_returns_the_result() {
        let mut reader = stream(&[ServerMessage::ProbeResult(ProbeResult::Dir)]);
        let mut written = Vec::new();
        let request = ProbeRequest::Stat { path: "/srv".to_string() };
        assert_eq!(probe(&mut reader, &mut written, request.clone()).unwrap(), ProbeResult::Dir);
        assert_eq!(read_client(&mut Cursor::new(written)).unwrap(), Some(ClientMessage::Probe(request)));
    }

    #[test]
    fn output_is_relayed_until_the_exit() {
        let mut reader = stream(&[
            ServerMessage::Started { pid: 1 },
            ServerMessage::Stdout(b"out\n".to_vec()),
            ServerMessage::Stderr(b"err\n".to_vec()),
            ServerMessage::Exited(ExitStatus::Code(3)),
        ]);
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let status = relay(&mut reader, &mut Sink::new(&mut out, &mut err, None, None)).unwrap();
        assert_eq!(status, ExitStatus::Code(3));
        assert_eq!((out.as_slice(), err.as_slice()), (&b"out\n"[..], &b"err\n"[..]));
    }

    #[test]
    fn an_error_from_the_remote_side_ends_the_relay() {
        let refused =
            RemoteError { kind: ErrorKind::ProgramNotFound, message: "program 'x' was not found".to_string() };
        let mut reader = stream(&[ServerMessage::Error(refused)]);
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let result = relay(&mut reader, &mut Sink::new(&mut out, &mut err, None, None));
        match result {
            Err(error @ ClientError::Remote { kind: ErrorKind::ProgramNotFound, .. }) => {
                assert_eq!(
                    error.to_string(),
                    "program 'x' was not found; to run shell code or a command built into the shell, use -c"
                );
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn a_stream_that_ends_before_the_exit_is_a_lost_connection() {
        let mut reader = stream(&[ServerMessage::Started { pid: 1 }, ServerMessage::Stdout(b"partial".to_vec())]);
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let result = relay(&mut reader, &mut Sink::new(&mut out, &mut err, None, None));
        assert!(matches!(result, Err(ClientError::ConnectionLost)));
        assert_eq!(out, b"partial", "what arrived before the loss is still shown");
    }

    #[test]
    fn a_message_that_does_not_belong_to_a_running_command_is_a_protocol_error() {
        let mut reader = stream(&[hello(PROTOCOL_VERSION)]);
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let result = relay(&mut reader, &mut Sink::new(&mut out, &mut err, None, None));
        assert!(matches!(result, Err(ClientError::Protocol(_))));
    }
}
