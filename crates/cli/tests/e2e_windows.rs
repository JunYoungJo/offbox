//! The whole program on Windows: the real `offbox.exe` as the client, and the same program
//! started through the target's connect command as the remote side.
//!
//! The mount maps a folder to itself, so these tests cover running commands, not path
//! conversion; that is covered by the tests of the pathmap crate, which run on every system.

#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use offbox_testkit::wait_until_gone;

const BIN: &str = env!("CARGO_BIN_EXE_offbox");

struct World {
    _dir: tempfile::TempDir,
    root: PathBuf,
    config: PathBuf,
}

impl World {
    fn new() -> World {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("shared");
        std::fs::create_dir(&root).unwrap();
        let config = dir.path().join("config.toml");
        let text = format!(
            "[targets.here]\nconnect = ['{BIN}', 'serve']\n\n[[targets.here.mounts]]\nlocal = '{0}'\nremote = '{0}'\n",
            root.display()
        );
        std::fs::write(&config, text).unwrap();
        World { _dir: dir, root, config }
    }

    fn offbox(&self) -> Command {
        let mut command = Command::new(BIN);
        command
            .env("OFFBOX_CONFIG", &self.config)
            .env("OFFBOX_LOG_DIR", self.root.join("logs"))
            .current_dir(&self.root);
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.offbox().args(args).stdin(Stdio::null()).output().unwrap()
    }
}

#[test]
fn words_start_the_program_directly_with_its_arguments_unchanged() {
    let world = World::new();
    std::fs::write(world.root.join("show.cmd"), "@echo off\r\necho [%~1][%~2]\r\nexit /b 5\r\n").unwrap();
    let output = world.run(&["run", r".\show", "a b", "c"]);
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "[a b][c]");
    assert_eq!(output.status.code(), Some(5));
}

#[test]
fn a_script_runs_in_powershell_and_passes_its_exit_code_on() {
    let world = World::new();
    let output = world.run(&["run", "-c", "Write-Output 'out'; cmd /c exit 9"]);
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "out");
    assert_eq!(output.status.code(), Some(9));
}

#[test]
fn powershell_output_is_utf8() {
    let world = World::new();
    let output = world.run(&["run", "-c", "Write-Output '한글'"]);
    assert_eq!(String::from_utf8(output.stdout).unwrap().trim(), "한글");
}

#[test]
fn killing_the_client_ends_the_remote_process_tree() {
    let world = World::new();
    let mut client = world
        .offbox()
        .args(["run", "-c", "$p = Start-Process ping -ArgumentList '-n','300','127.0.0.1' -PassThru -NoNewWindow; $p.Id; $p.WaitForExit()"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(client.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let background: u32 = line.trim().parse().unwrap();

    client.kill().unwrap();
    client.wait().unwrap();
    wait_until_gone(background);
}

#[test]
fn doctor_reports_a_working_target() {
    let world = World::new();
    let output = world.run(&["doctor"]);
    let report = String::from_utf8_lossy(&output.stdout).into_owned();
    assert_eq!(output.status.code(), Some(0), "{report}");
    assert!(report.contains("are the same folder"), "{report}");
}
