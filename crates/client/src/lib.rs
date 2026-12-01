//! The local side of offbox.
//!
//! - [`config`]: the targets a user has set up.
//! - [`edit`]: write targets into the configuration file, keeping the rest of it.
//! - [`select`]: which target, and which remote folder, belongs to a local folder.
//! - [`run`]: connect, start the command, relay its output, report how it ended.
//! - [`doctor`]: check that a target is usable.
//! - [`convert`]: convert single paths between the two machines.
//!
//! This crate decides nothing about how results are shown to the user: it returns values and
//! errors, and writes only the command's own output to the streams it is given.

#![forbid(unsafe_code)]

pub mod config;
pub mod convert;
pub mod doctor;
pub mod edit;
pub mod logs;
pub mod run;
pub mod select;

mod cancel;
mod connect;
mod error;
mod output;
mod session;

pub use cancel::Cancel;
pub use error::ClientError;
