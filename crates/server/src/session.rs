//! One client session.
//!
//! Everything that can happen arrives as an [`Event`] on one channel, and the session thread
//! is the only place that decides what to do. The helper threads only read: one reads the
//! client's messages, one each reads the command's stdout and stderr, one waits for the
//! command's root process.

use std::io::{self, BufReader, Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use offbox_protocol::preamble::write_marker;
use offbox_protocol::{
    ClientMessage, ErrorKind, ExecRequest, ExitStatus, Os, PROTOCOL_VERSION, RemoteError, ServerHello, ServerMessage,
    check_pattern, read_client, write_server,
};
use offbox_supervise::{Exit, SpawnError, Spec, Tree};

use crate::{End, Options, probe};

/// Output is relayed in pieces of at most this size.
const CHUNK: usize = 32 * 1024;

/// Once the tree is gone its pipes end at once, unless a process left the tree on purpose
/// and still holds them. Such a process is not waited for longer than this.
const PIPE_CLOSE_WAIT: Duration = Duration::from_secs(2);

enum Event {
    Message(ClientMessage),
    /// The client's stream ended or carried something unreadable.
    InputClosed,
    /// Writing to the client failed.
    OutputBroken,
    RootExited,
    /// One of the command's output pipes has ended.
    PumpEnded,
}

/// The stream to the client, shared by the session and the output pumps.
struct Outbox {
    writer: Mutex<Box<dyn Write + Send>>,
}

impl Outbox {
    /// Returns `false` when the client can no longer be written to.
    fn send(&self, message: &ServerMessage) -> bool {
        // A writer is still usable for whole frames after another thread panicked: frames
        // are written with a single call.
        let mut writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        write_server(&mut *writer, message).is_ok()
    }
}

struct Session {
    outbox: Arc<Outbox>,
    events: Receiver<Event>,
    sender: Sender<Event>,
    options: Options,
    /// When the client was last heard from.
    last_heard: Instant,
}

pub(crate) fn run<R, W>(input: R, output: W, options: Options) -> End
where
    R: Read + Send + 'static,
    W: Write + Send + 'static,
{
    let mut output: Box<dyn Write + Send> = Box::new(output);
    if write_marker(&mut output).is_err() {
        return End::ClientGone;
    }
    let (sender, events) = mpsc::channel();
    spawn_reader(input, sender.clone());
    let session = Session {
        outbox: Arc::new(Outbox { writer: Mutex::new(output) }),
        events,
        sender,
        options,
        last_heard: Instant::now(),
    };
    session.run()
}

impl Session {
    fn run(mut self) -> End {
        let greeted = self.outbox.send(&ServerMessage::Hello(hello()))
            && self.outbox.send(&ServerMessage::Check(check_pattern()));
        if !greeted {
            return End::ClientGone;
        }
        if let Err(end) = self.read_greeting() {
            return end;
        }
        loop {
            match self.next_event() {
                Event::Message(ClientMessage::Ping) => {}
                Event::Message(ClientMessage::Probe(request)) => {
                    if !self.outbox.send(&ServerMessage::ProbeResult(probe::run(&request))) {
                        return End::ClientGone;
                    }
                }
                Event::Message(ClientMessage::Exec(request)) => return self.exec(request),
                Event::Message(ClientMessage::Cancel) => return End::Finished,
                Event::Message(ClientMessage::Hello(_) | ClientMessage::Check(_)) => {
                    return self.refuse(ErrorKind::BadRequest, "the greeting was sent twice".to_string());
                }
                Event::InputClosed | Event::OutputBroken => return End::ClientGone,
                Event::RootExited | Event::PumpEnded => {}
            }
        }
    }

    /// The client's hello and check, in that order.
    fn read_greeting(&mut self) -> Result<(), End> {
        match self.next_event() {
            Event::Message(ClientMessage::Hello(client)) if client.protocol == PROTOCOL_VERSION => {}
            Event::Message(ClientMessage::Hello(client)) => {
                let message = format!(
                    "the remote offbox {} uses protocol {PROTOCOL_VERSION}, the local offbox {} uses protocol {}; \
                     install the same version on both machines",
                    env!("CARGO_PKG_VERSION"),
                    client.version,
                    client.protocol
                );
                return Err(self.refuse(ErrorKind::VersionMismatch, message));
            }
            Event::Message(_) => {
                return Err(self.refuse(ErrorKind::BadRequest, "the first message must be the hello".to_string()));
            }
            _ => return Err(End::ClientGone),
        }
        match self.next_event() {
            Event::Message(ClientMessage::Check(bytes)) if bytes == check_pattern() => Ok(()),
            Event::Message(ClientMessage::Check(bytes)) => {
                let message = format!(
                    "the connection changes bytes on the way to the remote side: {} of 256 test bytes arrived, \
                     or arrived altered",
                    bytes.len()
                );
                Err(self.refuse(ErrorKind::ChannelNotClean, message))
            }
            Event::Message(_) => {
                Err(self.refuse(ErrorKind::BadRequest, "the hello must be followed by the check".to_string()))
            }
            _ => Err(End::ClientGone),
        }
    }

    /// The next event. Silence from the client for the whole heartbeat timeout counts as the
    /// client being gone; events from the session's own threads do not count as hearing it.
    fn next_event(&mut self) -> Event {
        let remaining = self.options.heartbeat_timeout.saturating_sub(self.last_heard.elapsed());
        match self.events.recv_timeout(remaining) {
            Ok(Event::Message(message)) => {
                self.last_heard = Instant::now();
                Event::Message(message)
            }
            Ok(event) => event,
            Err(_) => Event::InputClosed,
        }
    }

    fn refuse(&self, kind: ErrorKind, message: String) -> End {
        self.outbox.send(&ServerMessage::Error(RemoteError { kind, message }));
        End::Refused
    }

    fn exec(mut self, request: ExecRequest) -> End {
        let cwd = PathBuf::from(&request.cwd);
        if !cwd.is_dir() {
            let message = format!("the folder '{}' does not exist on the remote machine", request.cwd);
            return self.refuse(ErrorKind::CwdNotFound, message);
        }
        let mut spec = Spec::new(request.program, request.args);
        spec.cwd = Some(cwd);
        spec.env = request.env.into_iter().collect();
        spec.die_with_parent = true;
        let (tree, pipes) = match Tree::spawn(&spec) {
            Ok(started) => started,
            Err(error @ SpawnError::NotFound(_)) => return self.refuse(ErrorKind::ProgramNotFound, error.to_string()),
            Err(error) => return self.refuse(ErrorKind::SpawnFailed, error.to_string()),
        };
        // From here on, leaving this function drops the tree, and a dropped tree is killed.
        let tree = Arc::new(tree);
        if !self.outbox.send(&ServerMessage::Started { pid: tree.pid() }) {
            return End::ClientGone;
        }

        let mut pumps = 0;
        if let Some(stdout) = pipes.stdout {
            self.spawn_pump(stdout, ServerMessage::Stdout);
            pumps += 1;
        }
        if let Some(stderr) = pipes.stderr {
            self.spawn_pump(stderr, ServerMessage::Stderr);
            pumps += 1;
        }
        self.spawn_waiter(tree.clone());

        // Until the root exits or the client is gone.
        let mut client_gone = false;
        loop {
            match self.next_event() {
                Event::Message(ClientMessage::Cancel) => tree.terminate(self.options.grace),
                Event::Message(_) => {}
                Event::InputClosed | Event::OutputBroken => {
                    client_gone = true;
                    break;
                }
                Event::RootExited => break,
                Event::PumpEnded => pumps -= 1,
            }
        }
        if client_gone {
            tree.terminate(self.options.grace);
        } else {
            // What the root wrote last is usually still on its way through the pipes.
            client_gone = self.wait_for_pumps(&mut pumps, self.options.drain);
        }
        // Ends whatever the root left running, so the pipes end too.
        let exit = tree.finish();
        client_gone |= self.wait_for_pumps(&mut pumps, PIPE_CLOSE_WAIT);
        if client_gone {
            return End::ClientGone;
        }

        let report = match exit {
            Ok(Exit::Code(code)) => ServerMessage::Exited(ExitStatus::Code(code)),
            Ok(Exit::Signal(signal)) => ServerMessage::Exited(ExitStatus::Signal(signal)),
            Err(error) => ServerMessage::Error(RemoteError {
                kind: ErrorKind::Internal,
                message: format!("cannot read how the command ended: {error}"),
            }),
        };
        if self.outbox.send(&report) { End::Finished } else { End::ClientGone }
    }

    /// Waits until every output pipe has ended, at most for `limit`. Returns whether the
    /// client was found to be gone meanwhile.
    fn wait_for_pumps(&mut self, pumps: &mut usize, limit: Duration) -> bool {
        let deadline = Instant::now() + limit;
        let mut client_gone = false;
        while *pumps > 0 {
            let remaining = deadline.saturating_duration_since(Instant::now());
            match self.events.recv_timeout(remaining) {
                Ok(Event::PumpEnded) => *pumps -= 1,
                Ok(Event::InputClosed | Event::OutputBroken) => client_gone = true,
                Ok(Event::Message(_) | Event::RootExited) => {}
                Err(_) => break,
            }
        }
        client_gone
    }

    /// Relays one output pipe of the command until it ends.
    fn spawn_pump(&self, mut pipe: impl Read + Send + 'static, wrap: fn(Vec<u8>) -> ServerMessage) {
        let outbox = self.outbox.clone();
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let mut buffer = vec![0u8; CHUNK];
            loop {
                match pipe.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(count) => {
                        if !outbox.send(&wrap(buffer[..count].to_vec())) {
                            let _ = sender.send(Event::OutputBroken);
                            break;
                        }
                    }
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
            let _ = sender.send(Event::PumpEnded);
        });
    }

    fn spawn_waiter(&self, tree: Arc<Tree>) {
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            // An error here means the root cannot be waited for; `finish` reports it.
            let _ = tree.wait_root();
            let _ = sender.send(Event::RootExited);
        });
    }
}

/// Reads the client's messages until its stream ends.
fn spawn_reader(input: impl Read + Send + 'static, sender: Sender<Event>) {
    std::thread::spawn(move || {
        let mut input = BufReader::new(input);
        loop {
            match read_client(&mut input) {
                Ok(Some(message)) => {
                    if sender.send(Event::Message(message)).is_err() {
                        break;
                    }
                }
                Ok(None) | Err(_) => {
                    let _ = sender.send(Event::InputClosed);
                    break;
                }
            }
        }
    });
}

fn hello() -> ServerHello {
    let os = match std::env::consts::OS {
        "windows" => Os::Windows,
        "linux" => Os::Linux,
        "macos" => Os::Macos,
        _ => Os::Other,
    };
    ServerHello {
        protocol: PROTOCOL_VERSION,
        version: env!("CARGO_PKG_VERSION").to_string(),
        os,
        arch: std::env::consts::ARCH.to_string(),
    }
}
