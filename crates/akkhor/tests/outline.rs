//! One table of contents for every format (Phase 6b.5): entries in book
//! order with a locator and its progress.

use akkhor::{Book, Locator, OutlineEntry, Reading, Source};

fn path(rel: &str) -> String {
    format!("{}/../../tests/{rel}", env!("CARGO_MANIFEST_DIR"))
}

fn outline(book: &Book) -> Vec<OutlineEntry> {
    Reading::new(book).outline(book).unwrap()
}

/// Progress the way the scrubber counts it, for the same place.
fn check_progress(book: &Book, entries: &[OutlineEntry], what: &str) {
    let mut r = Reading::new(book);
    for e in entries {
        let p = r.progress(book, e.locator).unwrap();
        assert!((p - e.progress).abs() < 1e-9, "{what}: {e:?} vs {p}");
        // The JSON the app reads gives the same number, not a rounded one.
        let json = e.to_json();
        let written: f64 = json
            .split("\"progress\":")
            .nth(1)
            .and_then(|t| t.trim_end_matches('}').parse().ok())
            .unwrap();
        assert_eq!(written, e.progress, "{what}: {json}");
    }
    assert!(
        entries.windows(2).all(|w| w[0].progress <= w[1].progress),
        "{what}: entries in book order"
    );
}

fn titles(entries: &[OutlineEntry]) -> Vec<&str> {
    entries.iter().map(|e| e.title.as_str()).collect()
}

#[test]
fn every_reflowable_format_gives_its_contents() {
    let bn = ["প্রথম অধ্যায়: সকাল", "দ্বিতীয় অধ্যায়: হাট", "তৃতীয় অধ্যায়: সন্ধ্যা"];
    for file in [
        "corpus/formats/src/bn.epub",
        "corpus/formats/bn.kf7.mobi",
        "corpus/formats/bn.azw3",
        "corpus/formats/bn.both.mobi",
        "corpus/formats/bn.fb2",
    ] {
        let book = akkhor::open(path(file)).unwrap();
        let entries = outline(&book);
        assert_eq!(titles(&entries), bn, "{file}");
        for (i, e) in entries.iter().enumerate() {
            assert_eq!(e.level, 0, "{file}");
            assert_eq!(
                e.locator,
                Locator::Flow {
                    chapter: i,
                    block: 0,
                    offset: 0
                },
                "{file}"
            );
        }
        assert_eq!(entries[0].progress, 0.0);
        check_progress(&book, &entries, file);
        // The entry's chapter has its title as a heading.
        let mut r = Reading::new(&book);
        for e in &entries {
            let Locator::Flow { chapter, .. } = e.locator else {
                unreachable!()
            };
            let doc = &r.chapter(&book, chapter).unwrap().document;
            assert!(
                doc.blocks.iter().any(|b| b.text.contains(&e.title)),
                "{file}: {}",
                e.title
            );
        }
        let json = entries[1].to_json();
        assert!(json.starts_with("{\"title\":\"দ্বিতীয় অধ্যায়: হাট\",\"level\":0,\"locator\":\"akkhor:1/c1/b0/o0\",\"progress\":0."), "{json}");
    }
    // An FB2 whose first section has no title: entries start later.
    let book = akkhor::open(path("corpus/formats/rich.bn.fb2")).unwrap();
    let entries = outline(&book);
    assert_eq!(entries.len(), 3);
    assert!(entries[0].progress > 0.0);
    check_progress(&book, &entries, "rich.bn.fb2");
}

#[test]
fn pdf_outlines_are_page_places_and_comics_have_bookmarks() {
    let book = akkhor::open(path("corpus/books/pdf/bn.typst.one.pdf")).unwrap();
    let entries = outline(&book);
    assert_eq!(entries.len(), 4);
    assert_eq!(
        entries.iter().map(|e| e.level).collect::<Vec<_>>(),
        [0, 1, 1, 1]
    );
    assert_eq!(entries[3].locator, Locator::Page { page: 1, offset: 0 });
    assert_eq!(entries[3].progress, 0.5);
    assert!(entries.iter().all(|e| !e.title.is_empty()));
    check_progress(&book, &entries, "bn.typst.one.pdf");

    // A PDF without an outline: no entries (its headings would need every
    // page read).
    let book = akkhor::open(path("fixtures/small.pdf")).unwrap();
    assert!(outline(&book).is_empty());

    let book = akkhor::open(path("corpus/formats/manga.cbz")).unwrap();
    let entries = outline(&book);
    assert_eq!(titles(&entries), ["প্রথম পর্ব", "Part Two"]);
    assert_eq!(entries[1].locator, Locator::Page { page: 1, offset: 0 });
    assert!((entries[1].progress - 1.0 / 3.0).abs() < 1e-9);
    check_progress(&book, &entries, "manga.cbz");
    // A comic without ComicInfo has none.
    let book = akkhor::open(path("corpus/formats/mixed.cbz")).unwrap();
    assert!(outline(&book).is_empty());
}

/// A stored (uncompressed) zip, written by hand.
fn zip(files: &[(&str, &str)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, body) in files {
        let off = out.len() as u32;
        let len = (body.len() as u32).to_le_bytes();
        out.extend_from_slice(b"PK\x03\x04\x14\0\0\0\0\0\0\0\0\0\0\0\0\0");
        out.extend_from_slice(&len);
        out.extend_from_slice(&len);
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(body.as_bytes());
        central.extend_from_slice(b"PK\x01\x02\x14\0\x14\0\0\0\0\0\0\0\0\0\0\0\0\0");
        central.extend_from_slice(&len);
        central.extend_from_slice(&len);
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        central.extend_from_slice(&[0; 12]);
        central.extend_from_slice(&off.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let cd = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(b"PK\x05\x06\0\0\0\0");
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out
}

/// An EPUB of two chapters; `nav` is the nav document's body, or none.
fn epub(nav: Option<&str>) -> Book {
    let container = r#"<container><rootfiles><rootfile full-path="OEBPS/content.opf"/></rootfiles></container>"#;
    let nav_item = if nav.is_some() {
        r#"<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>"#
    } else {
        ""
    };
    let opf = format!(
        r#"<package version="3.0"><metadata><dc:title>বই</dc:title></metadata>
        <manifest>{nav_item}
        <item id="c1" href="Text/one.xhtml" media-type="application/xhtml+xml"/>
        <item id="c2" href="Text/two.xhtml" media-type="application/xhtml+xml"/>
        <item id="x" href="Text/extra.xhtml" media-type="application/xhtml+xml"/></manifest>
        <spine><itemref idref="c1"/><itemref idref="c2"/></spine></package>"#
    );
    let one = r#"<html><body><h1>Part One</h1><p>Words before.</p>
        <h2 id="s1">The First Section</h2><p>Some text here.</p>
        <h2>The Second Section</h2><p>More text.</p></body></html>"#;
    let two = r#"<html><body><h1>Part Two</h1><p>Opening words.</p>
        <p id="deep">A place deep in the chapter.</p><h3>Small</h3></body></html>"#;
    let nav_doc = format!("<html><body>{}</body></html>", nav.unwrap_or(""));
    let bytes = zip(&[
        ("mimetype", "application/epub+zip"),
        ("META-INF/container.xml", container),
        ("OEBPS/content.opf", &opf),
        ("OEBPS/nav.xhtml", &nav_doc),
        ("OEBPS/Text/one.xhtml", one),
        ("OEBPS/Text/two.xhtml", two),
        (
            "OEBPS/Text/extra.xhtml",
            "<html><body><p>x</p></body></html>",
        ),
    ]);
    akkhor::open_source(Source::from_vec(bytes), Some("t.epub")).unwrap()
}

#[test]
fn epub_entries_find_their_place_in_a_chapter() {
    let book = epub(Some(
        r#"<nav epub:type="toc"><ol>
        <li><a href="Text/one.xhtml">Part One</a><ol>
            <li><a href="Text/one.xhtml#s1">The First Section</a></li>
            <li><a href="Text/one.xhtml">The  second section</a></li>
        </ol></li>
        <li><a href="Text/extra.xhtml">Not in the spine</a></li>
        <li><a href="Text/two.xhtml">Part Two</a><ol>
            <li><a href="Text/two.xhtml#deep">Deep</a></li>
            <li><a href="Text/two.xhtml#missing">Missing id</a></li>
        </ol></li>
        </ol></nav>"#,
    ));
    let entries = outline(&book);
    let at = |e: &OutlineEntry| match e.locator {
        Locator::Flow {
            chapter,
            block,
            offset,
        } => (chapter, block, offset),
        _ => unreachable!(),
    };
    assert_eq!(
        entries
            .iter()
            .map(|e| (e.title.as_str(), e.level, at(e)))
            .collect::<Vec<_>>(),
        [
            ("Part One", 0, (0, 0, 0)),
            // By its id.
            ("The First Section", 1, (0, 2, 0)),
            // No id, the same file as the entry before: by its title.
            ("The second section", 1, (0, 4, 0)),
            ("Part Two", 0, (1, 0, 0)),
            ("Deep", 1, (1, 2, 0)),
            // An id the chapter lacks: the chapter's start.
            ("Missing id", 1, (1, 0, 0)),
        ]
    );
    assert!(entries[1].progress > 0.0 && entries[2].progress > entries[1].progress);
    let mut r = Reading::new(&book);
    for e in &entries {
        let p = r.progress(&book, e.locator).unwrap();
        assert!((p - e.progress).abs() < 1e-9, "{e:?} vs {p}");
    }
}

#[test]
fn books_without_contents_get_their_headings() {
    // No nav, no NCX: h1 and h2 headings, h3 left out.
    let book = epub(None);
    let entries = outline(&book);
    assert_eq!(
        entries
            .iter()
            .map(|e| (e.title.as_str(), e.level))
            .collect::<Vec<_>>(),
        [
            ("Part One", 0),
            ("The First Section", 1),
            ("The Second Section", 1),
            ("Part Two", 0),
        ]
    );
    check_progress(&book, &entries, "headings");
    // A nav with no entries counts as none.
    assert_eq!(
        outline(&epub(Some("<nav epub:type=\"toc\"><ol></ol></nav>"))).len(),
        4
    );
    // A text file has no headings.
    let book = akkhor::open(path("corpus/books/bn-book.txt")).unwrap();
    assert!(outline(&book).is_empty());
}

#[test]
fn kindle_entries_land_on_their_headings() {
    for file in [
        "en.kf7.mobi",
        "en.azw3",
        "bn.kf7.mobi",
        "bn.azw3",
        "hi.both.mobi",
    ] {
        let path = format!(
            "{}/../../tests/corpus/formats/{file}",
            env!("CARGO_MANIFEST_DIR")
        );
        let book = akkhor::open(&path).unwrap();
        let mut r = Reading::new(&book);
        let entries = r.outline(&book).unwrap();
        assert!(entries.len() >= 3, "{file}: {entries:?}");
        let mut on_title = 0;
        for e in &entries {
            let akkhor::Locator::Flow {
                chapter,
                block,
                offset,
            } = e.locator
            else {
                panic!("{file}")
            };
            let doc = &r.chapter(&book, chapter).unwrap().document;
            let text = doc
                .blocks
                .get(block)
                .map_or("", |b| &b.text[offset.min(b.text.len())..]);
            if text.trim().starts_with(e.title.trim()) {
                on_title += 1;
            }
        }
        // Every chapter entry sits on its heading (a notes entry may not
        // have one).
        assert!(
            on_title + 1 >= entries.len(),
            "{file}: {on_title} of {}: {entries:?}",
            entries.len()
        );
    }
}
