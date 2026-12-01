//! The configuration file: the targets a user has set up.
//!
//! ```toml
//! [targets.build]
//! ssh = "build-server"              # or: connect = ["docker", "exec", "-i", "dev", "offbox", "serve"]
//! shell = "powershell"              # optional
//!
//! [[targets.build.mounts]]
//! local = 'Z:\'
//! remote = 'D:\src'
//! ```

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use offbox_pathmap::{Mount, MountTable};
use offbox_shell::Shell;
use serde::Deserialize;

/// How many log files are kept when the file does not say.
pub const DEFAULT_KEPT_LOGS: usize = 50;

/// The program started on the remote side when the file does not say.
const DEFAULT_REMOTE_BIN: &str = "offbox";

/// Options for ssh when it carries an offbox connection: no terminal, never ask a question,
/// give up on an unreachable host after ten seconds, and notice a dead connection within
/// about 45 seconds.
const SSH_OPTIONS: [&str; 9] = [
    "-T",
    "-o",
    "BatchMode=yes",
    "-o",
    "ConnectTimeout=10",
    "-o",
    "ServerAliveInterval=15",
    "-o",
    "ServerAliveCountMax=3",
];

const SHELL_NAMES: &str = "sh, bash, zsh, dash, ksh, powershell, pwsh";

#[derive(Debug, Clone)]
pub struct Config {
    /// In the order of their names.
    pub targets: Vec<Target>,
    pub kept_logs: usize,
}

/// One remote environment.
#[derive(Debug, Clone)]
pub struct Target {
    pub name: String,
    /// The local command that starts `offbox serve` on the remote side, with its standard
    /// input and output connected to this process.
    pub connect: Vec<String>,
    pub mounts: MountTable,
    /// `None` means the default for the remote operating system.
    pub shell: Option<Shell>,
    /// Added to the environment of every command run on this target.
    pub env: BTreeMap<String, String>,
}

/// Values that depend on this machine and are not written in the file.
#[derive(Debug, Clone)]
pub struct Defaults {
    /// The ssh program used by targets that give an `ssh` destination.
    pub ssh_program: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("cannot read the configuration file {path}: {source}")]
    Read { path: PathBuf, source: io::Error },
    #[error("the configuration file is not valid: {0}")]
    Syntax(String),
    #[error("target '{target}': {problem}")]
    Target { target: String, problem: String },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    #[serde(default)]
    logs: RawLogs,
    #[serde(default)]
    targets: BTreeMap<String, RawTarget>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawLogs {
    keep: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTarget {
    ssh: Option<String>,
    ssh_program: Option<String>,
    remote_bin: Option<String>,
    connect: Option<Vec<String>>,
    shell: Option<RawShell>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default)]
    mounts: Vec<RawMount>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawShell {
    Name(String),
    Detailed(RawShellDetails),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawShellDetails {
    name: String,
    program: Option<String>,
    #[serde(default)]
    login: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMount {
    local: String,
    remote: String,
}

impl Defaults {
    /// Looks at this machine. On Windows the OpenSSH client that ships with the system is
    /// preferred over whatever `ssh` is first on `PATH`.
    pub fn detect() -> Defaults {
        let bundled = if cfg!(windows) {
            std::env::var_os("SystemRoot")
                .map(|root| PathBuf::from(root).join("System32").join("OpenSSH").join("ssh.exe"))
                .filter(|path| path.is_file())
        } else {
            None
        };
        let ssh_program = bundled.map_or_else(|| "ssh".to_string(), |path| path.to_string_lossy().into_owned());
        Defaults { ssh_program }
    }
}

impl Config {
    /// A file without targets is valid: no folder is shared, as after the last target was
    /// removed.
    pub fn parse(text: &str, defaults: &Defaults) -> Result<Config, ConfigError> {
        let raw: RawConfig = toml::from_str(text).map_err(|error| ConfigError::Syntax(error.to_string()))?;
        let mut targets = Vec::new();
        for (name, raw_target) in raw.targets {
            let target = build_target(&name, raw_target, defaults)
                .map_err(|problem| ConfigError::Target { target: name.clone(), problem })?;
            targets.push(target);
        }
        Ok(Config { targets, kept_logs: raw.logs.keep.unwrap_or(DEFAULT_KEPT_LOGS) })
    }

    pub fn load(path: &Path, defaults: &Defaults) -> Result<Config, ConfigError> {
        let text =
            std::fs::read_to_string(path).map_err(|source| ConfigError::Read { path: path.to_path_buf(), source })?;
        Config::parse(&text, defaults)
    }

    pub fn target(&self, name: &str) -> Option<&Target> {
        self.targets.iter().find(|target| target.name == name)
    }
}

impl Target {
    /// A target that reaches `host` with ssh and shares no folder: enough to check the
    /// connection and the remote offbox before the target is written into the file.
    /// `remote_bin` is the remote program when it is not found on the remote PATH.
    pub fn ssh_only(host: &str, remote_bin: Option<&str>, defaults: &Defaults) -> Result<Target, ConfigError> {
        let problem = |problem: String| ConfigError::Target { target: host.to_string(), problem };
        let remote_bin = remote_bin.map(str::to_string);
        let connect = ssh_command(host.to_string(), None, remote_bin, defaults).map_err(problem)?;
        let mounts = MountTable::new(Vec::new()).map_err(|error| problem(error.to_string()))?;
        Ok(Target { name: host.to_string(), connect, mounts, shell: None, env: BTreeMap::new() })
    }
}

/// Where the configuration file is: `OFFBOX_CONFIG` if set, otherwise the user's
/// configuration folder. `env` looks up an environment variable.
pub fn config_path(env: impl Fn(&str) -> Option<String>, windows: bool) -> Option<PathBuf> {
    let env = |name: &str| env(name).filter(|value| !value.is_empty());
    if let Some(path) = env("OFFBOX_CONFIG") {
        return Some(PathBuf::from(path));
    }
    let base = if windows {
        PathBuf::from(env("APPDATA")?)
    } else {
        match env("XDG_CONFIG_HOME") {
            Some(xdg) => PathBuf::from(xdg),
            None => PathBuf::from(env("HOME")?).join(".config"),
        }
    };
    Some(base.join("offbox").join("config.toml"))
}

/// Checks one target and fills in its defaults. The error is the problem, without the
/// target's name.
fn build_target(name: &str, raw: RawTarget, defaults: &Defaults) -> Result<Target, String> {
    let connect = match (raw.ssh, raw.connect) {
        (Some(_), Some(_)) => return Err("give either ssh or connect, not both".to_string()),
        (None, None) => return Err("give ssh (a host to reach with ssh) or connect (a command)".to_string()),
        (Some(host), None) => ssh_command(host, raw.ssh_program, raw.remote_bin, defaults)?,
        (None, Some(command)) => {
            if raw.ssh_program.is_some() || raw.remote_bin.is_some() {
                return Err("remote_bin and ssh_program only apply together with ssh".to_string());
            }
            if command.is_empty() {
                return Err("connect must name a program".to_string());
            }
            command
        }
    };
    let shell = raw.shell.map(build_shell).transpose()?;

    if raw.mounts.is_empty() {
        return Err(format!("define at least one mount ([[targets.{name}.mounts]])"));
    }
    let mut mounts = Vec::new();
    for (index, mount) in raw.mounts.iter().enumerate() {
        let mount = Mount::new(&mount.local, &mount.remote).map_err(|error| format!("mount {}: {error}", index + 1))?;
        mounts.push(mount);
    }
    let mounts = MountTable::new(mounts).map_err(|error| error.to_string())?;

    Ok(Target { name: name.to_string(), connect, mounts, shell, env: raw.env })
}

/// The command that starts `offbox serve` on `host` through ssh.
fn ssh_command(
    host: String,
    ssh_program: Option<String>,
    remote_bin: Option<String>,
    defaults: &Defaults,
) -> Result<Vec<String>, String> {
    if host.starts_with('-') {
        return Err(format!("the ssh host '{host}' must not start with '-'"));
    }
    let mut command = vec![ssh_program.unwrap_or_else(|| defaults.ssh_program.clone())];
    command.extend(SSH_OPTIONS.iter().map(|option| (*option).to_string()));
    command.push(host);
    command.push(remote_bin.unwrap_or_else(|| DEFAULT_REMOTE_BIN.to_string()));
    command.push("serve".to_string());
    Ok(command)
}

fn build_shell(raw: RawShell) -> Result<Shell, String> {
    let (name, program, login) = match raw {
        RawShell::Name(name) => (name, None, false),
        RawShell::Detailed(details) => (details.name, details.program, details.login),
    };
    let named = Shell::from_name(&name).ok_or_else(|| format!("unknown shell '{name}'; supported: {SHELL_NAMES}"))?;
    match named {
        Shell::Posix { program: default_program, .. } => {
            Ok(Shell::Posix { program: program.unwrap_or(default_program), login })
        }
        Shell::PowerShell { .. } if login => Err(format!("login only applies to sh-like shells, not to {name}")),
        Shell::PowerShell { program: default_program } => {
            Ok(Shell::PowerShell { program: program.unwrap_or(default_program) })
        }
    }
}
