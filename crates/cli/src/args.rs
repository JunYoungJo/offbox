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
    /// Print the guides for agents, or install the skill that points agents to them
    #[command(subcommand)]
    Skills(SkillsCmd),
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
    #[arg(short = 't', long, value_name = "TARGET")]
    pub(crate) target: Option<String>,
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
    /// Install the skill for Claude Code (.claude/skills) and for other agents (.agents/skills)
    Install {
        /// Install into the current folder instead of the home folder
        #[arg(long)]
        project: bool,
        /// Replace a skill file that offbox did not write
        #[arg(long)]
        force: bool,
    },
    /// Remove the skill files that offbox installed
    Uninstall {
        /// Remove from the current folder instead of the home folder
        #[arg(long)]
        project: bool,
    },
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
