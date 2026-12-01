//! Links and notes in every reflowable format (Phase 6b.2): the corpus
//! books (EPUB sources and their Calibre MOBI 7, AZW3 and combined MOBI
//! versions) each have a footnote and a link back to chapter one; the
//! hand-written FB2 has a note.

use akkhor::links::Followed;
use akkhor::{Locator, Reading};

fn path(rel: &str) -> String {
    format!(
        "{}/../../tests/corpus/formats/{rel}",
        env!("CARGO_MANIFEST_DIR")
    )
}

const BOOKS: [(&str, &str, &str, &str); 3] = [
    (
        "bn",
        "প্রথম অধ্যায়: সকাল",
        "বটগাছটির বয়স প্রায় দুশো বছর",
        "প্রথম অধ্যায়ে ফিরে যান",
    ),
    (
        "hi",
        "पहला अध्याय: सुबह",
        "मंदिर लगभग तीन सौ साल पुराना",
        "पहले अध्याय पर लौटें",
    ),
    (
        "en",
        "Chapter One: Morning",
        "People believe the banyan tree",
        "Back to chapter one",
    ),
];

/// Every link of the book with where it leads.
fn follow_all(file: &str) -> Vec<(String, Option<Followed>, usize)> {
    let book = akkhor::open(path(file)).unwrap();
    let mut r = Reading::new(&book);
    let mut out = Vec::new();
    for c in 0..r.chapter_count() {
        let doc = r.chapter(&book, c).unwrap().document.clone();
        for b in &doc.blocks {
            for l in &b.links {
                let text = b.text[l.start..l.end].to_string();
                let f = r.follow_link(&book, c, l, &text).unwrap();
                out.push((text, f, c));
            }
        }
    }
    out
}

#[test]
fn notes_and_links_in_every_format() {
    for (lang, title, note, back) in BOOKS {
        // Calibre's FB2 writer drops links; rich_fb2_notes covers FB2.
        for ext in ["src/{}.epub", "{}.kf7.mobi", "{}.azw3", "{}.both.mobi"] {
            let file = ext.replace("{}", lang);
            let links = follow_all(&file);
            assert!(!links.is_empty(), "{file}: no links");
            // The footnote pops up with its text.
            let notes: Vec<&String> = links
                .iter()
                .filter_map(|(_, f, _)| match f {
                    Some(Followed::Internal { note: Some(n), .. }) => Some(n),
                    _ => None,
                })
                .collect();
            assert!(
                notes.iter().any(|n| n.contains(note)),
                "{file}: note not found in {notes:?}"
            );
            // The link back opens chapter one's heading.
            let (_, f, _) = links
                .iter()
                .find(|(t, _, _)| t.contains(back))
                .unwrap_or_else(|| panic!("{file}: no link {back}"));
            let Some(Followed::Internal { locator, note }) = f else {
                panic!("{file}: back link not followed: {f:?}")
            };
            assert!(note.is_none(), "{file}: a cross-reference is not a note");
            let book = akkhor::open(path(&file)).unwrap();
            let mut r = Reading::new(&book);
            let Locator::Flow {
                chapter,
                block,
                offset,
            } = *locator
            else {
                panic!()
            };
            let doc = &r.chapter(&book, chapter).unwrap().document;
            let at = &doc.blocks[block].text[offset..];
            assert!(at.starts_with(title), "{file}: back link lands on {at:?}");
        }
    }
}

#[test]
fn rich_fb2_notes() {
    let links = follow_all("rich.bn.fb2");
    let note = links.iter().find_map(|(t, f, _)| match f {
        Some(Followed::Internal { note: Some(n), .. }) if t.contains("[1]") => Some(n.clone()),
        _ => None,
    });
    assert_eq!(note.as_deref(), Some("1\nগ্রামটি নদীর পূর্ব পাড়ে।"));
}
