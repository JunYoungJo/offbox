//! Unix: the tree is a process group in its own session.
//!
//! The root calls `setsid` before it runs any code, so the process group id equals the root's
//! pid and every descendant that does not leave on purpose is in that group. Signals are
//! sent to the group.
//!
//! A pid can be given to a new process once its old owner has been collected by its parent.
//! To never signal a stranger, the root is watched with `waitid(WNOWAIT)`, which reports the
//! exit without collecting it. The root stays a zombie, and its pid and group id stay ours,
//! until [`Tree::finish`] has killed the rest of the group.

use std::io;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::{Exit, Input, Output, Pipes, SpawnError, Spec};

/// How often [`Tree::terminate`] looks whether the root has exited.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

#[derive(Debug)]
pub(crate) struct Tree {
    pid: libc::pid_t,
    state: Mutex<State>,
}

#[derive(Debug, Clone, Copy)]
enum State {
    Running,
    /// The root has exited but is not collected: its pid and group id are still reserved.
    RootExited,
    /// The root is collected. The pid may belong to another process from now on.
    Collected(Exit),
}

impl Tree {
    pub(crate) fn spawn(spec: &Spec) -> Result<(Tree, Pipes), SpawnError> {
        let mut command = Command::new(&spec.program);
        command.args(&spec.args).envs(spec.env.iter().map(|(key, value)| (key, value)));
        if let Some(cwd) = &spec.cwd {
            command.current_dir(cwd);
        }
        command.stdin(match spec.stdin {
            Input::Null => Stdio::null(),
            Input::Piped => Stdio::piped(),
        });
        command.stdout(stdio(spec.stdout));
        command.stderr(stdio(spec.stderr));

        let die_with_parent = spec.die_with_parent;
        let parent = libc::pid_t::try_from(std::process::id()).unwrap_or(0);
        // SAFETY: the closure runs in the forked child before exec. It calls only
        // async-signal-safe functions and builds its errors without allocating.
        unsafe {
            command.pre_exec(move || prepare_child(die_with_parent, parent));
        }

        let mut child = command.spawn().map_err(|source| match source.kind() {
            io::ErrorKind::NotFound => SpawnError::NotFound(spec.program.clone()),
            _ => SpawnError::Io { program: spec.program.clone(), source },
        })?;
        let pipes = Pipes { stdin: child.stdin.take(), stdout: child.stdout.take(), stderr: child.stderr.take() };
        let pid = libc::pid_t::try_from(child.id()).map_err(|_| SpawnError::Io {
            program: spec.program.clone(),
            source: io::Error::other("the process id does not fit the system's pid type"),
        })?;
        // From here on the process is waited for through its pid, so that its exit can be seen
        // without collecting it. Dropping the std handle neither waits nor kills.
        drop(child);
        Ok((Tree { pid, state: Mutex::new(State::Running) }, pipes))
    }

    pub(crate) fn pid(&self) -> u32 {
        self.pid.unsigned_abs()
    }

    pub(crate) fn wait_root(&self) -> io::Result<()> {
        loop {
            if !matches!(*self.state(), State::Running) {
                return Ok(());
            }
            match root_has_exited(self.pid, true) {
                Ok(_) => {
                    let mut state = self.state();
                    if matches!(*state, State::Running) {
                        *state = State::RootExited;
                    }
                    return Ok(());
                }
                // Another thread collected the root in `finish`; the state says so on the next
                // turn of the loop.
                Err(error) if error.raw_os_error() == Some(libc::ECHILD) => {}
                Err(error) => return Err(error),
            }
        }
    }

    pub(crate) fn terminate(&self, grace: Duration) {
        if !self.signal_group(libc::SIGTERM) {
            return;
        }
        let deadline = Instant::now() + grace;
        while Instant::now() < deadline {
            if self.root_exited() {
                // What is left of the group is killed by `finish`.
                return;
            }
            std::thread::sleep(POLL_INTERVAL);
        }
        self.signal_group(libc::SIGKILL);
    }

    pub(crate) fn finish(&self) -> io::Result<Exit> {
        self.wait_root()?;
        let mut state = self.state();
        if let State::Collected(exit) = *state {
            return Ok(exit);
        }
        let exit = kill_group_and_collect(self.pid)?;
        *state = State::Collected(exit);
        Ok(exit)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // The state is a plain value that is valid after every assignment, so a panic in
        // another thread cannot have left it half-updated.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Signals the whole group. Returns `false`, without signalling, once the root is
    /// collected and the group id may belong to someone else.
    fn signal_group(&self, signal: libc::c_int) -> bool {
        let state = self.state();
        if matches!(*state, State::Collected(_)) {
            return false;
        }
        // SAFETY: kill has no memory-safety requirements. The lock is held and the root is not
        // collected, so the group id still names this tree.
        unsafe { libc::kill(-self.pid, signal) };
        true
    }

    fn root_exited(&self) -> bool {
        let mut state = self.state();
        if matches!(*state, State::Running) && matches!(root_has_exited(self.pid, false), Ok(true)) {
            *state = State::RootExited;
        }
        !matches!(*state, State::Running)
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let state = self.state.get_mut().unwrap_or_else(PoisonError::into_inner);
        if !matches!(*state, State::Collected(_)) {
            // Killing first makes the wait below return at once.
            let _ = kill_group_and_collect(self.pid);
        }
    }
}

fn stdio(output: Output) -> Stdio {
    match output {
        Output::Piped => Stdio::piped(),
        Output::Inherit => Stdio::inherit(),
    }
}

/// Runs in the child between fork and exec.
fn prepare_child(die_with_parent: bool, parent: libc::pid_t) -> io::Result<()> {
    // SAFETY: setsid takes no arguments and is async-signal-safe.
    if unsafe { libc::setsid() } == -1 {
        return Err(io::Error::last_os_error());
    }
    #[cfg(target_os = "linux")]
    if die_with_parent {
        // SAFETY: prctl with PR_SET_PDEATHSIG takes a signal number; both calls are
        // async-signal-safe.
        if unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) } == -1 {
            return Err(io::Error::last_os_error());
        }
        // The parent may have ended before the request above took effect.
        if unsafe { libc::getppid() } != parent {
            return Err(io::Error::from_raw_os_error(libc::ESRCH));
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (die_with_parent, parent);
    Ok(())
}

/// Whether the process has exited, without collecting it. With `block`, waits until it has.
fn root_has_exited(pid: libc::pid_t, block: bool) -> io::Result<bool> {
    let options = libc::WEXITED | libc::WNOWAIT | if block { 0 } else { libc::WNOHANG };
    loop {
        // SAFETY: siginfo_t is plain data for which all-zero is a valid value.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        // SAFETY: `info` is a valid siginfo_t to write to; the other arguments are plain values.
        let result = unsafe { libc::waitid(libc::P_PID, pid.unsigned_abs(), &mut info, options) };
        if result == 0 {
            // With WNOHANG and nothing to report, the structure is left zeroed.
            return Ok(info.si_signo != 0);
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

/// Kills every process of the group and collects the root. The caller guarantees that the
/// root has not been collected yet.
fn kill_group_and_collect(pid: libc::pid_t) -> io::Result<Exit> {
    // SAFETY: kill has no memory-safety requirements; the uncollected root keeps the group id
    // reserved for this tree.
    unsafe { libc::kill(-pid, libc::SIGKILL) };
    let mut status: libc::c_int = 0;
    loop {
        // SAFETY: `status` is a valid c_int to write to.
        let result = unsafe { libc::waitpid(pid, &mut status, 0) };
        if result == pid {
            break;
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
    Ok(if libc::WIFSIGNALED(status) {
        Exit::Signal(libc::WTERMSIG(status))
    } else {
        Exit::Code(i64::from(libc::WEXITSTATUS(status)))
    })
}
