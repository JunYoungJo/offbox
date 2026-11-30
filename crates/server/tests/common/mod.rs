//! A test client that talks to a `serve` session running in a thread of the test process.

#![allow(clippy::unwrap_used, clippy::expect_used, dead_code)]

use std::collections::BTreeMap;
use std::io::{BufReader, PipeReader, PipeWriter};
use std::thread::JoinHandle;

use offbox_protocol::preamble::read_marker;
use offbox_protocol::{
    ClientHello, ClientMessage, ExecRequest, ExitStatus, PROTOCOL_VERSION, RemoteError, ServerHello, ServerMessage,
    check_pattern, read_server, write_client,
};
use offbox_server::{End, Options, serve};

pub struct Client {
    to_server: Option<PipeWriter>,
    from_server: BufReader<PipeReader>,
    session: Option<JoinHandle<End>>,
}

/// Everything a command produced.
pub struct Finished {
    pub pid: u32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub status: ExitStatus,
}

impl Client {
    /// Starts a session without greeting it.
    pub fn connect(options: Options) -> Client {
        let (server_input, to_server) = std::io::pipe().unwrap();
        let (from_server, server_output) = std::io::pipe().unwrap();
        let session = std::thread::spawn(move || serve(server_input, server_output, options));
        Client { to_server: Some(to_server), from_server: BufReader::new(from_server), session: Some(session) }
    }

    /// Starts a session and completes the greeting in both directions.
    pub fn start(options: Options) -> Client {
        let mut client = Client::connect(options);
        client.read_greeting();
        client.send(ClientMessage::Hello(ClientHello { protocol: PROTOCOL_VERSION, version: "test".to_string() }));
        client.send(ClientMessage::Check(check_pattern()));
        client
    }

    /// Reads what the session sends first: bytes before the marker, its hello, its check.
    pub fn read_greeting(&mut self) -> (Vec<u8>, ServerHello, Vec<u8>) {
        let noise = read_marker(&mut self.from_server).unwrap();
        let Some(ServerMessage::Hello(hello)) = self.recv() else { panic!("expected the hello") };
        let Some(ServerMessage::Check(check)) = self.recv() else { panic!("expected the check") };
        (noise, hello, check)
    }

    pub fn send(&mut self, message: ClientMessage) {
        write_client(self.to_server.as_mut().unwrap(), &message).unwrap();
    }

    /// The next message, or `None` when the session has closed its output.
    pub fn recv(&mut self) -> Option<ServerMessage> {
        read_server(&mut self.from_server).unwrap()
    }

    pub fn expect_error(&mut self) -> RemoteError {
        match self.recv() {
            Some(ServerMessage::Error(error)) => error,
            other => panic!("expected an error, got {other:?}"),
        }
    }

    /// Closes the stream to the session, as a client that went away does.
    pub fn hang_up(&mut self) {
        self.to_server = None;
    }

    /// Waits for the session to end.
    pub fn end(&mut self) -> End {
        self.session.take().unwrap().join().unwrap()
    }

    pub fn exec(&mut self, cwd: &str, program: &str, args: &[&str], env: &[(&str, &str)]) {
        self.send(ClientMessage::Exec(ExecRequest {
            cwd: cwd.to_string(),
            program: program.to_string(),
            args: args.iter().map(|arg| (*arg).to_string()).collect(),
            env: env.iter().map(|(key, value)| ((*key).to_string(), (*value).to_string())).collect::<BTreeMap<_, _>>(),
        }));
    }

    pub fn sh(&mut self, script: &str) {
        self.exec("/", "sh", &["-c", script], &[]);
    }

    pub fn expect_started(&mut self) -> u32 {
        match self.recv() {
            Some(ServerMessage::Started { pid }) => pid,
            other => panic!("expected started, got {other:?}"),
        }
    }

    /// Reads output until the first complete line of stdout.
    pub fn read_stdout_line(&mut self) -> String {
        let mut line = Vec::new();
        while !line.ends_with(b"\n") {
            match self.recv() {
                Some(ServerMessage::Stdout(bytes)) => line.extend(bytes),
                Some(ServerMessage::Stderr(_)) => {}
                other => panic!("expected output, got {other:?}"),
            }
        }
        String::from_utf8(line).unwrap()
    }

    /// Collects output until the command has exited.
    pub fn until_exit(&mut self) -> (Vec<u8>, Vec<u8>, ExitStatus) {
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        loop {
            match self.recv() {
                Some(ServerMessage::Stdout(bytes)) => stdout.extend(bytes),
                Some(ServerMessage::Stderr(bytes)) => stderr.extend(bytes),
                Some(ServerMessage::Exited(status)) => return (stdout, stderr, status),
                other => panic!("expected output or the exit, got {other:?}"),
            }
        }
    }

    /// Runs a shell script from start to exit.
    pub fn run_sh(&mut self, script: &str) -> Finished {
        self.sh(script);
        let pid = self.expect_started();
        let (stdout, stderr, status) = self.until_exit();
        Finished { pid, stdout, stderr, status }
    }
}
