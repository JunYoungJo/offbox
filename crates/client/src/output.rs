//! Where the command's output goes: the local streams and the log file.

use std::io::{self, Write};
use std::sync::Arc;

use offbox_pathmap::{Rewriter, StreamRewriter};

/// Receives the command's output chunk by chunk, rewrites remote paths to local ones, and
/// writes the result to the local streams and to the log.
pub(crate) struct Sink<'a> {
    stdout: &'a mut dyn Write,
    stderr: &'a mut dyn Write,
    /// Each stream is rewritten on its own: a line may arrive in pieces, with output of the
    /// other stream in between.
    stdout_stream: StreamRewriter,
    stderr_stream: StreamRewriter,
    log: Option<Box<dyn Write>>,
    log_failed: bool,
    /// Reused for the rewritten bytes of each chunk.
    ready: Vec<u8>,
}

impl<'a> Sink<'a> {
    /// `rewriter` of `None` passes the output through unchanged. `log` receives both streams
    /// in the order they arrive.
    pub(crate) fn new(
        stdout: &'a mut dyn Write,
        stderr: &'a mut dyn Write,
        rewriter: Option<Arc<Rewriter>>,
        log: Option<Box<dyn Write>>,
    ) -> Sink<'a> {
        Sink {
            stdout,
            stderr,
            stdout_stream: StreamRewriter::new(rewriter.clone()),
            stderr_stream: StreamRewriter::new(rewriter),
            log,
            log_failed: false,
            ready: Vec::new(),
        }
    }

    pub(crate) fn stdout(&mut self, chunk: &[u8]) -> io::Result<()> {
        self.ready.clear();
        self.stdout_stream.push(chunk, &mut self.ready);
        emit(&mut *self.stdout, &mut self.log, &mut self.log_failed, &self.ready)
    }

    pub(crate) fn stderr(&mut self, chunk: &[u8]) -> io::Result<()> {
        self.ready.clear();
        self.stderr_stream.push(chunk, &mut self.ready);
        emit(&mut *self.stderr, &mut self.log, &mut self.log_failed, &self.ready)
    }

    /// Writes out what was held back waiting for the end of a line.
    pub(crate) fn finish(&mut self) -> io::Result<()> {
        self.ready.clear();
        self.stdout_stream.finish(&mut self.ready);
        emit(&mut *self.stdout, &mut self.log, &mut self.log_failed, &self.ready)?;
        self.ready.clear();
        self.stderr_stream.finish(&mut self.ready);
        emit(&mut *self.stderr, &mut self.log, &mut self.log_failed, &self.ready)?;
        if let Some(log) = &mut self.log
            && log.flush().is_err()
        {
            self.log_failed = true;
        }
        Ok(())
    }

    /// Whether writing to the log failed at some point. The command's output is still
    /// complete on the local streams.
    pub(crate) fn log_failed(&self) -> bool {
        self.log_failed
    }
}

/// Writes `bytes` to the stream at once, so the reader sees output as it is produced, and
/// to the log. A log that fails is given up on; the stream is what matters.
fn emit(
    stream: &mut dyn Write,
    log: &mut Option<Box<dyn Write>>,
    log_failed: &mut bool,
    bytes: &[u8],
) -> io::Result<()> {
    if bytes.is_empty() {
        return Ok(());
    }
    stream.write_all(bytes)?;
    stream.flush()?;
    if let Some(writer) = log
        && writer.write_all(bytes).is_err()
    {
        *log_failed = true;
        *log = None;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::cell::RefCell;
    use std::io::{self, Write};
    use std::rc::Rc;
    use std::sync::Arc;

    use offbox_pathmap::{Direction, Mount, MountTable, Rewriter};

    use super::Sink;

    /// A writer whose content can be read after the sink is done with it.
    #[derive(Clone, Default)]
    struct Shared(Rc<RefCell<Vec<u8>>>);

    impl Write for Shared {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.borrow_mut().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    struct FailingLog;

    impl Write for FailingLog {
        fn write(&mut self, _bytes: &[u8]) -> io::Result<usize> {
            Err(io::Error::other("disk full"))
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn rewriter() -> Option<Arc<Rewriter>> {
        let table = MountTable::new(vec![Mount::new("/local/src", "/srv/src").unwrap()]).unwrap();
        Some(Arc::new(Rewriter::new(&table, Direction::RemoteToLocal)))
    }

    #[test]
    fn each_stream_goes_to_its_own_writer_with_remote_paths_rewritten() {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let mut sink = Sink::new(&mut out, &mut err, rewriter(), None);
        sink.stdout(b"built /srv/src/a.o\n").unwrap();
        sink.stderr(b"/srv/src/a.c:1: warning\n").unwrap();
        sink.finish().unwrap();
        assert_eq!(out, b"built /local/src/a.o\n");
        assert_eq!(err, b"/local/src/a.c:1: warning\n");
    }

    #[test]
    fn the_log_holds_both_streams_in_arrival_order() {
        let log = Shared::default();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let mut sink = Sink::new(&mut out, &mut err, rewriter(), Some(Box::new(log.clone())));
        sink.stdout(b"one\n").unwrap();
        sink.stderr(b"two /srv/src\n").unwrap();
        sink.stdout(b"three\n").unwrap();
        sink.finish().unwrap();
        assert_eq!(*log.0.borrow(), b"one\ntwo /local/src\nthree\n");
    }

    #[test]
    fn a_path_split_between_chunks_is_rewritten_per_stream() {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let mut sink = Sink::new(&mut out, &mut err, rewriter(), None);
        sink.stdout(b"in /srv/s").unwrap();
        sink.stderr(b"note\n").unwrap();
        sink.stdout(b"rc/x\n").unwrap();
        sink.finish().unwrap();
        assert_eq!(out, b"in /local/src/x\n");
        assert_eq!(err, b"note\n");
    }

    #[test]
    fn finishing_writes_an_unterminated_last_line() {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let mut sink = Sink::new(&mut out, &mut err, rewriter(), None);
        sink.stdout(b"no newline /srv/src").unwrap();
        sink.finish().unwrap();
        assert_eq!(out, b"no newline /local/src");
    }

    #[test]
    fn without_a_rewriter_output_is_passed_through_at_once() {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        {
            let mut sink = Sink::new(&mut out, &mut err, None, None);
            sink.stdout(b"/srv/src partial").unwrap();
        }
        assert_eq!(out, b"/srv/src partial");
    }

    #[test]
    fn a_failing_log_does_not_stop_the_output() {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let mut sink = Sink::new(&mut out, &mut err, None, Some(Box::new(FailingLog)));
        sink.stdout(b"still here\n").unwrap();
        sink.finish().unwrap();
        assert!(sink.log_failed());
        drop(sink);
        assert_eq!(out, b"still here\n");
    }
}
