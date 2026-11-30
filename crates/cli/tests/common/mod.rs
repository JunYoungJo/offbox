//! A small world for whole-program tests on Unix.
//!
//! The "remote machine" is this machine. The mount maps a real folder to a symbolic link that
//! points at it, so the two sides see the same folder under different paths, as they do
//! across a network share.

#![allow(clippy::unwrap_used, clippy::expect_used, dead_code)]

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};

pub const BIN: &str = env!("CARGO_BIN_EXE_offbox");

pub struct World {
    _dir: tempfile::TempDir,
    pub root: PathBuf,
    /// The local root of the mount: a real folder.
    pub real: PathBuf,
    /// The remote root of the mount: a symbolic link to `real`.
    pub link: PathBuf,
    pub config: PathBuf,
    pub logs: PathBuf,
}

impl World {
    pub fn new() -> World {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let real = root.join("real");
        let link = root.join("link");
        std::fs::create_dir(&real).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let world = World { config: root.join("config.toml"), logs: root.join("logs"), _dir: dir, root, real, link };
        world.write_config(&world.target("here", &world.link));
        world
    }

    /// The text of one target that reaches the "remote side" by starting `offbox serve`.
    pub fn target(&self, name: &str, remote: &Path) -> String {
        format!(
            "[targets.{name}]\nconnect = ['{BIN}', 'serve']\nshell = \"sh\"\n\n\
             [[targets.{name}.mounts]]\nlocal = '{}'\nremote = '{}'\n\n",
            self.real.display(),
            remote.display()
        )
    }

    /// The text of the default target with another connect command, given as a TOML array.
    pub fn target_connecting_with(&self, connect: &str) -> String {
        self.target("here", &self.link)
            .replace(&format!("connect = ['{BIN}', 'serve']"), &format!("connect = {connect}"))
    }

    pub fn write_config(&self, text: &str) {
        std::fs::write(&self.config, text).unwrap();
    }

    /// `offbox` with this world's configuration, started in the local root.
    pub fn offbox(&self) -> Command {
        let mut command = Command::new(BIN);
        command.env("OFFBOX_CONFIG", &self.config).env("OFFBOX_LOG_DIR", &self.logs).current_dir(&self.real);
        command
    }

    pub fn run(&self, args: &[&str]) -> Output {
        self.offbox().args(args).stdin(Stdio::null()).output().unwrap()
    }

    pub fn real(&self, below: &str) -> String {
        format!("{}/{below}", self.real.display())
    }

    pub fn link(&self, below: &str) -> String {
        format!("{}/{below}", self.link.display())
    }

    pub fn log_files(&self) -> Vec<PathBuf> {
        let Ok(entries) = std::fs::read_dir(&self.logs) else { return Vec::new() };
        let mut files: Vec<PathBuf> = entries.map(|entry| entry.unwrap().path()).collect();
        files.sort();
        files
    }
}

pub fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

pub fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

/// The last line offbox itself wrote: the summary of a command that ran.
pub fn summary(output: &Output) -> String {
    stderr(output).lines().last().unwrap_or_default().to_string()
}

/// Starts a command whose root waits for a background process, and returns the client with
/// the pid of that background process.
pub fn start_long_running(world: &World) -> (Child, u32) {
    let mut client = world
        .offbox()
        .args(["run", "-c", "sleep 300 & echo $!; wait"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(client.stdout.take().unwrap()).read_line(&mut line).unwrap();
    (client, line.trim().parse().unwrap())
}
