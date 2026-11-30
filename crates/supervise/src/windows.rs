//! Windows: the tree is a Job Object.
//!
//! The root is created suspended, put into the job, and only then allowed to run, so every
//! process it starts is born inside the job. The job is set to kill its processes when its
//! last handle closes: if this process dies for any reason, the tree dies with it.

use std::ffi::c_void;
use std::io;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
    TerminateJobObject,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NEW_PROCESS_GROUP, CREATE_SUSPENDED, INFINITE, OpenThread, ResumeThread, THREAD_SUSPEND_RESUME,
    WaitForSingleObject,
};

use crate::resolve::candidates;
use crate::{Exit, Input, Output, Pipes, SpawnError, Spec};

/// Used when the environment has no `PATHEXT`.
const DEFAULT_PATHEXT: &str = ".COM;.EXE;.BAT;.CMD";

/// The exit code given to processes that are ended by [`Tree::terminate`].
const TERMINATED_EXIT_CODE: u32 = 1;

#[derive(Debug)]
pub(crate) struct Tree {
    pid: u32,
    job: OwnedHandle,
    child: Mutex<Child>,
    exit: Mutex<Option<Exit>>,
}

/// A handle that is closed when dropped.
#[derive(Debug)]
struct OwnedHandle(HANDLE);

// SAFETY: a kernel handle is a process-wide identifier. The functions called on it here are
// documented as callable from any thread.
unsafe impl Send for OwnedHandle {}
// SAFETY: see above; none of the calls made through a shared reference mutate local state.
unsafe impl Sync for OwnedHandle {}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: the handle was returned by a successful create/open call and is closed once.
        unsafe { CloseHandle(self.0) };
    }
}

impl Tree {
    pub(crate) fn spawn(spec: &Spec) -> Result<(Tree, Pipes), SpawnError> {
        let program = resolve_program(spec)?;
        let failed = |source: io::Error| SpawnError::Io { program: spec.program.clone(), source };
        let job = create_job().map_err(failed)?;

        let mut command = Command::new(&program);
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
        // Suspended: the process must not run before it is in the job.
        // New process group: Ctrl-C at this process's console is handled by this process, which
        // then ends the tree in an orderly way, instead of hitting the tree directly.
        command.creation_flags(CREATE_SUSPENDED | CREATE_NEW_PROCESS_GROUP);

        let mut child = command.spawn().map_err(failed)?;
        let pipes = Pipes { stdin: child.stdin.take(), stdout: child.stdout.take(), stderr: child.stderr.take() };
        if let Err(source) = assign_to_job(&job, &child).and_then(|()| resume_threads(child.id())) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(failed(source));
        }
        Ok((Tree { pid: child.id(), job, child: Mutex::new(child), exit: Mutex::new(None) }, pipes))
    }

    pub(crate) fn pid(&self) -> u32 {
        self.pid
    }

    pub(crate) fn wait_root(&self) -> io::Result<()> {
        if lock(&self.exit).is_some() {
            return Ok(());
        }
        // The raw handle stays valid while `self.child` lives; the lock is not held during
        // the wait so that `terminate` can run meanwhile.
        let process = lock(&self.child).as_raw_handle() as HANDLE;
        // SAFETY: `process` is a valid process handle owned by `self.child`.
        let result = unsafe { WaitForSingleObject(process, INFINITE) };
        if result == WAIT_OBJECT_0 { Ok(()) } else { Err(io::Error::last_os_error()) }
    }

    pub(crate) fn terminate(&self, _grace: Duration) {
        if lock(&self.exit).is_some() {
            return;
        }
        // SAFETY: the job handle is valid for the lifetime of `self`.
        unsafe { TerminateJobObject(self.job.0, TERMINATED_EXIT_CODE) };
    }

    pub(crate) fn finish(&self) -> io::Result<Exit> {
        self.wait_root()?;
        let mut exit = lock(&self.exit);
        if let Some(exit) = *exit {
            return Ok(exit);
        }
        // The root has exited; this ends whatever it left behind.
        // SAFETY: the job handle is valid for the lifetime of `self`.
        unsafe { TerminateJobObject(self.job.0, TERMINATED_EXIT_CODE) };
        let status = lock(&self.child).wait()?;
        // A Windows exit code is an unsigned 32-bit value that std hands out as i32.
        let code = status.code().map_or(i64::from(TERMINATED_EXIT_CODE), |code| i64::from(code.cast_unsigned()));
        let finished = Exit::Code(code);
        *exit = Some(finished);
        Ok(finished)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Both guarded values stay valid whatever happens to a thread that holds the lock.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn stdio(output: Output) -> Stdio {
    match output {
        Output::Piped => Stdio::piped(),
        Output::Inherit => Stdio::inherit(),
    }
}

/// Finds the file to start: see [`crate::resolve`].
fn resolve_program(spec: &Spec) -> Result<String, SpawnError> {
    let variable = |name: &str| {
        let requested =
            spec.env.iter().rev().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.clone());
        requested.or_else(|| std::env::var(name).ok())
    };
    let path = variable("PATH").unwrap_or_default();
    let pathext = variable("PATHEXT").unwrap_or_else(|| DEFAULT_PATHEXT.to_string());
    let dirs: Vec<String> = path.split(';').map(|dir| dir.trim_matches('"').to_string()).collect();
    let extensions: Vec<String> = pathext.split(';').filter(|ext| !ext.is_empty()).map(str::to_string).collect();
    let cwd = spec.cwd.as_ref().map(|cwd| cwd.to_string_lossy().into_owned());

    candidates(&spec.program, cwd.as_deref(), &dirs, &extensions)
        .into_iter()
        .find(|candidate| Path::new(candidate).is_file())
        .ok_or_else(|| SpawnError::NotFound(spec.program.clone()))
}

/// Creates a job that kills its processes when its last handle is closed.
fn create_job() -> io::Result<OwnedHandle> {
    // SAFETY: both arguments may be null: default security, no name.
    let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    let job = OwnedHandle(handle);
    // SAFETY: the structure is plain data for which all-zero is a valid value.
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: `limits` is a valid structure of the size passed, matching the information class.
    let set = unsafe {
        SetInformationJobObject(
            job.0,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast::<c_void>(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    };
    if set == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(job)
}

fn assign_to_job(job: &OwnedHandle, child: &Child) -> io::Result<()> {
    // SAFETY: both handles are valid: the job is owned by the caller, the process by `child`.
    let assigned = unsafe { AssignProcessToJobObject(job.0, child.as_raw_handle() as HANDLE) };
    if assigned == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// Lets a process that was created suspended run.
///
/// std does not hand out the handle of the new process's first thread, so the thread is
/// looked up in a snapshot of the system's threads.
fn resume_threads(pid: u32) -> io::Result<()> {
    // SAFETY: plain values; the result is checked before use.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let snapshot = OwnedHandle(snapshot);

    // SAFETY: the structure is plain data for which all-zero is a valid value.
    let mut entry: THREADENTRY32 = unsafe { std::mem::zeroed() };
    entry.dwSize = size_of::<THREADENTRY32>() as u32;
    let mut resumed = 0;
    // SAFETY: `entry` is a valid THREADENTRY32 with dwSize set, as the API requires.
    let mut more = unsafe { Thread32First(snapshot.0, &mut entry) };
    while more != 0 {
        if entry.th32OwnerProcessID == pid {
            // SAFETY: plain values; the result is checked before use.
            let thread = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) };
            if thread.is_null() {
                return Err(io::Error::last_os_error());
            }
            let thread = OwnedHandle(thread);
            // SAFETY: `thread` is a valid handle opened with the right to resume.
            if unsafe { ResumeThread(thread.0) } == u32::MAX {
                return Err(io::Error::last_os_error());
            }
            resumed += 1;
        }
        // SAFETY: as for Thread32First.
        more = unsafe { Thread32Next(snapshot.0, &mut entry) };
    }
    if resumed == 0 {
        return Err(io::Error::other("the new process has no thread to resume"));
    }
    Ok(())
}
