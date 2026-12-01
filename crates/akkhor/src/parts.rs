//! Long chapters laid out in parts.
//!
//! Some books are one huge chapter (a converted text file, an FB2 with a
//! single section): laying it out whole before the first screen costs a
//! second or more on a phone. Such a chapter is laid out in parts of about
//! 64 KB of text. The number of parts comes from the chapter's size in the
//! file, so it is known when the book opens, before any chapter is read;
//! where the parts are cut is decided from the chapter's text, so it is the
//! same on every screen and font size. Locators keep naming the chapter,
//! block and offset: parts only change what one layout covers.

use akkhor_flow::model::{Block, BlockKind, LinkSpan, StyleSpan};
use akkhor_flow::{Document, Position};

/// A chapter bigger than this in the file is split.
pub const SPLIT_ABOVE: u64 = 96 * 1024;

/// How many parts a chapter of `size` bytes (in the file) is laid out in.
pub fn parts_for(size: u64) -> usize {
    if size <= SPLIT_ABOVE {
        1
    } else {
        size.div_ceil(SPLIT_ABOVE).min(MAX_PARTS as u64) as usize
    }
}

/// The most parts a chapter is cut into (a 200 MB chapter), whatever its
/// file claims.
pub const MAX_PARTS: usize = 2048;

/// Where the `parts` parts of `doc` start, plus its end: `parts + 1`
/// positions, the first `(0, 0)`, the last one past the last block
/// (`(blocks, 0)`, so a final picture without text is inside). Cuts fall at
/// the paragraph start nearest an equal share; inside a paragraph (at a
/// space) only when it is longer than a part; never inside a picture.
/// Cuts only move forward: when the chapter has fewer places to cut than
/// parts, the parts left over are empty and come last.
pub fn part_bounds(doc: &Document, parts: usize) -> Vec<Position> {
    let parts = parts.max(1);
    let n = doc.blocks.len();
    let end = Position::new(n, 0);
    if n == 0 {
        return vec![end; parts + 1];
    }
    let mut out = vec![Position::new(0, 0)];
    if parts == 1 {
        out.push(end);
        return out;
    }
    // Every block weighs its text plus one; a picture weighs as a page.
    let weight =
        |b: &Block| b.text.len() as u64 + 1 + if b.kind == BlockKind::Image { 4096 } else { 0 };
    let total: u64 = doc.blocks.iter().map(weight).sum();
    let mut starts = Vec::with_capacity(n);
    let mut acc = 0u64;
    for b in &doc.blocks {
        starts.push(acc);
        acc += weight(b);
    }
    let part_len = total / parts as u64;
    for k in 1..parts {
        let target = total * k as u64 / parts as u64;
        let prev = *out.last().expect("not empty");
        // The paragraph start nearest the target, after the last cut.
        let i = starts.partition_point(|&s| s <= target);
        let candidates = [i.saturating_sub(1), i.min(n - 1)];
        let best = candidates
            .into_iter()
            .filter(|&b| Position::new(b, 0) > prev)
            .min_by_key(|&b| starts[b].abs_diff(target));
        // Inside a paragraph when the nearest start is more than half a
        // part away (a paragraph longer than a part).
        let cut = match best {
            Some(b) if starts[b].abs_diff(target) <= part_len / 2 => Some(Position::new(b, 0)),
            _ => {
                let b = i.saturating_sub(1);
                let block = &doc.blocks[b];
                let inside = (block.kind != BlockKind::Image).then(|| {
                    let want = (target - starts[b]).min(block.text.len() as u64) as usize;
                    Position::new(b, space_near(&block.text, want))
                });
                inside
                    .filter(|p| *p > prev && p.offset > 0 && p.offset < block.text.len())
                    .or(best.map(|b| Position::new(b, 0)))
            }
        };
        if let Some(c) = cut.filter(|c| *c > prev) {
            out.push(c);
        }
    }
    // Parts with nowhere to start are empty, at the end.
    out.resize(parts + 1, end);
    out
}

/// A byte offset in `text` near `want`, just after a space when one is
/// within 4 KB, else the nearest character boundary.
fn space_near(text: &str, want: usize) -> usize {
    let mut at = want.min(text.len());
    while at > 0 && !text.is_char_boundary(at) {
        at -= 1;
    }
    let lo = at.saturating_sub(4096);
    let hi = (at + 4096).min(text.len());
    let window = &text.as_bytes()[lo..hi];
    window
        .iter()
        .enumerate()
        .filter(|(_, c)| **c == b' ' || **c == b'\n')
        .map(|(i, _)| lo + i + 1)
        .min_by_key(|p| p.abs_diff(at))
        .unwrap_or(at)
}

/// One part of a chapter, as a document of its own.
#[derive(Clone, Debug, Default)]
pub struct Part {
    pub doc: Document,
    /// Where the part starts and ends in the chapter.
    pub start: Position,
    pub end: Position,
}

impl Part {
    /// The part of `doc` between `start` and `end`.
    pub fn of(doc: &Document, start: Position, end: Position) -> Part {
        Part {
            doc: slice(doc, start, end),
            start,
            end,
        }
    }

    /// A position in the part as one in the chapter.
    pub fn to_chapter(&self, p: Position) -> Position {
        let offset = if p.block == 0 {
            p.offset + self.start.offset
        } else {
            p.offset
        };
        Position::new(p.block + self.start.block, offset)
    }

    /// A position in the chapter as one in the part, when it falls in it.
    pub fn to_local(&self, p: Position) -> Option<Position> {
        (p >= self.start && p <= self.end).then(|| self.clamp_local(p))
    }

    /// A chapter position as one in the part: before the part is its
    /// start, after it its end (the end of its last block).
    pub fn clamp_local(&self, p: Position) -> Position {
        let p = p.clamp(self.start, self.end);
        let block = p.block - self.start.block;
        let offset = if block == 0 {
            p.offset - self.start.offset
        } else {
            p.offset
        };
        match self.doc.blocks.len() {
            0 => Position::new(0, 0),
            n if block >= n => Position::new(n - 1, self.doc.blocks[n - 1].text.len()),
            _ => Position::new(block, offset),
        }
    }
}

/// The blocks of `doc` from `start` up to `end` (exclusive), the first
/// and last cut to the range; style spans and links follow.
pub fn slice(doc: &Document, start: Position, end: Position) -> Document {
    let mut out = doc.clone_empty();
    if start >= end {
        return out;
    }
    let last = if end.offset == 0 && end.block > start.block {
        end.block - 1
    } else {
        end.block.min(doc.blocks.len().saturating_sub(1))
    };
    for i in start.block..=last {
        let Some(b) = doc.blocks.get(i) else { break };
        let from = if i == start.block { start.offset } else { 0 };
        let to = if i == end.block {
            end.offset
        } else {
            b.text.len()
        };
        out.blocks
            .push(cut_block(b, from.min(b.text.len()), to.min(b.text.len())));
    }
    out
}

fn cut_block(b: &Block, from: usize, to: usize) -> Block {
    if from == 0 && to == b.text.len() {
        return b.clone();
    }
    let keep =
        |s: usize, e: usize| (e > from && s < to).then(|| (s.max(from) - from, e.min(to) - from));
    let mut style = b.style.clone();
    if from > 0 {
        // The rest of a paragraph cut in two is not a new paragraph.
        style.indent = Some(0.0);
        style.margin_top = Some(0.0);
        style.page_break_before = false;
    }
    Block {
        kind: b.kind,
        text: b.text[from..to].to_string(),
        spans: b
            .spans
            .iter()
            .filter_map(|sp| {
                keep(sp.start, sp.end).map(|(start, end)| StyleSpan {
                    start,
                    end,
                    style: sp.style,
                })
            })
            .collect(),
        links: b
            .links
            .iter()
            .filter_map(|l| {
                keep(l.start, l.end).map(|(start, end)| LinkSpan {
                    start,
                    end,
                    href: l.href.clone(),
                    note: l.note,
                })
            })
            .collect(),
        style,
        image: b.image.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc_of(paragraphs: &[String]) -> Document {
        let html: String = paragraphs.iter().map(|p| format!("<p>{p}</p>")).collect();
        Document::from_html(&html)
    }

    /// Every part's text, joined, is the chapter's text, and positions
    /// map back and forth.
    fn check(doc: &Document, parts: usize) -> Vec<Position> {
        let bounds = part_bounds(doc, parts);
        assert_eq!(bounds.len(), parts + 1);
        assert!(bounds.windows(2).all(|w| w[0] <= w[1]), "{bounds:?}");
        let mut joined: Vec<String> = Vec::new();
        for w in bounds.windows(2) {
            let part = Part::of(doc, w[0], w[1]);
            for (i, b) in part.doc.blocks.iter().enumerate() {
                // A paragraph cut in two joins back.
                if i == 0 && w[0].offset > 0 {
                    joined.last_mut().unwrap().push_str(&b.text);
                } else {
                    joined.push(b.text.clone());
                }
                for (o, c) in b.text.char_indices().step_by(97) {
                    let local = Position::new(i, o);
                    let there = part.to_chapter(local);
                    assert_eq!(part.to_local(there), Some(local));
                    let whole = &doc.blocks[there.block].text;
                    assert_eq!(whole[there.offset..].chars().next(), Some(c));
                }
            }
        }
        let original: Vec<String> = doc.blocks.iter().map(|b| b.text.clone()).collect();
        assert_eq!(joined, original);
        bounds
    }

    #[test]
    fn many_paragraphs_cut_at_paragraph_starts() {
        let paras: Vec<String> = (0..400)
            .map(|i| format!("অনুচ্ছেদ {i}: আমার সোনার বাংলা, আমি তোমায় ভালোবাসি। ").repeat(3))
            .collect();
        let doc = doc_of(&paras);
        for parts in [1, 2, 3, 7, 40] {
            let b = check(&doc, parts);
            assert!(b[1..parts].iter().all(|p| p.offset == 0), "{b:?}");
            // Parts are near equal shares.
            let sizes: Vec<usize> = b.windows(2).map(|w| w[1].block - w[0].block).collect();
            let (lo, hi) = (*sizes.iter().min().unwrap(), *sizes.iter().max().unwrap());
            assert!(hi - lo <= 2, "{sizes:?}");
        }
    }

    #[test]
    fn one_huge_paragraph_is_cut_at_spaces() {
        let doc = doc_of(&["word ".repeat(60_000)]);
        let b = check(&doc, 5);
        for p in &b[1..5] {
            assert_eq!(p.block, 0);
            assert_eq!(&doc.blocks[0].text[p.offset - 1..p.offset], " ", "{p:?}");
        }
        // The cut part does not start a new paragraph.
        let second = Part::of(&doc, b[1], b[2]);
        assert_eq!(second.doc.blocks[0].style.indent, Some(0.0));
    }

    #[test]
    fn pictures_stay_whole_and_the_last_one_stays() {
        // Text, then a picture without alt text at the very end.
        let mut html: String = (0..300)
            .map(|i| format!("<p>Paragraph {i} with enough words to weigh something real.</p>"))
            .collect();
        html.push_str("<p><img src='a.png'/></p><img src='end.png'/>");
        let doc = Document::from_html(&html);
        let pics = |d: &Document| {
            d.blocks
                .iter()
                .filter(|b| b.kind == BlockKind::Image)
                .count()
        };
        assert_eq!(pics(&doc), 2);
        for parts in [2, 3, 7] {
            let b = part_bounds(&doc, parts);
            let total: usize = b
                .windows(2)
                .map(|w| pics(&Part::of(&doc, w[0], w[1]).doc))
                .sum();
            assert_eq!(total, 2, "{parts} parts: {b:?}");
        }
        // A chapter of pictures only: parts that can start somewhere come
        // first, each with a picture; the rest are empty and last.
        let only: String = (0..3).map(|i| format!("<img src='{i}.png'/>")).collect();
        let doc = Document::from_html(&only);
        let b = part_bounds(&doc, 5);
        let counts: Vec<usize> = b
            .windows(2)
            .map(|w| pics(&Part::of(&doc, w[0], w[1]).doc))
            .collect();
        assert_eq!(counts, [1, 1, 1, 0, 0], "{b:?}");
    }

    #[test]
    fn small_and_odd_chapters() {
        let empty = Document::default();
        assert_eq!(part_bounds(&empty, 3).len(), 4);
        let tiny = doc_of(&["ab".into()]);
        let b = check(&tiny, 4);
        assert_eq!(b[0], Position::new(0, 0));
        assert_eq!(*b.last().unwrap(), Position::new(1, 0));
        assert_eq!(parts_for(10), 1);
        assert_eq!(parts_for(SPLIT_ABOVE), 1);
        assert_eq!(parts_for(SPLIT_ABOVE + 1), 2);
        assert_eq!(parts_for(SPLIT_ABOVE * 27), 27);
        // Links and styles follow a cut.
        let d = Document::from_html("<p>one <a href='#x'>two <b>three</b> four</a> five</p>");
        let cut = Position::new(0, 6); // inside "two"
        let tail = slice(&d, cut, Position::new(0, d.blocks[0].text.len()));
        let t = &tail.blocks[0];
        assert_eq!(t.text, "o three four five");
        assert_eq!(&t.text[t.links[0].start..t.links[0].end], "o three four");
        assert_eq!(&t.text[t.spans[0].start..t.spans[0].end], "three");
    }
}
