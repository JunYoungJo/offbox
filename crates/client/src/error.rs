//! Everything that can keep a client request from being carried out.

use std::io;

use offbox_protocol::{ErrorKind, RemoteError};
use offbox_shell::ShellError;

use crate::config::ConfigError;
use crate::select::SelectError;

#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Select(#[from] SelectError),
    #[error(transparent)]
    Shell(#[from] ShellError),
    #[error("cannot read the current folder: {0}")]
    CurrentDir(io::Error),
    #[error("cannot read the script file '{path}': {source}")]
    ScriptFile { path: String, source: io::Error },
    #[error("target '{target}': the connect program '{program}' was not found on this machine")]
    ConnectProgramMissing { target: String, program: String },
    #[error("target '{target}': cannot start the connect command: {source}")]
    ConnectFailed { target: String, source: io::Error },
    #[error(
        "target '{target}': the connect command ended with code 255 before it reached the remote side; its own \
         message is printed above. With ssh this means the connection or the login failed. Inside an agent \
         sandbox it usually means network access is blocked: allow network access for this command and run it \
         again"
    )]
    Unreachable { target: String },
    #[error(
        "target '{target}': offbox serve did not start on the remote side{detail}. \
         Is offbox installed there and on the PATH of a non-interactive session? \
         If not, give its full path: remote_bin in the target, or --remote-bin for 'offbox doctor --ssh' \
         and 'offbox target add'"
    )]
    NoServe { target: String, detail: String },
    #[error(
        "target '{target}': the remote offbox {remote_version} uses protocol {remote_protocol}, this offbox \
         {local_version} uses protocol {local_protocol}; install the same version on both machines"
    )]
    VersionMismatch {
        target: String,
        remote_version: String,
        remote_protocol: u32,
        local_version: String,
        local_protocol: u32,
    },
    #[error(
        "target '{target}': the connection changes bytes on the way from the remote side; \
         offbox needs a connection that passes every byte through unchanged"
    )]
    ChannelNotClean { target: String },
    #[error("{message}{hint}")]
    Remote { kind: ErrorKind, message: String, hint: &'static str },
    #[error("the connection to the remote side was lost before the command ended")]
    ConnectionLost,
    #[error("the remote side sent something unexpected: {0}")]
    Protocol(String),
    #[error("cannot write the command's output: {0}")]
    Output(io::Error),
}

impl ClientError {
    /// A fixed word for the kind of failure. Messages are for people and may be reworded;
    /// this value is what a program or an agent decides on.
    pub fn reason(&self) -> &'static str {
        match self {
            ClientError::Config(ConfigError::Read { source, .. }) if source.kind() == io::ErrorKind::NotFound => {
                "config_missing"
            }
            ClientError::Config(_) => "config_invalid",
            ClientError::Select(SelectError::UnknownTarget { .. }) => "unknown_target",
            ClientError::Select(SelectError::NotMounted { .. }) => "not_mounted",
            ClientError::Select(SelectError::Ambiguous { .. }) => "ambiguous_target",
            ClientError::Shell(ShellError::TooLong { .. }) => "script_too_long",
            ClientError::Shell(ShellError::NoProgram | ShellError::Nul) => "usage",
            ClientError::CurrentDir(_) | ClientError::ScriptFile { .. } | ClientError::Output(_) => "local_io",
            ClientError::ConnectProgramMissing { .. } => "connect_program_missing",
            ClientError::ConnectFailed { .. } | ClientError::Unreachable { .. } => "connect_failed",
            ClientError::NoServe { .. } => "no_serve",
            ClientError::VersionMismatch { .. } => "version_mismatch",
            ClientError::ChannelNotClean { .. } => "channel_not_clean",
            ClientError::Remote { kind, .. } => match kind {
                ErrorKind::CwdNotFound => "remote_folder_missing",
                ErrorKind::ProgramNotFound => "program_not_found",
                ErrorKind::SpawnFailed => "spawn_failed",
                ErrorKind::VersionMismatch => "version_mismatch",
                ErrorKind::ChannelNotClean => "channel_not_clean",
                ErrorKind::BadRequest | ErrorKind::Internal | ErrorKind::Unknown => "remote_error",
            },
            ClientError::ConnectionLost => "connection_lost",
            ClientError::Protocol(_) => "protocol",
        }
    }
}

impl From<RemoteError> for ClientError {
    fn from(error: RemoteError) -> ClientError {
        let hint = match error.kind {
            ErrorKind::ProgramNotFound => "; to run shell code or a command built into the shell, use -c",
            ErrorKind::CwdNotFound => "; check the remote root of the mount",
            _ => "",
        };
        ClientError::Remote { kind: error.kind, message: error.message, hint }
    }
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::path::PathBuf;

    use offbox_protocol::{ErrorKind, RemoteError};
    use offbox_shell::ShellError;

    use super::ClientError;
    use crate::config::ConfigError;
    use crate::select::SelectError;

    fn remote(kind: ErrorKind) -> ClientError {
        RemoteError { kind, message: String::new() }.into()
    }

    #[test]
    fn every_failure_has_a_fixed_reason() {
        let target = || "t".to_string();
        let missing = || io::Error::from(io::ErrorKind::NotFound);
        let denied = || io::Error::from(io::ErrorKind::PermissionDenied);
        let cases: Vec<(ClientError, &str)> = vec![
            (ConfigError::Read { path: PathBuf::from("c"), source: missing() }.into(), "config_missing"),
            (ConfigError::Read { path: PathBuf::from("c"), source: denied() }.into(), "config_invalid"),
            (ConfigError::Syntax(String::new()).into(), "config_invalid"),
            (ConfigError::Target { target: target(), problem: String::new() }.into(), "config_invalid"),
            (SelectError::UnknownTarget { name: target(), known: Vec::new() }.into(), "unknown_target"),
            (SelectError::NotMounted { path: String::new(), roots: Vec::new() }.into(), "not_mounted"),
            (SelectError::Ambiguous { path: String::new(), targets: Vec::new() }.into(), "ambiguous_target"),
            (ShellError::NoProgram.into(), "usage"),
            (ShellError::Nul.into(), "usage"),
            (ShellError::TooLong { shell: String::new(), actual: 2, limit: 1 }.into(), "script_too_long"),
            (ClientError::CurrentDir(denied()), "local_io"),
            (ClientError::ScriptFile { path: String::new(), source: missing() }, "local_io"),
            (
                ClientError::ConnectProgramMissing { target: target(), program: String::new() },
                "connect_program_missing",
            ),
            (ClientError::ConnectFailed { target: target(), source: denied() }, "connect_failed"),
            (ClientError::Unreachable { target: target() }, "connect_failed"),
            (ClientError::NoServe { target: target(), detail: String::new() }, "no_serve"),
            (
                ClientError::VersionMismatch {
                    target: target(),
                    remote_version: String::new(),
                    remote_protocol: 2,
                    local_version: String::new(),
                    local_protocol: 1,
                },
                "version_mismatch",
            ),
            (ClientError::ChannelNotClean { target: target() }, "channel_not_clean"),
            (remote(ErrorKind::CwdNotFound), "remote_folder_missing"),
            (remote(ErrorKind::ProgramNotFound), "program_not_found"),
            (remote(ErrorKind::SpawnFailed), "spawn_failed"),
            (remote(ErrorKind::VersionMismatch), "version_mismatch"),
            (remote(ErrorKind::ChannelNotClean), "channel_not_clean"),
            (remote(ErrorKind::Internal), "remote_error"),
            (remote(ErrorKind::Unknown), "remote_error"),
            (ClientError::ConnectionLost, "connection_lost"),
            (ClientError::Protocol(String::new()), "protocol"),
            (ClientError::Output(denied()), "local_io"),
        ];
        for (error, reason) in cases {
            assert_eq!(error.reason(), reason, "{error:?}");
        }
    }
}
