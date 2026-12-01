//! What one laid-out screen shows, for the app: its pictures (to zoom and
//! share, screen R08) and its paragraphs (one TalkBack node each, X12).
//!
//! A screen is a [`Page`] laid out from a [`Part`] of a book chapter;
//! places come out as locators of the book chapter, as everywhere else.

use crate::flow::image::{DecodedImage, ImageProvider, resize};
use crate::flow::{BlockKind, Page, Position};
use crate::parts::Part;
use crate::reading::Locator;

/// A picture on a screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    /// The picture's block in its book chapter: the id `renderPicture`
    /// takes. The same picture keeps it on any layout.
    pub id: usize,
    /// Its source, as the book names it (for the image provider).
    pub src: String,
    /// Where it is drawn: left, top, right, bottom in screen pixels.
    pub rect: [f32; 4],
    /// The picture's own size in pixels (a PDF region at 2 pixels a
    /// point).
    pub width_px: u32,
    pub height_px: u32,
    /// Its alt text (a PDF picture's labels, a wide table's cells).
    pub alt: String,
    /// A wide PDF table shown as a picture, not a picture.
    pub table: bool,
}

impl Picture {
    pub fn to_json(&self) -> String {
        crate::json::Obj::new()
            .num("id", self.id as f64)
            .nums("box", &self.rect.map(round1))
            .num("width_px", f64::from(self.width_px))
            .num("height_px", f64::from(self.height_px))
            .str("alt", &self.alt)
            .str("kind", if self.table { "table" } else { "image" })
            .end()
    }
}

/// Pixels to one decimal place, so boxes read cleanly.
fn round1(v: f32) -> f64 {
    (f64::from(v) * 10.0).round() / 10.0
}

/// Whether an image source names a wide table drawn as a picture.
fn is_table(src: &str) -> bool {
    #[cfg(feature = "pdf")]
    return crate::pdf::reflow::is_table_source(src);
    #[cfg(not(feature = "pdf"))]
    {
        let _ = src;
        false
    }
}

/// The pictures on `page`, a screen of `part`, in reading order.
/// `images` gives their own sizes; without it, or for a picture it cannot
/// read, the drawn size is given.
pub fn pictures_on_screen(
    part: &Part,
    page: &Page,
    images: Option<&dyn ImageProvider>,
) -> Vec<Picture> {
    page.images
        .iter()
        .map(|img| {
            let own = images.and_then(|p| p.size(&img.src));
            let (width_px, height_px) = own.unwrap_or((
                img.width.round().max(1.0) as u32,
                img.height.round().max(1.0) as u32,
            ));
            Picture {
                id: part.to_chapter(Position::new(img.block, 0)).block,
                src: img.src.clone(),
                rect: [img.x, img.y, img.x + img.width, img.y + img.height],
                width_px,
                height_px,
                alt: part
                    .doc
                    .blocks
                    .get(img.block)
                    .map(|b| b.text.split_whitespace().collect::<Vec<_>>().join(" "))
                    .unwrap_or_default(),
                table: is_table(&img.src),
            }
        })
        .collect()
}

/// A picture drawn for zooming or sharing.
pub struct DrawnPicture {
    /// Its size in the buffer (top left); the rest is clear.
    pub width: u32,
    pub height: u32,
    /// Premultiplied RGBA, `width * height * 4` bytes of the box asked for.
    pub rgba: Vec<u8>,
}

/// Draws the whole picture `src` fitted into a `width` x `height` box
/// (top left, its shape kept, the rest clear), at that size: a PDF region
/// is drawn from the page at the scale it needs, so a bigger box is a
/// sharper picture. `None` when the picture can't be read.
pub fn render_picture(
    images: &dyn ImageProvider,
    src: &str,
    width: u32,
    height: u32,
) -> Option<DrawnPicture> {
    let mut rgba = vec![0u8; width as usize * height as usize * 4];
    let (w, h) = render_picture_into(images, src, width, height, &mut rgba)?;
    Some(DrawnPicture {
        width: w,
        height: h,
        rgba,
    })
}

/// [`render_picture`] straight into `out` (premultiplied RGBA, rows of
/// `width * 4` bytes, at least `width * height * 4` long): no second
/// buffer of the box's size. Gives the size drawn.
pub fn render_picture_into(
    images: &dyn ImageProvider,
    src: &str,
    width: u32,
    height: u32,
    out: &mut [u8],
) -> Option<(u32, u32)> {
    let need = width as usize * height as usize * 4;
    if width == 0 || height == 0 || out.len() < need {
        return None;
    }
    let (iw, ih) = images.size(src)?;
    let fit =
        (f64::from(width) / f64::from(iw.max(1))).min(f64::from(height) / f64::from(ih.max(1)));
    let w = ((f64::from(iw) * fit).round() as u32).clamp(1, width);
    let h = ((f64::from(ih) * fit).round() as u32).clamp(1, height);
    let img: DecodedImage = images.decoded(src, w, h)?;
    let pixels = if (img.width, img.height) == (w, h) {
        img.rgba
    } else {
        resize(&img, w, h)
    };
    out[..need].fill(0);
    for y in 0..h as usize {
        let src_row = &pixels[y * w as usize * 4..][..w as usize * 4];
        let dst_row = &mut out[y * width as usize * 4..][..w as usize * 4];
        for (d, s) in dst_row
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(src_row.as_chunks::<4>().0)
        {
            let a = u16::from(s[3]);
            for k in 0..3 {
                d[k] = ((u16::from(s[k]) * a + 127) / 255) as u8;
            }
            d[3] = s[3];
        }
    }
    Some((w, h))
}

/// What a paragraph on a screen is, for TalkBack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParagraphKind {
    Paragraph,
    /// A heading and its level, 1 to 6.
    Heading(u8),
    Quote,
    List,
    Picture,
}

impl ParagraphKind {
    fn of(kind: BlockKind) -> Self {
        match kind {
            BlockKind::Heading(l) => ParagraphKind::Heading(l),
            BlockKind::Quote => ParagraphKind::Quote,
            BlockKind::ListItem => ParagraphKind::List,
            BlockKind::Image => ParagraphKind::Picture,
            BlockKind::Paragraph | BlockKind::Preformatted => ParagraphKind::Paragraph,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ParagraphKind::Paragraph => "paragraph",
            ParagraphKind::Heading(_) => "heading",
            ParagraphKind::Quote => "quote",
            ParagraphKind::List => "list",
            ParagraphKind::Picture => "picture",
        }
    }

    /// A heading's level; 0 for the others.
    pub fn level(self) -> u8 {
        match self {
            ParagraphKind::Heading(l) => l,
            _ => 0,
        }
    }
}

/// The part of one paragraph (block) shown on a screen.
#[derive(Clone, Debug, PartialEq)]
pub struct ScreenParagraph {
    pub start: Locator,
    pub end: Locator,
    /// The text shown on this screen; a picture's alt text.
    pub text: String,
    /// Left, top, right, bottom in screen pixels.
    pub rect: [f32; 4],
    pub kind: ParagraphKind,
}

impl ScreenParagraph {
    pub fn to_json(&self) -> String {
        crate::json::Obj::new()
            .str("start", &self.start.to_string())
            .str("end", &self.end.to_string())
            .str("text", &self.text)
            .nums("box", &self.rect.map(round1))
            .str("kind", self.kind.name())
            .num("level", f64::from(self.kind.level()))
            .end()
    }
}

/// The paragraphs on `page`, a screen of `part` (of book chapter
/// `chapter`), in reading order: one per block, only the lines this
/// screen shows, with their box. A picture is one, its text its alt.
pub fn paragraphs_on_screen(chapter: usize, part: &Part, page: &Page) -> Vec<ScreenParagraph> {
    // Block, text range and box, in block order.
    let mut found: Vec<(usize, usize, usize, [f32; 4])> = Vec::new();
    let mut add = |block: usize, start: usize, end: usize, r: [f32; 4]| {
        if let Some(last) = found.iter_mut().rev().find(|f| f.0 == block) {
            last.1 = last.1.min(start);
            last.2 = last.2.max(end);
            last.3 = [
                last.3[0].min(r[0]),
                last.3[1].min(r[1]),
                last.3[2].max(r[2]),
                last.3[3].max(r[3]),
            ];
        } else {
            found.push((block, start, end, r));
        }
    };
    for line in &page.lines {
        add(
            line.block,
            line.range.start,
            line.range.end,
            [line.left, line.top, line.right, line.bottom],
        );
    }
    for img in &page.images {
        let len = part.doc.blocks.get(img.block).map_or(0, |b| b.text.len());
        add(
            img.block,
            0,
            len,
            [img.x, img.y, img.x + img.width, img.y + img.height],
        );
    }
    found.sort_by_key(|f| (f.0, f.1));
    found
        .into_iter()
        .filter_map(|(block, start, end, rect)| {
            let b = part.doc.blocks.get(block)?;
            let end = end.min(b.text.len());
            let start = start.min(end);
            let text = b.text.get(start..end).unwrap_or("");
            let text = if b.kind == BlockKind::Image {
                text.split_whitespace().collect::<Vec<_>>().join(" ")
            } else {
                text.trim().to_string()
            };
            let at = |offset: usize| {
                let p = part.to_chapter(Position::new(block, offset));
                Locator::Flow {
                    chapter,
                    block: p.block,
                    offset: p.offset,
                }
            };
            Some(ScreenParagraph {
                start: at(start),
                end: at(end),
                text,
                rect,
                kind: ParagraphKind::of(b.kind),
            })
        })
        .collect()
}
