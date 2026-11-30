//! Checking that the targets are usable.
//!
//! For each target: can the remote side be reached, do both roots of each mount exist, are
//! they really the same folder, and does the shell pass exit codes on.

use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use offbox_pathmap::Mount;
use offbox_protocol::{ExecRequest, ExitStatus, Os, ProbeRequest, ProbeResult};
use offbox_shell::Shell;

use crate::cancel::Cancel;
use crate::config::{Config, Target};
use crate::connect::Connection;
use crate::error::ClientError;
use crate::output::Sink;
use crate::select::eligible;

/// A file made on one side of a share can take a moment to show up on the other.
const APPEAR_TRIES: u32 = 10;
const APPEAR_WAIT: Duration = Duration::from_millis(300);

/// The exit code the shell check asks for; anything else coming back means codes are lost.
const PROBE_EXIT_CODE: i64 = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Ok,
    /// Works, but something is unusual.
    Warn,
    /// Commands on this target will not work as set up.
    Fail,
}

/// One line of the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub level: Level,
    pub text: String,
}

/// Checks one target, or all of them, and hands each finding to `report` as it is made.
pub fn doctor(config: &Config, target: Option<&str>, report: &mut dyn FnMut(Finding)) -> Result<(), ClientError> {
    for target in eligible(config, target)? {
        check_target(target, &mut |level, text| report(Finding { level, text }));
    }
    Ok(())
}

type Report<'a> = &'a mut dyn FnMut(Level, String);

fn check_target(target: &Target, report: Report<'_>) {
    let name = &target.name;
    let mut connection = match Connection::open(target) {
        Ok(connection) => connection,
        Err(error) => return report(Level::Fail, error.to_string()),
    };
    let hello = &connection.greeting.hello;
    let os = hello.os;
    report(
        Level::Ok,
        format!("{name}: connected; the remote side runs offbox {} on {os:?} {}", hello.version, hello.arch),
    );
    let noise = &connection.greeting.noise;
    if !noise.is_empty() {
        let text = String::from_utf8_lossy(noise);
        let first_line = text.lines().next().unwrap_or_default();
        report(
            Level::Warn,
            format!(
                "{name}: the remote side printed {} bytes before offbox serve started, beginning with \
                 \"{first_line}\"; a login script that prints slows every command down",
                noise.len()
            ),
        );
    }

    for mount in target.mounts.mounts() {
        check_mount(target, mount, &mut connection, report);
    }
    connection.close();
    check_shell(target, os, report);
}

fn check_mount(target: &Target, mount: &Mount, connection: &mut Connection, report: Report<'_>) {
    let name = &target.name;
    let (local, remote) = (mount.local_root(), mount.remote_root());

    let local_exists = Path::new(&local).is_dir();
    if !local_exists {
        report(
            Level::Fail,
            format!("{name}: the local root {local} is not a folder on this machine; is the share connected?"),
        );
    }
    let remote_exists = match connection.probe(ProbeRequest::Stat { path: remote.clone() }) {
        Ok(ProbeResult::Dir) => true,
        Ok(_) => {
            report(Level::Fail, format!("{name}: the remote root {remote} is not a folder on the remote machine"));
            false
        }
        Err(error) => {
            report(Level::Fail, format!("{name}: cannot look at the remote root {remote}: {error}"));
            false
        }
    };
    if !(local_exists && remote_exists) {
        return;
    }

    let (level, text) = same_folder(target, &local, &remote, connection);
    report(level, format!("{name}: {text}"));
}

/// Checks that the two roots are one folder: a file made through one side must be there
/// when looked at through the other. The remote side makes the file if it can; if it cannot
/// (a read-only root), this side does.
fn same_folder(target: &Target, local: &str, remote: &str, connection: &mut Connection) -> (Level, String) {
    let same = (Level::Ok, format!("{local} and {remote} are the same folder"));
    let different = |made_on: &str, missing_on: &str| {
        (
            Level::Fail,
            format!(
                "{local} and {remote} are not the same folder: a file made in the {made_on} root did not appear \
                 in the {missing_on} root"
            ),
        )
    };

    let marker = marker_name();
    let local_marker = Path::new(local).join(&marker);
    let remote_marker = local_marker.to_str().and_then(|path| target.mounts.to_remote(path));
    let Some(remote_marker) = remote_marker.map(|mapped| mapped.path) else {
        return (
            Level::Warn,
            format!(
                "cannot check that {local} and {remote} are the same folder: the path of a test file is not valid text"
            ),
        );
    };

    let write = ProbeRequest::WriteFile { path: remote_marker.clone(), content: marker.clone() };
    let remote_refusal = match connection.probe(write) {
        Ok(ProbeResult::Done) => {
            let appeared = eventually(|| std::fs::read_to_string(&local_marker).is_ok_and(|content| content == marker));
            let _ = connection.probe(ProbeRequest::RemoveFile { path: remote_marker });
            return if appeared { same } else { different("remote", "local") };
        }
        Ok(ProbeResult::Failed { message }) => message,
        Ok(other) => format!("unexpected answer {other:?}"),
        Err(error) => error.to_string(),
    };

    match create_new(&local_marker, &marker) {
        Ok(()) => {
            let stat = ProbeRequest::Stat { path: remote_marker };
            let appeared = eventually(|| matches!(connection.probe(stat.clone()), Ok(ProbeResult::File)));
            let _ = std::fs::remove_file(&local_marker);
            if appeared { same } else { different("local", "remote") }
        }
        Err(local_refusal) => (
            Level::Warn,
            format!(
                "cannot check that {local} and {remote} are the same folder: neither side can make a file there \
                 (remote: {remote_refusal}; local: {local_refusal})"
            ),
        ),
    }
}

/// Runs `exit 7` through the target's shell and checks that 7 comes back.
fn check_shell(target: &Target, os: Os, report: Report<'_>) {
    let name = &target.name;
    let shell = target.shell.clone().unwrap_or_else(|| Shell::default_for(os == Os::Windows));
    let program = shell.program().to_string();
    let Some(mount) = target.mounts.mounts().first() else { return };

    let outcome = shell.script(&format!("exit {PROBE_EXIT_CODE}")).map_err(ClientError::from).and_then(|invocation| {
        let connection = Connection::open(target)?;
        let request = ExecRequest {
            cwd: mount.remote_root(),
            program: invocation.program,
            args: invocation.args,
            env: target.env.clone(),
        };
        let (mut stdout, mut stderr) = (io::sink(), io::sink());
        connection.exec(request, &mut Sink::new(&mut stdout, &mut stderr, None, None), &Cancel::new())
    });
    match outcome {
        Ok(ExitStatus::Code(PROBE_EXIT_CODE)) => {
            report(Level::Ok, format!("{name}: the shell {program} passes exit codes on"))
        }
        Ok(status) => report(
            Level::Fail,
            format!("{name}: the shell {program} was asked to exit with {PROBE_EXIT_CODE} and ended with {status:?}"),
        ),
        Err(error) => report(Level::Fail, format!("{name}: cannot run the shell {program}: {error}")),
    }
}

/// A file name that no other run of doctor, on any machine sharing the folder, will use.
fn marker_name() -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_nanos());
    format!(".offbox-doctor-{}-{nanos}", std::process::id())
}

fn create_new(path: &Path, content: &str) -> io::Result<()> {
    OpenOptions::new().write(true).create_new(true).open(path)?.write_all(content.as_bytes())
}

/// Tries `check` until it holds or the tries are used up.
fn eventually(mut check: impl FnMut() -> bool) -> bool {
    for attempt in 0..APPEAR_TRIES {
        if check() {
            return true;
        }
        if attempt + 1 < APPEAR_TRIES {
            std::thread::sleep(APPEAR_WAIT);
        }
    }
    false
}
