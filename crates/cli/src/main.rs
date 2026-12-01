//! The `offbox` program.
//!
//! This file only connects the parts: it reads the command line, calls the client or the
//! server, and turns what they return into text and an exit code.

#![forbid(unsafe_code)]

mod args;
mod files;
mod help;
mod install;
mod skills;
mod status;

use std::fmt::Display;
use std::io::{self, Read};
use std::path::PathBuf;
use std::time::Duration;

use clap::Parser;
use offbox_client::config::{Config, ConfigError, Defaults, Target, config_path};
use offbox_client::doctor::{Finding, Level, doctor, doctor_connection};
use offbox_client::edit::{EditError, NewTarget, add_target, remove_target};
use offbox_client::run::{CommandLine, RunRequest, run};
use offbox_client::select::SelectError;
use offbox_client::{Cancel, ClientError, convert, logs};
use offbox_server::{End, Options, serve};

use crate::args::{Cli, Cmd, DoctorArgs, PathArgs, RunArgs, ServeArgs, SkillsCmd, TargetCmd, WhereArgs};
use crate::install::{InstallError, Places};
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
        Cmd::Target(command) => target_command(command),
        Cmd::Skills(command) => skills_command(command),
        Cmd::Install(args) => {
            report_install(places(args.project).and_then(|places| install::install(&places, args.force)))
        }
        Cmd::Uninstall(args) => report_install(places(args.project).and_then(|places| install::uninstall(&places))),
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

const NO_CONFIG_LOCATION: &str = "cannot tell where the configuration file is; set OFFBOX_CONFIG to its path";

/// Reads the configuration file, or reports why it cannot be read and returns the exit code.
fn load_config() -> Result<Config, i32> {
    let Some(path) = config_path(environment, cfg!(windows)) else {
        return Err(fail("config_missing", NO_CONFIG_LOCATION));
    };
    Config::load(&path, &Defaults::detect()).map_err(|error| fail_with(&error.into()))
}

/// Like `load_config`, but a configuration file that does not exist is `None`: offbox is not
/// set up on this machine, so no folder is shared.
fn load_config_if_set_up() -> Result<Option<Config>, i32> {
    let Some(path) = config_path(environment, cfg!(windows)) else {
        return Err(fail("config_missing", NO_CONFIG_LOCATION));
    };
    match Config::load(&path, &Defaults::detect()) {
        Ok(config) => Ok(Some(config)),
        Err(ConfigError::Read { source, .. }) if source.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(fail_with(&error.into())),
    }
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
    let config = match load_config_if_set_up() {
        Ok(Some(config)) => config,
        Ok(None) => {
            let path = match &args.dir {
                Some(dir) => dir.clone(),
                None => match std::env::current_dir() {
                    Ok(dir) => dir.display().to_string(),
                    Err(error) => return fail_with(&ClientError::CurrentDir(error)),
                },
            };
            return report_not_shared(args.json, &path, &[]);
        }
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
            report_not_shared(args.json, &path, &roots)
        }
        Err(error) => fail_with(&error),
    }
}

fn report_not_shared(json: bool, path: &str, roots: &[String]) -> i32 {
    if json {
        println!("{}", serde_json::json!({ "shared": false, "path": path, "local_roots": roots }));
    } else {
        let roots = if roots.is_empty() { "none".to_string() } else { roots.join(", ") };
        println!("shared: no\npath: {path}\nlocal roots: {roots}");
    }
    NOT_SHARED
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

/// Prints each finding as it is made, or all of them as one JSON object at the end. Exits
/// with 1 when any finding is a failure.
fn check_targets(args: &DoctorArgs) -> i32 {
    let mut findings = Vec::new();
    let checked = {
        let mut report = |finding: Finding| {
            if !args.json {
                println!("{}", finding_line(&finding));
            }
            findings.push(finding);
        };
        match &args.ssh {
            Some(host) => match Target::ssh_only(host, args.remote_bin.as_deref(), &Defaults::detect()) {
                Ok(target) => {
                    doctor_connection(&target, &mut report);
                    Ok(())
                }
                Err(error) => return fail("usage", error),
            },
            None => match load_config() {
                Ok(config) => doctor(&config, args.target.as_deref(), &mut report),
                Err(code) => return code,
            },
        }
    };
    if let Err(error) = checked {
        return fail_with(&error);
    }
    if args.json {
        let findings: Vec<serde_json::Value> = findings.iter().map(finding_json).collect();
        println!("{}", serde_json::json!({ "findings": findings }));
    }
    if findings.iter().any(|finding| finding.level == Level::Fail) { 1 } else { 0 }
}

/// `ok   <text>`, or the level with its reason in brackets, the way failures of offbox itself
/// are written: `FAIL[not_same_folder] <text>`.
fn finding_line(finding: &Finding) -> String {
    match finding.level {
        Level::Ok => format!("ok   {}", finding.text),
        Level::Warn => format!("warn[{}] {}", finding.reason.unwrap_or("warning"), finding.text),
        Level::Fail => format!("FAIL[{}] {}", finding.reason.unwrap_or("failed"), finding.text),
    }
}

fn finding_json(finding: &Finding) -> serde_json::Value {
    let level = match finding.level {
        Level::Ok => "ok",
        Level::Warn => "warn",
        Level::Fail => "fail",
    };
    let target = (!finding.target.is_empty()).then_some(&finding.target);
    serde_json::json!({ "target": target, "level": level, "reason": finding.reason, "text": finding.text })
}

fn target_command(command: TargetCmd) -> i32 {
    match command {
        TargetCmd::Add(args) => {
            let new = NewTarget {
                name: args.name,
                ssh: args.ssh,
                local: args.local,
                remote: args.remote,
                shell: args.shell,
                remote_bin: args.remote_bin,
            };
            let done = format!("added target '{}' to", new.name);
            edit_config(|text| add_target(text, &new, &Defaults::detect()), &done)
        }
        TargetCmd::Remove { name } => {
            edit_config(|text| remove_target(text, &name), &format!("removed target '{name}' from"))
        }
        TargetCmd::List { json } => list_targets(json),
    }
}

/// Reads the configuration file (none yet is an empty one), changes it with `edit`, and
/// writes it back. Nothing is written when `edit` fails.
fn edit_config(edit: impl FnOnce(&str) -> Result<String, EditError>, done: &str) -> i32 {
    let Some(path) = config_path(environment, cfg!(windows)) else {
        return fail("config_missing", NO_CONFIG_LOCATION);
    };
    let text = match files::read_if_present(&path) {
        Ok(text) => text.unwrap_or_default(),
        Err(error) => return fail("local_io", format!("{}: {error}", path.display())),
    };
    let written = match edit(&text) {
        Ok(written) => written,
        Err(error) => return fail(error.reason(), error),
    };
    if let Err(error) = files::write_file(&path, &written) {
        return fail("local_io", format!("{}: {error}", path.display()));
    }
    println!("{done} {}", path.display());
    0
}

fn list_targets(json: bool) -> i32 {
    let targets = match load_config_if_set_up() {
        Ok(config) => config.map(|config| config.targets).unwrap_or_default(),
        Err(code) => return code,
    };
    if json {
        let listed: Vec<serde_json::Value> = targets
            .iter()
            .map(|target| {
                let mounts: Vec<serde_json::Value> = target
                    .mounts
                    .mounts()
                    .iter()
                    .map(|mount| serde_json::json!({ "local": mount.local_root(), "remote": mount.remote_root() }))
                    .collect();
                let shell = target.shell.as_ref().map(|shell| shell.program().to_string());
                serde_json::json!({ "name": target.name, "connect": target.connect, "shell": shell, "mounts": mounts })
            })
            .collect();
        println!("{}", serde_json::Value::Array(listed));
        return 0;
    }
    for target in &targets {
        println!("{}", target.name);
        println!("  connect: {}", target.connect.join(" "));
        for mount in target.mounts.mounts() {
            println!("  {} -> {}", mount.local_root(), mount.remote_root());
        }
    }
    0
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
    }
}

/// Where `install` writes: below the current folder for a project, otherwise in the home
/// folder and in Codex's folder.
fn places(project: bool) -> Result<Places, InstallError> {
    if project {
        let dir = std::env::current_dir().map_err(|source| InstallError::Io { path: PathBuf::from("."), source })?;
        return Ok(Places::project(&dir));
    }
    let home = environment("HOME").or_else(|| environment("USERPROFILE")).filter(|home| !home.is_empty());
    let Some(home) = home.map(PathBuf::from) else {
        let path = PathBuf::from("the home folder (HOME is not set)");
        return Err(InstallError::Io { path, source: io::ErrorKind::NotFound.into() });
    };
    let codex_home = environment("CODEX_HOME").filter(|path| !path.is_empty()).map(PathBuf::from);
    Ok(Places::home(&home, codex_home))
}

fn report_install(result: Result<Vec<String>, InstallError>) -> i32 {
    match result {
        Ok(lines) => {
            for line in lines {
                println!("{line}");
            }
            0
        }
        Err(error @ InstallError::Conflict { .. }) => fail("skill_conflict", error),
        Err(error @ InstallError::BrokenRule { .. }) => fail("rule_conflict", error),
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
