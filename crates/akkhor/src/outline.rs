//! The table of contents of any book, for the side bar, the contents
//! sheet and notes grouped by chapter.
//!
//! Each format's own list is read: a PDF's outline (page places), an
//! EPUB's nav or NCX, a Kindle book's NCX, an FB2's sections, a comic's
//! ComicInfo bookmarks. A reflowable book without a list gets its h1 and
//! h2 headings instead. Every entry has a locator and the progress of that
//! place, so the app can put knots on the side bar and file a note under
//! the last entry at or before it.

use crate::flow::{BlockKind, Document, Position};
use crate::reading::{Locator, Reading};
use crate::{Book, Result};

/// One entry of the table of contents.
#[derive(Clone, Debug, PartialEq)]
pub struct OutlineEntry {
    pub title: String,
    /// Nesting level, 0 for top-level entries.
    pub level: usize,
    /// Where it points: a page place for PDFs and comics, a reflow place
    /// (book chapter, block, offset) for the others.
    pub locator: Locator,
    /// How far through the book that place is, 0 to 1.
    pub progress: f64,
}

impl OutlineEntry {
    pub fn to_json(&self) -> String {
        crate::json::Obj::new()
            .str("title", &self.title)
            .num("level", self.level as f64)
            .str("locator", &self.locator.to_string())
            .exact("progress", self.progress)
            .end()
    }
}

/// Where an entry of a book's own list points. A build without some
/// formats never makes some kinds.
#[derive(Clone, Debug, PartialEq)]
#[allow(dead_code)]
enum Target {
    Page(usize),
    /// A chapter; an element id in it; whether the entry shares its
    /// chapter with the one before, so its place is found by its title
    /// among the chapter's headings.
    Chapter {
        chapter: usize,
        fragment: Option<String>,
        by_title: bool,
    },
    /// An entry that points nowhere (a PDF outline's group heading): it
    /// takes the place of the entry after it.
    Nowhere,
}

struct Raw {
    title: String,
    level: usize,
    target: Target,
}

/// Collapses whitespace.
fn clean(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Most heading entries made for a book without its own list.
const MAX_HEADINGS: usize = 5_000;

impl Reading {
    /// The book's table of contents, in book order (see the module
    /// documentation). Empty for a book with neither a list nor headings,
    /// and for a PDF without an outline (finding its headings would mean
    /// reading every page).
    pub fn outline(&self, book: &Book) -> Result<Vec<OutlineEntry>> {
        let mut raw = own_list(book);
        // Entries sharing a chapter after the first are found by title.
        let mut prev_chapter = None;
        for r in &mut raw {
            if let Target::Chapter {
                chapter,
                fragment,
                by_title,
            } = &mut r.target
            {
                *by_title = fragment.is_none() && prev_chapter == Some(*chapter);
                prev_chapter = Some(*chapter);
            }
        }
        let mut cache = Docs::new(book);
        let mut out: Vec<Option<OutlineEntry>> = Vec::with_capacity(raw.len());
        // The last place found in each chapter, so titles are looked for
        // after it.
        let mut last_in: Option<(usize, Position)> = None;
        for r in &raw {
            let entry = match &r.target {
                Target::Page(page) => {
                    self.page_entry(book, *page)
                        .map(|(locator, progress)| OutlineEntry {
                            title: clean(&r.title),
                            level: r.level,
                            locator,
                            progress,
                        })
                }
                Target::Chapter {
                    chapter,
                    fragment,
                    by_title,
                } => {
                    let chapter = *chapter;
                    let after = last_in.filter(|(c, _)| *c == chapter).map(|(_, p)| p);
                    let anchored = fragment
                        .as_deref()
                        .and_then(|id| cache.get(chapter).and_then(|d| d.anchor(id)));
                    // An id that is not there falls back to the title.
                    let found = anchored.or_else(|| {
                        (*by_title || fragment.is_some())
                            .then(|| {
                                cache
                                    .get(chapter)
                                    .and_then(|d| find_title(d, &r.title, after))
                            })
                            .flatten()
                    });
                    let pos = found.unwrap_or_default();
                    // Later titles are looked for after the last place found.
                    if found.is_some() || last_in.is_none_or(|(c, _)| c != chapter) {
                        last_in = Some((chapter, pos));
                    }
                    let within = if pos == Position::default() {
                        0.0
                    } else {
                        cache.get(chapter).map_or(0.0, |d| within(d, pos))
                    };
                    Some(OutlineEntry {
                        title: clean(&r.title),
                        level: r.level,
                        locator: Locator::Flow {
                            chapter,
                            block: pos.block,
                            offset: pos.offset,
                        },
                        progress: self.chapter_progress(chapter, within),
                    })
                }
                Target::Nowhere => None,
            };
            out.push(entry);
        }
        // Entries pointing nowhere take the next entry's place (else the
        // one before's).
        let places: Vec<Option<(Locator, f64)>> = out
            .iter()
            .map(|e| e.as_ref().map(|e| (e.locator, e.progress)))
            .collect();
        let mut entries: Vec<OutlineEntry> = Vec::with_capacity(out.len());
        for ((e, r), place) in out.into_iter().zip(&raw).zip(borrow_places(&places)) {
            match (e, place) {
                (Some(e), _) => entries.push(e),
                (None, Some((locator, progress))) => entries.push(OutlineEntry {
                    title: clean(&r.title),
                    level: r.level,
                    locator,
                    progress,
                }),
                (None, None) => {}
            }
        }
        if entries.is_empty() && book.flow().is_some() {
            entries = self.headings(book);
        }
        Ok(entries)
    }

    /// A page place and its progress, for a page of a PDF or a comic.
    fn page_entry(&self, book: &Book, page: usize) -> Option<(Locator, f64)> {
        let n: usize = match book {
            #[cfg(feature = "pdf")]
            Book::Pdf(p) => p.page_count(),
            #[cfg(feature = "cbz")]
            Book::Cbz(c) => c.page_count(),
            #[allow(unreachable_patterns)]
            _ => 0,
        };
        (page < n).then(|| {
            (
                Locator::Page { page, offset: 0 },
                page as f64 / n.max(1) as f64,
            )
        })
    }

    /// The h1 and h2 headings of a reflowable book, as entries (levels 0
    /// and 1; 0 for h2 when the book has no h1).
    fn headings(&self, book: &Book) -> Vec<OutlineEntry> {
        let Some(flow) = book.flow() else {
            return Vec::new();
        };
        let mut found: Vec<(usize, Position, u8, String)> = Vec::new();
        let mut within_of = Vec::new();
        'chapters: for chapter in 0..flow.chapter_count() {
            let Ok(doc) = flow.chapter(chapter) else {
                continue;
            };
            for (i, b) in doc.blocks.iter().enumerate() {
                let BlockKind::Heading(level @ (1 | 2)) = b.kind else {
                    continue;
                };
                let title = clean(&b.text);
                if title.is_empty() {
                    continue;
                }
                let pos = Position::new(i, 0);
                within_of.push(within(&doc, pos));
                found.push((chapter, pos, level, title));
                if found.len() >= MAX_HEADINGS {
                    break 'chapters;
                }
            }
        }
        let top = found.iter().map(|f| f.2).min().unwrap_or(1);
        found
            .into_iter()
            .zip(within_of)
            .map(|((chapter, pos, level, title), w)| OutlineEntry {
                title,
                level: usize::from(level - top),
                locator: Locator::Flow {
                    chapter,
                    block: pos.block,
                    offset: pos.offset,
                },
                progress: self.chapter_progress(chapter, w),
            })
            .collect()
    }
}

/// The book's own list of contents, before places are found.
fn own_list(book: &Book) -> Vec<Raw> {
    match book {
        #[cfg(feature = "pdf")]
        Book::Pdf(p) => p
            .outline()
            .into_iter()
            .map(|o| Raw {
                title: o.title,
                level: o.level,
                target: o.page.map_or(Target::Nowhere, Target::Page),
            })
            .collect(),
        #[cfg(feature = "epub")]
        Book::Epub(b) => b
            .toc
            .iter()
            .filter_map(|e| {
                // Files outside the spine (the nav page itself) are left out.
                let chapter = b.spine.iter().position(|s| *s == e.href)?;
                Some(Raw {
                    title: e.title.clone(),
                    level: usize::from(e.depth),
                    target: Target::Chapter {
                        chapter,
                        fragment: e.fragment.clone(),
                        by_title: false,
                    },
                })
            })
            .collect(),
        #[cfg(feature = "mobi")]
        Book::Mobi(b) => b
            .toc()
            .into_iter()
            .map(|e| Raw {
                title: e.title,
                level: usize::from(e.depth),
                target: Target::Chapter {
                    chapter: e.chapter,
                    fragment: e.fragment,
                    by_title: false,
                },
            })
            .collect(),
        #[cfg(feature = "fb2")]
        Book::Fb2(b) => b
            .toc()
            .into_iter()
            .map(|e| Raw {
                title: e.title,
                level: usize::from(e.depth),
                target: Target::Chapter {
                    chapter: e.chapter,
                    fragment: None,
                    by_title: false,
                },
            })
            .collect(),
        #[cfg(feature = "cbz")]
        Book::Cbz(c) => c
            .metadata
            .bookmarks
            .iter()
            .map(|(page, title)| Raw {
                title: title.clone(),
                level: 0,
                target: Target::Page(*page),
            })
            .collect(),
        #[allow(unreachable_patterns)]
        _ => Vec::new(),
    }
}

/// Places for entries without one: the next entry's, else the one
/// before's.
fn borrow_places<T: Copy>(places: &[Option<T>]) -> Vec<Option<T>> {
    let mut out = places.to_vec();
    let mut next = None;
    for (o, p) in out.iter_mut().zip(places).rev() {
        match p {
            Some(p) => next = Some(*p),
            None => *o = next,
        }
    }
    let mut prev = None;
    for o in &mut out {
        match o {
            Some(p) => prev = Some(*p),
            None => *o = prev,
        }
    }
    out
}

/// Chapters read for finding places, one kept at a time (entries come in
/// book order, so each chapter is read once).
struct Docs<'b> {
    book: &'b Book,
    kept: Option<(usize, Option<Document>)>,
}

impl<'b> Docs<'b> {
    fn new(book: &'b Book) -> Self {
        Self { book, kept: None }
    }

    fn get(&mut self, chapter: usize) -> Option<&Document> {
        if self.kept.as_ref().is_none_or(|(c, _)| *c != chapter) {
            let doc = self.book.flow().and_then(|f| f.chapter(chapter).ok());
            self.kept = Some((chapter, doc));
        }
        self.kept.as_ref().and_then(|(_, d)| d.as_ref())
    }
}

/// How far into `doc`'s text `pos` is, 0 to 1.
fn within(doc: &Document, pos: Position) -> f64 {
    let len: usize = doc.blocks.iter().map(|b| b.text.len()).sum();
    let before: usize = doc
        .blocks
        .iter()
        .take(pos.block)
        .map(|b| b.text.len())
        .sum();
    let here = doc
        .blocks
        .get(pos.block)
        .map_or(0, |b| pos.offset.min(b.text.len()));
    (before + here) as f64 / len.max(1) as f64
}

/// The block after `after` whose text is the title: a heading first, then
/// any block. Case and spacing are ignored; a heading that starts with the
/// title (a title of two lines) counts, and so does a heading holding at
/// least the first half of it.
fn find_title(doc: &Document, title: &str, after: Option<Position>) -> Option<Position> {
    let want = clean(title).to_lowercase();
    if want.is_empty() {
        return None;
    }
    let from = after.map_or(0, |p| p.block + 1);
    let matches = |text: &str| {
        let t = clean(text).to_lowercase();
        // A title of two lines may start a heading; a heading may hold
        // the start of a long title, but at least half of it (so a
        // heading "I" is not "Introduction").
        !t.is_empty()
            && (t == want
                || t.starts_with(&want)
                || (want.starts_with(&t) && t.chars().count() * 2 >= want.chars().count()))
    };
    let blocks = doc.blocks.iter().enumerate().skip(from);
    blocks
        .clone()
        .find(|(_, b)| matches!(b.kind, BlockKind::Heading(_)) && matches(&b.text))
        .or_else(|| {
            blocks
                .clone()
                .find(|(_, b)| b.kind != BlockKind::Image && clean(&b.text).to_lowercase() == want)
        })
        .map(|(i, _)| Position::new(i, 0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::Block;

    fn heading(text: &str, level: u8) -> Block {
        let mut b = Block::paragraph(text);
        b.kind = BlockKind::Heading(level);
        b
    }

    #[test]
    fn entries_pointing_nowhere_borrow_a_place() {
        assert_eq!(
            borrow_places(&[None, Some(1), None, None, Some(4), None]),
            [Some(1), Some(1), Some(4), Some(4), Some(4), Some(4)]
        );
        assert_eq!(borrow_places::<u8>(&[None, None]), [None, None]);
    }

    #[test]
    fn titles_are_found_among_headings_in_order() {
        let doc = Document {
            blocks: vec![
                heading("Part One", 1),
                Block::paragraph("Chapter  1 is mentioned here."),
                heading("Chapter 1", 2),
                Block::paragraph("text"),
                heading("chapter 1", 2),
                Block::paragraph("Notes"),
            ],
            ..Default::default()
        };
        assert_eq!(
            find_title(&doc, "Chapter 1", None),
            Some(Position::new(2, 0))
        );
        // After a place already used, the next one.
        assert_eq!(
            find_title(&doc, "Chapter 1", Some(Position::new(2, 0))),
            Some(Position::new(4, 0))
        );
        // A paragraph that is exactly the title, when no heading is.
        assert_eq!(find_title(&doc, "notes", None), Some(Position::new(5, 0)));
        assert_eq!(find_title(&doc, "Epilogue", None), None);
        assert_eq!(find_title(&doc, "  ", None), None);
        assert!((within(&doc, Position::new(2, 0)) - 37.0 / 64.0).abs() < 1e-9);
    }
}
