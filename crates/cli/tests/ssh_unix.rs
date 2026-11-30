//! The whole program over a real SSH connection.
//!
//! These tests start their own `sshd`: on 127.0.0.1 and a free port, with a host key and a
//! login key made for the test, and without touching the user's SSH files. They are skipped
//! unless asked for, because not every machine has `sshd`:
//!
//! ```text
//! cargo test -p offbox --test ssh_unix -- --ignored
//! ```

#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use common::{BIN, World, start_long_running, stdout, summary};
use offbox_testkit::wait_until_gone;

struct Sshd {
    process: Child,
    _dir: tempfile::TempDir,
    port: u16,
    login_key: PathBuf,
    known_hosts: PathBuf,
}

impl Sshd {
    fn start() -> Sshd {
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().join(name);
        make_key(&path("host_key"));
        make_key(&path("login_key"));
        std::fs::copy(path("login_key.pub"), path("authorized_keys")).unwrap();
        std::fs::set_permissions(path("authorized_keys"), std::fs::Permissions::from_mode(0o600)).unwrap();

        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let config = format!(
            "Port {port}\nListenAddress 127.0.0.1\nHostKey {}\nPidFile {}\nAuthorizedKeysFile {}\n\
             PubkeyAuthentication yes\nPasswordAuthentication no\nKbdInteractiveAuthentication no\n\
             UsePAM no\nStrictModes no\n",
            path("host_key").display(),
            path("sshd.pid").display(),
            path("authorized_keys").display(),
        );
        std::fs::write(path("sshd_config"), config).unwrap();

        let program = ["/usr/sbin/sshd", "/usr/bin/sshd"].into_iter().find(|candidate| Path::new(candidate).exists());
        let program = program.expect("no sshd on this machine");
        let process = Command::new(program)
            .args(["-D", "-e", "-f"])
            .arg(path("sshd_config"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();

        let deadline = Instant::now() + Duration::from_secs(10);
        while TcpStream::connect(("127.0.0.1", port)).is_err() {
            assert!(Instant::now() < deadline, "sshd did not start listening on port {port}");
            std::thread::sleep(Duration::from_millis(50));
        }
        Sshd { process, port, login_key: path("login_key"), known_hosts: path("known_hosts"), _dir: dir }
    }

    /// A connect command, as a TOML array, that reaches `offbox serve` through this sshd.
    ///
    /// `-F /dev/null` keeps the user's own SSH configuration out of the test.
    fn connect_command(&self) -> String {
        let options = [
            "-F".to_string(),
            "/dev/null".to_string(),
            "-T".to_string(),
            "-p".to_string(),
            self.port.to_string(),
            "-i".to_string(),
            self.login_key.display().to_string(),
            "-o".to_string(),
            "IdentitiesOnly=yes".to_string(),
            "-o".to_string(),
            "BatchMode=yes".to_string(),
            "-o".to_string(),
            "StrictHostKeyChecking=no".to_string(),
            "-o".to_string(),
            format!("UserKnownHostsFile={}", self.known_hosts.display()),
            "-o".to_string(),
            "LogLevel=ERROR".to_string(),
            "127.0.0.1".to_string(),
            BIN.to_string(),
            "serve".to_string(),
        ];
        let quoted: Vec<String> = options.iter().map(|option| format!("'{option}'")).collect();
        format!("['ssh', {}]", quoted.join(", "))
    }
}

impl Drop for Sshd {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn make_key(path: &Path) {
    let made = Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-f"])
        .arg(path)
        .stdin(Stdio::null())
        .status()
        .unwrap();
    assert!(made.success(), "ssh-keygen failed");
}

/// A world whose target is reached through `sshd`.
fn world_over_ssh(sshd: &Sshd) -> World {
    let world = World::new();
    world.write_config(&world.target_connecting_with(&sshd.connect_command()));
    world
}

#[test]
#[ignore = "starts a local sshd; run with --ignored"]
fn commands_run_over_ssh_with_their_output_and_exit_code() {
    let sshd = Sshd::start();
    let world = world_over_ssh(&sshd);

    let words = world.run(&["run", "printf", "%s|", "a b", "it's", "", "$HOME"]);
    assert_eq!(stdout(&words), "a b|it's||$HOME|", "{}", common::stderr(&words));
    assert_eq!(words.status.code(), Some(0));

    let script = world.run(&["run", "-c", &format!("echo {}; exit 7", world.link("a.c"))]);
    assert_eq!(stdout(&script), format!("{}\n", world.real("a.c")));
    assert_eq!(script.status.code(), Some(7));
    assert!(summary(&script).starts_with("offbox: exit 7 after "), "{}", summary(&script));
}

#[test]
#[ignore = "starts a local sshd; run with --ignored"]
fn bytes_pass_through_ssh_unchanged() {
    let sshd = Sshd::start();
    let world = world_over_ssh(&sshd);
    // Every byte value except NUL, which a shell cannot hold in an argument.
    let output = world.run(&[
        "run",
        "--no-path-rewrite",
        "-c",
        "i=1; while [ $i -le 255 ]; do printf \"\\\\$(printf %03o $i)\"; i=$((i+1)); done",
    ]);
    let expected: Vec<u8> = (1..=255).collect();
    assert_eq!(output.stdout, expected);
}

#[test]
#[ignore = "starts a local sshd; run with --ignored"]
fn killing_the_client_ends_the_remote_process_tree_over_ssh() {
    let sshd = Sshd::start();
    let world = world_over_ssh(&sshd);
    let (mut client, background) = start_long_running(&world);
    client.kill().unwrap();
    client.wait().unwrap();
    wait_until_gone(background);
}

#[test]
#[ignore = "starts a local sshd; run with --ignored"]
fn doctor_passes_over_ssh() {
    let sshd = Sshd::start();
    let world = world_over_ssh(&sshd);
    let output = world.run(&["doctor"]);
    let report = stdout(&output);
    assert_eq!(output.status.code(), Some(0), "{report}{}", common::stderr(&output));
    assert!(report.contains("are the same folder"), "{report}");
}
