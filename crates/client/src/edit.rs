//! Writing targets into the configuration file while keeping everything else in it: the
//! other targets, the settings, the comments and the layout.

use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, value};

use crate::config::{Config, ConfigError, Defaults};

/// A target as `offbox target add` writes it: reached with ssh, with one shared folder.
#[derive(Debug, Clone)]
pub struct NewTarget {
    pub name: String,
    pub ssh: String,
    pub local: String,
    pub remote: String,
    pub shell: Option<String>,
    pub remote_bin: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum EditError {
    #[error("the configuration file is not valid: {0}")]
    Syntax(String),
    #[error("there is already a target named '{0}'; remove it first with 'offbox target remove {0}'")]
    Exists(String),
    #[error("nothing was written, because the target would not work: {0}")]
    Invalid(ConfigError),
    #[error("there is no target named '{name}'; the configured targets are: {}", .known.join(", "))]
    UnknownTarget { name: String, known: Vec<String> },
}

impl EditError {
    /// A fixed word for the kind of failure, like `ClientError::reason`.
    pub fn reason(&self) -> &'static str {
        match self {
            EditError::Syntax(_) | EditError::Invalid(_) => "config_invalid",
            EditError::Exists(_) => "target_exists",
            EditError::UnknownTarget { .. } => "unknown_target",
        }
    }
}

/// `text` with `new` added after the targets already there. The result is read back the way
/// every command reads it, so a target that would not work is never written.
pub fn add_target(text: &str, new: &NewTarget, defaults: &Defaults) -> Result<String, EditError> {
    let mut document = parse(text)?;
    let starts_empty = text.trim().is_empty();
    let targets = targets_table(&mut document)?;
    if targets.contains_key(&new.name) {
        return Err(EditError::Exists(new.name.clone()));
    }

    let mut target = Table::new();
    if !starts_empty {
        target.decor_mut().set_prefix("\n");
    }
    target.insert("ssh", value(new.ssh.as_str()));
    if let Some(shell) = &new.shell {
        target.insert("shell", value(shell.as_str()));
    }
    if let Some(remote_bin) = &new.remote_bin {
        target.insert("remote_bin", value(remote_bin.as_str()));
    }
    let mut mount = Table::new();
    mount.decor_mut().set_prefix("\n");
    mount.insert("local", value(new.local.as_str()));
    mount.insert("remote", value(new.remote.as_str()));
    let mut mounts = ArrayOfTables::new();
    mounts.push(mount);
    target.insert("mounts", Item::ArrayOfTables(mounts));
    targets.insert(&new.name, Item::Table(target));

    let written = document.to_string();
    Config::parse(&written, defaults).map_err(EditError::Invalid)?;
    Ok(written)
}

/// `text` without the target `name`. The rest of the file is not checked, so that a broken
/// target can always be removed.
pub fn remove_target(text: &str, name: &str) -> Result<String, EditError> {
    let mut document = parse(text)?;
    let Some(targets) = document.get_mut("targets").and_then(Item::as_table_like_mut) else {
        return Err(EditError::UnknownTarget { name: name.to_string(), known: Vec::new() });
    };
    if targets.remove(name).is_none() {
        let known = targets.iter().map(|(key, _)| key.to_string()).collect();
        return Err(EditError::UnknownTarget { name: name.to_string(), known });
    }
    Ok(document.to_string())
}

fn parse(text: &str) -> Result<DocumentMut, EditError> {
    text.parse::<DocumentMut>().map_err(|error| EditError::Syntax(error.to_string()))
}

/// The `targets` table, made when the file has none. It has no header of its own: each
/// target is written as `[targets.<name>]`.
fn targets_table(document: &mut DocumentMut) -> Result<&mut Table, EditError> {
    let item = document.entry("targets").or_insert_with(|| {
        let mut table = Table::new();
        table.set_implicit(true);
        Item::Table(table)
    });
    item.as_table_mut()
        .ok_or_else(|| EditError::Syntax("targets must be written as [targets.<name>] sections".to_string()))
}
