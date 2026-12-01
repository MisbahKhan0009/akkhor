//! Long chapters read in parts (Phase 6b.11): a 2.6 MB single-chapter text
//! file opens its first screen fast, parts join back into the chapter, and
//! every place falls in exactly one part.

use std::time::Instant;

use akkhor::flow::{FontSet, LayoutOptions, Position, paginate};
use akkhor::{Locator, Reading, Source};

fn big_text() -> Vec<u8> {
    let para = "আমার সোনার বাংলা, আমি তোমায় ভালোবাসি। চিরদিন তোমার আকাশ, তোমার বাতাস, \
                আমার প্রাণে বাজায় বাঁশি। The quick brown fox jumps over the lazy dog.\n\n";
    let mut s = String::new();
    while s.len() < 2_600_000 {
        s.push_str(para);
    }
    s.into_bytes()
}

#[test]
fn a_long_text_file_reads_in_parts() {
    let book = akkhor::open_source(Source::from_vec(big_text()), Some("long.txt")).unwrap();
    let mut r = Reading::new(&book);
    assert_eq!(r.chapter_count(), 1);
    let n = r.unit_count();
    assert!((20..=40).contains(&n), "{n} units");

    // Parts cover the chapter in order without gaps.
    let whole = r.chapter(&book, 0).unwrap().document.clone();
    let mut prev_end = Position::new(0, 0);
    for i in 0..n {
        let p = r.part(&book, i).unwrap();
        assert_eq!(p.start, prev_end, "unit {i}");
        assert!(p.end > p.start);
        prev_end = p.end;
        // Every unit's start opens that unit.
        let loc = Locator::Flow {
            chapter: 0,
            block: p.start.block,
            offset: p.start.offset,
        };
        assert_eq!(r.unit_of(&book, loc).unwrap(), i);
        // So does a place just before its end.
        if p.end.offset > 0 {
            let loc = Locator::Flow {
                chapter: 0,
                block: p.end.block,
                offset: p.end.offset - 1,
            };
            let u = r.unit_of(&book, loc).unwrap();
            assert!(u == i || p.end.offset - 1 < p.start.offset, "{u} vs {i}");
        }
    }
    assert_eq!(prev_end, Position::new(whole.blocks.len(), 0));

    // The first screen: open, take the first part, lay it out.
    let fonts = FontSet::bundled();
    let opts = LayoutOptions {
        width: 1080.0,
        height: 2200.0,
        font_size: 44.0,
        ..Default::default()
    };
    // Warm the fonts once (the app does this at start-up).
    paginate(&r.part(&book, 0).unwrap().doc, &opts, &fonts);
    let t = Instant::now();
    let book = akkhor::open_source(Source::from_vec(big_text()), Some("long.txt")).unwrap();
    let mut r = Reading::new(&book);
    let part = r.part(&book, 0).unwrap();
    let pages = paginate(&part.doc, &opts, &fonts);
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    assert!(!pages.is_empty());
    eprintln!(
        "first screen of a 2.6 MB chapter: {ms:.1} ms, {} screens in part 0",
        pages.len()
    );
    // Generous for debug builds and slow CI; the release target is 50 ms.
    let limit = if cfg!(debug_assertions) {
        3000.0
    } else {
        150.0
    };
    assert!(ms < limit, "{ms} ms");
}

#[test]
fn short_books_have_one_unit_per_chapter() {
    let path = format!(
        "{}/../../tests/fixtures/indic-sample.epub",
        env!("CARGO_MANIFEST_DIR")
    );
    let book = akkhor::open(path).unwrap();
    let mut r = Reading::new(&book);
    assert_eq!(r.unit_count(), r.chapter_count());
    for i in 0..r.unit_count() {
        let u = r.unit(i).unwrap();
        assert_eq!((u.chapter, u.part, u.parts), (i, 0, 1));
        assert_eq!(r.unit_index(i, 0), Some(i));
        let p = r.part(&book, i).unwrap();
        assert_eq!(
            p.doc.blocks.len(),
            r.chapter(&book, i).unwrap().document.blocks.len()
        );
    }
    assert_eq!(r.unit_index(r.chapter_count(), 0), None);
}

#[test]
fn a_hostile_claimed_size_does_not_make_endless_parts() {
    // Every chapter claims 4 GB uncompressed: the parts follow what the
    // data can really hold, not the claim.
    let path = format!(
        "{}/../../tests/fixtures/indic-sample.epub",
        env!("CARGO_MANIFEST_DIR")
    );
    let mut bytes = std::fs::read(path).unwrap();
    let mut i = 0;
    while i + 28 <= bytes.len() {
        if bytes[i..i + 4] == [0x50, 0x4b, 0x01, 0x02] {
            bytes[i + 24..i + 28].copy_from_slice(&[0xff; 4]);
        }
        i += 1;
    }
    let Ok(book) = akkhor::open_source(Source::from_vec(bytes), Some("x.epub")) else {
        return;
    };
    let r = Reading::new(&book);
    assert!(r.unit_count() < 200, "{} units", r.unit_count());
}
