//! The skill that tells an agent when to use offbox, and the guides the skill points to.
//!
//! What gets installed into an agent's skill folder is a short file that does not change
//! between versions. The guides themselves are kept in this program and printed on request,
//! so an agent always reads the guide of the version it is about to run.

/// The file installed as `SKILL.md`.
pub(crate) const STUB: &str = include_str!("../skills/stub.md");

/// A line that only a file written by offbox contains.
pub(crate) const MARKER: &str = "<!-- offbox:skill -->";

/// A guide and the references it names.
pub(crate) struct Guide {
    pub(crate) name: &'static str,
    pub(crate) summary: &'static str,
    text: &'static str,
    references: &'static [(&'static str, &'static str)],
}

pub(crate) const GUIDES: &[Guide] = &[
    Guide {
        name: "use",
        summary: "Running commands through offbox and acting on the result",
        text: include_str!("../skills/use.md"),
        references: &[],
    },
    Guide {
        name: "setup",
        summary: "Setting offbox up for a new pair of machines",
        text: include_str!("../skills/setup.md"),
        references: &[
            ("sharing", include_str!("../skills/setup-sharing.md")),
            ("install", include_str!("../skills/setup-install.md")),
            ("sandbox", include_str!("../skills/setup-sandbox.md")),
        ],
    },
];

/// The text of a guide, or of one of its references. The error names what exists.
pub(crate) fn get(name: &str, reference: Option<&str>) -> Result<&'static str, String> {
    let Some(guide) = GUIDES.iter().find(|guide| guide.name == name) else {
        let names: Vec<&str> = GUIDES.iter().map(|guide| guide.name).collect();
        return Err(format!("there is no guide named '{name}'; the guides are: {}", names.join(", ")));
    };
    let Some(reference) = reference else { return Ok(guide.text) };
    match guide.references.iter().find(|(known, _)| *known == reference) {
        Some((_, text)) => Ok(text),
        None if guide.references.is_empty() => Err(format!("the guide '{name}' has no references")),
        None => {
            let names: Vec<&str> = guide.references.iter().map(|(known, _)| *known).collect();
            Err(format!("the guide '{name}' has no reference '{reference}'; it has: {}", names.join(", ")))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{GUIDES, MARKER, STUB};

    #[test]
    fn the_installed_skill_carries_the_marker_that_identifies_it() {
        assert!(STUB.contains(MARKER));
    }

    #[test]
    fn the_skill_texts_use_unix_line_endings() {
        assert!(!STUB.contains('\r'));
        for guide in GUIDES {
            assert!(!guide.text.contains('\r'), "{}", guide.name);
        }
    }

    #[test]
    fn guides_stay_short_enough_to_read_whole() {
        for guide in GUIDES {
            assert!(guide.text.lines().count() <= 150, "{} is {} lines", guide.name, guide.text.lines().count());
        }
    }
}
