//! File system checks for `offbox doctor`.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

use offbox_protocol::{ProbeRequest, ProbeResult};

pub(crate) fn run(request: &ProbeRequest) -> ProbeResult {
    match request {
        ProbeRequest::Stat { path } => {
            let path = Path::new(path);
            if path.is_dir() {
                ProbeResult::Dir
            } else if path.is_file() {
                ProbeResult::File
            } else {
                ProbeResult::Missing
            }
        }
        ProbeRequest::WriteFile { path, content } => done_or_failed(write_new(path, content)),
        ProbeRequest::RemoveFile { path } => done_or_failed(fs::remove_file(path)),
    }
}

/// Creates the file. An existing file is an error: a probe never replaces anything.
fn write_new(path: &str, content: &str) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(content.as_bytes())
}

fn done_or_failed(result: io::Result<()>) -> ProbeResult {
    match result {
        Ok(()) => ProbeResult::Done,
        Err(error) => ProbeResult::Failed { message: error.to_string() },
    }
}
