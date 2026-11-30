//! Absolute paths in the two supported formats.

/// The format of a path: which separators it uses and how its root is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flavor {
    /// `/` separates components, names are case-sensitive, the root is `/`.
    Posix,
    /// `\` and `/` separate components, names compare without ASCII case, the root is a drive
    /// (`D:\`) or a share (`\\server\share`).
    Windows,
}

impl Flavor {
    /// The separator this format writes.
    pub fn separator(self) -> char {
        match self {
            Flavor::Posix => '/',
            Flavor::Windows => '\\',
        }
    }

    pub(crate) fn separator_bytes(self) -> &'static [u8] {
        match self {
            Flavor::Posix => b"/",
            Flavor::Windows => b"\\",
        }
    }

    /// Whether `byte` separates components when this format is read.
    pub(crate) fn is_separator(self, byte: u8) -> bool {
        byte == b'/' || (self == Flavor::Windows && byte == b'\\')
    }

    pub(crate) fn names_equal(self, a: &[u8], b: &[u8]) -> bool {
        match self {
            Flavor::Posix => a == b,
            Flavor::Windows => a.eq_ignore_ascii_case(b),
        }
    }
}

/// Why a string is not an absolute path.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PathError {
    #[error("'{0}' is not an absolute path")]
    NotAbsolute(String),
}

/// Where an absolute path starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Anchor {
    Posix,
    /// Upper-case ASCII drive letter.
    Drive(u8),
    Unc {
        server: String,
        share: String,
    },
}

/// A parsed absolute path: an anchor and the components below it, with `.` and `..` resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AbsPath {
    pub(crate) anchor: Anchor,
    pub(crate) components: Vec<String>,
}

impl AbsPath {
    /// Parses a root written in a configuration file. The format is taken from how the text
    /// starts: a drive or `\\` means Windows, anything else is read as POSIX.
    pub(crate) fn detect(text: &str) -> Result<AbsPath, PathError> {
        let bytes = text.as_bytes();
        let drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
        let flavor = if drive || text.starts_with(r"\\") { Flavor::Windows } else { Flavor::Posix };
        AbsPath::parse(text, flavor, false)
    }

    /// Parses an absolute path written in `flavor`. With `allow_msys`, a Windows path may also
    /// be written the way Git Bash shows drives (`/z/dir`).
    pub(crate) fn parse(text: &str, flavor: Flavor, allow_msys: bool) -> Result<AbsPath, PathError> {
        let split = match flavor {
            Flavor::Posix => text.strip_prefix('/').map(|rest| (Anchor::Posix, rest)),
            Flavor::Windows => split_windows_anchor(text, allow_msys),
        };
        let (anchor, rest) = split.ok_or_else(|| PathError::NotAbsolute(text.to_string()))?;
        let mut components: Vec<String> = Vec::new();
        for part in rest.split(|c: char| c.is_ascii() && flavor.is_separator(c as u8)) {
            match part {
                "" | "." => {}
                ".." => {
                    components.pop();
                }
                name => components.push(name.to_string()),
            }
        }
        Ok(AbsPath { anchor, components })
    }

    pub(crate) fn flavor(&self) -> Flavor {
        match self.anchor {
            Anchor::Posix => Flavor::Posix,
            Anchor::Drive(_) | Anchor::Unc { .. } => Flavor::Windows,
        }
    }

    pub(crate) fn is_posix_root(&self) -> bool {
        self.anchor == Anchor::Posix && self.components.is_empty()
    }

    pub(crate) fn is_bare_drive(&self) -> bool {
        matches!(self.anchor, Anchor::Drive(_)) && self.components.is_empty()
    }

    fn same_anchor(&self, other: &AbsPath) -> bool {
        match (&self.anchor, &other.anchor) {
            (Anchor::Posix, Anchor::Posix) => true,
            (Anchor::Drive(a), Anchor::Drive(b)) => a == b,
            (Anchor::Unc { server: s1, share: h1 }, Anchor::Unc { server: s2, share: h2 }) => {
                s1.eq_ignore_ascii_case(s2) && h1.eq_ignore_ascii_case(h2)
            }
            _ => false,
        }
    }

    /// The components of `self` below `root`, if `self` is `root` or lies under it.
    pub(crate) fn strip_root<'a>(&'a self, root: &AbsPath) -> Option<&'a [String]> {
        if !self.same_anchor(root) || self.components.len() < root.components.len() {
            return None;
        }
        let flavor = self.flavor();
        let (head, rest) = self.components.split_at(root.components.len());
        let same = head.iter().zip(&root.components).all(|(a, b)| flavor.names_equal(a.as_bytes(), b.as_bytes()));
        same.then_some(rest)
    }

    pub(crate) fn same_path(&self, other: &AbsPath) -> bool {
        self.strip_root(other).is_some_and(<[String]>::is_empty)
    }

    pub(crate) fn join(&self, rest: &[String]) -> AbsPath {
        let mut components = self.components.clone();
        components.extend_from_slice(rest);
        AbsPath { anchor: self.anchor.clone(), components }
    }

    /// Appends the path to `out` with `separator` between its parts.
    ///
    /// A bare drive is written as `D:` plus a separator only when `close_bare_drive` is set.
    /// A caller that continues with text starting with a separator leaves it unset, so that
    /// the result is `D:\rest` and not `D:\\rest`.
    pub(crate) fn write(&self, separator: &[u8], close_bare_drive: bool, out: &mut Vec<u8>) {
        match &self.anchor {
            Anchor::Posix => {
                if self.components.is_empty() {
                    out.push(b'/');
                }
            }
            Anchor::Drive(letter) => {
                out.push(*letter);
                out.push(b':');
                if self.components.is_empty() && close_bare_drive {
                    out.extend_from_slice(separator);
                }
            }
            Anchor::Unc { server, share } => {
                out.extend_from_slice(separator);
                out.extend_from_slice(separator);
                out.extend_from_slice(server.as_bytes());
                out.extend_from_slice(separator);
                out.extend_from_slice(share.as_bytes());
            }
        }
        for component in &self.components {
            out.extend_from_slice(separator);
            out.extend_from_slice(component.as_bytes());
        }
    }

    /// The path as its own format writes it.
    pub(crate) fn render(&self) -> String {
        let mut out = Vec::new();
        self.write(self.flavor().separator_bytes(), true, &mut out);
        // Every part written above is a `str` or an ASCII byte.
        String::from_utf8_lossy(&out).into_owned()
    }
}

fn is_windows_separator(c: char) -> bool {
    c == '\\' || c == '/'
}

fn split_windows_anchor(text: &str, allow_msys: bool) -> Option<(Anchor, &str)> {
    if let Some(verbatim) = text.strip_prefix(r"\\?\") {
        let unc = verbatim.get(..4).filter(|head| head.eq_ignore_ascii_case(r"UNC\"));
        return match unc {
            Some(_) => split_unc(&verbatim[4..]),
            None => split_drive(verbatim),
        };
    }
    if let Some(found) = split_drive(text) {
        return Some(found);
    }
    let mut chars = text.chars();
    if chars.next().is_some_and(is_windows_separator) && chars.next().is_some_and(is_windows_separator) {
        return split_unc(text[2..].trim_start_matches(is_windows_separator));
    }
    if allow_msys {
        return split_msys(text);
    }
    None
}

/// `D:` at the start, followed by the end of the text or a separator.
fn split_drive(text: &str) -> Option<(Anchor, &str)> {
    let bytes = text.as_bytes();
    if bytes.len() < 2 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' {
        return None;
    }
    let rest = &text[2..];
    (rest.is_empty() || rest.starts_with(is_windows_separator))
        .then(|| (Anchor::Drive(bytes[0].to_ascii_uppercase()), rest))
}

/// `server\share` and whatever follows; the leading separators are already removed.
fn split_unc(text: &str) -> Option<(Anchor, &str)> {
    let (server, after_server) = text.split_once(is_windows_separator)?;
    let after_server = after_server.trim_start_matches(is_windows_separator);
    let (share, rest) = after_server.split_once(is_windows_separator).unwrap_or((after_server, ""));
    if server.is_empty() || share.is_empty() {
        return None;
    }
    Some((Anchor::Unc { server: server.to_string(), share: share.to_string() }, rest))
}

/// `/z` at the start, followed by the end of the text or `/`.
fn split_msys(text: &str) -> Option<(Anchor, &str)> {
    let bytes = text.as_bytes();
    if bytes.len() < 2 || bytes[0] != b'/' || !bytes[1].is_ascii_alphabetic() {
        return None;
    }
    let rest = &text[2..];
    (rest.is_empty() || rest.starts_with('/')).then(|| (Anchor::Drive(bytes[1].to_ascii_uppercase()), rest))
}
