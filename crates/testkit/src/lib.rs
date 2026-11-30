//! Helpers shared by the tests of several crates. Not part of the product.

#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::process::Command;
use std::time::{Duration, Instant};

/// Whether a process with this id exists and has not exited.
#[cfg(unix)]
pub fn is_running(pid: u32) -> bool {
    // A process that has exited but was not yet collected by its parent still has a pid;
    // ps shows its state as Z.
    let output = Command::new("ps").args(["-o", "stat=", "-p", &pid.to_string()]).output().unwrap();
    let state = String::from_utf8_lossy(&output.stdout);
    let state = state.trim();
    !state.is_empty() && !state.starts_with('Z')
}

/// Whether a process with this id exists and has not exited.
#[cfg(windows)]
pub fn is_running(pid: u32) -> bool {
    let filter = format!("PID eq {pid}");
    let output = Command::new("tasklist").args(["/FI", &filter, "/NH", "/FO", "CSV"]).output().unwrap();
    String::from_utf8_lossy(&output.stdout).contains(&format!("\"{pid}\""))
}

/// Waits until the process is gone. Panics if it is still running after five seconds.
pub fn wait_until_gone(pid: u32) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while is_running(pid) {
        assert!(Instant::now() < deadline, "process {pid} is still running");
        std::thread::sleep(Duration::from_millis(20));
    }
}
