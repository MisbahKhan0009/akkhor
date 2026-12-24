//! Akkhor in a web page: the smallest C interface the site's demo needs.
//! One book at a time, one thread. JavaScript writes a request into `IN`,
//! calls a function, and reads the answer (JSON) from `OUT` and pixels
//! from `PIX`. A Rust panic traps; the page then loads a fresh copy.

use std::cell::RefCell;
use std::ops::Range;

use akkhor::flow::{
    Document, FontSet, GlyphCache, ImageProvider, LayoutOptions, Page, Position, find_all,
    render_page, script::syllables, selection_rects,
};
use akkhor::{Book, Source, Theme, json};

const MAX_SCREENS: usize = 4000;

#[derive(Default)]
struct State {
    input: Vec<u8>,
    out: Vec<u8>,
    pix: Vec<u8>,
    book: Option<Book>,
    fonts: Option<FontSet>,
    cache: GlyphCache,
    laid: Option<Laid>,
    /// What `page` drew last, for taps and marks.
    shown: Option<Shown>,
}

struct Laid {
    key: (usize, u32, u32, u32, bool),
    doc: Document,
    pages: Vec<Page>,
}

enum Shown {
    Flow { screen: usize },
    Pdf { page: usize, scale: f32 },
    Picture,
}

thread_local!(static S: RefCell<State> = RefCell::default());

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    S.with(|s| f(&mut s.borrow_mut()))
}

#[unsafe(no_mangle)]
pub extern "C" fn input(n: usize) -> *mut u8 {
    with(|s| {
        s.input = vec![0; n];
        s.input.as_mut_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn out_ptr() -> *const u8 {
    with(|s| s.out.as_ptr())
}
#[unsafe(no_mangle)]
pub extern "C" fn out_len() -> usize {
    with(|s| s.out.len())
}
#[unsafe(no_mangle)]
pub extern "C" fn pix_ptr() -> *const u8 {
    with(|s| s.pix.as_ptr())
}

fn text_in(s: &State) -> String {
    String::from_utf8_lossy(&s.input).into_owned()
}

fn theme(t: u32) -> Theme {
    match t {
        1 => Theme::SEPIA,
        2 => Theme::DUSK,
        3 => Theme::NIGHT,
        4 => Theme::ORIGINAL,
        _ => Theme::PAPER,
    }
}

/// `IN` = file name, then the file. Answers with the book's card, or an error.
#[unsafe(no_mangle)]
pub extern "C" fn open(name_len: usize) -> u32 {
    with(|s| {
        let mut data = std::mem::take(&mut s.input);
        let body = data.split_off(name_len.min(data.len()));
        let name = String::from_utf8_lossy(&data).into_owned();
        s.book = None;
        s.laid = None;
        s.shown = None;
        s.cache = GlyphCache::default();
        match akkhor::open_source(Source::from_vec(body), Some(&name)) {
            Ok(book) => {
                let (units, chapters) = match &book {
                    Book::Pdf(p) => (p.page_count(), p.reflow_chapters().len()),
                    Book::Cbz(c) => (c.page_count(), 0),
                    b => (b.flow().map_or(0, |f| f.chapter_count()), 0),
                };
                let info = book.info().to_json();
                s.out = format!(
                    "{{\"units\":{units},\"chapters\":{chapters},\"paged\":{},\"info\":{info}}}",
                    book.is_paged()
                )
                .into_bytes();
                s.book = Some(book);
                1
            }
            Err(e) => {
                s.out = format!("{{\"error\":{}}}", json::string(&e.to_string())).into_bytes();
                0
            }
        }
    })
}

/// Draws one screen into `PIX`. For a PDF, `reflow` lays its text out like an
/// ebook chapter; otherwise the page is fitted into the width and height.
#[unsafe(no_mangle)]
pub extern "C" fn page(unit: usize, screen: usize, w: u32, h: u32, th: u32, font: u32, reflow: u32) -> u32 {
    with(|s| {
        let State { book, fonts, cache, laid, shown, pix, out, .. } = s;
        let Some(book) = book.as_ref() else { return 0 };
        let theme = theme(th);
        let fail = |out: &mut Vec<u8>, e: String| {
            *out = format!("{{\"error\":{}}}", json::string(&e)).into_bytes();
            0
        };
        match book {
            Book::Pdf(p) if reflow == 0 => {
                let (pw, ph) = match p.page_size(unit) {
                    Ok(v) => v,
                    Err(e) => return fail(out, e.to_string()),
                };
                let scale = (w as f32 / pw).min(h as f32 / ph);
                match p.render_page(unit, scale, &theme) {
                    Ok(r) => {
                        *out = format!("{{\"w\":{},\"h\":{},\"screens\":1}}", r.width, r.height).into_bytes();
                        *pix = r.pixels;
                        *shown = Some(Shown::Pdf { page: unit, scale });
                        1
                    }
                    Err(e) => fail(out, e.to_string()),
                }
            }
            Book::Cbz(c) => {
                let one = match c.render_page(unit, 1.0, &theme) {
                    Ok(r) => r,
                    Err(e) => return fail(out, e.to_string()),
                };
                let scale = (w as f32 / one.width as f32).min(h as f32 / one.height as f32);
                match c.render_page(unit, scale, &theme) {
                    Ok(r) => {
                        *out = format!("{{\"w\":{},\"h\":{},\"screens\":1}}", r.width, r.height).into_bytes();
                        *pix = r.pixels;
                        *shown = Some(Shown::Picture);
                        1
                    }
                    Err(e) => fail(out, e.to_string()),
                }
            }
            _ => {
                let fonts = fonts.get_or_insert_with(FontSet::bundled);
                let pdf_images;
                let flow_images;
                let images: Option<&dyn ImageProvider> = match book {
                    Book::Pdf(p) => {
                        pdf_images = p.reflow_images();
                        Some(&pdf_images)
                    }
                    b => {
                        flow_images = b.flow().and_then(|f| f.images(unit));
                        flow_images.as_deref()
                    }
                };
                let key = (unit, w, h, font, reflow != 0);
                if laid.as_ref().is_none_or(|l| l.key != key) {
                    let doc = match book {
                        Book::Pdf(p) => match p.reflow_chapters().get(unit).cloned() {
                            Some(r) => p.reflow(r).map(|r| r.document),
                            None => return fail(out, "no such chapter".into()),
                        },
                        b => match b.flow() {
                            Some(f) => f.chapter(unit),
                            None => return fail(out, "not a book of text".into()),
                        },
                    };
                    let doc = match doc {
                        Ok(d) => d,
                        Err(e) => return fail(out, e.to_string()),
                    };
                    let m = w as f32 * 0.085;
                    let opts = LayoutOptions {
                        width: w as f32,
                        height: h as f32,
                        margin_left: m,
                        margin_right: m,
                        margin_top: m * 1.15,
                        margin_bottom: m * 1.15,
                        font_size: font as f32,
                        ..Default::default()
                    };
                    let pages: Vec<Page> = akkhor::flow::Paginator::new(&doc, &opts, fonts, images)
                        .take(MAX_SCREENS)
                        .collect();
                    *laid = Some(Laid { key, doc, pages });
                }
                let l = laid.as_ref().unwrap();
                let screen = screen.min(l.pages.len().saturating_sub(1));
                pix.clear();
                pix.resize(w as usize * h as usize * 4, 0);
                let empty = Page::default();
                let pg = l.pages.get(screen).unwrap_or(&empty);
                if let Err(e) = render_page(pg, fonts, images, cache, &theme, w, h, pix) {
                    return fail(out, e.to_string());
                }
                *out = format!(
                    "{{\"w\":{w},\"h\":{h},\"screen\":{screen},\"screens\":{}}}",
                    l.pages.len().max(1)
                )
                .into_bytes();
                *shown = Some(Shown::Flow { screen });
                1
            }
        }
    })
}

type Box4 = [f32; 4];

fn boxes(v: &[Box4]) -> String {
    json::array(v.iter().map(|r| format!("[{:.1},{:.1},{:.1},{:.1}]", r[0], r[1], r[2], r[3])))
}

/// The syllable under a point of the last drawn screen, whole: its text, its
/// letters and its box. A conjunct is never cut.
#[unsafe(no_mangle)]
pub extern "C" fn tap(x: f32, y: f32) -> u32 {
    with(|s| {
        let State { book, laid, shown, out, .. } = s;
        let found: Option<(String, Vec<Box4>)> = match (shown.as_ref(), book.as_ref()) {
            (Some(Shown::Flow { screen }), _) => laid.as_ref().and_then(|l| {
                let page = l.pages.get(*screen)?;
                let line = page.lines.iter().find(|l| y >= l.top && y < l.bottom)?;
                let text = &l.doc.blocks.get(line.block)?.text;
                let r = syllables(&text[line.range.clone()])
                    .into_iter()
                    .map(|r| r.start + line.range.start..r.end + line.range.start)
                    .find(|r| x >= line.x_of(r.start) && x < line.x_of(r.end))?;
                let rects = selection_rects(page, Position::new(line.block, r.start), Position::new(line.block, r.end));
                Some((text[r].to_string(), rects.iter().map(|r| [r.x, r.y, r.width, r.height]).collect()))
            }),
            (Some(Shown::Pdf { page, scale }), Some(Book::Pdf(p))) => p.page_text_cached(*page).ok().and_then(|t| {
                let (px, py) = ((x / scale) as f64, (y / scale) as f64);
                let span = t.spans.iter().find(|s| px >= s.rect.x0 && px < s.rect.x1 && py >= s.rect.y0 && py < s.rect.y1)?;
                let start = t.snap(span.range.start);
                let line = t.lines.get(span.line)?.clone();
                let end = syllables(&t.text[line.clone()])
                    .into_iter()
                    .map(|r| r.end + line.start)
                    .find(|&e| e > start)?;
                let rects = t.rects(start..end);
                Some((
                    t.text[start..end].to_string(),
                    rects
                        .iter()
                        .map(|r| [r.x0 as f32 * scale, r.y0 as f32 * scale, r.width() as f32 * scale, r.height() as f32 * scale])
                        .collect(),
                ))
            }),
            _ => None,
        };
        match found {
            Some((t, r)) if !t.trim().is_empty() => {
                *out = format!("{{\"text\":{},\"boxes\":{}}}", json::string(&t), boxes(&r)).into_bytes();
                1
            }
            _ => 0,
        }
    })
}

/// Search the current page or chapter for `IN`. Answers with the number of
/// matches and, for a laid-out chapter, the screens they are on; and the
/// boxes on the screen shown.
#[unsafe(no_mangle)]
pub extern "C" fn find() -> u32 {
    with(|s| {
        let q = text_in(s);
        let State { book, laid, shown, out, .. } = s;
        let (mut count, mut marks, mut screens): (usize, Vec<Box4>, Vec<usize>) = (0, vec![], vec![]);
        match (shown.as_ref(), book.as_ref()) {
            (Some(Shown::Flow { screen }), _) => {
                if let Some(l) = laid.as_ref() {
                    for m in find_all(&l.doc, &q) {
                        count += 1;
                        let on = l.pages.iter().rposition(|p| {
                            p.start().is_some_and(|(b, o)| (b, o) <= (m.start.block, m.start.offset))
                        });
                        let on = on.unwrap_or(0);
                        if screens.last() != Some(&on) {
                            screens.push(on);
                        }
                        if on == *screen
                            && let Some(p) = l.pages.get(on)
                        {
                            marks.extend(selection_rects(p, m.start, m.end).iter().map(|r| [r.x, r.y, r.width, r.height]));
                        }
                    }
                }
            }
            (Some(Shown::Pdf { page, scale }), Some(Book::Pdf(p))) => {
                if let Ok(t) = p.page_text_cached(*page) {
                    let hits: Vec<Range<usize>> = t.find(&q);
                    count = hits.len();
                    for h in hits {
                        marks.extend(t.rects(h).iter().map(|r| {
                            [r.x0 as f32 * scale, r.y0 as f32 * scale, r.width() as f32 * scale, r.height() as f32 * scale]
                        }));
                    }
                }
            }
            _ => {}
        }
        *out = format!(
            "{{\"count\":{count},\"boxes\":{},\"screens\":{}}}",
            boxes(&marks),
            json::array(screens.iter().map(|s| s.to_string()))
        )
        .into_bytes();
        1
    })
}

/// The text of what is on show, as copying it would give.
#[unsafe(no_mangle)]
pub extern "C" fn text() -> u32 {
    with(|s| {
        let State { book, laid, shown, out, .. } = s;
        let t = match (shown.as_ref(), book.as_ref()) {
            (Some(Shown::Flow { screen }), _) => laid.as_ref().and_then(|l| {
                let page = l.pages.get(*screen)?;
                let mut t = String::new();
                let mut last = None;
                for line in &page.lines {
                    if last.is_some_and(|b| b != line.block) {
                        t.push('\n');
                    }
                    last = Some(line.block);
                    t.push_str(&l.doc.blocks.get(line.block)?.text[line.range.clone()]);
                }
                Some(t)
            }),
            (Some(Shown::Pdf { page, .. }), Some(Book::Pdf(p))) => p.page_text_cached(*page).ok().map(|t| t.text.clone()),
            _ => None,
        };
        *out = t.unwrap_or_default().into_bytes();
        1
    })
}

/// `IN` cut into orthographic syllables, as a JSON list.
#[unsafe(no_mangle)]
pub extern "C" fn split() -> u32 {
    with(|s| {
        let t = text_in(s);
        s.out = json::array(syllables(&t).into_iter().map(|r| json::string(&t[r]))).into_bytes();
        1
    })
}

/// Bijoy text in `IN` as Unicode.
#[unsafe(no_mangle)]
pub extern "C" fn bijoy() -> u32 {
    with(|s| {
        s.out = akkhor::flow::bijoy::bijoy_to_unicode(&text_in(s)).into_bytes();
        1
    })
}
