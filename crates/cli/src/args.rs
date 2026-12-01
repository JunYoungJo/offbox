//! The command line.

use clap::{Args, Parser, Subcommand};

use crate::help;

#[derive(Parser)]
#[command(
    name = "offbox",
    version,
    about = "Run commands on a remote machine that shares your source folder",
    after_help = help::AFTER_HELP,
    arg_required_else_help = true
)]
pub(crate) struct Cli {
    #[command(subcommand)]
    pub(crate) command: Cmd,
}

#[derive(Subcommand)]
pub(crate) enum Cmd {
    /// Run a command in the remote folder that matches the current folder
    #[command(after_help = help::RUN_AFTER_HELP)]
    Run(RunArgs),
    /// Tell whether a folder is shared and where its commands would run, without connecting
    Where(WhereArgs),
    /// Convert paths between this machine and the remote one
    Path(PathArgs),
    /// Check that the targets are set up and reachable
    Doctor(DoctorArgs),
    /// Write targets into the configuration file, remove them, or list them
    #[command(subcommand)]
    Target(TargetCmd),
    /// Print the guides for agents
    #[command(subcommand)]
    Skills(SkillsCmd),
    /// Install the skill and the rule that send agents to offbox in shared folders
    #[command(after_help = help::INSTALL_AFTER_HELP)]
    Install(InstallArgs),
    /// Remove what 'offbox install' wrote
    Uninstall(UninstallArgs),
    /// The remote side; started by a target's connect command, not by hand
    Serve(ServeArgs),
}

#[derive(Args)]
pub(crate) struct RunArgs {
    /// Run in DIR instead of the current folder
    #[arg(short = 'C', value_name = "DIR")]
    pub(crate) dir: Option<String>,

    /// Use this target (needed when a folder belongs to more than one)
    #[arg(short = 't', long, value_name = "TARGET")]
    pub(crate) target: Option<String>,

    /// Do not convert paths in the command or in its output
    #[arg(long)]
    pub(crate) no_path_rewrite: bool,

    /// Do not save the output to a log file
    #[arg(long)]
    pub(crate) no_log: bool,

    /// Run TEXT as code of the target's shell
    #[arg(short = 'c', value_name = "TEXT", conflicts_with = "script_file")]
    pub(crate) script: Option<String>,

    /// Run the content of the local file FILE as code of the target's shell ('-': standard input)
    #[arg(long, value_name = "FILE")]
    pub(crate) script_file: Option<String>,

    /// The program to run and its arguments, each passed on unchanged
    #[arg(trailing_var_arg = true, allow_hyphen_values = true, value_name = "PROGRAM [ARG]...")]
    pub(crate) words: Vec<String>,
}

#[derive(Args)]
pub(crate) struct PathArgs {
    /// Use this target (needed when a path belongs to more than one)
    #[arg(short = 't', long, value_name = "TARGET")]
    pub(crate) target: Option<String>,

    /// The paths are remote paths; print the local ones
    #[arg(long)]
    pub(crate) to_local: bool,

    #[arg(required = true, value_name = "PATH")]
    pub(crate) paths: Vec<String>,
}

#[derive(Args)]
pub(crate) struct DoctorArgs {
    /// Check only this target
    #[arg(short = 't', long, value_name = "TARGET", conflicts_with = "ssh")]
    pub(crate) target: Option<String>,

    /// Check a host that is not in the configuration file yet: the ssh login and its offbox
    #[arg(long, value_name = "HOST")]
    pub(crate) ssh: Option<String>,

    /// With --ssh: the full path of offbox on that host, when a non-interactive session does
    /// not find it on the PATH
    #[arg(long, value_name = "PATH", requires = "ssh")]
    pub(crate) remote_bin: Option<String>,

    /// Print the findings as one JSON object
    #[arg(long)]
    pub(crate) json: bool,
}

#[derive(Subcommand)]
pub(crate) enum TargetCmd {
    /// Write a target reached with ssh, with one shared folder, into the configuration file
    Add(TargetAddArgs),
    /// Remove a target from the configuration file
    Remove {
        #[arg(value_name = "NAME")]
        name: String,
    },
    /// List the targets and their shared folders
    List {
        /// Print the targets as one JSON array
        #[arg(long)]
        json: bool,
    },
}

#[derive(Args)]
pub(crate) struct TargetAddArgs {
    #[arg(value_name = "NAME")]
    pub(crate) name: String,

    /// The remote machine: a Host from the ssh configuration, or user@host
    #[arg(long, value_name = "HOST")]
    pub(crate) ssh: String,

    /// The shared folder as this machine sees it
    #[arg(long, value_name = "DIR")]
    pub(crate) local: String,

    /// The same folder as the remote machine sees it
    #[arg(long, value_name = "DIR")]
    pub(crate) remote: String,

    /// The shell for code given with -c (default: powershell on a Windows target, sh on others)
    #[arg(long, value_name = "SHELL")]
    pub(crate) shell: Option<String>,

    /// The full path of offbox on the remote machine, when a non-interactive session does not
    /// find it on the PATH
    #[arg(long, value_name = "PATH")]
    pub(crate) remote_bin: Option<String>,
}

#[derive(Args)]
pub(crate) struct WhereArgs {
    /// Ask about DIR instead of the current folder
    #[arg(short = 'C', value_name = "DIR")]
    pub(crate) dir: Option<String>,

    /// Consider only this target
    #[arg(short = 't', long, value_name = "TARGET")]
    pub(crate) target: Option<String>,

    /// Print the answer as one JSON object
    #[arg(long)]
    pub(crate) json: bool,
}

#[derive(Subcommand)]
pub(crate) enum SkillsCmd {
    /// List the guides this version of offbox has
    List,
    /// Print a guide, or one of the references it names
    Get {
        #[arg(value_name = "GUIDE")]
        name: String,
        /// Print this reference of the guide instead of the guide
        #[arg(long = "ref", value_name = "REFERENCE")]
        reference: Option<String>,
    },
}

#[derive(Args)]
pub(crate) struct InstallArgs {
    /// Install into the current folder instead of the home folder
    #[arg(long)]
    pub(crate) project: bool,

    /// Replace a skill file that offbox did not write
    #[arg(long)]
    pub(crate) force: bool,
}

#[derive(Args)]
pub(crate) struct UninstallArgs {
    /// Remove from the current folder instead of the home folder
    #[arg(long)]
    pub(crate) project: bool,
}

#[derive(Args)]
pub(crate) struct ServeArgs {
    /// End the command after this much silence from the client
    #[arg(long, value_name = "MILLISECONDS", hide = true)]
    pub(crate) heartbeat_timeout_ms: Option<u64>,

    /// How long a command that was asked to stop may take before it is killed
    #[arg(long, value_name = "MILLISECONDS", hide = true)]
    pub(crate) grace_ms: Option<u64>,
}
