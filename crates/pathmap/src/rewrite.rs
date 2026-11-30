//! Rewriting paths that appear inside text.
//!
//! A root is replaced only where it stands as a whole path prefix:
//!
//! - it starts the text or follows a byte that cannot be part of a path, so URLs and longer
//!   paths are left alone;
//! - it is followed by the end of the text, a separator, or a byte that cannot continue a
//!   file name, so `D:\srcfoo` does not match the root `D:\src`.
//!
//! When the two sides use different formats, the separators of the rest of that path are
//! converted too, up to the first byte that ends a path (a space, a quote, a colon and so on).
//! Every other byte is copied unchanged, whether or not the text is valid UTF-8.

use std::borrow::Cow;
use std::ops::Range;

use crate::mount::MountTable;
use crate::path::{AbsPath, Anchor, Flavor};

/// Which way text is rewritten.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Command text written on the local machine, to be run on the remote one.
    LocalToRemote,
    /// Output produced on the remote machine, to be read on the local one.
    RemoteToLocal,
}

/// Rewrites every mount root found in a piece of text.
#[derive(Debug, Clone)]
pub struct Rewriter {
    /// Deepest source root first, so that a nested mount wins over the mount around it.
    rules: Vec<Rule>,
}

#[derive(Debug, Clone)]
struct Rule {
    source: AbsPath,
    target: AbsPath,
    /// Also look for the source written the way Git Bash shows drives (`/z/dir`).
    msys: bool,
}

/// A source root found in text.
struct Found<'r> {
    rule: &'r Rule,
    /// The format the matched text is written in. A Git Bash drive path reads as POSIX text.
    text_flavor: Flavor,
    /// Index just past the root.
    end: usize,
    /// The first run of separators inside the matched root, if it has one.
    inner_separator: Option<Range<usize>>,
}

impl Rewriter {
    pub fn new(table: &MountTable, direction: Direction) -> Rewriter {
        let mut rules: Vec<Rule> = table
            .mounts()
            .iter()
            .map(|mount| match direction {
                Direction::LocalToRemote => Rule {
                    source: mount.local.clone(),
                    target: mount.remote.clone(),
                    msys: matches!(mount.local.anchor, Anchor::Drive(_)),
                },
                Direction::RemoteToLocal => {
                    Rule { source: mount.remote.clone(), target: mount.local.clone(), msys: false }
                }
            })
            .collect();
        rules.sort_by_key(|rule| std::cmp::Reverse(rule.source.components.len()));
        Rewriter { rules }
    }

    /// Returns `text` with every source root replaced. Borrows when nothing matched.
    pub fn rewrite<'a>(&self, text: &'a [u8]) -> Cow<'a, [u8]> {
        let mut rewritten: Option<Vec<u8>> = None;
        let mut copied = 0;
        let mut at = 0;
        while at < text.len() {
            let found = if starts_cleanly(text, at) { self.find(text, at) } else { None };
            let Some(found) = found else {
                at += 1;
                continue;
            };
            let out = rewritten.get_or_insert_with(|| Vec::with_capacity(text.len() + 16));
            out.extend_from_slice(&text[copied..at]);
            at = write_replacement(&found, text, out);
            copied = at;
        }
        match rewritten {
            None => Cow::Borrowed(text),
            Some(mut out) => {
                out.extend_from_slice(&text[copied..]);
                Cow::Owned(out)
            }
        }
    }

    /// [`Rewriter::rewrite`] for text that is known to be UTF-8.
    pub fn rewrite_str(&self, text: &str) -> String {
        // Replacements are UTF-8 and start and end on character boundaries of `text`.
        String::from_utf8_lossy(&self.rewrite(text.as_bytes())).into_owned()
    }

    fn find(&self, text: &[u8], at: usize) -> Option<Found<'_>> {
        for rule in &self.rules {
            let source_flavor = rule.source.flavor();
            if let Some((end, inner_separator)) = match_native(&rule.source, text, at)
                && ends_cleanly(text, end, &rule.source, source_flavor)
            {
                return Some(Found { rule, text_flavor: source_flavor, end, inner_separator });
            }
            if rule.msys
                && let Some(end) = match_msys(&rule.source, text, at)
                && ends_cleanly(text, end, &rule.source, Flavor::Posix)
            {
                return Some(Found { rule, text_flavor: Flavor::Posix, end, inner_separator: None });
            }
        }
        None
    }
}

/// Bytes that may be part of a path: a root that directly follows one of them is the middle
/// of a longer path or of a URL.
fn joins_a_path(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'~' | b'/' | b'\\') || byte >= 0x80
}

/// Bytes that continue a file name: a root that is directly followed by one of them is a
/// different, longer name.
fn continues_a_name(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(byte, b'_' | b'.' | b'-' | b'~' | b'+' | b'@' | b'#' | b'%')
        || byte >= 0x80
}

/// Bytes at which separator conversion stops when the two sides use different formats.
fn ends_a_path(byte: u8) -> bool {
    byte <= b' '
        || byte == 0x7f
        || matches!(byte, b'"' | b'\'' | b'`' | b'<' | b'>' | b'|' | b'*' | b'?' | b':' | b';' | b',' | b'=')
}

fn starts_cleanly(text: &[u8], at: usize) -> bool {
    at == 0 || !joins_a_path(text[at - 1])
}

fn ends_cleanly(text: &[u8], end: usize, source: &AbsPath, text_flavor: Flavor) -> bool {
    // "D:" alone is too little to recognize as a path; a bare drive needs a separator after it.
    let needs_separator = source.is_bare_drive();
    match text.get(end) {
        None => !needs_separator,
        Some(&byte) if text_flavor.is_separator(byte) => true,
        Some(&byte) => !needs_separator && !continues_a_name(byte),
    }
}

/// Length of the run of separators at `at`.
fn separator_run(text: &[u8], at: usize, flavor: Flavor) -> usize {
    text.get(at..).map_or(0, |rest| rest.iter().take_while(|byte| flavor.is_separator(**byte)).count())
}

/// The index after `name` if the text at `at` is `name`.
fn match_name(text: &[u8], at: usize, name: &str, flavor: Flavor) -> Option<usize> {
    let end = at.checked_add(name.len())?;
    let candidate = text.get(at..end)?;
    flavor.names_equal(candidate, name.as_bytes()).then_some(end)
}

/// Matches `source` written in its own format at `at`. Returns the index after the root and
/// the first separator run inside it.
fn match_native(source: &AbsPath, text: &[u8], at: usize) -> Option<(usize, Option<Range<usize>>)> {
    let flavor = source.flavor();
    let mut pos = at;
    let mut inner_separator = None;
    match &source.anchor {
        Anchor::Posix => {}
        Anchor::Drive(letter) => {
            if text.get(pos)?.to_ascii_uppercase() != *letter || *text.get(pos + 1)? != b':' {
                return None;
            }
            pos += 2;
        }
        Anchor::Unc { server, share } => {
            let leading = separator_run(text, pos, flavor);
            if leading < 2 {
                return None;
            }
            pos = match_name(text, pos + leading, server, flavor)?;
            let run = separator_run(text, pos, flavor);
            if run == 0 {
                return None;
            }
            inner_separator = Some(pos..pos + run);
            pos = match_name(text, pos + run, share, flavor)?;
        }
    }
    for (index, component) in source.components.iter().enumerate() {
        let run = separator_run(text, pos, flavor);
        // A POSIX root starts with exactly one '/': "//srv/src" is the host part of a URL.
        let leading_slash = index == 0 && source.anchor == Anchor::Posix;
        if run == 0 || (leading_slash && run != 1) {
            return None;
        }
        if inner_separator.is_none() && !leading_slash {
            inner_separator = Some(pos..pos + run);
        }
        pos = match_name(text, pos + run, component, flavor)?;
    }
    Some((pos, inner_separator))
}

/// Matches a drive-rooted `source` written the way Git Bash shows it (`/z/dir`) at `at`.
fn match_msys(source: &AbsPath, text: &[u8], at: usize) -> Option<usize> {
    let Anchor::Drive(letter) = source.anchor else { return None };
    if *text.get(at)? != b'/' || text.get(at + 1)?.to_ascii_uppercase() != letter {
        return None;
    }
    let mut pos = at + 2;
    for component in &source.components {
        let run = separator_run(text, pos, Flavor::Posix);
        if run == 0 {
            return None;
        }
        pos = match_name(text, pos + run, component, Flavor::Windows)?;
    }
    Some(pos)
}

/// Writes the target root for `found` and, when the formats differ, the rest of that path
/// with converted separators. Returns the index of the first byte not yet handled.
fn write_replacement(found: &Found<'_>, text: &[u8], out: &mut Vec<u8>) -> usize {
    let target = &found.rule.target;
    let target_flavor = target.flavor();
    let following = separator_run(text, found.end, found.text_flavor);
    let same_format = found.text_flavor == target_flavor;

    // Between two Windows sides the separator the text already uses is kept, so "D:/src/x"
    // stays a forward-slash path and a JSON-escaped "D:\\src\\x" stays escaped.
    let separator: &[u8] = if same_format && target_flavor == Flavor::Windows {
        if following > 0 {
            &text[found.end..found.end + following]
        } else if let Some(range) = &found.inner_separator {
            &text[range.clone()]
        } else {
            target_flavor.separator_bytes()
        }
    } else {
        target_flavor.separator_bytes()
    };
    target.write(separator, following == 0, out);
    if same_format {
        return found.end;
    }

    let mut pos = found.end;
    while let Some(&byte) = text.get(pos) {
        if ends_a_path(byte) {
            break;
        }
        if found.text_flavor.is_separator(byte) {
            out.extend_from_slice(target_flavor.separator_bytes());
        } else {
            out.push(byte);
        }
        pos += 1;
    }
    pos
}
