//! # Akkhor
//!
//! A tiny, fast reading engine that gets Indic scripts right.
//!
//! ```no_run
//! let book = akkhor::open("book.epub")?;
//! println!("{:?}", book.format());
//! # Ok::<(), akkhor::Error>(())
//! ```
//!
//! Formats are Cargo features (`pdf`, `epub`, `txt`, `mobi`, `fb2`, `cbz`).
//! Opening a format that was switched off returns [`Error::FormatDisabled`].

pub use akkhor_core::{
    Error, ErrorKind, Format, LruCache, Result, Rgba, Source, Theme, Tile, sniff,
};

#[cfg(feature = "flow")]
pub use akkhor_flow as flow;

#[cfg(feature = "pdf")]
pub use akkhor_pdf as pdf;

#[cfg(feature = "epub")]
pub use akkhor_epub as epub;

#[cfg(feature = "mobi")]
pub use akkhor_mobi as mobi;

#[cfg(feature = "fb2")]
pub use akkhor_fb2 as fb2;

#[cfg(feature = "cbz")]
pub use akkhor_cbz as cbz;

use std::path::Path;

pub mod fingerprint;
#[cfg(feature = "flow")]
mod flowbook;
#[cfg(feature = "flow")]
pub mod info;
pub mod json;
#[cfg(feature = "flow")]
pub mod links;
#[cfg(feature = "flow")]
pub mod outline;
#[cfg(feature = "flow")]
pub mod parts;
#[cfg(feature = "flow")]
pub mod peek;
#[cfg(feature = "flow")]
pub mod quote;
#[cfg(feature = "flow")]
pub mod reading;
#[cfg(feature = "flow")]
pub mod screen;
#[cfg(feature = "flow")]
pub mod search;

#[cfg(feature = "flow")]
pub use flowbook::FlowBook;
#[cfg(feature = "flow")]
pub use info::{BookInfo, Cover};
#[cfg(feature = "flow")]
pub use outline::OutlineEntry;
#[cfg(feature = "flow")]
pub use reading::{Locator, Reading, Unit};

/// An open book of any enabled format.
pub enum Book {
    #[cfg(feature = "pdf")]
    Pdf(akkhor_pdf::PdfDocument),
    #[cfg(feature = "epub")]
    Epub(akkhor_epub::EpubBook),
    #[cfg(feature = "txt")]
    Text(TextBook),
    #[cfg(feature = "mobi")]
    Mobi(akkhor_mobi::MobiBook),
    #[cfg(feature = "fb2")]
    Fb2(akkhor_fb2::Fb2Book),
    #[cfg(feature = "cbz")]
    Cbz(akkhor_cbz::CbzBook),
}

/// A plain-text book, with the encoding it was read in.
#[cfg(feature = "txt")]
pub struct TextBook {
    pub document: akkhor_flow::Document,
    /// `LegacyBijoy` means the file was Bangla typed with Bijoy; the document
    /// holds it converted to Unicode.
    pub encoding: akkhor_flow::TextEncoding,
}

impl Book {
    pub fn format(&self) -> Format {
        match *self {
            #[cfg(feature = "pdf")]
            Book::Pdf(_) => Format::Pdf,
            #[cfg(feature = "epub")]
            Book::Epub(_) => Format::Epub,
            #[cfg(feature = "txt")]
            Book::Text(_) => Format::Txt,
            #[cfg(feature = "mobi")]
            Book::Mobi(_) => Format::Mobi,
            #[cfg(feature = "fb2")]
            Book::Fb2(_) => Format::Fb2,
            #[cfg(feature = "cbz")]
            Book::Cbz(_) => Format::Cbz,
        }
    }

    /// Whether the book is pictures of pages (PDF, CBZ) rather than
    /// reflowable text.
    pub fn is_paged(&self) -> bool {
        matches!(self.format(), Format::Pdf | Format::Cbz)
    }
}

/// A container the engine recognises but does not read, by its first
/// bytes, or by its name when its bytes say nothing clearer: the format
/// code, the name for messages, and whether it is DRM.
pub(crate) fn unsupported(
    bytes: &[u8],
    name: Option<&str>,
) -> Option<(&'static str, &'static str, bool)> {
    if bytes.starts_with(b"\xeaDRMION\xee") {
        return Some(("kfx", "KFX (DRM)", true));
    }
    if bytes.starts_with(b"CONT\x02\x00") || bytes.starts_with(b"CONT\x01\x00") {
        return Some(("kfx", "KFX", false));
    }
    if bytes.starts_with(b"TPZ") {
        return Some(("topaz", "Topaz", false));
    }
    if bytes.starts_with(b"Rar!") {
        return Some(("cbr", "CBR (RAR)", false));
    }
    if bytes.starts_with(b"7z\xbc\xaf") {
        return Some(("cb7", "CB7 (7-Zip)", false));
    }
    let ext = name?.rsplit_once('.')?.1.to_ascii_lowercase();
    let by_name = match ext.as_str() {
        "kfx" | "kfx-zip" => ("kfx", "KFX", false),
        "tpz" | "azw1" => ("topaz", "Topaz", false),
        "cbr" => ("cbr", "CBR (RAR)", false),
        "cb7" => ("cb7", "CB7 (7-Zip)", false),
        _ => return None,
    };
    // The name only counts when the bytes are not a book the engine
    // reads: a comic named .cbr is often a zip, and opens as one.
    match sniff(bytes, None) {
        Some(Format::Pdf | Format::Epub | Format::Mobi | Format::Fb2) => None,
        Some(Format::Cbz) if by_name.0 != "kfx" => None,
        _ => Some(by_name),
    }
}

/// Opens a book from a file path. The file is memory-mapped, not read.
pub fn open(path: impl AsRef<Path>) -> Result<Book> {
    open_with_password(path, "")
}

/// Opens a book that may need a password (a PDF with a user password;
/// other formats ignore it). Empty means none.
pub fn open_with_password(path: impl AsRef<Path>, password: &str) -> Result<Book> {
    let path = path.as_ref();
    let source = Source::open(path)?;
    open_source_with_password(source, path.file_name().and_then(|n| n.to_str()), password)
}

/// Opens a book from a [`Source`]. `name` helps tell zip-based formats apart.
pub fn open_source(source: Source, name: Option<&str>) -> Result<Book> {
    open_source_with_password(source, name, "")
}

/// [`open_source`] with a password, as [`open_with_password`].
pub fn open_source_with_password(
    source: Source,
    name: Option<&str>,
    password: &str,
) -> Result<Book> {
    let _ = password;
    if let Some((_, what, _)) = unsupported(source.bytes(), name) {
        return Err(Error::Unsupported(what));
    }
    let format = sniff(source.bytes(), name).ok_or_else(|| unrecognised(name))?;
    match format {
        #[cfg(feature = "pdf")]
        Format::Pdf => Ok(Book::Pdf(akkhor_pdf::PdfDocument::open_with_password(
            &source, password,
        )?)),
        #[cfg(feature = "epub")]
        Format::Epub => Ok(Book::Epub(akkhor_epub::EpubBook::open(source)?)),
        #[cfg(feature = "txt")]
        Format::Txt => {
            let decoded = akkhor_flow::decode_text(source.bytes());
            Ok(Book::Text(TextBook {
                document: akkhor_flow::Document::from_plain_text(&decoded.text),
                encoding: decoded.encoding,
            }))
        }
        #[cfg(feature = "mobi")]
        Format::Mobi => Ok(Book::Mobi(akkhor_mobi::MobiBook::open(source)?)),
        #[cfg(feature = "fb2")]
        Format::Fb2 => Ok(Book::Fb2(akkhor_fb2::Fb2Book::open(source)?)),
        #[cfg(feature = "cbz")]
        Format::Cbz => Ok(Book::Cbz(akkhor_cbz::CbzBook::open(source)?)),
        #[allow(unreachable_patterns)]
        other => Err(Error::FormatDisabled(other)),
    }
}

/// Why a file's bytes name no format: damaged when its name says it is a
/// book of a known kind (an empty or cut `.epub`), else unknown.
pub(crate) fn unrecognised(name: Option<&str>) -> Error {
    let name = name.unwrap_or("").to_ascii_lowercase();
    let known = [
        ".pdf", ".epub", ".txt", ".mobi", ".azw", ".azw3", ".prc", ".fb2", ".fb2.zip", ".cbz",
    ];
    if known.iter().any(|e| name.ends_with(e)) {
        Error::malformed("the file is empty or cut short")
    } else {
        Error::UnknownFormat
    }
}
