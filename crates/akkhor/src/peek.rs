//! Looking at a book without opening it (Phase 6b.6), for a library scan
//! and for the screens that explain why a book cannot be read: DRM (X01),
//! not supported (X03), damaged (X02), a password (X10).
//!
//! Only what describes the book is read: an EPUB's package document
//! (readable even with Adobe DRM), a Kindle book's headers and EXTH
//! records, a PDF's trailer and information dictionary, a comic's
//! ComicInfo, an FB2's description, the first lines of a text file. KFX,
//! Topaz, CBR and CB7 are recognised by their first bytes or their name.

use std::path::Path;

use crate::info::Cover;
use crate::{Error, ErrorKind, Format, Result, Source, json, sniff, unsupported};

/// What a look at a file found.
#[derive(Clone, Debug, PartialEq)]
pub struct Peek {
    /// `pdf`, `epub`, `mobi`, `fb2`, `cbz`, `txt`, or a container the
    /// engine does not read: `kfx`, `topaz`, `cbr`, `cb7`. None when the
    /// file is no format the engine knows.
    pub format: Option<&'static str>,
    /// The engine reads this format (and this build has it switched on).
    pub supported: bool,
    /// DRM: the book cannot be opened.
    pub protected: bool,
    /// A PDF that needs a user password.
    pub password: bool,
    pub title: Option<String>,
    pub authors: Vec<String>,
    pub language: Option<String>,
    /// A cover that [`peek_cover`] can draw (not encrypted).
    pub has_cover: bool,
    /// The kind of failure opening the book would give: [`ErrorKind::None`]
    /// when it opens, `Damaged`, `Protected`, `PasswordNeeded`,
    /// `Unsupported` or `UnknownFormat` otherwise.
    pub error: ErrorKind,
}

impl Peek {
    fn new(format: Option<&'static str>) -> Self {
        Self {
            format,
            supported: true,
            protected: false,
            password: false,
            title: None,
            authors: Vec::new(),
            language: None,
            has_cover: false,
            error: ErrorKind::None,
        }
    }

    /// Records why the book would not open.
    fn failed(mut self, e: &Error) -> Self {
        self.error = e.kind();
        match self.error {
            ErrorKind::Protected => self.protected = true,
            ErrorKind::PasswordNeeded => self.password = true,
            ErrorKind::Unsupported | ErrorKind::UnknownFormat => self.supported = false,
            _ => {}
        }
        self
    }

    pub fn to_json(&self) -> String {
        json::Obj::new()
            .opt_str("format", self.format)
            .bool("supported", self.supported)
            .bool("protected", self.protected)
            .bool("password", self.password)
            .opt_str("title", self.title.as_deref())
            .strs("authors", &self.authors)
            .opt_str("language", self.language.as_deref())
            .bool("has_cover", self.has_cover)
            .num("error", self.error as u8 as f64)
            .end()
    }
}

fn code(format: Format) -> &'static str {
    match format {
        Format::Pdf => "pdf",
        Format::Epub => "epub",
        Format::Mobi => "mobi",
        Format::Fb2 => "fb2",
        Format::Cbz => "cbz",
        Format::Txt => "txt",
    }
}

/// Looks at the file at `path`. Fails only when the file cannot be read
/// at all (missing, no permission); a damaged or protected book is a
/// [`Peek`] that says so.
pub fn peek(path: impl AsRef<Path>) -> Result<Peek> {
    let path = path.as_ref();
    let source = Source::open(path)?;
    Ok(peek_source(
        source,
        path.file_name().and_then(|n| n.to_str()),
    ))
}

/// [`peek`] for a [`Source`]; `name` (a file name) helps recognise
/// containers by their extension.
pub fn peek_source(source: Source, name: Option<&str>) -> Peek {
    if let Some((format, what, drm)) = unsupported(source.bytes(), name) {
        let mut p = Peek::new(Some(format)).failed(&Error::Unsupported(what));
        p.protected = drm;
        return p;
    }
    let Some(format) = sniff(source.bytes(), name) else {
        return Peek::new(None).failed(&crate::unrecognised(name));
    };
    let p = Peek::new(Some(code(format)));
    match format {
        #[cfg(feature = "pdf")]
        Format::Pdf => match crate::pdf::PdfDocument::open(&source) {
            Ok(d) => {
                let info = d.info();
                Peek {
                    title: info.title,
                    authors: info.author.into_iter().collect(),
                    language: info.language,
                    has_cover: d.page_count() > 0,
                    ..p
                }
            }
            Err(e) => p.failed(&e),
        },
        #[cfg(feature = "epub")]
        Format::Epub => match crate::epub::EpubPeek::new(source) {
            Ok(e) => {
                let p = Peek {
                    has_cover: e.has_readable_cover(),
                    title: e.metadata.title.clone(),
                    authors: e.metadata.creators.clone(),
                    language: e.metadata.language.clone(),
                    ..p
                };
                if e.protected {
                    p.failed(&Error::Protected)
                } else {
                    p
                }
            }
            Err(e) => p.failed(&e),
        },
        #[cfg(feature = "mobi")]
        Format::Mobi => match crate::mobi::MobiBook::peek(source) {
            Ok(b) => {
                let p = Peek {
                    has_cover: b.cover_bytes().is_some(),
                    title: b.metadata.title.clone(),
                    authors: b.metadata.authors.clone(),
                    language: b.metadata.language.clone(),
                    ..p
                };
                if b.protected {
                    p.failed(&Error::Protected)
                } else {
                    p
                }
            }
            Err(e) => p.failed(&e),
        },
        #[cfg(feature = "fb2")]
        Format::Fb2 => match crate::fb2::Fb2Book::open(source) {
            Ok(b) => Peek {
                has_cover: b.metadata.cover.is_some(),
                title: b.metadata.title.clone(),
                authors: b.metadata.authors.clone(),
                language: b.metadata.language.clone(),
                ..p
            },
            Err(e) => p.failed(&e),
        },
        #[cfg(feature = "cbz")]
        Format::Cbz => match crate::cbz::CbzBook::open(source) {
            Ok(c) => Peek {
                has_cover: true,
                title: c.metadata.title.clone(),
                authors: c.metadata.writers.clone(),
                language: c.metadata.language.clone(),
                ..p
            },
            Err(e) => p.failed(&e),
        },
        #[cfg(feature = "txt")]
        Format::Txt => {
            let (title, language) = text_head(source.bytes());
            Peek {
                title,
                language,
                ..p
            }
        }
        #[allow(unreachable_patterns)]
        other => p.failed(&Error::FormatDisabled(other)),
    }
}

/// The title (first line) and language of a text file, from its first
/// 16 KB.
#[cfg(feature = "txt")]
fn text_head(bytes: &[u8]) -> (Option<String>, Option<String>) {
    let mut head = &bytes[..bytes.len().min(16 << 10)];
    if head.len() < bytes.len()
        && let Err(e) = std::str::from_utf8(head)
        && e.error_len().is_none()
    {
        // Cut inside a letter: stop before it, so the text stays UTF-8.
        head = &head[..e.valid_up_to()];
    }
    let text = crate::flow::decode_text(head).text;
    let title = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(|l| l.chars().take(80).collect::<String>());
    (title, crate::info::guess_language(&text))
}

/// The cover of a book that may not open, fitted inside `max_width` x
/// `max_height`: an EPUB cover not listed as encrypted, a Kindle book's
/// cover record (never encrypted), and otherwise the cover the opened
/// book gives. None when there is none to draw.
pub fn peek_cover(
    source: Source,
    name: Option<&str>,
    max_width: u32,
    max_height: u32,
) -> Option<Cover> {
    let (mw, mh) = (max_width.max(1), max_height.max(1));
    if unsupported(source.bytes(), name).is_some() {
        return None;
    }
    match sniff(source.bytes(), name)? {
        #[cfg(feature = "epub")]
        Format::Epub => {
            let e = crate::epub::EpubPeek::new(source).ok()?;
            crate::info::fit(&e.cover_bytes()?, mw, mh)
        }
        #[cfg(feature = "mobi")]
        Format::Mobi => {
            let b = crate::mobi::MobiBook::peek(source).ok()?;
            crate::info::fit(&b.cover_bytes()?, mw, mh)
        }
        _ => crate::open_source(source, name).ok()?.cover(mw, mh),
    }
}

/// [`peek_cover`] for a file.
pub fn peek_cover_path(
    path: impl AsRef<Path>,
    max_width: u32,
    max_height: u32,
) -> Result<Option<Cover>> {
    let path = path.as_ref();
    let source = Source::open(path)?;
    Ok(peek_cover(
        source,
        path.file_name().and_then(|n| n.to_str()),
        max_width,
        max_height,
    ))
}
