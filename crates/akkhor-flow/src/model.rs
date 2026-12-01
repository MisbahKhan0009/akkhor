//! The one document model every reflowable format is converted into.
//!
//! A document is a flat list of blocks (paragraphs, headings, images, ...).
//! Each block holds its text as one string plus style spans over byte
//! ranges, and the block-level style the book's CSS gave it. Reading
//! positions are `(block, byte offset)`, so they survive any change of font,
//! size or screen.

use crate::css::{Align, Decl, ElementInfo, Stylesheet, parse_declarations};
use crate::markup::{Token, Tokenizer};

/// A place in a document: a block and a byte offset into its text.
/// Positions order the way the text reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Position {
    pub block: usize,
    pub offset: usize,
}

impl Position {
    pub fn new(block: usize, offset: usize) -> Self {
        Self { block, offset }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StyleSpan {
    pub start: usize,
    pub end: usize,
    pub style: Style,
}

/// A link over a byte range of a block's text: `href` as the book wrote it
/// (a path and fragment inside the book, or a URL outside it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkSpan {
    pub start: usize,
    pub end: usize,
    pub href: String,
    /// Marked as a note reference (`epub:type="noteref"`, `role=
    /// "doc-noteref"`, FB2 `type="note"`).
    pub note: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Paragraph,
    /// Heading level 1 to 6.
    Heading(u8),
    Quote,
    ListItem,
    Preformatted,
    /// An image; `Block::image` holds its source and `text` its alt text.
    Image,
}

/// Block-level presentation from the book's CSS. `None` means "not set":
/// the layout uses its own default.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlockStyle {
    pub align: Option<Align>,
    /// First-line indent, in ems.
    pub indent: Option<f32>,
    /// Space above and below, in ems.
    pub margin_top: Option<f32>,
    pub margin_bottom: Option<f32>,
    /// Font size relative to the body text.
    pub font_scale: Option<f32>,
    pub page_break_before: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub kind: BlockKind,
    /// Text with whitespace collapsed. A `'\n'` is a forced line break.
    pub text: String,
    pub spans: Vec<StyleSpan>,
    /// Links, in text order.
    pub links: Vec<LinkSpan>,
    pub style: BlockStyle,
    /// Source path or URL of an image block, as written in the book.
    pub image: Option<String>,
}

impl Block {
    pub fn paragraph(text: impl Into<String>) -> Self {
        Block {
            kind: BlockKind::Paragraph,
            text: text.into(),
            spans: Vec::new(),
            links: Vec::new(),
            style: BlockStyle::default(),
            image: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Document {
    pub blocks: Vec<Block>,
    /// BCP 47 language from the source, if it declared one.
    pub lang: Option<String>,
    /// Where each element id (`id`, or `name` on `<a>`) sits, in document
    /// order: link targets.
    pub anchors: Vec<(String, Position)>,
    /// Ids of elements marked as notes (`epub:type` footnote, endnote or
    /// rearnote; `role` doc-footnote or doc-endnote; not ARIA `note`, which
    /// is a callout).
    pub notes: Vec<String>,
}

impl Document {
    /// The same document with no blocks or anchors (its language kept).
    pub fn clone_empty(&self) -> Document {
        Document {
            blocks: Vec::new(),
            lang: self.lang.clone(),
            anchors: Vec::new(),
            notes: Vec::new(),
        }
    }

    /// Where the element with id `id` is.
    pub fn anchor(&self, id: &str) -> Option<Position> {
        self.anchors.iter().find(|(a, _)| a == id).map(|(_, p)| *p)
    }

    /// Builds a document from HTML or XHTML (EPUB chapters, MOBI text).
    /// `<style>` blocks and `style` attributes are honoured.
    pub fn from_html(html: &str) -> Self {
        Self::from_html_with_css(html, &[])
    }

    /// Like [`from_html`](Self::from_html), with linked stylesheets the
    /// caller has already loaded (EPUB `<link rel="stylesheet">`).
    pub fn from_html_with_css(html: &str, stylesheets: &[&str]) -> Self {
        let mut b = Builder::default();
        for css in stylesheets {
            b.sheet.add(css);
        }
        for tok in Tokenizer::new(html) {
            b.token(tok);
        }
        b.finish()
    }

    /// Builds a document from plain text. Files that separate paragraphs
    /// with blank lines (and may hard-wrap lines inside them) are read that
    /// way; files with one paragraph per line, common for Bangla text, keep
    /// every line as its own paragraph.
    pub fn from_plain_text(text: &str) -> Self {
        let mut doc = Document::default();
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let lines = text.lines().filter(|l| !l.trim().is_empty()).count();
        let blank_separated = text.matches("\n\n").count();
        let one_per_line = lines >= 8 && blank_separated * 8 < lines;
        let paragraphs: Box<dyn Iterator<Item = &str>> = if one_per_line {
            Box::new(text.lines())
        } else {
            Box::new(text.split("\n\n"))
        };
        for para in paragraphs.map(str::trim).filter(|p| !p.is_empty()) {
            doc.blocks.push(Block::paragraph(collapse_ws(para)));
        }
        doc
    }

    /// Total characters, a rough measure of length for progress bars.
    pub fn char_count(&self) -> usize {
        self.blocks.iter().map(|b| b.text.chars().count()).sum()
    }
}

/// `href`s of `<link rel="stylesheet">` elements, in document order.
pub fn linked_stylesheets(html: &str) -> Vec<String> {
    let mut out = Vec::new();
    for tok in Tokenizer::new(html) {
        match tok {
            Token::Start { name, attrs, .. } if name == "link" => {
                let get = |k: &str| attrs.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str());
                if get("rel").is_some_and(|r| r.to_ascii_lowercase().contains("stylesheet"))
                    && let Some(href) = get("href")
                {
                    out.push(href.to_string());
                }
            }
            Token::Start { name, .. } if name == "body" => break,
            _ => {}
        }
    }
    out
}

/// Inherited computed style of an open element.
#[derive(Clone, Debug, Default)]
struct Computed {
    bold: bool,
    italic: bool,
    hidden: bool,
    pre: bool,
    align: Option<Align>,
    indent: Option<f32>,
    font_scale: Option<f32>,
}

struct Frame {
    computed: Computed,
    opens_block: bool,
}

/// Deeper nesting than this is treated as flat: real books never get close,
/// and it bounds the work hostile files can cause.
const MAX_DEPTH: usize = 256;

#[derive(Default)]
struct Builder {
    doc: Document,
    sheet: Stylesheet,
    stack: Vec<Frame>,
    /// Selector facts of the open elements, parallel to `stack`.
    infos: Vec<ElementInfo>,
    kind: Option<BlockKind>,
    block_style: Option<BlockStyle>,
    text: String,
    spans: Vec<StyleSpan>,
    span_start: usize,
    /// Text of the `<style>` element being read.
    css: Option<String>,
    /// Links of the block being read.
    links: Vec<LinkSpan>,
    /// Open `<a href>` elements: stack depth, start in `text`, target,
    /// whether it is marked as a note reference.
    open_links: Vec<(usize, usize, String, bool)>,
    /// Ids met in the block being read, with their offset in `text`.
    pending_anchors: Vec<(String, usize)>,
}

/// Whether the innermost open element hides its content.
fn c_hidden_parent(stack: &[Frame]) -> bool {
    stack.last().is_some_and(|f| f.computed.hidden)
}

const VOID: &[&str] = &[
    "br", "img", "image", "hr", "meta", "link", "input", "col", "area", "base", "wbr", "source",
];

impl Builder {
    fn top(&self) -> Computed {
        self.stack
            .last()
            .map(|f| f.computed.clone())
            .unwrap_or_default()
    }

    fn style(&self) -> Style {
        let c = self.top();
        Style {
            bold: c.bold,
            italic: c.italic,
        }
    }

    fn token(&mut self, tok: Token<'_>) {
        match tok {
            Token::Start {
                name,
                attrs,
                self_closing,
            } => self.open(name, attrs, self_closing),
            Token::End { name } => self.close(&name),
            Token::Text(t) => {
                if let Some(css) = self.css.as_mut() {
                    css.push_str(&t);
                } else if !self.top().hidden {
                    self.push_text(&t);
                }
            }
        }
    }

    fn open(&mut self, name: String, attrs: Vec<(String, String)>, self_closing: bool) {
        let get = |k: &str| attrs.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone());
        if name == "html"
            && let Some(lang) = get("lang")
        {
            self.doc.lang = Some(lang);
        }
        let info = ElementInfo {
            id: get("id"),
            classes: get("class")
                .map(|c| c.split_whitespace().map(String::from).collect())
                .unwrap_or_default(),
            name,
        };
        if !c_hidden_parent(&self.stack) {
            let id = info
                .id
                .clone()
                .or_else(|| (info.name == "a").then(|| get("name")).flatten());
            if let Some(id) = id.filter(|i| !i.is_empty()) {
                // `epub:type` arrives as `type` (names lose their prefix).
                let kinds = format!(
                    "{} {}",
                    get("type").unwrap_or_default(),
                    get("role").unwrap_or_default()
                )
                .to_ascii_lowercase();
                if kinds.split_whitespace().any(|k| {
                    matches!(
                        k,
                        "footnote" | "endnote" | "rearnote" | "doc-footnote" | "doc-endnote"
                    )
                }) {
                    self.doc.notes.push(id.clone());
                }
                self.pending_anchors.push((id, self.text.len()));
            }
        }
        let mut decls = self.sheet.matching(&info, &self.infos);
        if let Some(inline) = get("style") {
            decls.extend(parse_declarations(&inline));
        }

        // Computed style: inherit, apply the element's defaults, then CSS.
        let parent = self.top();
        let mut c = parent.clone();
        let name = info.name.as_str();
        match name {
            "b" | "strong" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "th" => c.bold = true,
            "i" | "em" | "cite" | "dfn" | "var" => c.italic = true,
            "head" | "script" | "style" | "title" | "template" => c.hidden = true,
            "pre" => c.pre = true,
            _ => {}
        }
        let mut block = BlockStyle::default();
        for d in &decls {
            match *d {
                Decl::Bold(v) => c.bold = v,
                Decl::Italic(v) => c.italic = v,
                Decl::DisplayNone(v) => c.hidden |= v,
                Decl::TextAlign(a) => c.align = Some(a),
                Decl::TextIndent(v) => c.indent = Some(v),
                Decl::FontSize(f) => c.font_scale = Some(parent.font_scale.unwrap_or(1.0) * f),
                Decl::MarginTop(v) => block.margin_top = Some(v),
                Decl::MarginBottom(v) => block.margin_bottom = Some(v),
                Decl::PageBreakBefore(v) => block.page_break_before = v,
            }
        }

        // Images become blocks of their own.
        if (name == "img" || name == "image") && !c.hidden {
            let src = get("src").or_else(|| get("href"));
            if let Some(src) = src {
                // An id on the picture names the picture's block.
                let own: Vec<(String, usize)> = self
                    .pending_anchors
                    .iter()
                    .filter(|(_, at)| *at == self.text.len())
                    .cloned()
                    .collect();
                self.pending_anchors
                    .retain(|(_, at)| *at != self.text.len());
                self.flush();
                let at = Position::new(self.doc.blocks.len(), 0);
                self.doc
                    .anchors
                    .extend(own.into_iter().map(|(id, _)| (id, at)));
                let alt = get("alt").unwrap_or_default();
                // A picture inside a link leads where the link does.
                let links = self
                    .open_links
                    .last()
                    .map(|(_, _, href, note)| LinkSpan {
                        start: 0,
                        end: alt.len(),
                        href: href.clone(),
                        note: *note,
                    })
                    .into_iter()
                    .collect();
                self.doc.blocks.push(Block {
                    kind: BlockKind::Image,
                    text: alt,
                    spans: Vec::new(),
                    links,
                    style: block,
                    image: Some(src),
                });
            }
            return;
        }
        if name == "br" {
            if !c.hidden {
                self.push_break();
            }
            return;
        }

        let kind = block_kind(name);
        let opens_block = kind.is_some() || is_block(name) || name == "pre";
        if opens_block && !c.hidden {
            self.flush();
            self.kind = kind.or(if name == "pre" {
                Some(BlockKind::Preformatted)
            } else {
                None
            });
            block.align = c.align;
            block.indent = c.indent;
            block.font_scale = c.font_scale;
            // A page break carried from an empty element before this one.
            let carried = self.block_style.take().is_some_and(|b| b.page_break_before);
            block.page_break_before |= carried;
            self.block_style = Some(block);
        }
        if self_closing || VOID.contains(&name) || self.stack.len() >= MAX_DEPTH {
            return;
        }
        if name == "style" {
            self.css = Some(String::new());
        }
        self.close_span();
        let is_link = info.name == "a" && !c.hidden;
        self.stack.push(Frame {
            computed: c,
            opens_block,
        });
        self.infos.push(info);
        self.span_start = self.text.len();
        if is_link && let Some(href) = get("href").filter(|h| !h.trim().is_empty()) {
            // `epub:type` and FB2's `type` both arrive as `type`.
            let marks = format!(
                "{} {}",
                get("type").unwrap_or_default(),
                get("role").unwrap_or_default()
            )
            .to_ascii_lowercase();
            let note = marks
                .split_whitespace()
                .any(|k| matches!(k, "noteref" | "doc-noteref" | "note"));
            self.open_links.push((
                self.stack.len(),
                self.text.len(),
                href.trim().to_string(),
                note,
            ));
        }
    }

    fn close(&mut self, name: &str) {
        let Some(at) = self.infos.iter().rposition(|i| i.name == name) else {
            return; // stray end tag
        };
        self.close_span();
        let mut block_closed = false;
        while self.stack.len() > at {
            let depth = self.stack.len();
            while let Some(&(d, start, _, _)) = self.open_links.last() {
                if d < depth {
                    break;
                }
                let (_, _, href, note) = self.open_links.pop().expect("just looked");
                // The link ends at its last letter, not a space after it.
                let end = self.text.trim_end_matches(' ').len();
                if end > start {
                    self.links.push(LinkSpan {
                        start,
                        end,
                        href,
                        note,
                    });
                }
            }
            let f = self.stack.pop().expect("non-empty");
            let info = self.infos.pop().expect("parallel to stack");
            block_closed |= f.opens_block && !f.computed.hidden;
            if info.name == "style"
                && let Some(css) = self.css.take()
            {
                self.sheet.add(&css);
            }
        }
        if block_closed {
            self.flush();
        }
        self.span_start = self.text.len();
    }

    fn close_span(&mut self) {
        let style = self.style();
        if style != Style::default() && self.text.len() > self.span_start {
            match self.spans.last_mut() {
                // Extend the previous span when the style simply continues.
                Some(last) if last.end == self.span_start && last.style == style => {
                    last.end = self.text.len()
                }
                _ => self.spans.push(StyleSpan {
                    start: self.span_start,
                    end: self.text.len(),
                    style,
                }),
            }
        }
        self.span_start = self.text.len();
    }

    fn push_text(&mut self, t: &str) {
        if self.top().pre {
            self.text.push_str(t);
            return;
        }
        for c in t.chars() {
            if c.is_ascii_whitespace() {
                if !self.text.is_empty() && !self.text.ends_with([' ', '\n']) {
                    self.text.push(' ');
                }
            } else {
                self.text.push(c);
            }
        }
    }

    /// An explicit `<br>`.
    fn push_break(&mut self) {
        trim_trailing_space(&mut self.text);
        self.text.push('\n');
    }

    fn flush(&mut self) {
        self.close_span();
        let kind = self.kind.take().unwrap_or(BlockKind::Paragraph);
        let top = self.top();
        let style = self.block_style.take().unwrap_or_else(|| BlockStyle {
            align: top.align,
            indent: top.indent,
            font_scale: top.font_scale,
            ..Default::default()
        });
        // A link still open where the block ends goes on in the next one.
        for (_, start, href, note) in &mut self.open_links {
            if self.text.len() > *start {
                self.links.push(LinkSpan {
                    start: *start,
                    end: self.text.len(),
                    href: href.clone(),
                    note: *note,
                });
            }
            *start = 0;
        }
        let text = std::mem::take(&mut self.text);
        let mut spans = std::mem::take(&mut self.spans);
        let mut links = std::mem::take(&mut self.links);
        let trimmed_end = text.trim_end().len();
        let lead = text.len() - text.trim_start().len();
        if trimmed_end > lead {
            let text = text[lead..trimmed_end].to_string();
            let fit = |start: &mut usize, end: &mut usize| {
                *start = start.saturating_sub(lead).min(text.len());
                *end = end.saturating_sub(lead).min(text.len());
                *end > *start
            };
            spans.retain_mut(|s| fit(&mut s.start, &mut s.end));
            links.retain_mut(|l| fit(&mut l.start, &mut l.end));
            let block = self.doc.blocks.len();
            for (id, at) in self.pending_anchors.drain(..) {
                let offset = at.saturating_sub(lead).min(text.len());
                self.doc.anchors.push((id, Position::new(block, offset)));
            }
            self.doc.blocks.push(Block {
                kind,
                text,
                spans,
                links,
                style,
                image: None,
            });
        } else {
            // Ids of an empty element name the start of the next block.
            for (_, at) in &mut self.pending_anchors {
                *at = 0;
            }
            if style.page_break_before {
                // An empty element that only asks for a page break: carry
                // it to the next block.
                self.block_style = Some(BlockStyle {
                    page_break_before: true,
                    ..Default::default()
                });
            }
        }
        self.span_start = 0;
    }

    fn finish(mut self) -> Document {
        self.flush();
        // Ids after the last text name the end.
        let end = match self.doc.blocks.len() {
            0 => Position::new(0, 0),
            n => Position::new(n - 1, self.doc.blocks[n - 1].text.len()),
        };
        for (id, _) in self.pending_anchors.drain(..) {
            self.doc.anchors.push((id, end));
        }
        self.doc
    }
}

fn trim_trailing_space(s: &mut String) {
    while s.ends_with(' ') {
        s.pop();
    }
}

fn block_kind(name: &str) -> Option<BlockKind> {
    Some(match name {
        "p" => BlockKind::Paragraph,
        "h1" => BlockKind::Heading(1),
        "h2" => BlockKind::Heading(2),
        "h3" => BlockKind::Heading(3),
        "h4" => BlockKind::Heading(4),
        "h5" => BlockKind::Heading(5),
        "h6" => BlockKind::Heading(6),
        "blockquote" => BlockKind::Quote,
        "li" | "dd" | "dt" => BlockKind::ListItem,
        // FictionBook
        "v" => BlockKind::Paragraph,
        _ => return None,
    })
}

fn is_block(name: &str) -> bool {
    matches!(
        name,
        "div"
            | "section"
            | "article"
            | "body"
            | "ul"
            | "ol"
            | "dl"
            | "table"
            | "tr"
            | "td"
            | "th"
            | "hr"
            | "figure"
            | "figcaption"
            | "header"
            | "footer"
            | "nav"
            | "aside"
            | "main"
            | "svg"
            | "poem"
            | "stanza"
            | "epigraph"
    )
}

fn collapse_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for word in s.split_ascii_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

#[cfg(test)]
mod tests {

    #[test]
    fn links_and_anchors() {
        let doc = Document::from_html(
            r##"<h1 id="top">Title</h1>
            <p>See <a href="notes.xhtml#n1">note <b>one</b></a> and <a href="https://x.org/">the site</a> here.</p>
            <p id="p2"><a name="old">Old</a> style <a href="#top">anchor</a></p>
            <div id="empty"></div>
            <p>After <span id="mid">middle</span>.</p>
            <img id="pic" src="a.png" alt="A"/>
            <p><a href="#p2">Over
            two</a></p><span id="last"></span>"##,
        );
        let b1 = &doc.blocks[1];
        assert_eq!(b1.text, "See note one and the site here.");
        let l: Vec<(&str, &str)> = b1
            .links
            .iter()
            .map(|l| (&b1.text[l.start..l.end], l.href.as_str()))
            .collect();
        assert_eq!(
            l,
            [
                ("note one", "notes.xhtml#n1"),
                ("the site", "https://x.org/")
            ]
        );
        assert_eq!(doc.blocks[2].links[0].href, "#top");
        assert_eq!(doc.anchor("top"), Some(Position::new(0, 0)));
        assert_eq!(doc.anchor("p2"), Some(Position::new(2, 0)));
        assert_eq!(doc.anchor("old"), Some(Position::new(2, 0)));
        // An empty element's id names the next block's start.
        assert_eq!(doc.anchor("empty"), Some(Position::new(3, 0)));
        assert_eq!(doc.anchor("mid"), Some(Position::new(3, 6)));
        assert_eq!(doc.anchor("pic"), Some(Position::new(4, 0)));
        assert_eq!(doc.blocks[4].kind, BlockKind::Image);
        assert_eq!(doc.blocks[5].text, "Over two");
        assert_eq!(doc.blocks[5].links[0].end, 8, "link covers the whole text");
        assert_eq!(doc.anchor("last"), Some(Position::new(5, 8)));
        assert_eq!(doc.anchor("nope"), None);
        // A linked picture carries its link.
        let d =
            Document::from_html("<p><a href='ch2.xhtml'><img src='next.png' alt='Next'/></a></p>");
        let pic = d
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::Image)
            .unwrap();
        assert_eq!(pic.links[0].href, "ch2.xhtml");
        // A space after a link stays between the words.
        let d = Document::from_html("<p><a href='#x'>one </a>two</p>");
        assert_eq!(d.blocks[0].text, "one two");
        assert_eq!(d.blocks[0].links[0].end, 3);
    }

    use super::*;

    #[test]
    fn builds_blocks_from_html() {
        let doc = Document::from_html(
            r#"<html lang="bn"><head><title>x</title><style>p{}</style></head>
            <body><h1> অধ্যায়   এক </h1>
            <p>আমার <b>সোনার</b> বাংলা,<br/> আমি তোমায় ভালোবাসি।</p>
            <div>नमस्ते <i>दुनिया</i></div></body></html>"#,
        );
        assert_eq!(doc.lang.as_deref(), Some("bn"));
        assert_eq!(doc.blocks.len(), 3);
        assert_eq!(doc.blocks[0].kind, BlockKind::Heading(1));
        assert_eq!(doc.blocks[0].text, "অধ্যায় এক");
        assert!(
            doc.blocks[0].spans[0].style.bold,
            "headings are bold by default"
        );
        let p = &doc.blocks[1];
        assert_eq!(p.text, "আমার সোনার বাংলা,\nআমি তোমায় ভালোবাসি।");
        assert_eq!(&p.text[p.spans[0].start..p.spans[0].end], "সোনার");
        assert!(p.spans[0].style.bold);
        let d = &doc.blocks[2];
        assert_eq!(&d.text[d.spans[0].start..d.spans[0].end], "दुनिया");
    }

    #[test]
    fn applies_css() {
        let doc = Document::from_html_with_css(
            r#"<html><head><style>
                .c { text-align: center; font-size: 1.2em }
                p.noindent { text-indent: 0 }
                .hide { display: none }
                h2 { font-weight: normal; page-break-before: always; margin-top: 3em }
                span.em { font-style: italic }
            </style></head><body>
            <p class="c">মাঝখানে</p>
            <p class="noindent">শুরু <span class="em">বাঁকা</span></p>
            <div class="hide"><p>লুকানো</p></div>
            <h2>দ্বিতীয়</h2>
            <p style="text-align:right; font-weight:bold">ডানে</p>
            <img src="../Images/cover.png" alt="প্রচ্ছদ"/>
            </body></html>"#,
            &["p { text-indent: 1.5em; text-align: justify }"],
        );
        let texts: Vec<&str> = doc.blocks.iter().map(|b| b.text.as_str()).collect();
        assert_eq!(texts, vec!["মাঝখানে", "শুরু বাঁকা", "দ্বিতীয়", "ডানে", "প্রচ্ছদ"]);
        let b = &doc.blocks;
        assert_eq!(b[0].style.align, Some(Align::Center));
        assert_eq!(b[0].style.font_scale, Some(1.2));
        assert_eq!(b[0].style.indent, Some(1.5), "linked sheet applies");
        assert_eq!(b[1].style.indent, Some(0.0));
        assert!(b[1].spans.iter().any(|s| s.style.italic));
        assert!(b[2].style.page_break_before);
        assert_eq!(b[2].style.margin_top, Some(3.0));
        assert!(
            b[2].spans.is_empty(),
            "font-weight: normal un-bolds the heading"
        );
        assert_eq!(b[3].style.align, Some(Align::End));
        assert!(b[3].spans[0].style.bold);
        assert_eq!(b[4].kind, BlockKind::Image);
        assert_eq!(b[4].image.as_deref(), Some("../Images/cover.png"));
    }

    #[test]
    fn finds_linked_stylesheets() {
        let html = r#"<html><head><link rel="stylesheet" href="../Styles/a.css"/>
            <link rel="icon" href="x.png"/><link href="b.css" rel="Stylesheet"></head><body/></html>"#;
        assert_eq!(linked_stylesheets(html), vec!["../Styles/a.css", "b.css"]);
    }
}

#[cfg(test)]
mod review_tests {
    use super::*;

    #[test]
    fn self_closing_style_does_not_swallow_text() {
        let doc = Document::from_html("<head><style/></head><body><p>দেখা যায়</p></body>");
        assert_eq!(doc.blocks.len(), 1, "{doc:?}");
    }

    #[test]
    fn plain_text_paragraph_styles() {
        let blank = "এক লাইন\nআরও এক\n\nদ্বিতীয় অনুচ্ছেদ\n";
        assert_eq!(Document::from_plain_text(blank).blocks.len(), 2);
        let per_line = (0..20).map(|i| format!("অনুচ্ছেদ {i}\n")).collect::<String>();
        assert_eq!(Document::from_plain_text(&per_line).blocks.len(), 20);
    }

    #[test]
    fn empty_page_break_element_carries_to_next_block() {
        let doc = Document::from_html(
            r#"<p>এক</p><div style="page-break-before:always"></div><p>দুই</p>"#,
        );
        assert!(doc.blocks[1].style.page_break_before, "{:?}", doc.blocks[1]);
    }
}
