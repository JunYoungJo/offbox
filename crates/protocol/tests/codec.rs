//! Encoding and decoding of messages, and the start-of-stream marker.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::io::Cursor;

use offbox_protocol::preamble::{MARKER, NOISE_LIMIT, PreambleError, read_marker, write_marker};
use offbox_protocol::{
    ClientHello, ClientMessage, ErrorKind, ExecRequest, ExitStatus, FrameError, MAX_FRAME, Os, PROTOCOL_VERSION,
    ProbeRequest, ProbeResult, RemoteError, ServerHello, ServerMessage, check_pattern, read_client, read_server,
    write_client, write_server,
};
use proptest::prelude::*;

fn client_bytes(message: &ClientMessage) -> Vec<u8> {
    let mut bytes = Vec::new();
    write_client(&mut bytes, message).unwrap();
    bytes
}

fn server_bytes(message: &ServerMessage) -> Vec<u8> {
    let mut bytes = Vec::new();
    write_server(&mut bytes, message).unwrap();
    bytes
}

fn exec_request() -> ExecRequest {
    ExecRequest {
        cwd: r"D:\src\proj".to_string(),
        program: "cmake".to_string(),
        args: vec!["--build".to_string(), "a b".to_string(), "한글 \"q\"".to_string(), String::new()],
        env: BTreeMap::from([("KEY".to_string(), "value".to_string())]),
    }
}

#[test]
fn every_client_message_round_trips() {
    let messages = [
        ClientMessage::Hello(ClientHello { protocol: PROTOCOL_VERSION, version: "0.1.0".to_string() }),
        ClientMessage::Check(check_pattern()),
        ClientMessage::Exec(exec_request()),
        ClientMessage::Probe(ProbeRequest::Stat { path: "/srv/src".to_string() }),
        ClientMessage::Probe(ProbeRequest::WriteFile { path: "/srv/src/.probe".to_string(), content: "x".to_string() }),
        ClientMessage::Probe(ProbeRequest::RemoveFile { path: "/srv/src/.probe".to_string() }),
        ClientMessage::Ping,
        ClientMessage::Cancel,
    ];
    for message in messages {
        let bytes = client_bytes(&message);
        assert_eq!(read_client(&mut Cursor::new(bytes)).unwrap(), Some(message));
    }
}

#[test]
fn every_server_message_round_trips() {
    let messages = [
        ServerMessage::Hello(ServerHello {
            protocol: PROTOCOL_VERSION,
            version: "0.1.0".to_string(),
            os: Os::Windows,
            arch: "x86_64".to_string(),
        }),
        ServerMessage::Check(check_pattern()),
        ServerMessage::Started { pid: 4242 },
        ServerMessage::Stdout(b"out\r\n\x00\xff".to_vec()),
        ServerMessage::Stderr(Vec::new()),
        ServerMessage::Exited(ExitStatus::Code(0xC000_0005)),
        ServerMessage::Exited(ExitStatus::Signal(9)),
        ServerMessage::ProbeResult(ProbeResult::Done),
        ServerMessage::ProbeResult(ProbeResult::Dir),
        ServerMessage::ProbeResult(ProbeResult::File),
        ServerMessage::ProbeResult(ProbeResult::Missing),
        ServerMessage::ProbeResult(ProbeResult::Failed { message: "denied".to_string() }),
        ServerMessage::Error(RemoteError { kind: ErrorKind::CwdNotFound, message: "no such folder".to_string() }),
    ];
    for message in messages {
        let bytes = server_bytes(&message);
        assert_eq!(read_server(&mut Cursor::new(bytes)).unwrap(), Some(message));
    }
}

#[test]
fn messages_are_read_one_after_another_from_one_stream() {
    let mut stream = server_bytes(&ServerMessage::Stdout(b"a".to_vec()));
    stream.extend(server_bytes(&ServerMessage::Stderr(b"b".to_vec())));
    stream.extend(server_bytes(&ServerMessage::Exited(ExitStatus::Code(3))));
    let mut reader = Cursor::new(stream);
    assert_eq!(read_server(&mut reader).unwrap(), Some(ServerMessage::Stdout(b"a".to_vec())));
    assert_eq!(read_server(&mut reader).unwrap(), Some(ServerMessage::Stderr(b"b".to_vec())));
    assert_eq!(read_server(&mut reader).unwrap(), Some(ServerMessage::Exited(ExitStatus::Code(3))));
    assert_eq!(read_server(&mut reader).unwrap(), None);
}

#[test]
fn the_end_of_the_stream_between_messages_is_not_an_error() {
    assert_eq!(read_client(&mut Cursor::new(Vec::new())).unwrap(), None);
    assert_eq!(read_server(&mut Cursor::new(Vec::new())).unwrap(), None);
}

#[test]
fn a_stream_that_ends_inside_a_message_is_truncated() {
    let bytes = server_bytes(&ServerMessage::Stdout(b"0123456789".to_vec()));
    for cut in 1..bytes.len() {
        let result = read_server(&mut Cursor::new(bytes[..cut].to_vec()));
        assert!(matches!(result, Err(FrameError::Truncated)), "cut at {cut}: {result:?}");
    }
}

#[test]
fn an_oversized_length_is_rejected_before_reading_the_payload() {
    let mut bytes = vec![0x84];
    bytes.extend(u32::MAX.to_le_bytes());
    assert!(matches!(read_server(&mut Cursor::new(bytes)), Err(FrameError::TooLarge(_))));
}

#[test]
fn an_oversized_message_is_not_written() {
    let mut out = Vec::new();
    let result = write_server(&mut out, &ServerMessage::Stdout(vec![0; MAX_FRAME + 1]));
    assert!(matches!(result, Err(FrameError::TooLarge(_))));
    assert!(out.is_empty());
}

#[test]
fn an_unknown_kind_is_rejected() {
    let bytes = vec![0x7f, 0, 0, 0, 0];
    assert!(matches!(read_server(&mut Cursor::new(bytes.clone())), Err(FrameError::UnknownKind(0x7f))));
    assert!(matches!(read_client(&mut Cursor::new(bytes)), Err(FrameError::UnknownKind(0x7f))));
}

#[test]
fn each_side_rejects_the_other_sides_messages() {
    let from_server = server_bytes(&ServerMessage::Started { pid: 1 });
    assert!(matches!(read_client(&mut Cursor::new(from_server)), Err(FrameError::UnknownKind(_))));
    let from_client = client_bytes(&ClientMessage::Ping);
    assert!(matches!(read_server(&mut Cursor::new(from_client)), Err(FrameError::UnknownKind(_))));
}

#[test]
fn a_payload_that_is_not_the_expected_json_is_malformed() {
    let mut bytes = client_bytes(&ClientMessage::Exec(exec_request()));
    let last = bytes.len() - 1;
    bytes[last] = b'!';
    assert!(matches!(read_client(&mut Cursor::new(bytes)), Err(FrameError::Malformed { .. })));
}

#[test]
fn values_added_by_a_newer_version_are_still_readable() {
    let kind: ErrorKind = serde_json::from_str("\"added_later\"").unwrap();
    assert_eq!(kind, ErrorKind::Unknown);
    let os: Os = serde_json::from_str("\"freebsd\"").unwrap();
    assert_eq!(os, Os::Other);
    let hello: ServerHello =
        serde_json::from_str(r#"{"protocol":1,"version":"9","os":"linux","arch":"riscv64","added":true}"#).unwrap();
    assert_eq!(hello.os, Os::Linux);
}

#[test]
fn the_check_pattern_is_every_byte_value_once() {
    let pattern = check_pattern();
    assert_eq!(pattern.len(), 256);
    assert!(pattern.iter().enumerate().all(|(index, byte)| usize::from(*byte) == index));
}

#[test]
fn the_marker_is_found_at_the_start() {
    let mut stream = Vec::new();
    write_marker(&mut stream).unwrap();
    stream.extend(b"rest");
    let mut reader = Cursor::new(stream);
    assert_eq!(read_marker(&mut reader).unwrap(), b"");
    assert_eq!(reader.position(), MARKER.len() as u64);
}

#[test]
fn bytes_before_the_marker_are_returned_as_noise() {
    let mut stream = b"Welcome to the build server\r\n".to_vec();
    write_marker(&mut stream).unwrap();
    assert_eq!(read_marker(&mut Cursor::new(stream)).unwrap(), b"Welcome to the build server\r\n");
}

#[test]
fn a_stream_that_ends_without_the_marker_reports_what_arrived() {
    let result = read_marker(&mut Cursor::new(b"bash: offbox: command not found\n".to_vec()));
    match result {
        Err(PreambleError::NoMarker { received }) => assert_eq!(received, b"bash: offbox: command not found\n"),
        other => panic!("unexpected: {other:?}"),
    }
}

#[test]
fn too_much_noise_before_the_marker_gives_up() {
    let mut stream = vec![b'x'; NOISE_LIMIT + 1];
    write_marker(&mut stream).unwrap();
    assert!(matches!(read_marker(&mut Cursor::new(stream)), Err(PreambleError::NoMarker { .. })));
}

proptest! {
    #[test]
    fn output_bytes_arrive_unchanged(data in prop::collection::vec(any::<u8>(), 0..4096)) {
        let bytes = server_bytes(&ServerMessage::Stdout(data.clone()));
        prop_assert_eq!(read_server(&mut Cursor::new(bytes)).unwrap(), Some(ServerMessage::Stdout(data)));
    }

    #[test]
    fn arguments_arrive_unchanged(args in prop::collection::vec(any::<String>(), 0..8)) {
        let request = ExecRequest { cwd: "/".to_string(), program: "p".to_string(), args, env: BTreeMap::new() };
        let bytes = client_bytes(&ClientMessage::Exec(request.clone()));
        prop_assert_eq!(read_client(&mut Cursor::new(bytes)).unwrap(), Some(ClientMessage::Exec(request)));
    }
}
