//! Path formats, mounts and path rewriting.
//!
//! A mount is one folder seen from two machines: a local root and a remote root. This crate
//! converts whole paths and paths embedded in text between the two views.
//!
//! Nothing here touches the file system, and nothing depends on the operating system the code
//! runs on: Windows paths are handled on a POSIX host and the other way round.

#![forbid(unsafe_code)]

mod mount;
mod path;
mod rewrite;
mod stream;

pub use mount::{Mapped, Mount, MountError, MountTable};
pub use path::{Flavor, PathError};
pub use rewrite::{Direction, Rewriter};
pub use stream::StreamRewriter;
