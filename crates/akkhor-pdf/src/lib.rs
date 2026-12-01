//! PDF support for Akkhor.
//!
//! Opening never reads the whole file: the PDF is memory-mapped, the
//! cross-reference table at the end of the file is read first, and objects
//! are parsed only when a page asks for them.
//!
//! Rendering works on tiles. The caller asks for any rectangle of a page at
//! any zoom and the engine draws straight into the caller's pixel buffer (on
//! Android, the bitmap's own memory), so a zoomed-in page never needs a
//! full-page bitmap.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, Mutex};

pub mod glyphs;
pub mod outline;
mod read;
pub mod recover;
pub mod reference;
pub mod reflow;
pub mod shape;
mod stored;
pub mod structure;
pub mod tables;
pub use stored::set_cache_dir;
pub mod text;
mod theme;
#[cfg(feature = "write")]
mod write;
#[cfg(feature = "write")]
pub use write::PageWriter;
mod xmp;

pub use reference::register_reference_font;

pub use glyphs::{PageGlyphs, PdfFont, PdfGlyph};
pub use outline::OutlineItem;
pub use text::{PageText, TextSpan};

use akkhor_core::{Error, Result, Source, Theme, Tile};
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::{LoadPdfError, Pdf};
use hayro::kurbo::Affine;
use hayro::vello_cpu::color::AlphaColor;
use hayro::vello_cpu::color::Srgb;
use hayro::vello_cpu::{RasterizerSettings, RenderContext, Resources, TargetInit};
use hayro::{RenderCache, RenderSettings, render_into};

pub use hayro::vello_cpu::PixmapMut;

/// An open PDF.
pub struct PdfDocument {
    /// Parsed fonts, glyph outlines and decoded images, kept between draws.
    /// Declared before `pdf` so it is dropped first: it points into `pdf`.
    render_cache: Mutex<Option<render_cache::Shared>>,
    /// The file, kept to open it afresh in [`trimmed`](Self::trimmed).
    data: Arc<akkhor_core::Bytes>,
    /// The password it was opened with (empty for none), for the same.
    password: String,
    pdf: Pdf,
    interpreter: InterpreterSettings,
    /// Glyph-to-letter tables per embedded font (see [`recover`]).
    recoveries: Mutex<HashMap<u128, Option<Arc<recover::Recovery>>>>,
    /// Text of recently used pages, most recent last.
    texts: Mutex<Vec<(usize, Arc<PageText>)>>,
    /// Where colour images land on recently themed pages.
    image_boxes: Mutex<Vec<(usize, Arc<theme::ImageBoxes>)>>,
}

/// Draws a reflow's image blocks: regions of PDF pages.
pub struct ReflowImages<'a> {
    doc: &'a PdfDocument,
}

impl akkhor_flow::ImageProvider for ReflowImages<'_> {
    fn bytes(&self, _: &str) -> Option<Vec<u8>> {
        None
    }

    /// Two pixels per point: sharp on a phone at the width a picture gets.
    /// A picture on a turned page is given upright, as its text is read.
    fn size(&self, src: &str) -> Option<(u32, u32)> {
        let (page, r) = reflow::parse_image_source(src)?;
        let (w, h) = (
            (r.width() * 2.0).round().max(1.0) as u32,
            (r.height() * 2.0).round().max(1.0) as u32,
        );
        Some(match self.turn(page) {
            Some(t) if t.swaps() => (h, w),
            _ => (w, h),
        })
    }

    fn decoded(&self, src: &str, w: u32, h: u32) -> Option<akkhor_flow::image::DecodedImage> {
        let (page, r) = reflow::parse_image_source(src)?;
        let turn = self.turn(page);
        // The region is cut from the page as displayed, then turned back.
        let (w, h) = match turn {
            Some(t) if t.swaps() => (h, w),
            _ => (w, h),
        };
        let scale = (w as f64 / r.width().max(1.0))
            .max(h as f64 / r.height().max(1.0))
            .clamp(0.1, 8.0);
        let tile = Tile::new(
            (r.x0 * scale).floor().max(0.0) as u32,
            (r.y0 * scale).floor().max(0.0) as u32,
            (r.width() * scale).ceil().max(1.0) as u32,
            (r.height() * scale).ceil().max(1.0) as u32,
        );
        let mut rgba = vec![0u8; tile.rgba_len()];
        self.doc
            .render_tile(page, scale as f32, tile, &Theme::ORIGINAL, &mut rgba)
            .ok()?;
        let (width, height, rgba) = match turn {
            Some(t) => t.apply(tile.width, tile.height, &rgba),
            None => (tile.width, tile.height, rgba),
        };
        Some(akkhor_flow::image::DecodedImage {
            width,
            height,
            rgba,
        })
    }
}

impl ReflowImages<'_> {
    /// How a turned page's upright content lies on the displayed page.
    fn turn(&self, page: usize) -> Option<Turn> {
        let p = self.doc.pdf.pages().get(page)?;
        Turn::from_affine(glyphs::upright_to_display(p)?)
    }
}

/// A quarter turn (or half) taking upright content to the displayed page:
/// the linear part of that map, entries -1, 0 or 1.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Turn([i32; 4]);

impl Turn {
    fn from_affine(a: hayro::kurbo::Affine) -> Option<Self> {
        let c = a.as_coeffs();
        let mut m = [0i32; 4];
        for (i, v) in c[..4].iter().enumerate() {
            let r = v.round();
            if (v - r).abs() > 1e-3 || r.abs() > 1.0 {
                return None;
            }
            m[i] = r as i32;
        }
        let det = m[0] * m[3] - m[1] * m[2];
        (det.abs() == 1 && m != [1, 0, 0, 1]).then_some(Self(m))
    }

    /// Whether width and height trade places.
    fn swaps(self) -> bool {
        self.0[0] == 0
    }

    /// Turns pixels cut from the displayed page (`dw` x `dh`, RGBA) back
    /// upright.
    fn apply(self, dw: u32, dh: u32, rgba: &[u8]) -> (u32, u32, Vec<u8>) {
        let (uw, uh) = if self.swaps() { (dh, dw) } else { (dw, dh) };
        let [a, b, c, d] = self.0.map(i64::from);
        let mut out = vec![0u8; uw as usize * uh as usize * 4];
        // Twice the pixel centres, about the middle, keep the maths exact.
        for oy in 0..uh as i64 {
            for ox in 0..uw as i64 {
                let (px, py) = (2 * ox + 1 - uw as i64, 2 * oy + 1 - uh as i64);
                let (qx, qy) = (a * px + c * py, b * px + d * py);
                let (dx, dy) = ((qx + dw as i64 - 1) / 2, (qy + dh as i64 - 1) / 2);
                if dx < 0 || dy < 0 || dx >= dw as i64 || dy >= dh as i64 {
                    continue;
                }
                let s = (dy as usize * dw as usize + dx as usize) * 4;
                let o = (oy as usize * uw as usize + ox as usize) * 4;
                out[o..o + 4].copy_from_slice(&rgba[s..s + 4]);
            }
        }
        (uw, uh, out)
    }
}

type FontData = Arc<dyn AsRef<[u8]> + Send + Sync>;

fn standard_fonts() -> &'static Mutex<HashMap<String, FontData>> {
    static FONTS: std::sync::OnceLock<Mutex<HashMap<String, FontData>>> =
        std::sync::OnceLock::new();
    FONTS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Supplies one of the 14 standard PDF fonts, for PDFs that use them
/// without embedding: `name` is its PostScript name ("Helvetica",
/// "Times-Bold", "Courier-Oblique", "Symbol", "ZapfDingbats", ...); the data
/// is any TrueType, OpenType or CFF font. On Android the phone's own fonts
/// do (Roboto for Helvetica, Noto Serif for Times, a monospace for Courier),
/// so the engine need not carry them. A registered font is used even when
/// the `standard-fonts` feature embeds its own.
pub fn register_standard_font(name: &str, data: FontData) {
    standard_fonts()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(name.to_string(), data);
}

/// Interpreter settings: standard fonts come from [`register_standard_font`]
/// first, then (with the `standard-fonts` feature) from the embedded set.
pub(crate) fn interpreter_settings() -> InterpreterSettings {
    use hayro::hayro_interpret::font::FontQuery;
    let embedded = InterpreterSettings::default().font_resolver;
    InterpreterSettings {
        font_resolver: Arc::new(move |query: &FontQuery| {
            let wanted = match query {
                FontQuery::Standard(s) => *s,
                FontQuery::Fallback(f) => f.pick_standard_font(),
            };
            let registered = {
                let fonts = standard_fonts().lock().unwrap_or_else(|e| e.into_inner());
                fonts.get(wanted.postscript_name()).cloned().or_else(|| {
                    // Any face of the same family beats nothing.
                    let family = wanted.postscript_name().split('-').next().unwrap_or("");
                    fonts
                        .iter()
                        .find(|(k, _)| k.split('-').next() == Some(family))
                        .map(|(_, d)| d.clone())
                })
            };
            registered.map(|d| (d, 0)).or_else(|| embedded(query))
        }),
        ..InterpreterSettings::default()
    }
}

/// Recognised Type 3 glyphs get ids from here up (Type 3 glyphs otherwise
/// all have id 0), so they never meet a real glyph id.
const TYPE3_IDS: u32 = 0x4000_0000;

/// Pages per reflow chapter when the outline gives none (or a long one).
pub const REFLOW_PAGES: usize = 16;

/// [`PdfDocument::text_quality`] at or above this: the text is sure. Below
/// it, some conjuncts cannot be read without the book's font (a font pack
/// helps). Conjunct glyphs are a few percent of a page, so even a few
/// unsure ones matter.
pub const TEXT_QUALITY_GOOD: f32 = 0.98;

/// Pages whose image boxes are kept for theming (a few KB each).
const IMAGE_BOX_PAGES: usize = 16;

/// Fonts per page whose glyphs are recovered; a page with more (a hostile
/// file) reads the rest from its text layer.
const MAX_RECOVERED_FONTS: usize = 48;

/// Pages whose text [`PdfDocument::page_text_cached`] keeps.
const TEXT_CACHE_PAGES: usize = 4;

/// A search hit in a PDF.
#[derive(Clone, Debug, PartialEq)]
pub struct PdfMatch {
    pub page: usize,
    /// Byte range in that page's [`PageText::text`].
    pub range: std::ops::Range<usize>,
    /// Highlight boxes, in points (top-left origin), one per line.
    pub rects: Vec<hayro::kurbo::Rect>,
}

impl PdfDocument {
    /// Opens a PDF from a memory-mapped source.
    pub fn open(source: &Source) -> Result<Self> {
        Self::open_with_password(source, "")
    }

    /// Opens a PDF that may have a user password. With none (empty), a
    /// PDF that needs one fails with [`Error::PasswordNeeded`]; with a
    /// wrong one, [`Error::WrongPassword`]. Owner-only passwords never
    /// need one. Encryption the PDF standard doesn't define (an eBook
    /// store's DRM handler) is [`Error::Protected`].
    pub fn open_with_password(source: &Source, password: &str) -> Result<Self> {
        source.advise_random();
        Self::from_bytes(source.shared(), password)
    }

    fn from_bytes(data: Arc<akkhor_core::Bytes>, password: &str) -> Result<Self> {
        use hayro_syntax::DecryptionError as D;
        let pdf =
            contain(|| Pdf::new_with_password(data.clone(), password))?.map_err(|e| match e {
                LoadPdfError::Decryption(D::PasswordProtected) if password.is_empty() => {
                    Error::PasswordNeeded
                }
                LoadPdfError::Decryption(D::PasswordProtected) => Error::WrongPassword,
                LoadPdfError::Decryption(D::UnsupportedAlgorithm) => Error::Protected,
                LoadPdfError::Decryption(_) => Error::malformed("damaged encryption"),
                LoadPdfError::Invalid => Error::malformed("unreadable PDF structure"),
            })?;
        Ok(Self {
            render_cache: Mutex::new(None),
            data,
            password: password.to_string(),
            pdf,
            interpreter: interpreter_settings(),
            recoveries: Mutex::new(HashMap::new()),
            texts: Mutex::new(Vec::new()),
            image_boxes: Mutex::new(Vec::new()),
        })
    }

    /// The same document opened afresh, without what reading it has
    /// accumulated: every page read keeps its decoded content (a few KB to
    /// tens of KB each), and the render cache keeps fonts and images. For
    /// low-memory moments (Android's `onTrimMemory`); opening costs well
    /// under a millisecond. The text recovery tables are carried over.
    pub fn trimmed(&self) -> Result<Self> {
        let fresh = Self::from_bytes(self.data.clone(), &self.password)?;
        let tables = self
            .recoveries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        *fresh.recoveries.lock().unwrap_or_else(|e| e.into_inner()) = tables;
        Ok(fresh)
    }

    /// Chosen pages (0-based, in this order, repeats allowed) as a new
    /// PDF: each page with everything it uses, streams copied as they are,
    /// so text stays selectable. Links, form fields, the outline and the
    /// rest of the document are left out. Encrypted PDFs are refused
    /// ([`Error::Protected`]).
    #[cfg(feature = "write")]
    pub fn write_pages(&self, pages: &[usize]) -> Result<Vec<u8>> {
        contain(|| write::pages(&self.pdf, pages))?
    }

    /// The same copy as [`write_pages`](Self::write_pages), made a few
    /// pages at a time with [`write_step`](Self::write_step), for
    /// progress and stopping. Refused as `write_pages` refuses.
    #[cfg(feature = "write")]
    pub fn page_writer(&self, pages: &[usize]) -> Result<PageWriter> {
        contain(|| PageWriter::new(&self.pdf, pages, false))?
    }

    /// Copies up to `max_pages` more pages into `w` (fewer once
    /// `max_bytes` of output wait to be taken), and ends the file after
    /// the last. True when the file is complete. `w` must come from this
    /// document's [`page_writer`](Self::page_writer).
    #[cfg(feature = "write")]
    pub fn write_step(
        &self,
        w: &mut PageWriter,
        max_pages: usize,
        max_bytes: usize,
    ) -> Result<bool> {
        contain(|| w.step(&self.pdf, max_pages, max_bytes))?
    }

    /// The exact size in bytes of the file [`write_pages`](Self::write_pages)
    /// would make: every object the pages use counted once, streams
    /// counted without being copied.
    #[cfg(feature = "write")]
    pub fn write_size(&self, pages: &[usize]) -> Result<u64> {
        contain(|| {
            let mut w = PageWriter::new(&self.pdf, pages, true)?;
            while !w.step(&self.pdf, 64, usize::MAX)? {
                w.take_output();
            }
            Ok(w.len())
        })?
    }

    /// The table of contents (PDF outlines), read on demand. Empty when
    /// the PDF has none.
    pub fn outline(&self) -> Vec<OutlineItem> {
        contain(|| outline::read(&self.pdf)).unwrap_or_default()
    }

    /// The chapters a reflow is made of, as page ranges: one per top-level
    /// outline entry when the outline points at increasing pages, else runs
    /// of [`REFLOW_PAGES`] pages. Together they cover every page once.
    pub fn reflow_chapters(&self) -> Vec<Range<usize>> {
        let n = self.page_count();
        let mut starts: Vec<usize> = self
            .outline()
            .into_iter()
            .filter(|o| o.level == 0)
            .filter_map(|o| o.page)
            .filter(|&p| p < n)
            .collect();
        starts.dedup();
        let increasing = starts.windows(2).all(|w| w[0] < w[1]);
        let mut cuts: Vec<usize> = if starts.len() >= 2 && increasing {
            starts
        } else {
            Vec::new()
        };
        if cuts.first() != Some(&0) {
            cuts.insert(0, 0);
        }
        cuts.push(n);
        let mut out = Vec::new();
        for w in cuts.windows(2) {
            // A long chapter is still split, so one reflow stays small.
            let mut s = w[0];
            while s < w[1] {
                let e = (s + REFLOW_PAGES).min(w[1]);
                out.push(s..e);
                s = e;
            }
        }
        out
    }

    /// Reflows the pages of `pages` (see [`reflow`]): paragraphs and
    /// headings in reading order, without running headers or page numbers,
    /// for the flow layout to set on any screen.
    ///
    /// The page before and the page after the range are read too, as
    /// context: running headers are found by repeating on nearby pages,
    /// which a one-page chapter cannot show on its own.
    pub fn reflow(&self, pages: Range<usize>) -> Result<reflow::Reflow> {
        let n = self.page_count();
        let end = pages.end.min(n);
        let pages = pages.start.min(end)..end;
        if pages.is_empty() {
            return Ok(reflow::Reflow::default());
        }
        let around = pages.start.saturating_sub(1)..(end + 1).min(n);
        let mut texts = Vec::with_capacity(around.len());
        let mut shapes = Vec::with_capacity(around.len());
        let mut sizes = Vec::with_capacity(around.len());
        // Pages turned by /Rotate are read upright: text, shapes and size
        // all in reading orientation.
        for i in around.clone() {
            texts.push(self.upright_text(i)?);
            shapes.push(self.page_shapes(i)?);
            let page = self.pdf.pages().get(i).ok_or(Error::OutOfRange)?;
            sizes.push(glyphs::page_transform(page, true).1);
        }
        let input: Vec<reflow::ReflowPage<'_>> = texts
            .iter()
            .zip(&shapes)
            .zip(sizes)
            .map(|((t, s), size)| reflow::ReflowPage {
                text: t,
                shapes: s,
                size,
            })
            .collect();
        let own = pages.start - around.start..end - around.start;
        let mut out = contain(|| reflow::reflow(around.start, &input, own))?;
        // Pictures are drawn from the page as displayed.
        for block in &mut out.document.blocks {
            let Some((page, rect)) = block.image.as_deref().and_then(reflow::parse_image_source)
            else {
                continue;
            };
            if let Some(t) = self
                .pdf
                .pages()
                .get(page)
                .and_then(glyphs::upright_to_display)
            {
                let table = block.image.as_deref().is_some_and(reflow::is_table_source);
                let rect = t.transform_rect_bbox(rect);
                block.image = Some(if table {
                    reflow::table_source(page, rect)
                } else {
                    reflow::image_source(page, rect)
                });
            }
        }
        Ok(out)
    }

    /// The pictures, rules and filled boxes of a page, as page structure
    /// sees them (points from the top left, in reading orientation: a page
    /// turned by `/Rotate` as if it were not).
    pub fn page_shapes(&self, index: usize) -> Result<reflow::PageShapes> {
        let page = self.pdf.pages().get(index).ok_or(Error::OutOfRange)?;
        let (pictures, vector) = contain(|| theme::page_shapes(page))?;
        Ok(reflow::PageShapes {
            pictures,
            rules: vector.rules,
            fills: vector.fills,
        })
    }

    /// The pictures of a reflow ([`reflow::image_source`] names), drawn
    /// from the page at the size the layout asks for.
    pub fn reflow_images(&self) -> ReflowImages<'_> {
        ReflowImages { doc: self }
    }

    /// A small picture of a page, its longer side `max_side` pixels.
    pub fn thumbnail(&self, index: usize, max_side: u32, theme: &Theme) -> Result<RenderedPage> {
        let (w, h) = self.page_size(index)?;
        let scale = max_side.max(1) as f32 / w.max(h).max(1.0);
        self.render_page(index, scale, theme)
    }

    /// Title, author and subject from the document information dictionary,
    /// with text strings decoded (UTF-16 or PDFDocEncoding); a title or
    /// author it lacks comes from the XMP metadata (`dc:title`,
    /// `dc:creator`). Producers often leave the title as a file name or
    /// "Untitled"; such values are dropped.
    pub fn info(&self) -> PdfInfo {
        let m = self.pdf.metadata();
        let text = |v: &Option<Box<[u8]>>| {
            v.as_deref()
                .map(glyphs::text_string)
                .map(|t| t.trim().trim_matches('\0').trim().to_string())
                .filter(|t| !t.is_empty())
        };
        let usable = |t: &String| {
            let lower = t.to_ascii_lowercase();
            !(lower == "untitled"
                || lower.starts_with("microsoft word - ")
                || [
                    ".doc", ".docx", ".pdf", ".odt", ".indd", ".tex", ".html", ".htm", ".txt",
                ]
                .iter()
                .any(|ext| lower.ends_with(ext)))
        };
        let mut title = text(&m.title).filter(usable);
        let mut author = text(&m.author);
        if title.is_none() || author.is_none() {
            let xmp = contain(|| self.xmp()).ok().flatten();
            if let Some(xmp) = xmp {
                if title.is_none() {
                    title = xmp::first(&xmp, "dc:title").filter(usable);
                }
                if author.is_none() {
                    let creators = xmp::all(&xmp, "dc:creator");
                    author = (!creators.is_empty()).then(|| creators.join(", "));
                }
            }
        }
        PdfInfo {
            title,
            author,
            subject: text(&m.subject),
            language: contain(|| self.language()).ok().flatten(),
        }
    }

    /// The document's language (the catalogue's `/Lang`), if it names one.
    fn language(&self) -> Option<String> {
        use hayro_syntax::object::{Dict, String as PdfString};
        let xref = self.pdf.xref();
        let catalog = xref.get::<Dict<'_>>(xref.root_id())?;
        let lang = catalog.get::<PdfString<'_>>(b"Lang")?;
        let t = glyphs::text_string(lang.as_bytes());
        let t = t.trim().trim_matches('\0').trim();
        (!t.is_empty() && t.len() <= 35).then(|| t.to_string())
    }

    /// The document's XMP metadata as text, if it has some (at most 1 MB).
    fn xmp(&self) -> Option<String> {
        use hayro_syntax::object::{Dict, Stream};
        let xref = self.pdf.xref();
        let catalog = xref.get::<Dict<'_>>(xref.root_id())?;
        let stream = catalog.get::<Stream<'_>>(b"Metadata")?;
        let data = stream.decoded().ok()?;
        (data.len() <= 1 << 20).then(|| String::from_utf8_lossy(&data).into_owned())
    }

    pub fn page_count(&self) -> usize {
        self.pdf.pages().len()
    }

    /// Page size in PDF points (1/72 inch), after rotation and crop box.
    pub fn page_size(&self, index: usize) -> Result<(f32, f32)> {
        let page = self.pdf.pages().get(index).ok_or(Error::OutOfRange)?;
        Ok(page.render_dimensions())
    }

    /// The glyphs drawn on a page, with fonts, positions (points, top-left
    /// origin) and whatever the PDF's own text layer says they mean.
    pub fn glyphs(&self, index: usize) -> Result<PageGlyphs> {
        let page = self.pdf.pages().get(index).ok_or(Error::OutOfRange)?;
        contain(|| glyphs::collect(page, false))
    }

    /// [`glyphs`](Self::glyphs) in reading orientation, for reading text.
    fn upright_glyphs(&self, index: usize) -> Result<PageGlyphs> {
        let page = self.pdf.pages().get(index).ok_or(Error::OutOfRange)?;
        contain(|| glyphs::collect(page, true))
    }

    /// Text read upright, its boxes moved onto the page as displayed.
    fn displayed(&self, index: usize, mut text: PageText) -> PageText {
        let turn = self
            .pdf
            .pages()
            .get(index)
            .and_then(glyphs::upright_to_display);
        if let Some(t) = turn {
            for s in &mut text.spans {
                s.rect = t.transform_rect_bbox(s.rect);
            }
            for l in &mut text.line_info {
                l.rect = t.transform_rect_bbox(l.rect);
            }
        }
        text
    }

    /// The page's text exactly as the PDF's own text layer (`ToUnicode`)
    /// gives it, with no repair. Useful for comparison; use
    /// [`page_text`](Self::page_text) for reading, search and copy.
    pub fn page_text_raw(&self, index: usize) -> Result<PageText> {
        let glyphs = self.upright_glyphs(index)?;
        let text = text::assemble(
            &glyphs,
            |word| {
                word.iter()
                    .map(|g| {
                        let t = g
                            .unicode
                            .clone()
                            .filter(|u| text::usable(u))
                            .unwrap_or_default();
                        text::GlyphPiece::new(g, t, recover::Role::Base)
                    })
                    .collect()
            },
            |line| line,
        );
        Ok(self.displayed(index, text))
    }

    /// The page's text, repaired for reading, search and copy.
    ///
    /// For every embedded font the letters of each glyph are recovered by
    /// running the font's own shaping rules (see [`recover`]); that fixes
    /// conjuncts and rephs the PDF's text layer lost, and works even when
    /// the PDF has no text layer at all. Glyphs are then put back into
    /// reading order: vowel signs drawn before their consonant, rephs drawn
    /// after their syllable and two-part vowels.
    ///
    /// A page turned by `/Rotate` is read as if it were not, so its lines
    /// run in reading order; the boxes are on the page as displayed. On
    /// such a page [`LineInfo::baseline`](text::LineInfo) stays in reading
    /// orientation.
    pub fn page_text(&self, index: usize) -> Result<PageText> {
        Ok(self.displayed(index, self.read_upright(index)?))
    }

    fn read_upright(&self, index: usize) -> Result<PageText> {
        let (glyphs, fonts) = self.prepared(index)?;
        let actual = read::ActualTexts::new(&glyphs);
        contain(|| {
            text::assemble(
                &glyphs,
                |word| read::word_pieces(word, &fonts, &actual),
                text::reorder,
            )
        })
    }

    /// How sure the page text of `pages` is, 0 to 1, for Bangla and
    /// Devanagari: the share of their glyphs whose letters come from the
    /// producer's `/ActualText`, from a complete font (one with its shaping
    /// rules, embedded or registered), or that are plain letters the font's
    /// character map and the text layer agree on. The rest (conjuncts,
    /// reordered signs) rest on the PDF's `ToUnicode` map alone, which often
    /// loses them. Low means the phone lacks the book's font: offering a
    /// font pack helps. `None` when the pages hold no Indic text.
    pub fn text_quality(&self, pages: Range<usize>) -> Option<f32> {
        let (mut sure, mut all) = (0usize, 0usize);
        for i in pages.start..pages.end.min(self.page_count()) {
            let Ok((glyphs, fonts)) = self.prepared(i) else {
                continue;
            };
            for g in &glyphs.glyphs {
                let reading = fonts.get(g.font);
                let table = reading.and_then(|r| r.table.as_deref());
                let recovered = table.and_then(|t| t.map.get(&g.glyph_id));
                let letters = recovered
                    .map(|r| r.text.as_str())
                    .or(g.unicode.as_deref().filter(|u| text::usable(u)))
                    .unwrap_or("");
                // Bangla and Devanagari glyphs, and glyphs nothing names at
                // all (no text layer, no font: unreadable in any script).
                let indic = letters.chars().any(|c| {
                    matches!(
                        akkhor_flow::script::script_of(c),
                        akkhor_flow::Script::Bengali | akkhor_flow::Script::Devanagari
                    )
                });
                let unnamed = letters.is_empty() && g.actual.is_none() && g.advance > 0.0;
                if !indic && !unnamed {
                    continue;
                }
                all += 1;
                let complete = table.is_some_and(|t| t.complete) && recovered.is_some();
                // The text layer names it, and is believed for this font (a
                // conjunct the layer leaves out is what goes wrong).
                let layer = reading.is_some_and(|r| r.trust_text_layer)
                    && g.unicode
                        .as_deref()
                        .is_some_and(|u| text::usable(u) && !u.trim().is_empty());
                if g.actual.is_some() || complete || layer {
                    sure += 1;
                }
            }
        }
        (all > 0).then(|| sure as f32 / all as f32)
    }

    /// A page's glyphs and how to read each of its fonts.
    fn prepared(&self, index: usize) -> Result<(PageGlyphs, Vec<read::FontReading>)> {
        let mut glyphs = self.upright_glyphs(index)?;
        let mut tables: Vec<Option<Arc<recover::Recovery>>> = glyphs
            .fonts
            .iter()
            .enumerate()
            .map(|(i, f)| {
                if i < MAX_RECOVERED_FONTS {
                    self.recovery(f)
                } else {
                    None
                }
            })
            .collect();
        // Type 3 glyphs with no text (Chrome's synthetic bold) are known by
        // their look: matched against the reference fonts' glyphs, they get
        // a table of their own, keyed by shape.
        // Only shapes that nothing else names (no ActualText span either)
        // are worth recognising.
        let needed: std::collections::HashSet<u32> = glyphs
            .glyphs
            .iter()
            .filter(|g| g.actual.is_none())
            .filter_map(|g| g.type3)
            .collect();
        let probes = glyphs.type3_probes.len();
        if !needed.is_empty() || probes > 0 {
            let mut wanted: Vec<(shape::Shape, f32)> = glyphs
                .type3_shapes
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    if needed.contains(&(i as u32)) {
                        *s
                    } else {
                        (shape::Shape::default(), s.1)
                    }
                })
                .collect();
            // Glyphs that carry text are matched only to see whether the
            // page's Type 3 fonts are synthetic bold (Chrome's).
            wanted.extend(glyphs.type3_probes.iter().copied());
            let mut found = contain(|| reference::recognise(&wanted)).unwrap_or_default();
            let probed = found.split_off(found.len().min(glyphs.type3_shapes.len()));
            let votes: Vec<bool> = found
                .iter()
                .enumerate()
                .filter(|(i, _)| needed.contains(&(*i as u32)))
                .chain(probed.iter().enumerate())
                .filter_map(|(_, r)| r.as_ref().map(|r| r.bolder))
                .collect();
            if votes.iter().filter(|b| **b).count() * 2 > votes.len() {
                for g in glyphs.glyphs.iter_mut().filter(|g| g.drawn_type3) {
                    g.bold = true;
                }
            }
            let mut table = recover::Recovery::default();
            for (i, t) in found.iter().enumerate() {
                // A Type 3 glyph that draws nothing is a space.
                if glyphs.type3_shapes[i].0.is_empty() {
                    table.blank.insert(TYPE3_IDS + i as u32);
                }
                if let Some(t) = t.as_ref().filter(|_| needed.contains(&(i as u32))) {
                    table.indic |= t
                        .text
                        .text
                        .chars()
                        .any(|c| akkhor_flow::script::indic_cat(c).is_some());
                    table.map.insert(TYPE3_IDS + i as u32, t.text.clone());
                }
            }
            if !table.map.is_empty() {
                table.complete = true;
                table.indic = false; // the PDF's own text, where there is any, comes first
                let table = Arc::new(table);
                for g in &mut glyphs.glyphs {
                    if let Some(i) = g.type3 {
                        g.glyph_id = TYPE3_IDS + i;
                        if let Some(slot) = tables.get_mut(g.font) {
                            *slot = Some(table.clone());
                        }
                    }
                }
            }
        }
        let fonts = read::readings(&glyphs, tables);
        Ok((glyphs, fonts))
    }

    /// [`page_text`](Self::page_text), kept for the last few pages: hit
    /// testing, selection and copy on one page reuse one extraction.
    pub fn page_text_cached(&self, index: usize) -> Result<Arc<PageText>> {
        let upright = self.upright_text(index)?;
        let turned = self
            .pdf
            .pages()
            .get(index)
            .and_then(glyphs::upright_to_display)
            .is_some();
        Ok(if turned {
            Arc::new(self.displayed(index, (*upright).clone()))
        } else {
            upright
        })
    }

    /// Page text in reading orientation, kept for the last few pages.
    fn upright_text(&self, index: usize) -> Result<Arc<PageText>> {
        {
            let cache = self.texts.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((_, t)) = cache.iter().find(|(i, _)| *i == index) {
                return Ok(t.clone());
            }
        }
        let text = Arc::new(self.read_upright(index)?);
        let mut cache = self.texts.lock().unwrap_or_else(|e| e.into_inner());
        if cache.len() >= TEXT_CACHE_PAGES {
            cache.remove(0);
        }
        cache.push((index, text.clone()));
        Ok(text)
    }

    /// Searches the document page by page from `first_page`, wrapping
    /// around. Lazy: a page's text is only extracted when the iterator
    /// reaches it, so the caller stops whenever it has enough hits. Pages
    /// that fail to load are skipped.
    pub fn search<'a>(
        &'a self,
        query: &str,
        first_page: usize,
    ) -> impl Iterator<Item = PdfMatch> + 'a {
        let query = query.to_string();
        let n = self.page_count();
        (0..n).flat_map(move |k| {
            let page = (first_page + k) % n;
            let hits: Vec<PdfMatch> = match self.page_text(page) {
                Ok(text) => text
                    .find(&query)
                    .into_iter()
                    .map(|range| PdfMatch {
                        page,
                        rects: text.rects(range.clone()),
                        range,
                    })
                    .collect(),
                Err(_) => Vec::new(),
            };
            hits
        })
    }

    /// The recovery table for a font, built once per document.
    fn recovery(&self, font: &PdfFont) -> Option<Arc<recover::Recovery>> {
        let data = font.data.as_ref()?;
        let mut cache = self.recoveries.lock().unwrap_or_else(|e| e.into_inner());
        cache
            .entry(font.key)
            .or_insert_with(|| {
                contain(|| reference::recover(data, font.name.as_deref()))
                    .ok()
                    .flatten()
                    .map(Arc::new)
            })
            .clone()
    }

    /// Pixel size of a whole page at `scale` (pixels per point).
    pub fn page_pixels(&self, index: usize, scale: f32) -> Result<(u32, u32)> {
        let (w, h) = self.page_size(index)?;
        Ok(((w * scale).ceil() as u32, (h * scale).ceil() as u32))
    }

    /// Draws one tile of a page into `out`, an RGBA8 premultiplied buffer of
    /// exactly `tile.width * tile.height * 4` bytes, with rows tightly packed.
    ///
    /// `scale` is pixels per PDF point; `tile` is in pixels of the page at
    /// that scale. The background is filled with the theme's background.
    pub fn render_tile(
        &self,
        index: usize,
        scale: f32,
        tile: Tile,
        theme: &Theme,
        out: &mut [u8],
    ) -> Result<()> {
        let needed = tile.rgba_len();
        if out.len() < needed {
            return Err(Error::BufferTooSmall {
                needed,
                got: out.len(),
            });
        }
        if tile.width == 0 || tile.height == 0 {
            return Ok(());
        }
        let (w, h) = (to_u16(tile.width)?, to_u16(tile.height)?);
        // The PDF interpreter is young; a panic on a malformed page becomes an
        // error instead of unwinding into the caller.
        contain(|| self.draw_tile(index, scale, tile, theme, w, h, &mut out[..needed]))?
    }

    /// Draws several tiles of one page, in order, sharing parsed fonts,
    /// glyph outlines and decoded images. `cancelled` is asked before each
    /// tile; once it says yes the rest are skipped (a tile already started
    /// finishes: the interpreter cannot be stopped mid-page). Returns how
    /// many tiles were drawn.
    pub fn render_tiles(
        &self,
        index: usize,
        scale: f32,
        theme: &Theme,
        tiles: &mut [(Tile, &mut [u8])],
        cancelled: &dyn Fn() -> bool,
    ) -> Result<usize> {
        let mut done = 0;
        for (tile, out) in tiles.iter_mut() {
            if cancelled() {
                break;
            }
            self.render_tile(index, scale, *tile, theme, out)?;
            done += 1;
        }
        Ok(done)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_tile(
        &self,
        index: usize,
        scale: f32,
        tile: Tile,
        theme: &Theme,
        w: u16,
        h: u16,
        out: &mut [u8],
    ) -> Result<()> {
        let page = self.pdf.pages().get(index).ok_or(Error::OutOfRange)?;

        // Move the page so the tile's corner lands at the origin, then scale.
        let transform = Affine::translate((-(tile.x as f64), -(tile.y as f64)))
            * Affine::scale(scale as f64)
            * to_affine(page.initial_transform(true));

        // The document's shared cache when no other thread is drawing with
        // it; a fresh one otherwise, so drawing never waits.
        let fresh;
        let mut slot = render_cache::lock(&self.render_cache);
        let cache: &RenderCache<'_> = match slot.as_deref_mut() {
            Some(slot) => render_cache::for_page(slot, index),
            None => {
                fresh = RenderCache::new();
                &fresh
            }
        };
        let mut ctx = RenderContext::new(w, h);
        render_into(
            page,
            cache,
            &self.interpreter,
            &RenderSettings::default(),
            &mut ctx,
            transform,
        );
        ctx.flush();
        drop(slot);

        // Drawn on white, as the PDF was designed; the theme is applied after.
        let target =
            PixmapMut::new(w, h, &mut *out).ok_or_else(|| Error::malformed("bad target size"))?;
        ctx.render_with(
            target,
            &mut Resources::default(),
            RasterizerSettings {
                target_init: TargetInit::Clear(AlphaColor::<Srgb>::from_rgba8(255, 255, 255, 255)),
                ..Default::default()
            },
        );
        if !theme::is_original(theme) {
            let boxes = self.image_boxes(index, page);
            theme::apply(out, tile, scale, &boxes, theme);
        }
        Ok(())
    }

    /// Where colour images land on a page (cached for recent pages).
    fn image_boxes(
        &self,
        index: usize,
        page: &hayro::hayro_syntax::page::Page<'_>,
    ) -> Arc<theme::ImageBoxes> {
        {
            let cache = self.image_boxes.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((_, b)) = cache.iter().find(|(i, _)| *i == index) {
                return b.clone();
            }
        }
        let boxes = Arc::new(theme::image_boxes(page));
        let mut cache = self.image_boxes.lock().unwrap_or_else(|e| e.into_inner());
        if cache.len() >= IMAGE_BOX_PAGES {
            cache.remove(0);
        }
        cache.push((index, boxes.clone()));
        boxes
    }

    /// Convenience: renders a whole page and returns its pixels.
    pub fn render_page(&self, index: usize, scale: f32, theme: &Theme) -> Result<RenderedPage> {
        let (w, h) = self.page_pixels(index, scale)?;
        let mut pixels = vec![0u8; w as usize * h as usize * 4];
        self.render_tile(index, scale, Tile::new(0, 0, w, h), theme, &mut pixels)?;
        Ok(RenderedPage {
            width: w,
            height: h,
            pixels,
        })
    }
}

/// A PDF's own description of itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PdfInfo {
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    /// A language tag from the catalogue (`/Lang`), as the PDF gives it.
    pub language: Option<String>,
}

/// A rendered page: RGBA8, premultiplied alpha, rows tightly packed.
pub struct RenderedPage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl RenderedPage {
    /// Straight-alpha RGBA, e.g. for PNG encoding.
    pub fn into_unpremultiplied(self) -> Vec<u8> {
        let mut px = self.pixels;
        for p in px.as_chunks_mut::<4>().0 {
            let a = p[3] as u32;
            if a != 0 && a != 255 {
                for c in &mut p[..3] {
                    *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        px
    }
}

/// The render cache shared by draws of one document.
mod render_cache {
    use std::sync::{Mutex, MutexGuard, TryLockError};

    use hayro::RenderCache;

    /// Pages drawn with one cache before it is replaced: hayro's cache only
    /// grows, so it is bounded by starting over.
    const PAGES_PER_CACHE: usize = 16;

    pub(crate) struct Shared {
        cache: RenderCache<'static>,
        pages: Vec<usize>,
    }

    // SAFETY: `RenderCache` is not `Send` because it holds `Rc`s. A `Shared`
    // is only reached through the document's `Mutex`, so one thread at a
    // time uses it, and the `Rc` clones hayro makes while drawing are
    // dropped before `render_into` returns: no clone is ever on two
    // threads.
    unsafe impl Send for Shared {}

    /// The cache slot, or `None` if another thread is drawing with it. A
    /// cache left behind by a panic is thrown away.
    pub(crate) fn lock(m: &Mutex<Option<Shared>>) -> Option<MutexGuard<'_, Option<Shared>>> {
        match m.try_lock() {
            Ok(g) => Some(g),
            Err(TryLockError::WouldBlock) => None,
            Err(TryLockError::Poisoned(p)) => {
                let mut g = p.into_inner();
                *g = None;
                m.clear_poison();
                Some(g)
            }
        }
    }

    /// The cache to draw `page` with.
    pub(crate) fn for_page<'a>(slot: &'a mut Option<Shared>, page: usize) -> &'a RenderCache<'a> {
        let shared = slot.get_or_insert_with(|| Shared {
            cache: RenderCache::new(),
            pages: Vec::new(),
        });
        if !shared.pages.contains(&page) {
            if shared.pages.len() >= PAGES_PER_CACHE {
                shared.cache = RenderCache::new();
                shared.pages.clear();
            }
            shared.pages.push(page);
        }
        // SAFETY: the cache only ever holds data borrowed from the
        // document's `Pdf`, which outlives it (it is declared after the
        // cache in `PdfDocument`, so dropped later), and the `Pdf`'s data
        // sits behind `Arc`s, so moving the document moves no borrowed
        // bytes. The 'static lifetime is shortened to the borrow here.
        unsafe { std::mem::transmute::<&RenderCache<'static>, &RenderCache<'a>>(&shared.cache) }
    }
}

/// Runs `f`, turning a panic into an error.
fn contain<T>(f: impl FnOnce() -> T) -> Result<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
        .map_err(|_| Error::malformed("the PDF interpreter failed on this file"))
}

fn to_u16(v: u32) -> Result<u16> {
    u16::try_from(v).map_err(|_| Error::malformed("tile larger than 65535 px"))
}

fn to_affine<T: hayro::hayro_interpret::util::TransformExt>(t: T) -> Affine {
    t.to_kurbo()
}

/// Whether a font name is one of the Bijoy ("MJ") fonts, whose text is
/// Latin-1 that only looks like Bangla: SutonnyMJ, SolaimanLipiMJ,
/// "Sutonny MJ Bold", ... The "OMJ" fonts (SutonnyOMJ) are their Unicode
/// versions and are not Bijoy.
pub fn is_bijoy_font(name: &str) -> bool {
    let base: String = name
        .split([',', '-', '+'])
        .find(|p| !p.is_empty() && !(p.len() == 6 && p.chars().all(|c| c.is_ascii_uppercase())))
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_uppercase();
    (base.ends_with("MJ") && !base.ends_with("OMJ")) || base.contains("BIJOY")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(name: &str) -> PdfDocument {
        // Reference fonts, whether or not `bundled-fonts` is on.
        static FONTS: std::sync::Once = std::sync::Once::new();
        FONTS.call_once(|| {
            for f in [
                "NotoSerifBengali-Regular.ttf",
                "NotoSerifDevanagari-Regular.ttf",
            ] {
                let path = format!("{}/../../fonts/{f}", env!("CARGO_MANIFEST_DIR"));
                register_reference_font(Arc::new(std::fs::read(path).unwrap()));
            }
        });
        let path = format!("{}/../../tests/{name}", env!("CARGO_MANIFEST_DIR"));
        PdfDocument::open(&Source::open(path).unwrap()).unwrap()
    }

    #[test]
    fn search_finds_words_the_text_layer_breaks() {
        let pdf = open("corpus/pdf/bn.chrome.raw.pdf");
        let raw = pdf.page_text_raw(0).unwrap();
        assert!(raw.find("যুক্তাক্ষরের").is_empty());
        let hits: Vec<PdfMatch> = pdf.search("যুক্তাক্ষরের", 0).collect();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].page, 0);
        assert!(!hits[0].rects.is_empty());
        // Lazy: taking one hit does not need the rest of the document.
        assert_eq!(pdf.search("কর", 0).take(1).count(), 1);
    }

    #[test]
    fn selection_snaps_to_syllables_and_words() {
        let pdf = open("corpus/pdf/bn.chrome.pdf");
        let text = pdf.page_text_cached(0).unwrap();
        let at = text.text.find("যুক্তাক্ষরের").unwrap();
        // Inside the conjunct ক্ত: snaps back to its start.
        let inside = at + "যুক্".len();
        assert_eq!(text.snap(inside), at + "যু".len());
        let word = text.word_at(inside);
        assert_eq!(&text.text[word], "যুক্তাক্ষরের");
        // Hit-testing the word's box lands in the word.
        let r = text.rects(at..at + "যুক্তাক্ষরের".len())[0];
        let hit = text
            .offset_at((r.x0 + r.x1) / 2.0, (r.y0 + r.y1) / 2.0)
            .unwrap();
        assert!(hit >= at && hit <= at + "যুক্তাক্ষরের".len());
        // The cache returns the same extraction.
        assert!(Arc::ptr_eq(&text, &pdf.page_text_cached(0).unwrap()));
    }

    /// A one-page PDF: a 2×2 RGB image (all green) at (50, 50, 100×100)
    /// and a black square at (200, 50, 100×100), on a 400×200 page.
    fn image_pdf(colour_space: &str, pixels: &[u8]) -> Vec<u8> {
        let content = "q 100 0 0 100 50 50 cm /Im Do Q 0 g 200 50 100 100 re f";
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 400 200] /Contents 4 0 R /Resources << /XObject << /Im 5 0 R >> >> >>".to_string(),
            format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
        ];
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (i, o) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
        }
        offsets.push(out.len());
        out.extend(format!("5 0 obj\n<< /Type /XObject /Subtype /Image /Width 2 /Height 2 /ColorSpace /{colour_space} /BitsPerComponent 8 /Length {} >>\nstream\n", pixels.len()).as_bytes());
        out.extend(pixels);
        out.extend(b"\nendstream\nendobj\n");
        let xref = out.len();
        out.extend(b"xref\n0 6\n0000000000 65535 f \n");
        for o in offsets {
            out.extend(format!("{o:010} 00000 n \n").as_bytes());
        }
        out.extend(
            format!("trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
        );
        out
    }

    fn pixel_at(page: &RenderedPage, x: u32, y: u32) -> [u8; 3] {
        let i = ((y * page.width + x) * 4) as usize;
        [page.pixels[i], page.pixels[i + 1], page.pixels[i + 2]]
    }

    #[test]
    fn themes_recolour_text_but_not_colour_images() {
        let green = [0u8, 200, 0].repeat(4);
        let pdf = PdfDocument::open(&Source::from_vec(image_pdf("DeviceRGB", &green))).unwrap();
        let t = Theme::NIGHT;
        let page = pdf.render_page(0, 1.0, &t).unwrap();
        // Top-left origin: the PDF's y = 50..150 is rows 50..150 here too.
        assert_eq!(
            pixel_at(&page, 100, 100),
            [0, 169, 0],
            "image keeps its colour, at 85% on a dark theme"
        );
        assert_eq!(
            pixel_at(&page, 250, 100),
            [t.text.r, t.text.g, t.text.b],
            "black becomes text colour"
        );
        assert_eq!(
            pixel_at(&page, 350, 20),
            [t.background.r, t.background.g, t.background.b]
        );
        // The original theme changes nothing.
        let page = pdf.render_page(0, 1.0, &Theme::ORIGINAL).unwrap();
        assert_eq!(pixel_at(&page, 250, 100), [0, 0, 0]);
        assert_eq!(pixel_at(&page, 350, 20), [255, 255, 255]);
    }

    #[test]
    fn greyscale_images_are_themed_like_scanned_text() {
        let white = [255u8; 4];
        let pdf = PdfDocument::open(&Source::from_vec(image_pdf("DeviceGray", &white))).unwrap();
        let t = Theme::NIGHT;
        let page = pdf.render_page(0, 1.0, &t).unwrap();
        assert_eq!(
            pixel_at(&page, 100, 100),
            [t.background.r, t.background.g, t.background.b]
        );
    }

    /// A PDF from numbered object bodies (object 1 is the catalog).
    fn pdf_from(objects: &[&str]) -> Vec<u8> {
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (i, o) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
        }
        let xref = out.len();
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
        for o in offsets {
            out.extend(format!("{o:010} 00000 n \n").as_bytes());
        }
        out.extend(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                objects.len() + 1
            )
            .as_bytes(),
        );
        out
    }

    fn page_widths(pdf: &PdfDocument) -> Vec<f32> {
        (0..pdf.page_count())
            .map(|i| pdf.page_size(i).unwrap().0)
            .collect()
    }

    #[test]
    fn nested_page_trees_are_walked_by_count() {
        // Root → [node(2 pages: 100, 200), page 300, node(1 page: 400)];
        // the media box of the first node is inherited by its pages.
        let pdf = pdf_from(&[
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Count 4 /Kids [3 0 R 6 0 R 7 0 R] >>",
            "<< /Type /Pages /Parent 2 0 R /Count 2 /Kids [4 0 R 5 0 R] /MediaBox [0 0 100 100] >>",
            "<< /Type /Page /Parent 3 0 R >>",
            "<< /Type /Page /Parent 3 0 R /MediaBox [0 0 200 100] >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 100] >>",
            "<< /Type /Pages /Parent 2 0 R /Count 1 /Kids [8 0 R] >>",
            "<< /Type /Page /Parent 7 0 R /MediaBox [0 0 400 100] >>",
        ]);
        let pdf = PdfDocument::open(&Source::from_vec(pdf)).unwrap();
        // Asked out of order, as a reader jumping around would.
        assert_eq!(pdf.page_size(3).unwrap().0, 400.0);
        assert_eq!(pdf.page_size(0).unwrap().0, 100.0);
        assert_eq!(page_widths(&pdf), vec![100.0, 200.0, 300.0, 400.0]);
        assert!(pdf.page_size(4).is_err());
    }

    #[test]
    fn outlines_resolve_every_kind_of_destination() {
        let pdf = pdf_from(&[
            // 1: catalog, with a name tree for named destinations
            "<< /Type /Catalog /Pages 2 0 R /Outlines 6 0 R /Names << /Dests << /Names [(ch3) [5 0 R /Fit]] >> >> >>",
            "<< /Type /Pages /Count 3 /Kids [3 0 R 4 0 R 5 0 R] >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] >>",
            "<< /Type /Outlines /First 7 0 R /Last 9 0 R /Count 3 >>",
            // 7: explicit destination, with a child using a GoTo action
            "<< /Title (Chapter 1) /Parent 6 0 R /Next 9 0 R /First 8 0 R /Dest [3 0 R /XYZ 0 0 0] >>",
            "<< /Title <FEFF0985099509CD09B709B0> /Parent 7 0 R /A << /S /GoTo /D [4 0 R /Fit] >> >>",
            // 9: a named destination, then a loop back to 7
            "<< /Title (Chapter\t3) /Parent 6 0 R /Dest (ch3) /Next 7 0 R >>",
        ]);
        let pdf = PdfDocument::open(&Source::from_vec(pdf)).unwrap();
        let toc = pdf.outline();
        let got: Vec<(&str, usize, Option<usize>)> = toc
            .iter()
            .map(|i| (i.title.as_str(), i.level, i.page))
            .collect();
        assert_eq!(
            got,
            vec![
                ("Chapter 1", 0, Some(0)),
                ("অক্ষর", 1, Some(1)),
                ("Chapter 3", 0, Some(2))
            ]
        );
        // No outlines: empty, not an error.
        let _ = open("fixtures/small.pdf").outline();
    }

    #[test]
    fn thumbnails_fit_the_requested_size() {
        let pdf = open("fixtures/indic.pdf");
        let t = pdf.thumbnail(0, 200, &Theme::PAPER).unwrap();
        assert_eq!(t.width.max(t.height), 200);
    }

    #[test]
    fn a_page_tree_that_lies_about_its_count_falls_back() {
        // Claims 3 pages, holds 2.
        let pdf = pdf_from(&[
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Count 3 /Kids [3 0 R 4 0 R] >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] >>",
        ]);
        let pdf = PdfDocument::open(&Source::from_vec(pdf)).unwrap();
        assert!(pdf.page_size(2).is_err());
        assert_eq!(page_widths(&pdf), vec![100.0, 200.0]);
        // A flat tree whose kid is really a node: also detected.
        let pdf = pdf_from(&[
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Count 2 /Kids [3 0 R 5 0 R] >>",
            "<< /Type /Pages /Parent 2 0 R /Count 1 /Kids [4 0 R] >>",
            "<< /Type /Page /Parent 3 0 R /MediaBox [0 0 100 100] >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] >>",
        ]);
        let pdf = PdfDocument::open(&Source::from_vec(pdf)).unwrap();
        assert_eq!(page_widths(&pdf), vec![100.0, 200.0]);
    }

    #[test]
    fn tiles_match_the_whole_page_and_can_be_cancelled() {
        let pdf = open("fixtures/indic.pdf");
        let whole = pdf.render_page(0, 1.0, &Theme::NIGHT).unwrap();
        let (w, h) = (whole.width, whole.height);
        let half = h / 2;
        let mut top = vec![0u8; (w * half * 4) as usize];
        let mut bottom = vec![0u8; (w * (h - half) * 4) as usize];
        {
            let mut tiles: Vec<(Tile, &mut [u8])> = vec![
                (Tile::new(0, 0, w, half), &mut top),
                (Tile::new(0, half, w, h - half), &mut bottom),
            ];
            assert_eq!(
                pdf.render_tiles(0, 1.0, &Theme::NIGHT, &mut tiles, &|| false)
                    .unwrap(),
                2
            );
        }
        let row = (w * 4) as usize;
        // Anti-aliasing at the seam can differ by a step; compare away from it.
        assert_eq!(
            &top[..row * (half as usize - 2)],
            &whole.pixels[..row * (half as usize - 2)]
        );
        assert_eq!(
            &bottom[row * 2..],
            &whole.pixels[row * (half as usize + 2)..]
        );
        // Drawn again with the shared cache: identical.
        let again = pdf.render_page(0, 1.0, &Theme::NIGHT).unwrap();
        assert_eq!(again.pixels, whole.pixels);
        // Cancelled after the first tile.
        let mut tiles: Vec<(Tile, &mut [u8])> = vec![
            (Tile::new(0, 0, w, half), &mut top),
            (Tile::new(0, half, w, h - half), &mut bottom),
        ];
        let calls = std::cell::Cell::new(0);
        let n = pdf
            .render_tiles(0, 1.0, &Theme::NIGHT, &mut tiles, &|| {
                calls.set(calls.get() + 1);
                calls.get() > 1
            })
            .unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn the_shared_cache_is_bounded_and_survives_threads() {
        let pdf = std::sync::Arc::new(open("fixtures/indic.pdf"));
        let reference = pdf.render_page(0, 0.5, &Theme::PAPER).unwrap().pixels;
        let len = reference.len();
        let threads: Vec<_> = (0..4)
            .map(|_| {
                let pdf = pdf.clone();
                std::thread::spawn(move || {
                    for _ in 0..10 {
                        assert_eq!(
                            pdf.render_page(0, 0.5, &Theme::PAPER).unwrap().pixels.len(),
                            len
                        );
                    }
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        assert_eq!(
            pdf.render_page(0, 0.5, &Theme::PAPER).unwrap().pixels,
            reference
        );
    }

    #[test]
    fn recognizes_bijoy_fonts() {
        for name in [
            "SutonnyMJ",
            "SolaimanLipiMJ,Italic",
            "Sutonny MJ",
            "BijoyBaijayanta",
        ] {
            assert!(is_bijoy_font(name), "{name}");
        }
        for name in [
            "NotoSerifBengali-Regular",
            "Kalpurush",
            "TimesNewRomanPSMT",
            "MJollnir",
            "SutonnyOMJ",
            "SutonnyOMJ-Bold",
        ] {
            assert!(!is_bijoy_font(name), "{name}");
        }
    }

    #[test]
    fn collects_glyphs_with_positions_and_fonts() {
        let pdf = open("corpus/pdf/bn.chrome.pdf");
        let (w, h) = pdf.page_size(0).unwrap();
        let page = pdf.glyphs(0).unwrap();
        assert!(page.glyphs.len() > 300, "{} glyphs", page.glyphs.len());
        assert!(
            page.fonts
                .iter()
                .any(|f| f.name.as_deref() == Some("NotoSerifBengali-Regular"))
        );
        for g in &page.glyphs {
            assert!(g.origin.0 >= 0.0 && g.origin.0 <= w && g.origin.1 >= 0.0 && g.origin.1 <= h);
            assert!((10.0..30.0).contains(&g.size), "size {}", g.size);
        }
        // Text runs top to bottom.
        let first = page.glyphs.first().unwrap().origin.1;
        let last = page.glyphs.last().unwrap().origin.1;
        assert!(first < last);
    }
}

#[cfg(test)]
mod turn_tests {
    use super::Turn;

    #[test]
    fn quarter_turns_round_trip() {
        let (w, h) = (3u32, 5u32);
        let img: Vec<u8> = (0..w * h * 4).map(|i| (i * 7 % 251) as u8).collect();
        // A quarter turn each way and a half turn; the inverse of a
        // rotation is its transpose.
        for m in [[0, 1, -1, 0], [0, -1, 1, 0], [-1, 0, 0, -1]] {
            let t = Turn(m);
            let back = Turn([m[0], m[2], m[1], m[3]]);
            let (dw, dh, shown) = back.apply(w, h, &img);
            assert_eq!(t.swaps(), (dw, dh) == (h, w));
            let (uw, uh, upright) = t.apply(dw, dh, &shown);
            assert_eq!((uw, uh), (w, h));
            assert_eq!(upright, img, "{m:?}");
        }
        assert!(Turn::from_affine(hayro::kurbo::Affine::IDENTITY).is_none());
        assert!(Turn::from_affine(hayro::kurbo::Affine::scale(2.0)).is_none());
    }
}
