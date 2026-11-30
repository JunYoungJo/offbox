//! The `offbox` program.
//!
//! This file only connects the parts: it reads the command line, calls the client or the
//! server, and turns what they return into text and an exit code.

#![forbid(unsafe_code)]

mod args;
mod help;
mod skills;
mod status;

use std::fmt::Display;
use std::io::{self, Read};
use std::path::PathBuf;
use std::time::Duration;

use clap::Parser;
use offbox_client::config::{Config, Defaults, config_path};
use offbox_client::doctor::{Level, doctor};
use offbox_client::run::{CommandLine, RunRequest, run};
use offbox_client::select::SelectError;
use offbox_client::{Cancel, ClientError, convert, logs};
use offbox_server::{End, Options, serve};

use crate::args::{Cli, Cmd, DoctorArgs, PathArgs, RunArgs, ServeArgs, SkillsCmd, WhereArgs};
use crate::skills::InstallError;
use crate::status::{CANCELLED, FAILURE};

/// The exit code of `where` for a folder that is not shared: an answer, not a failure.
const NOT_SHARED: i32 = 1;

fn main() {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        // Help and the version are "errors" to the parser but not failures.
        Err(error) if !error.use_stderr() => {
            let _ = error.print();
            std::process::exit(0);
        }
        Err(error) => {
            let message = error.to_string();
            std::process::exit(fail("usage", message.strip_prefix("error: ").unwrap_or(&message).trim_end()));
        }
    };
    let code = match cli.command {
        Cmd::Run(args) => run_command(args),
        Cmd::Where(args) => locate(&args),
        Cmd::Path(args) => convert_paths(&args),
        Cmd::Doctor(args) => check_targets(&args),
        Cmd::Skills(command) => skills_command(command),
        Cmd::Serve(args) => serve_client(&args),
    };
    std::process::exit(code);
}

/// Reports a failure of offbox itself. `reason` is the fixed word an agent decides on;
/// `message` is for reading.
fn fail(reason: &str, message: impl Display) -> i32 {
    eprintln!("offbox: error[{reason}]: {message}");
    FAILURE
}

fn fail_with(error: &ClientError) -> i32 {
    fail(error.reason(), error)
}

fn environment(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// Reads the configuration file, or reports why it cannot be read and returns the exit code.
fn load_config() -> Result<Config, i32> {
    let Some(path) = config_path(environment, cfg!(windows)) else {
        let message = "cannot tell where the configuration file is; set OFFBOX_CONFIG to its path";
        return Err(fail("config_missing", message));
    };
    Config::load(&path, &Defaults::detect()).map_err(|error| fail_with(&error.into()))
}

fn run_command(args: RunArgs) -> i32 {
    let command = match (args.script, args.script_file, args.words.is_empty()) {
        (Some(text), None, true) => CommandLine::Script(text),
        (None, Some(file), true) => match read_script(&file) {
            Ok(text) => CommandLine::Script(text),
            Err(source) => return fail_with(&ClientError::ScriptFile { path: file, source }),
        },
        (None, None, false) => CommandLine::Words(args.words),
        _ => {
            let message = "give either a program to run, or shell code with -c or --script-file; \
                           see 'offbox run --help'";
            return fail("usage", message);
        }
    };
    let config = match load_config() {
        Ok(config) => config,
        Err(code) => return code,
    };
    let request = RunRequest {
        dir: args.dir,
        target: args.target,
        command,
        rewrite_paths: !args.no_path_rewrite,
        log_dirs: if args.no_log { Vec::new() } else { log_dirs() },
    };

    let cancel = Cancel::new();
    cancel_on_interrupt(&cancel);
    match run(&config, &request, &cancel, &mut io::stdout(), &mut io::stderr()) {
        Ok(report) => {
            for warning in &report.warnings {
                eprintln!("offbox: warning: {warning}");
            }
            eprintln!("{}", status::summary(&report));
            status::exit_code(&report)
        }
        Err(error) => fail_with(&error),
    }
}

/// The user's log folder first, then the temporary folder for where the first is not writable.
fn log_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = logs::log_dir(environment, std::env::consts::OS).into_iter().collect();
    dirs.push(logs::fallback_dir());
    dirs
}

/// The first interrupt or termination request cancels the remote command and lets this
/// program report how it ended. A second one ends this program at once; the remote side
/// notices the closed connection and ends the command itself.
fn cancel_on_interrupt(cancel: &Cancel) {
    let cancel = cancel.clone();
    let installed = ctrlc::set_handler(move || {
        if cancel.is_cancelled() {
            std::process::exit(CANCELLED);
        }
        cancel.cancel();
    });
    if let Err(error) = installed {
        eprintln!("offbox: warning: Ctrl-C will end this program without waiting for the remote command: {error}");
    }
}

fn read_script(file: &str) -> io::Result<String> {
    if file == "-" {
        let mut text = String::new();
        io::stdin().read_to_string(&mut text)?;
        Ok(text)
    } else {
        std::fs::read_to_string(file)
    }
}

fn locate(args: &WhereArgs) -> i32 {
    let config = match load_config() {
        Ok(config) => config,
        Err(code) => return code,
    };
    match convert::locate(&config, args.target.as_deref(), args.dir.as_deref()) {
        Ok(location) => {
            let shell = location.shell.as_deref();
            if args.json {
                let answer = serde_json::json!({
                    "shared": true,
                    "target": location.target,
                    "remote": location.remote_path,
                    "shell": shell,
                });
                println!("{answer}");
            } else {
                println!("shared: yes\ntarget: {}\nremote: {}", location.target, location.remote_path);
                println!("shell: {}", shell.unwrap_or("powershell on a Windows target, sh on any other (not set)"));
            }
            0
        }
        Err(ClientError::Select(SelectError::NotMounted { path, roots })) => {
            if args.json {
                println!("{}", serde_json::json!({ "shared": false, "path": path, "local_roots": roots }));
            } else {
                println!("shared: no\npath: {path}\nlocal roots: {}", roots.join(", "));
            }
            NOT_SHARED
        }
        Err(error) => fail_with(&error),
    }
}

fn convert_paths(args: &PathArgs) -> i32 {
    let config = match load_config() {
        Ok(config) => config,
        Err(code) => return code,
    };
    for path in &args.paths {
        let converted = if args.to_local {
            convert::to_local(&config, args.target.as_deref(), path)
        } else {
            convert::to_remote(&config, args.target.as_deref(), path)
        };
        match converted {
            Ok(converted) => println!("{converted}"),
            Err(error) => return fail_with(&error),
        }
    }
    0
}

fn check_targets(args: &DoctorArgs) -> i32 {
    let config = match load_config() {
        Ok(config) => config,
        Err(code) => return code,
    };
    let mut failures = 0;
    let checked = doctor(&config, args.target.as_deref(), &mut |finding| {
        let label = match finding.level {
            Level::Ok => "ok  ",
            Level::Warn => "warn",
            Level::Fail => {
                failures += 1;
                "FAIL"
            }
        };
        println!("{label} {}", finding.text);
    });
    match checked {
        Err(error) => fail_with(&error),
        Ok(()) if failures > 0 => 1,
        Ok(()) => 0,
    }
}

fn skills_command(command: SkillsCmd) -> i32 {
    match command {
        SkillsCmd::List => {
            for guide in skills::GUIDES {
                println!("{:<7} {}", guide.name, guide.summary);
            }
            0
        }
        SkillsCmd::Get { name, reference } => match skills::get(&name, reference.as_deref()) {
            Ok(text) => {
                print!("{text}");
                0
            }
            Err(message) => fail("unknown_skill", message),
        },
        SkillsCmd::Install { project, force } => {
            report_skill_files(skill_base(project).and_then(|base| skills::install(&skills::skill_files(&base), force)))
        }
        SkillsCmd::Uninstall { project } => {
            report_skill_files(skill_base(project).and_then(|base| skills::uninstall(&skills::skill_files(&base))))
        }
    }
}

/// The folder below which the skill folders are: the current folder for a project, otherwise
/// the home folder.
fn skill_base(project: bool) -> Result<PathBuf, InstallError> {
    let missing = |what: &str| InstallError::Io { path: PathBuf::from(what), source: io::ErrorKind::NotFound.into() };
    if project {
        std::env::current_dir().map_err(|source| InstallError::Io { path: PathBuf::from("."), source })
    } else {
        let home = environment("HOME").or_else(|| environment("USERPROFILE")).filter(|home| !home.is_empty());
        home.map(PathBuf::from).ok_or_else(|| missing("the home folder (HOME is not set)"))
    }
}

fn report_skill_files(result: Result<Vec<String>, InstallError>) -> i32 {
    match result {
        Ok(lines) => {
            for line in lines {
                println!("{line}");
            }
            0
        }
        Err(error @ InstallError::Conflict { .. }) => fail("skill_conflict", error),
        Err(error @ InstallError::Io { .. }) => fail("local_io", error),
    }
}

fn serve_client(args: &ServeArgs) -> i32 {
    let mut options = Options::default();
    if let Some(milliseconds) = args.heartbeat_timeout_ms {
        options.heartbeat_timeout = Duration::from_millis(milliseconds);
    }
    if let Some(milliseconds) = args.grace_ms {
        options.grace = Duration::from_millis(milliseconds);
    }
    match serve(io::stdin(), io::stdout(), options) {
        End::Finished => 0,
        End::ClientGone | End::Refused => 1,
    }
}
