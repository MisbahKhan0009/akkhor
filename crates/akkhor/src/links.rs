//! Following links (Phase 6b.2): where a link leads, and the text of a
//! note for a pop-up.
//!
//! A link is a note when it says so (`epub:type="noteref"`, FB2
//! `type="note"`), when its target says so (`epub:type` footnote,
//! endnote or rearnote, FB2's notes body), or when its text is a short
//! marker such as `12`, `[3]` or `*`, as reading apps commonly treat them.

use crate::flow::{Document, LinkSpan, Position};
use crate::{Book, Locator, Reading, Result};

/// Where a link leads.
#[derive(Clone, Debug, PartialEq)]
pub enum Followed {
    /// A web, mail or phone address (http, https, mailto, tel).
    External(String),
    /// Another scheme (`javascript:`, `file:`, `content:`, `intent:` and
    /// the like): a book should not make the phone open these.
    Unsupported(String),
    /// A place in the book, with the note's text when it is a note.
    Internal {
        locator: Locator,
        note: Option<String>,
    },
}

/// The most text a note pop-up gets, in characters.
pub const NOTE_MAX: usize = 1000;

/// Whether `href` leaves the book (`https:`, `mailto:` and the like).
pub fn is_external(href: &str) -> bool {
    let Some((scheme, _)) = href.split_once(':') else {
        return false;
    };
    !scheme.is_empty()
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
        && scheme
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic())
        && !scheme.eq_ignore_ascii_case("kindle")
}

/// Whether a link's text looks like a note marker: up to six characters,
/// in brackets or not, of digits (any script) or symbols such as `*` and
/// `†`, one small Latin letter, or a small roman numeral.
pub fn looks_like_note_marker(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() || t.chars().count() > 6 {
        return false;
    }
    let core = t.trim_matches(|c| "[]()".contains(c));
    let n = core.chars().count();
    let symbol = |c: char| {
        c.is_numeric()
            || "*†‡§¶#.,".contains(c)
            || ('\u{2070}'..='\u{209F}').contains(&c)
            || "¹²³".contains(c)
    };
    n > 0
        && (core.chars().all(symbol)
            || (n == 1 && core.chars().all(|c| c.is_ascii_lowercase()))
            || (n <= 4 && core.chars().all(|c| "ivxlc".contains(c))))
}

impl Reading {
    /// Where `link`, in chapter `chapter`, leads. `text` is the link's
    /// text. None when the target is not in the book.
    pub fn follow_link(
        &mut self,
        book: &Book,
        chapter: usize,
        link: &LinkSpan,
        text: &str,
    ) -> Result<Option<Followed>> {
        let href = link.href.trim();
        if is_external(href) {
            let scheme = href.split(':').next().unwrap_or("").to_ascii_lowercase();
            return Ok(Some(match scheme.as_str() {
                "http" | "https" | "mailto" | "tel" => Followed::External(href.to_string()),
                _ => Followed::Unsupported(href.to_string()),
            }));
        }
        let Some(flow) = book.flow() else {
            return Ok(None);
        };
        let Some((target, id)) = flow.resolve_href(chapter, href) else {
            return Ok(None);
        };
        let doc = &self.chapter(book, target)?.document;
        let pos = id
            .as_deref()
            .and_then(|i| doc.anchor(i))
            .unwrap_or(Position::new(0, 0));
        let marked = id
            .as_deref()
            .is_some_and(|i| doc.notes.iter().any(|n| n == i));
        // A marker alone makes a note only when it leads to a found place
        // that is not a heading (a numbered cross-reference to a chapter
        // is a jump, not a note).
        let found = id.as_deref().and_then(|i| doc.anchor(i)).is_some();
        let heading = doc
            .blocks
            .get(pos.block)
            .is_some_and(|b| matches!(b.kind, crate::flow::BlockKind::Heading(_)));
        let guessed = looks_like_note_marker(text) && found && !heading;
        let note = (link.note || marked || guessed)
            .then(|| note_text(doc, pos))
            .filter(|t| !t.is_empty());
        Ok(Some(Followed::Internal {
            locator: Locator::Flow {
                chapter: target,
                block: pos.block,
                offset: pos.offset,
            },
            note,
        }))
    }
}

/// The note starting at `pos`: its text up to the next note (an anchor
/// starting a later block), at most [`NOTE_MAX`] characters and eight
/// blocks, blocks joined by line breaks.
pub fn note_text(doc: &Document, pos: Position) -> String {
    // Blocks where another note starts.
    let stops: Vec<usize> = doc
        .anchors
        .iter()
        .filter(|(id, p)| {
            p.block > pos.block
                && p.offset == 0
                && (doc.notes.is_empty() || doc.notes.iter().any(|n| n == id))
        })
        .map(|(_, p)| p.block)
        .collect();
    let end = stops.into_iter().min().unwrap_or(usize::MAX);
    let mut out = String::new();
    let mut chars = 0;
    for (i, b) in doc.blocks.iter().enumerate().skip(pos.block).take(8) {
        if i >= end {
            break;
        }
        let from = if i == pos.block {
            pos.offset.min(b.text.len())
        } else {
            0
        };
        let t = b.text.get(from..).unwrap_or("").trim();
        if t.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
            chars += 1;
        }
        for c in t.chars() {
            if chars >= NOTE_MAX {
                out.push('…');
                return out;
            }
            out.push(c);
            chars += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_and_markers() {
        for h in ["https://x.org/", "mailto:a@b.c", "tel:+880", "HTTP://X"] {
            assert!(is_external(h), "{h}");
        }
        for h in [
            "#n1",
            "notes.xhtml#n1",
            "kindle:pos:fid:0001:off:0000000000",
            "../a.html",
            "a:b/c#d",
        ] {
            assert_eq!(is_external(h), h == "a:b/c#d", "{h}");
        }
        for t in ["1", "12", "[3]", "(iv)", "*", "†", "১২", "²", "a", "[b]"] {
            assert!(looks_like_note_marker(t), "{t}");
        }
        for t in ["Chapter 2", "see here", "", "1234567", "in", "on"] {
            assert!(!looks_like_note_marker(t), "{t}");
        }
    }

    #[test]
    fn note_text_stops_at_the_next_note() {
        let doc = Document::from_html(
            "<p>Body <a href='#n1'>1</a>.</p>\
             <aside epub:type='footnote' id='n1'><p>First note.</p><p>Its second line.</p></aside>\
             <aside epub:type='footnote' id='n2'><p>Second note.</p></aside>",
        );
        assert_eq!(doc.notes, ["n1", "n2"]);
        let p = doc.anchor("n1").unwrap();
        assert_eq!(note_text(&doc, p), "First note.\nIts second line.");
        let long = Document::from_html(&format!("<p id='x'>{}</p>", "word ".repeat(400)));
        let t = note_text(&long, long.anchor("x").unwrap());
        assert_eq!(t.chars().count(), NOTE_MAX + 1);
        assert!(t.ends_with('…'));
    }
}
