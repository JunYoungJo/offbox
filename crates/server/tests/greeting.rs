//! The start of a session and the requests that need no command.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::Client;
use offbox_protocol::{
    ClientHello, ClientMessage, ErrorKind, PROTOCOL_VERSION, ProbeRequest, ProbeResult, ServerMessage, check_pattern,
};
use offbox_server::{End, Options};

fn probe(client: &mut Client, request: ProbeRequest) -> ProbeResult {
    client.send(ClientMessage::Probe(request));
    match client.recv() {
        Some(ServerMessage::ProbeResult(result)) => result,
        other => panic!("expected a probe result, got {other:?}"),
    }
}

#[test]
fn a_session_starts_with_the_marker_its_hello_and_the_check_pattern() {
    let mut client = Client::connect(Options::default());
    let (noise, hello, check) = client.read_greeting();
    assert!(noise.is_empty());
    assert_eq!(hello.protocol, PROTOCOL_VERSION);
    assert_eq!(hello.arch, std::env::consts::ARCH);
    assert_eq!(check, check_pattern());
}

#[test]
fn a_client_with_another_protocol_version_is_refused() {
    let mut client = Client::connect(Options::default());
    client.read_greeting();
    client.send(ClientMessage::Hello(ClientHello { protocol: PROTOCOL_VERSION + 1, version: "9.9.9".to_string() }));
    let error = client.expect_error();
    assert_eq!(error.kind, ErrorKind::VersionMismatch);
    assert!(error.message.contains("9.9.9"), "{}", error.message);
    assert_eq!(client.end(), End::Refused);
}

#[test]
fn a_stream_that_changes_bytes_is_refused() {
    let mut client = Client::connect(Options::default());
    client.read_greeting();
    client.send(ClientMessage::Hello(ClientHello { protocol: PROTOCOL_VERSION, version: "test".to_string() }));
    let mut altered = check_pattern();
    altered.retain(|byte| *byte != b'\r');
    client.send(ClientMessage::Check(altered));
    assert_eq!(client.expect_error().kind, ErrorKind::ChannelNotClean);
    assert_eq!(client.end(), End::Refused);
}

#[test]
fn a_request_before_the_greeting_is_refused() {
    let mut client = Client::connect(Options::default());
    client.read_greeting();
    client.send(ClientMessage::Ping);
    assert_eq!(client.expect_error().kind, ErrorKind::BadRequest);
    assert_eq!(client.end(), End::Refused);
}

#[test]
fn a_client_that_leaves_after_the_greeting_ends_the_session() {
    let mut client = Client::start(Options::default());
    client.hang_up();
    assert_eq!(client.end(), End::ClientGone);
    assert_eq!(client.recv(), None);
}

#[test]
fn a_stat_probe_tells_folders_files_and_nothing_apart() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("file"), "x").unwrap();
    let mut client = Client::start(Options::default());
    let folder = dir.path().to_string_lossy().into_owned();
    let file = dir.path().join("file").to_string_lossy().into_owned();
    let missing = dir.path().join("missing").to_string_lossy().into_owned();
    assert_eq!(probe(&mut client, ProbeRequest::Stat { path: folder }), ProbeResult::Dir);
    assert_eq!(probe(&mut client, ProbeRequest::Stat { path: file }), ProbeResult::File);
    assert_eq!(probe(&mut client, ProbeRequest::Stat { path: missing }), ProbeResult::Missing);
}

#[test]
fn a_probe_file_is_created_never_overwritten_and_removed() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("marker");
    let path = file.to_string_lossy().into_owned();
    let mut client = Client::start(Options::default());

    let write = ProbeRequest::WriteFile { path: path.clone(), content: "first".to_string() };
    assert_eq!(probe(&mut client, write), ProbeResult::Done);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "first");

    let again = ProbeRequest::WriteFile { path: path.clone(), content: "second".to_string() };
    assert!(matches!(probe(&mut client, again), ProbeResult::Failed { .. }));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "first");

    assert_eq!(probe(&mut client, ProbeRequest::RemoveFile { path: path.clone() }), ProbeResult::Done);
    assert!(!file.exists());
    assert!(matches!(probe(&mut client, ProbeRequest::RemoveFile { path }), ProbeResult::Failed { .. }));
}

#[test]
fn a_command_in_a_folder_that_does_not_exist_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing").to_string_lossy().into_owned();
    let mut client = Client::start(Options::default());
    client.exec(&missing, "anything", &[], &[]);
    let error = client.expect_error();
    assert_eq!(error.kind, ErrorKind::CwdNotFound);
    assert!(error.message.contains("missing"), "{}", error.message);
    assert_eq!(client.end(), End::Refused);
}

#[test]
fn a_program_that_does_not_exist_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path().to_string_lossy().into_owned();
    let mut client = Client::start(Options::default());
    client.exec(&cwd, "offbox-no-such-program", &[], &[]);
    assert_eq!(client.expect_error().kind, ErrorKind::ProgramNotFound);
    assert_eq!(client.end(), End::Refused);
}
