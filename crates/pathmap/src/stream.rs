//! Rewriting a byte stream that arrives in arbitrary chunks.

use std::sync::Arc;

use crate::rewrite::Rewriter;

/// A segment that has not ended after this many bytes is rewritten and released as it is.
/// Without the limit, output that never ends a line would be held in memory forever.
const HOLD_LIMIT: usize = 64 * 1024;

/// Rewrites a stream segment by segment, where a segment ends at `\n` or `\r`.
///
/// A chunk boundary can fall inside a path, so the unfinished segment is held back until its
/// end arrives. Line ends are never part of a path, which makes the result the same as
/// rewriting the whole stream at once.
#[derive(Debug)]
pub struct StreamRewriter {
    rewriter: Option<Arc<Rewriter>>,
    pending: Vec<u8>,
}

impl StreamRewriter {
    /// With `None` the stream is passed through unchanged and nothing is held back.
    pub fn new(rewriter: Option<Arc<Rewriter>>) -> StreamRewriter {
        StreamRewriter { rewriter, pending: Vec::new() }
    }

    /// Takes the next chunk and appends everything that is ready to `out`.
    pub fn push(&mut self, chunk: &[u8], out: &mut Vec<u8>) {
        let Some(rewriter) = &self.rewriter else {
            out.extend_from_slice(chunk);
            return;
        };
        self.pending.extend_from_slice(chunk);
        let ready = match self.pending.iter().rposition(|byte| matches!(byte, b'\n' | b'\r')) {
            Some(last_end) => last_end + 1,
            None if self.pending.len() > HOLD_LIMIT => self.pending.len(),
            None => return,
        };
        out.extend_from_slice(&rewriter.rewrite(&self.pending[..ready]));
        self.pending.drain(..ready);
    }

    /// Appends the unfinished last segment to `out`. Call once, when the stream has ended.
    pub fn finish(&mut self, out: &mut Vec<u8>) {
        if let Some(rewriter) = &self.rewriter {
            out.extend_from_slice(&rewriter.rewrite(&self.pending));
        }
        self.pending.clear();
    }
}
