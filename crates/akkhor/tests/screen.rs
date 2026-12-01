//! What a screen shows (Phase 6b.3 and 6b.4): the pictures on it, drawn
//! full size, and its paragraphs for TalkBack, in book-chapter places.

use akkhor::flow::image::{decode, resize};
use akkhor::flow::{BlockKind, FontSet, GlyphCache, LayoutOptions, Page, paginate_with_images};
use akkhor::parts::Part;
use akkhor::screen::{ParagraphKind, paragraphs_on_screen, pictures_on_screen, render_picture};
use akkhor::{Book, Locator, Reading, Source, Theme};

fn path(rel: &str) -> String {
    format!("{}/../../tests/{rel}", env!("CARGO_MANIFEST_DIR"))
}

fn opts(width: f32, height: f32) -> LayoutOptions {
    LayoutOptions {
        width,
        height,
        font_size: 40.0,
        ..Default::default()
    }
}

/// Premultiplies straight RGBA, as pictures are handed to the app.
fn premultiplied(rgba: &[u8]) -> Vec<u8> {
    rgba.chunks(4)
        .flat_map(|p| {
            let a = u16::from(p[3]);
            let m = |c: u8| ((u16::from(c) * a + 127) / 255) as u8;
            [m(p[0]), m(p[1]), m(p[2]), p[3]]
        })
        .collect()
}

#[test]
fn an_epub_picture_is_found_where_it_is_drawn_and_drawn_full_size() {
    let book = akkhor::open(path("fixtures/indic-sample.epub")).unwrap();
    let mut r = Reading::new(&book);
    let fonts = FontSet::bundled();
    // Chapter 3 (index 2) has a 600 x 300 picture.
    let unit = r.unit_index(2, 0).unwrap();
    let part = r.part(&book, unit).unwrap();
    let images = book.flow().unwrap().images(2).unwrap();
    let o = opts(720.0, 1000.0);
    let pages = paginate_with_images(&part.doc, &o, &fonts, Some(images.as_ref()));
    let (screen, pics) = pages
        .iter()
        .enumerate()
        .map(|(i, p)| (i, pictures_on_screen(&part, p, Some(images.as_ref()))))
        .find(|(_, p)| !p.is_empty())
        .expect("a screen with the picture");
    assert_eq!(pics.len(), 1);
    let pic = &pics[0];
    let block = &part.doc.blocks[pic.id];
    assert_eq!(block.kind, BlockKind::Image);
    assert_eq!((pic.width_px, pic.height_px), (600, 300));
    assert!(!pic.table);
    let placed = &pages[screen].images[0];
    assert_eq!(
        pic.rect,
        [
            placed.x,
            placed.y,
            placed.x + placed.width,
            placed.y + placed.height
        ]
    );
    let json = pic.to_json();
    assert!(json.contains("\"width_px\":600") && json.contains("\"kind\":\"image\""));

    // The box holds the drawn picture: its middle is not the page colour.
    let (w, h) = (o.width as u32, o.height as u32);
    let mut out = vec![0u8; (w * h * 4) as usize];
    let mut cache = GlyphCache::default();
    akkhor::flow::render_page(
        &pages[screen],
        &fonts,
        Some(images.as_ref()),
        &mut cache,
        &Theme::PAPER,
        w,
        h,
        &mut out,
    )
    .unwrap();
    let mid = |x: f32, y: f32| {
        let i = ((y as u32 * w + x as u32) * 4) as usize;
        [out[i], out[i + 1], out[i + 2]]
    };
    let bg = [
        Theme::PAPER.background.r,
        Theme::PAPER.background.g,
        Theme::PAPER.background.b,
    ];
    let [l, t, r_, b] = pic.rect;
    assert_ne!(mid((l + r_) / 2.0, (t + b) / 2.0), bg);

    // Drawn at its own size, it is its source; in a bigger box of another
    // shape, it keeps its shape at the top left.
    let src = decode(&images.bytes(&pic.src).unwrap()).unwrap();
    let own = render_picture(images.as_ref(), &pic.src, 600, 300).unwrap();
    assert_eq!((own.width, own.height), (600, 300));
    assert_eq!(own.rgba, premultiplied(&resize(&src, 600, 300)));
    let tall = render_picture(images.as_ref(), &pic.src, 1200, 1200).unwrap();
    assert_eq!((tall.width, tall.height), (1200, 600));
    assert_eq!(tall.rgba.len(), 1200 * 1200 * 4);
    assert!(tall.rgba[1200 * 700 * 4..].iter().all(|&v| v == 0));
    assert!(render_picture(images.as_ref(), "no/such.png", 10, 10).is_none());
}

#[test]
fn a_wide_pdf_table_is_a_picture_drawn_sharp_when_zoomed() {
    let book = akkhor::open(path("corpus/tables/pdf/bn.chrome.pdf")).unwrap();
    let Book::Pdf(pdf) = &book else {
        unreachable!()
    };
    let r = Reading::new(&book);
    let chapter = 0;
    let reflow = pdf.reflow(r.chapter_pages(chapter).unwrap()).unwrap();
    let doc = reflow.document.clone();
    let n = doc.blocks.len();
    let part = Part {
        start: Default::default(),
        end: akkhor::flow::Position::new(n - 1, doc.blocks[n - 1].text.len()),
        doc,
    };
    let images = pdf.reflow_images();
    let fonts = FontSet::bundled();
    let pages = paginate_with_images(&part.doc, &opts(720.0, 1000.0), &fonts, Some(&images));
    let pic = pages
        .iter()
        .flat_map(|p| pictures_on_screen(&part, p, Some(&images)))
        .find(|p| p.table)
        .expect("the wide table");
    assert!(pic.to_json().contains("\"kind\":\"table\""));
    // Its alt text is the table's cells.
    assert!(pic.alt.contains("গণিত"), "{}", pic.alt);
    let (page, rect) = akkhor::pdf::reflow::parse_image_source(&pic.src).unwrap();
    // Its own size is two pixels a point.
    assert_eq!(pic.width_px, (rect.width() * 2.0).round() as u32);
    assert_eq!(pic.height_px, (rect.height() * 2.0).round() as u32);

    // Zoomed to 3x, it is drawn from the page at 6 pixels a point, not
    // blown up from a smaller picture.
    let (w3, h3) = (pic.width_px * 3, pic.height_px * 3);
    let big = render_picture(&images, &pic.src, w3, h3).unwrap();
    assert_eq!((big.width, big.height), (w3, h3));
    let small = render_picture(&images, &pic.src, pic.width_px, pic.height_px).unwrap();
    let blown = resize(
        &akkhor::flow::image::DecodedImage {
            width: small.width,
            height: small.height,
            rgba: small.rgba.clone(),
        },
        w3,
        h3,
    );
    // Sharpness: blurred edges (partly covered, grey pixels) take three
    // times the room in a picture blown up from 2x as in one drawn at 6x.
    let grey = |rgba: &[u8]| -> usize {
        rgba.chunks(4)
            .filter(|p| (48..208).contains(&p[1]) && p[3] > 0)
            .count()
    };
    let (g_big, g_blown) = (grey(&big.rgba), grey(&blown));
    assert!(
        g_big * 10 < g_blown * 7,
        "the 3x picture should be sharper: {g_big} grey pixels vs {g_blown}"
    );
    let _ = page;
}

/// Every block of a chapter is told once per screen it is on, and the
/// pieces join into the whole block.
fn paragraphs_cover_the_chapter(book: &Book, chapter: usize, o: &LayoutOptions) -> usize {
    let mut r = Reading::new(book);
    let fonts = FontSet::bundled();
    let images = book.flow().unwrap().images(chapter);
    let whole = r.chapter(book, chapter).unwrap().document.clone();
    let mut pieces: Vec<(Locator, Locator, String, ParagraphKind)> = Vec::new();
    let mut screens = 0;
    let first = r.unit_index(chapter, 0).unwrap();
    let parts = r.unit(first).unwrap().parts;
    for u in first..first + parts {
        let part = r.part(book, u).unwrap();
        let pages: Vec<Page> = paginate_with_images(&part.doc, o, &fonts, images.as_deref());
        for page in &pages {
            screens += 1;
            let paras = paragraphs_on_screen(chapter, &part, page);
            assert!(!paras.is_empty() || page.is_empty());
            for p in &paras {
                // The box holds the screen's lines of that paragraph.
                let [l, t, rt, b] = p.rect;
                assert!(l < rt && t < b, "{:?}", p.rect);
                assert!(p.start <= p.end);
                assert!(p.to_json().starts_with("{\"start\":\"akkhor:1/c"));
                pieces.push((p.start, p.end, p.text.clone(), p.kind));
            }
            // Reading order.
            assert!(paras.windows(2).all(|w| w[0].start < w[1].start));
        }
    }
    // Pieces of one block follow each other without a gap.
    for (i, b) in whole.blocks.iter().enumerate() {
        let mine: Vec<_> = pieces
            .iter()
            .filter(|p| matches!(p.0, Locator::Flow { block, .. } if block == i))
            .collect();
        if b.kind == BlockKind::Image {
            // A picture the layout could size is one piece: its alt text.
            for p in &mine {
                assert_eq!(p.3, ParagraphKind::Picture);
                assert_eq!(p.2, b.text.split_whitespace().collect::<Vec<_>>().join(" "));
            }
            continue;
        }
        if b.text.trim().is_empty() {
            continue;
        }
        assert!(!mine.is_empty(), "block {i} is on no screen");
        let off = |l: &Locator| match *l {
            Locator::Flow { offset, .. } => offset,
            _ => unreachable!(),
        };
        assert_eq!(off(&mine[0].0), 0, "block {i} starts on a screen");
        assert_eq!(off(&mine[mine.len() - 1].1), b.text.len(), "block {i}");
        for w in mine.windows(2) {
            assert_eq!(off(&w[0].1), off(&w[1].0), "block {i} pieces join");
        }
        // Each piece's text is its range of the block (a long word may
        // be cut at a syllable between screens).
        for p in &mine {
            assert_eq!(p.2, b.text[off(&p.0)..off(&p.1)].trim(), "block {i}");
        }
        let kind = match b.kind {
            BlockKind::Heading(l) => ParagraphKind::Heading(l),
            BlockKind::Quote => ParagraphKind::Quote,
            BlockKind::ListItem => ParagraphKind::List,
            _ => ParagraphKind::Paragraph,
        };
        assert!(mine.iter().all(|p| p.3 == kind), "block {i}");
    }
    screens
}

#[test]
fn paragraphs_on_screens_join_into_their_blocks() {
    let book = akkhor::open(path("fixtures/indic-sample.epub")).unwrap();
    for chapter in 0..3 {
        // Short screens cut paragraphs.
        let screens = paragraphs_cover_the_chapter(&book, chapter, &opts(600.0, 500.0));
        assert!(screens > 1, "chapter {chapter}: {screens} screens");
    }
    // The first screen opens with the heading, level 1 or 2.
    let mut r = Reading::new(&book);
    let part = r.part(&book, 0).unwrap();
    let pages = paginate_with_images(&part.doc, &opts(600.0, 500.0), &FontSet::bundled(), None);
    let first = &paragraphs_on_screen(0, &part, &pages[0])[0];
    assert!(
        matches!(first.kind, ParagraphKind::Heading(1 | 2)),
        "{first:?}"
    );
    assert!(first.text.starts_with("প্রথম অধ্যায়"));
    let json = first.to_json();
    assert!(json.contains("\"kind\":\"heading\"") && json.contains("\"level\":"));
    // The text of a piece is the text between its places.
    for p in paragraphs_on_screen(0, &part, &pages[1]) {
        let t = r.text_between(&book, p.start, p.end).unwrap();
        assert_eq!(t.trim(), p.text);
    }
}

#[test]
fn paragraphs_of_a_part_are_chapter_places() {
    // A long text file is laid out in parts; places still name the chapter.
    let para = "আমার সোনার বাংলা, আমি তোমায় ভালোবাসি। The quick brown fox jumps.\n\n";
    let text = para.repeat(2500);
    let book = akkhor::open_source(Source::from_vec(text.into_bytes()), Some("long.txt")).unwrap();
    let mut r = Reading::new(&book);
    assert!(r.unit_count() > 2);
    let part = r.part(&book, 2).unwrap();
    assert!(part.start.block > 0);
    let pages = paginate_with_images(&part.doc, &opts(720.0, 900.0), &FontSet::bundled(), None);
    let paras = paragraphs_on_screen(0, &part, &pages[0]);
    let Locator::Flow { block, offset, .. } = paras[0].start else {
        unreachable!()
    };
    assert_eq!(
        akkhor::flow::Position::new(block, offset),
        part.to_chapter(akkhor::flow::Position::new(0, 0))
    );
    for p in &paras {
        assert_eq!(
            r.text_between(&book, p.start, p.end).unwrap().trim(),
            p.text
        );
    }
    assert!(paragraphs_cover_the_chapter(&book, 0, &opts(720.0, 900.0)) > 10);
}
