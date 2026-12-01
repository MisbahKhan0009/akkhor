//! Finding a stored quote again (Phase 6b.8): a highlight saved as its
//! text with a little text before and after it, looked up in a book that
//! changed or moved (X11). Matching folds Indic spellings as search does
//! (nukta letters, split vowels, ৎ, joiners, case, runs of spaces), never
//! cuts a conjunct, and lets a quote cross paragraphs (its line breaks
//! match the break between blocks).
//!
//! Every place the quote occurs is a candidate; the one whose surrounding
//! text matches `before` and `after` best wins: the score is how many
//! characters of `before` match backwards from the quote's start, plus how
//! many of `after` match forwards from its end. A quote found once is
//! returned whatever its context; with no context, only such a unique
//! match counts; a tie for the best score is no answer.

use crate::flow::BlockKind;
use crate::flow::search::{Folded, find_in_text, fold};
use crate::reading::{Locator, Reading};
use crate::{Book, Result, json};

/// Where a quote is: its start and end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuoteRange {
    pub start: Locator,
    pub end: Locator,
}

impl QuoteRange {
    pub fn to_json(&self) -> String {
        json::Obj::new()
            .str("start", &self.start.to_string())
            .str("end", &self.end.to_string())
            .end()
    }
}

/// The most context used on each side, in characters (the nearest ones).
pub const CONTEXT_MAX: usize = 200;

/// The best place for `quote` in the book, as described in the module's
/// notes. Reflowable books give reflow places (book chapters); PDFs give
/// page places, found in each page's text (convert them for the reflow
/// view); comics have no text. Reads every chapter or page, so call it
/// off the main thread.
pub fn find_quote(
    book: &Book,
    reading: &mut Reading,
    quote: &str,
    before: &str,
    after: &str,
) -> Result<Option<QuoteRange>> {
    let q = fold(quote);
    if q.text.trim().is_empty() {
        return Ok(None);
    }
    // Context helps to choose between places; past a few sentences it
    // only costs time.
    let tail = |t: &str| {
        let n = t.chars().count();
        t.chars()
            .skip(n.saturating_sub(CONTEXT_MAX))
            .collect::<String>()
    };
    let head = |t: &str| t.chars().take(CONTEXT_MAX).collect::<String>();
    let (before, after) = (fold(&tail(before)), fold(&head(after)));
    let mut found: Vec<(QuoteRange, usize)> = Vec::new();
    match book {
        #[cfg(feature = "pdf")]
        Book::Pdf(p) => {
            for page in 0..p.page_count() {
                let Ok(text) = p.page_text_cached(page) else {
                    continue;
                };
                for r in text.find(quote) {
                    let score = context_score(&text.text, r.clone(), &before, &after);
                    let at = |offset| Locator::Page { page, offset };
                    found.push((
                        QuoteRange {
                            start: at(r.start),
                            end: at(r.end),
                        },
                        score,
                    ));
                }
            }
        }
        #[cfg(feature = "cbz")]
        Book::Cbz(_) => {}
        #[allow(unreachable_patterns)]
        _ => {
            for chapter in 0..reading.chapter_count() {
                let Ok(c) = reading.chapter(book, chapter) else {
                    continue;
                };
                // The chapter's text as one string, blocks joined by a line
                // break (as textOfRange gives them), pictures left out.
                let mut joined = String::new();
                let mut starts: Vec<(usize, usize)> = Vec::new(); // (joined offset, block)
                for (b, block) in c.document.blocks.iter().enumerate() {
                    if block.kind == BlockKind::Image {
                        continue;
                    }
                    if !joined.is_empty() {
                        joined.push('\n');
                    }
                    starts.push((joined.len(), b));
                    joined.push_str(&block.text);
                }
                let place = |at: usize, end: bool| {
                    // The block holding `at`; an end at a block's end stays
                    // in that block, not at the next one's start.
                    let i = starts.partition_point(|&(s, _)| if end { s < at } else { s <= at });
                    let (s, b) = starts[i.saturating_sub(1)];
                    Locator::Flow {
                        chapter,
                        block: b,
                        offset: at.saturating_sub(s),
                    }
                };
                for (s, e) in find_in_text(&joined, &q) {
                    let score = context_score(&joined, s..e, &before, &after);
                    found.push((
                        QuoteRange {
                            start: place(s, false),
                            end: place(e, true),
                        },
                        score,
                    ));
                }
            }
        }
    }
    Ok(choose(
        found,
        before.text.trim().is_empty() && after.text.trim().is_empty(),
    ))
}

/// The unique match, or the one context points to.
fn choose(found: Vec<(QuoteRange, usize)>, no_context: bool) -> Option<QuoteRange> {
    if found.len() == 1 {
        return Some(found[0].0);
    }
    if no_context {
        return None;
    }
    let best = found.iter().map(|f| f.1).max()?;
    let mut top = found.iter().filter(|f| f.1 == best);
    let first = top.next()?;
    top.next().is_none().then_some(first.0)
}

/// How well the text around `range` matches the stored context: matching
/// characters of `before` backwards from the start, plus of `after`
/// forwards from the end, compared folded.
fn context_score(
    text: &str,
    range: std::ops::Range<usize>,
    before: &Folded,
    after: &Folded,
) -> usize {
    // A little more text than the context, so folding has room.
    let reach = |n: usize| n * 2 + 16;
    let mut from = range.start.saturating_sub(reach(before.text.len()));
    while !text.is_char_boundary(from) {
        from -= 1;
    }
    let mut to = (range.end + reach(after.text.len())).min(text.len());
    while !text.is_char_boundary(to) {
        to += 1;
    }
    let lead = fold(&text[from..range.start]);
    let trail = fold(&text[range.end..to]);
    let back = lead
        .text
        .trim_end()
        .chars()
        .rev()
        .zip(before.text.trim_end().chars().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let forward = trail
        .text
        .trim_start()
        .chars()
        .zip(after.text.trim_start().chars())
        .take_while(|(a, b)| a == b)
        .count();
    back + forward
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(c: usize) -> QuoteRange {
        let at = Locator::Flow {
            chapter: c,
            block: 0,
            offset: 0,
        };
        QuoteRange { start: at, end: at }
    }

    #[test]
    fn context_decides_and_ties_give_nothing() {
        assert_eq!(choose(vec![(range(1), 0)], true), Some(range(1)));
        assert_eq!(choose(vec![(range(1), 0), (range(2), 0)], true), None);
        assert_eq!(
            choose(vec![(range(1), 3), (range(2), 9)], false),
            Some(range(2))
        );
        assert_eq!(choose(vec![(range(1), 4), (range(2), 4)], false), None);
        assert_eq!(choose(vec![], false), None);
    }

    #[test]
    fn scores_count_matching_characters_out_from_the_quote() {
        let t = "আমি বাংলায় গান গাই। তুমি বাংলায় কথা বলো।";
        let i = t.find("বাংলায়").unwrap();
        let j = t.rfind("বাংলায়").unwrap();
        let (b, a) = (fold("আমি "), fold(" গান"));
        let n = "বাংলায়".len();
        let first = context_score(t, i..i + n, &b, &a);
        let second = context_score(t, j..j + n, &b, &a);
        assert_eq!(first, "আমি".chars().count() + "গান".chars().count());
        // Only মি of তুমি matches আমি.
        assert_eq!(second, 2);
    }
}
