//! Phase 6b.6 and 6b.8: a look at a file without opening it (protected,
//! unsupported and damaged files included), fingerprints, and finding a
//! stored quote again.

use akkhor::peek::{Peek, peek, peek_cover, peek_cover_path, peek_source};
use akkhor::quote::find_quote;
use akkhor::{Book, ErrorKind, Locator, Reading, Source};

fn path(rel: &str) -> String {
    format!("{}/../../tests/{rel}", env!("CARGO_MANIFEST_DIR"))
}

fn look(rel: &str) -> Peek {
    peek(path(rel)).unwrap()
}

fn bytes(b: &[u8], name: &str) -> Peek {
    peek_source(Source::from_vec(b.to_vec()), Some(name))
}

#[test]
fn readable_books_say_what_info_says() {
    for rel in [
        "corpus/formats/src/en.epub",
        "corpus/formats/bn.azw3",
        "corpus/formats/hi.kf7.mobi",
        "corpus/formats/bn.both.mobi",
        "corpus/formats/rich.bn.fb2",
        "corpus/formats/rich.bn.fb2.zip",
        "corpus/formats/manga.cbz",
        "corpus/books/pdf/bn.chrome.two.pdf",
        "corpus/password/owner-only.pdf",
        "fixtures/indic-sample.epub",
        "corpus/bn.txt",
    ] {
        let p = look(rel);
        let info = akkhor::open(path(rel)).unwrap().info();
        assert_eq!(p.error, ErrorKind::None, "{rel}");
        assert!(p.supported && !p.protected && !p.password, "{rel}");
        if p.format == Some("pdf") {
            // Only the info dictionary is read, not the first page, where
            // info finds a title the PDF does not give.
            assert!(p.title.is_none() || p.title == info.title, "{rel}");
        } else {
            assert_eq!(p.title, info.title, "{rel}");
        }
        assert_eq!(p.authors, info.authors, "{rel}");
        assert_eq!(p.has_cover, info.has_cover, "{rel}");
        if !info.language_guessed {
            assert_eq!(p.language, info.language, "{rel}");
        }
        let json = p.to_json();
        assert!(json.contains("\"error\":0"), "{json}");
    }
    let p = look("corpus/formats/src/en.epub");
    assert_eq!(
        p.to_json(),
        r#"{"format":"epub","supported":true,"protected":false,"password":false,"title":"The River Village","authors":["Akkhor Test"],"language":"en","has_cover":true,"error":0}"#
    );
    assert_eq!(look("corpus/bn.txt").format, Some("txt"));
    assert_eq!(look("corpus/bn.txt").language.as_deref(), Some("bn"));
}

#[test]
fn protected_books_still_show_title_and_cover() {
    let plain = look("corpus/formats/src/en.epub");
    let p = look("corpus/peek/adobe-drm.epub");
    assert!(p.protected && p.supported && !p.password);
    assert_eq!(p.error, ErrorKind::Protected);
    assert_eq!(p.title.as_deref(), Some("The River Village"));
    assert_eq!(p.authors, plain.authors);
    assert_eq!(p.language.as_deref(), Some("en"));
    assert!(p.has_cover, "the cover is not encrypted");
    let cover = peek_cover_path(path("corpus/peek/adobe-drm.epub"), 100, 160)
        .unwrap()
        .unwrap();
    assert!(cover.width <= 100 && cover.height <= 160 && cover.width > 10);
    assert!(matches!(
        akkhor::open(path("corpus/peek/adobe-drm.epub")),
        Err(akkhor::Error::Protected)
    ));

    let p = look("corpus/peek/drm-cover.epub");
    assert!(
        p.protected && !p.has_cover,
        "an encrypted cover is not drawn"
    );
    assert_eq!(p.title.as_deref(), Some("The River Village"));
    assert!(
        peek_cover_path(path("corpus/peek/drm-cover.epub"), 100, 160)
            .unwrap()
            .is_none()
    );

    // Obfuscated fonts are not DRM.
    let p = look("corpus/peek/fonts-only.epub");
    assert_eq!(p.error, ErrorKind::None);
    assert!(akkhor::open(path("corpus/peek/fonts-only.epub")).is_ok());

    for (rel, plain) in [
        ("corpus/peek/drm.azw3", "corpus/formats/en.azw3"),
        ("corpus/peek/drm.kf7.mobi", "corpus/formats/en.kf7.mobi"),
    ] {
        let p = look(rel);
        assert!(p.protected && p.supported, "{rel}");
        assert_eq!(p.error, ErrorKind::Protected, "{rel}");
        assert_eq!(p.format, Some("mobi"));
        assert_eq!(p.title, look(plain).title, "{rel}");
        assert!(p.title.is_some() && p.has_cover, "{rel}");
        let cover = peek_cover_path(path(rel), 200, 300).unwrap().unwrap();
        let plain_cover = akkhor::open(path(plain)).unwrap().cover(200, 300).unwrap();
        assert_eq!(cover, plain_cover, "{rel}: the cover record is the same");
        assert!(matches!(
            akkhor::open(path(rel)),
            Err(akkhor::Error::Protected)
        ));
    }
}

#[test]
fn passwords_damage_and_unknown_files_are_reported() {
    for rel in [
        "corpus/password/user-aes256.pdf",
        "corpus/password/user-rc4.pdf",
    ] {
        let p = look(rel);
        assert!(p.password && !p.protected && p.supported, "{rel}");
        assert_eq!(p.error, ErrorKind::PasswordNeeded, "{rel}");
        assert_eq!(p.format, Some("pdf"));
        assert!(p.title.is_none(), "its info is encrypted");
        // The cover needs the password too.
        assert!(peek_cover_path(path(rel), 100, 100).unwrap().is_none());
    }
    for (rel, format) in [
        ("corpus/peek/damaged.epub", "epub"),
        ("corpus/peek/no-package.epub", "epub"),
        ("corpus/peek/damaged.mobi", "mobi"),
    ] {
        let p = look(rel);
        assert_eq!(p.error, ErrorKind::Damaged, "{rel}");
        assert_eq!(p.format, Some(format), "{rel}");
        assert!(p.supported && !p.protected && !p.has_cover, "{rel}");
        assert!(p.to_json().ends_with("\"error\":1}"));
    }
    let p = bytes(b"\x00\x01\x02\x03 binary", "x.bin");
    assert_eq!((p.format, p.error), (None, ErrorKind::UnknownFormat));
    assert!(p.to_json().starts_with("{\"format\":null,"));
    assert!(!p.supported);
    // An empty file named as a book is a damaged book, not an unknown one.
    for name in ["empty.epub", "cut.pdf", "x.fb2.zip"] {
        let p = bytes(b"", name);
        assert_eq!(p.error, ErrorKind::Damaged, "{name}");
    }
    assert!(peek(path("no/such/book.epub")).is_err());
    // Hostile files found by fuzzing: an answer, never a panic.
    for f in std::fs::read_dir(path("corpus/fuzz")).unwrap().flatten() {
        let p = peek(f.path()).unwrap();
        let _ = p.to_json();
    }
}

#[test]
fn unsupported_containers_by_their_bytes_or_name() {
    let cases: [(&[u8], &str, &str, bool); 7] = [
        (b"\xeaDRMION\xee\x00\x00\x00", "a.azw", "kfx", true),
        (b"CONT\x02\x00\x08\x00\x00\x00", "a.azw", "kfx", false),
        (b"TPZ0\x00\x00\x00", "a.azw", "topaz", false),
        (b"Rar!\x1a\x07\x00 comic", "a.cbz", "cbr", false),
        (b"7z\xbc\xaf\x27\x1c comic", "a.cbz", "cb7", false),
        (b"some text, not KFX at all", "book.kfx", "kfx", false),
        (b"some text", "comic.cb7", "cb7", false),
    ];
    for (b, name, format, drm) in cases {
        let p = bytes(b, name);
        assert_eq!(p.format, Some(format), "{name}");
        assert!(!p.supported, "{name}");
        assert_eq!(p.protected, drm, "{name}");
        assert_eq!(p.error, ErrorKind::Unsupported, "{name}");
        let opened = akkhor::open_source(Source::from_vec(b.to_vec()), Some(name));
        assert!(
            matches!(opened, Err(akkhor::Error::Unsupported(_))),
            "{name}"
        );
    }
    // A comic named .cbr that is really a zip opens as a comic.
    let zip = std::fs::read(path("corpus/formats/manga.cbz")).unwrap();
    let p = bytes(&zip, "manga.cbr");
    assert_eq!((p.format, p.error), (Some("cbz"), ErrorKind::None));
    assert!(peek_cover(Source::from_vec(zip), Some("manga.cbr"), 50, 50).is_some());
}

#[test]
fn fingerprints_name_the_content() {
    use akkhor::fingerprint::{of_bytes, of_file, of_path, to_hex};
    let dir = std::env::temp_dir().join(format!("akkhor-fp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut seen = std::collections::HashSet::new();
    for rel in [
        "corpus/formats/src/en.epub",
        "corpus/formats/en.azw3",
        "corpus/books/pdf/bn.chrome.two.pdf",
        "fixtures/indic.pdf",
        "corpus/peek/drm.azw3",
        "corpus/password/user-aes256.pdf",
    ] {
        let data = std::fs::read(path(rel)).unwrap();
        let f = of_path(path(rel)).unwrap();
        assert_eq!(f, of_bytes(&data), "{rel}");
        let hex = to_hex(f);
        assert!(hex.len() == 16 && hex.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')));
        assert!(seen.insert(f), "{rel}: two files, one fingerprint");
        // A moved copy has the same fingerprint; a changed one does not.
        let copy = dir.join("moved.bin");
        std::fs::write(&copy, &data).unwrap();
        assert_eq!(of_path(&copy).unwrap(), f, "{rel}");
        let mut changed = data.clone();
        let last = changed.len() - 1;
        changed[last] ^= 1;
        assert_ne!(of_bytes(&changed), f, "{rel}");
    }
    // A big file: two reads, the file's position left alone, well under a
    // millisecond (checked loosely: debug build, shared machine).
    let big = dir.join("big.bin");
    let data: Vec<u8> = (0..8_000_000u32)
        .map(|i| i.wrapping_mul(2_654_435_761) as u8)
        .collect();
    std::fs::write(&big, &data).unwrap();
    let mut file = std::fs::File::open(&big).unwrap();
    use std::io::{Seek, SeekFrom};
    file.seek(SeekFrom::Start(1234)).unwrap();
    let start = std::time::Instant::now();
    let f = of_file(&file).unwrap();
    let took = start.elapsed();
    assert_eq!(f, of_bytes(&data));
    assert_eq!(file.stream_position().unwrap(), 1234);
    assert!(took.as_millis() < 50, "{took:?}");
    std::fs::remove_dir_all(&dir).ok();
}

/// The book's text from `q.start` to `q.end`.
fn text_of(book: &Book, r: &mut Reading, q: akkhor::quote::QuoteRange) -> String {
    r.text_between(book, q.start, q.end).unwrap()
}

#[test]
fn quotes_are_found_by_their_context() {
    let text = "আমি বাংলায় গান গাই।\n\nতুমি বাংলায় কথা বলো।\n\nসে কোথায় যায়?";
    let book =
        akkhor::open_source(Source::from_vec(text.as_bytes().to_vec()), Some("a.txt")).unwrap();
    let mut r = Reading::new(&book);
    let mut find = |q: &str, b: &str, a: &str| find_quote(&book, &mut r, q, b, a).unwrap();
    // Twice in the book: no context, no answer.
    assert_eq!(find("বাংলায়", "", ""), None);
    let first = find("বাংলায়", "আমি ", " গান").unwrap();
    let second = find("বাংলায়", "তুমি ", "").unwrap();
    assert!(matches!(first.start, Locator::Flow { block: 0, .. }));
    assert!(matches!(second.start, Locator::Flow { block: 1, .. }));
    // Context matching neither: a tie.
    assert_eq!(find("বাংলায়", "ঘর ", " জল"), None);
    // Unique: found whatever its context says (the book changed around it).
    let q = find("গান গাই", "অন্য কিছু", "").unwrap();
    assert_eq!(
        q.to_json(),
        r#"{"start":"akkhor:1/c0/b0/o32","end":"akkhor:1/c0/b0/o51"}"#
    );
    // Folded spellings: ো split in two, a different run of spaces.
    assert!(find("সে  ক\u{09C7}\u{09BE}থায়", "", "").is_some());
    // Across paragraphs: the stored line break is the block break.
    let across = find("গান গাই।\nতুমি", "", "").unwrap();
    assert!(matches!(across.start, Locator::Flow { block: 0, .. }));
    assert!(matches!(
        across.end,
        Locator::Flow {
            block: 1,
            offset: 12,
            ..
        }
    ));
    assert_eq!(find("নেই এমন কথা", "", ""), None);
    assert_eq!(find("   ", "", ""), None);
    assert_eq!(text_of(&book, &mut r, second), "বাংলায়");
    assert_eq!(text_of(&book, &mut r, across), "গান গাই।\nতুমি");
}

#[test]
fn quotes_in_books_long_chapters_and_pdfs() {
    // An EPUB: a phrase taken from its text comes back to the same place.
    let book = akkhor::open(path("corpus/formats/src/bn.epub")).unwrap();
    let mut r = Reading::new(&book);
    let block = r.chapter(&book, 1).unwrap().document.blocks[1].text.clone();
    let words: Vec<&str> = block.split_whitespace().collect();
    let quote = words[1..5].join(" ");
    let q = find_quote(&book, &mut r, &quote, words[0], words[5])
        .unwrap()
        .unwrap();
    assert!(
        matches!(
            q.start,
            Locator::Flow {
                chapter: 1,
                block: 1,
                ..
            }
        ),
        "{q:?}"
    );
    assert_eq!(text_of(&book, &mut r, q), quote);

    // A long chapter read in parts: places stay in book chapter terms.
    let line = "নদীর ধারে একটি গ্রাম। ";
    let mut long = line.repeat(20_000);
    long.push_str("শেষের কথা এখানে।");
    let book = akkhor::open_source(Source::from_vec(long.into_bytes()), Some("long.txt")).unwrap();
    let mut r = Reading::new(&book);
    assert!(r.unit_count() > 1);
    let q = find_quote(&book, &mut r, "শেষের কথা", "", "")
        .unwrap()
        .unwrap();
    assert!(matches!(q.start, Locator::Flow { chapter: 0, .. }));
    assert_eq!(r.unit_of(&book, q.start).unwrap(), r.unit_count() - 1);

    // A PDF: page places in the page's text.
    let book = akkhor::open(path("corpus/books/pdf/bn.chrome.two.pdf")).unwrap();
    let mut r = Reading::new(&book);
    let Book::Pdf(pdf) = &book else {
        unreachable!()
    };
    let page = pdf.page_text(1).unwrap().text;
    let words: Vec<&str> = page.split_whitespace().collect();
    let quote = words[3..7].join(" ");
    let q = find_quote(&book, &mut r, &quote, &words[..3].join(" "), words[7])
        .unwrap()
        .unwrap();
    assert!(matches!(q.start, Locator::Page { page: 1, .. }), "{q:?}");
    let found = text_of(&book, &mut r, q);
    assert_eq!(
        found.split_whitespace().collect::<Vec<_>>(),
        quote.split_whitespace().collect::<Vec<_>>()
    );

    // Comics have no text.
    let comic = akkhor::open(path("corpus/formats/manga.cbz")).unwrap();
    let mut r = Reading::new(&comic);
    assert_eq!(
        find_quote(&comic, &mut r, "anything", "", "").unwrap(),
        None
    );
}
