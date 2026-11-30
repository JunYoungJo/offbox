//! A connection to the remote side of a target.
//!
//! The connect command of the target is started as a child process. Its standard input and
//! output are the two directions of the protocol; its standard error goes straight to the
//! user, so that messages from ssh are seen as they are.

use std::io::{self, BufReader};
use std::process::{ChildStdin, ChildStdout};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use offbox_protocol::{ClientMessage, ExecRequest, ExitStatus, ProbeRequest, ProbeResult};
use offbox_supervise::{Exit, Input, Output, SpawnError, Spec, Tree};

use crate::cancel::Cancel;
use crate::config::Target;
use crate::error::ClientError;
use crate::output::Sink;
use crate::session::{GreetError, Greeting, greet, probe, relay, send};

/// How often the remote side is told that this side is still here. The remote side ends the
/// command after 20 seconds of silence.
const PING_INTERVAL: Duration = Duration::from_secs(5);

/// How often the keeper thread looks for a cancel request.
const KEEPER_TICK: Duration = Duration::from_millis(100);

/// How long the connect command gets to end by itself after the streams are closed.
const EXIT_WAIT: Duration = Duration::from_secs(2);

/// How long the connect command gets to end after it was asked to.
const KILL_GRACE: Duration = Duration::from_secs(2);

/// How much of what the remote side printed instead of starting `serve` is shown.
const SHOWN_NOISE: usize = 300;

/// The exit code ssh uses for its own failures: no connection, or no login.
const SSH_FAILURE: i64 = 255;

/// A running connect command with a greeted `offbox serve` at its far end.
pub(crate) struct Connection {
    reader: BufReader<ChildStdout>,
    writer: ChildStdin,
    pub(crate) greeting: Greeting,
    process: Process,
}

/// The connect command. Dropping it kills the command.
struct Process {
    tree: Arc<Tree>,
}

impl Connection {
    pub(crate) fn open(target: &Target) -> Result<Connection, ClientError> {
        let name = || target.name.clone();
        let failed = |source: io::Error| ClientError::ConnectFailed { target: name(), source };
        let Some((program, args)) = target.connect.split_first() else {
            return Err(failed(io::Error::other("the connect command is empty")));
        };
        let mut spec = Spec::new(program.clone(), args.to_vec());
        spec.stdin = Input::Piped;
        spec.stdout = Output::Piped;
        spec.stderr = Output::Inherit;
        // The connect command is not tied to this process's death. If this process is killed,
        // the pipe to the command's standard input closes, the remote side reads the end of its
        // input and ends its process tree in order. Killing the connect command instead would,
        // where that command is `offbox serve` itself, kill the one process that does the
        // cleanup.
        spec.die_with_parent = false;
        let (tree, pipes) = Tree::spawn(&spec).map_err(|error| match error {
            SpawnError::NotFound(program) => ClientError::ConnectProgramMissing { target: name(), program },
            SpawnError::Io { source, .. } => failed(source),
        })?;
        let process = Process { tree: Arc::new(tree) };
        let (Some(mut writer), Some(stdout)) = (pipes.stdin, pipes.stdout) else {
            return Err(failed(io::Error::other("the connect command has no pipes")));
        };
        let mut reader = BufReader::new(stdout);
        match greet(&mut reader, &mut writer) {
            Ok(greeting) => Ok(Connection { reader, writer, greeting, process }),
            Err(error) => {
                drop(writer);
                drop(reader);
                let exit = process.end();
                Err(greeting_failure(&target.name, error, exit))
            }
        }
    }

    pub(crate) fn probe(&mut self, request: ProbeRequest) -> Result<ProbeResult, ClientError> {
        probe(&mut self.reader, &mut self.writer, request)
    }

    /// Runs one command and relays its output to `sink` until it has ended. This uses up the
    /// connection: the remote side serves one command per connection.
    pub(crate) fn exec(
        self,
        request: ExecRequest,
        sink: &mut Sink<'_>,
        cancel: &Cancel,
    ) -> Result<ExitStatus, ClientError> {
        let Connection { mut reader, writer, process, .. } = self;
        let writer = Arc::new(Mutex::new(writer));
        send_shared(&writer, &ClientMessage::Exec(request))?;

        // While the main thread reads output, the keeper sends what this side has to say.
        let (stop, stopped) = mpsc::channel::<()>();
        let keeper = {
            let writer = writer.clone();
            let cancel = cancel.clone();
            std::thread::spawn(move || keep_alive(&writer, &cancel, &stopped))
        };
        let result = relay(&mut reader, sink);
        drop(stop);
        let _ = keeper.join();

        drop(writer);
        drop(reader);
        process.end();
        result
    }

    /// Ends the connection in an orderly way.
    pub(crate) fn close(self) {
        let Connection { reader, writer, process, .. } = self;
        drop(writer);
        drop(reader);
        process.end();
    }
}

impl Process {
    /// Gives the command a moment to end by itself, then ends it. Returns how it ended.
    fn end(&self) -> Option<Exit> {
        let (sender, receiver) = mpsc::channel();
        let tree = self.tree.clone();
        std::thread::spawn(move || {
            let _ = tree.wait_root();
            let _ = sender.send(());
        });
        if receiver.recv_timeout(EXIT_WAIT).is_err() {
            self.tree.terminate(KILL_GRACE);
        }
        self.tree.finish().ok()
    }
}

/// Sends pings at a fixed interval and a cancel when one is requested, until the session
/// drops its end of `stopped`.
fn keep_alive(writer: &Mutex<ChildStdin>, cancel: &Cancel, stopped: &Receiver<()>) {
    let mut last_ping = Instant::now();
    let mut cancel_sent = false;
    while matches!(stopped.recv_timeout(KEEPER_TICK), Err(RecvTimeoutError::Timeout)) {
        if cancel.is_cancelled() && !cancel_sent {
            cancel_sent = send_shared(writer, &ClientMessage::Cancel).is_ok();
        }
        if last_ping.elapsed() >= PING_INTERVAL {
            if send_shared(writer, &ClientMessage::Ping).is_err() {
                return;
            }
            last_ping = Instant::now();
        }
    }
}

fn send_shared(writer: &Mutex<ChildStdin>, message: &ClientMessage) -> Result<(), ClientError> {
    // Messages are written whole, so the stream is still in order after a panic elsewhere.
    let mut writer = writer.lock().unwrap_or_else(PoisonError::into_inner);
    send(&mut *writer, message)
}

fn greeting_failure(target: &str, error: GreetError, exit: Option<Exit>) -> ClientError {
    let target = target.to_string();
    match error {
        // ssh ends with 255 when it could not connect or log in; a remote shell that cannot find
        // offbox ends with 127. Only the second is a missing installation.
        GreetError::NoServe { received }
            if received.iter().all(u8::is_ascii_whitespace) && exit == Some(Exit::Code(SSH_FAILURE)) =>
        {
            ClientError::Unreachable { target }
        }
        GreetError::NoServe { received } => ClientError::NoServe { target, detail: describe_no_serve(&received, exit) },
        GreetError::VersionMismatch { hello } => ClientError::VersionMismatch {
            target,
            remote_version: hello.version,
            remote_protocol: hello.protocol,
            local_version: env!("CARGO_PKG_VERSION").to_string(),
            local_protocol: offbox_protocol::PROTOCOL_VERSION,
        },
        GreetError::NotClean => ClientError::ChannelNotClean { target },
        GreetError::Other(error) => error,
    }
}

/// What is known about a connect command that did not lead to `offbox serve`.
fn describe_no_serve(received: &[u8], exit: Option<Exit>) -> String {
    let mut facts = Vec::new();
    match exit {
        Some(Exit::Code(code)) => facts.push(format!("exited with code {code}")),
        Some(Exit::Signal(signal)) => facts.push(format!("was ended by signal {signal}")),
        None => {}
    }
    let printed = String::from_utf8_lossy(received);
    let printed = printed.trim();
    if !printed.is_empty() {
        let shown: String = printed.chars().take(SHOWN_NOISE).collect();
        facts.push(format!("printed \"{shown}\""));
    }
    if facts.is_empty() { String::new() } else { format!(": the connect command {}", facts.join(" and ")) }
}
