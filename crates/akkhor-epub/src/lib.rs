//! EPUB 2 and 3 support for Akkhor.
//!
//! Opening an EPUB reads the zip's central directory, `container.xml` and the
//! package document (OPF): the metadata, reading order (spine) and table of
//! contents. Chapters are inflated and parsed one at a time, on demand.

/// The zip reader (in `akkhor-core`, shared with FB2.ZIP and CBZ).
pub use akkhor_core::zip;

use akkhor_core::{Error, Result, Source};
use akkhor_flow::Document;
use akkhor_flow::image::ImageProvider;
use akkhor_flow::markup::{Token, Tokenizer};
use akkhor_flow::model::linked_stylesheets;
use akkhor_flow::search::{Match, find_all};

use crate::zip::ZipArchive;

#[derive(Clone, Debug, Default)]
pub struct Metadata {
    pub title: Option<String>,
    /// The first author (`dc:creator`).
    pub creator: Option<String>,
    /// Every author, in the order the book lists them.
    pub creators: Vec<String>,
    pub language: Option<String>,
    pub publisher: Option<String>,
    /// Archive path of the cover image, if the book names one.
    pub cover: Option<String>,
}

/// The most a `container.xml` or `encryption.xml` may hold.
const SMALL_FILE: usize = 1 << 20;
/// The most a package file (OPF) or table of contents may hold.
const PACKAGE_FILE: usize = 8 << 20;

#[derive(Clone, Debug)]
pub struct TocEntry {
    pub title: String,
    /// Full path inside the archive (fragment removed).
    pub href: String,
    /// The element id after `#` in the link, if any.
    pub fragment: Option<String>,
    pub depth: u8,
}

/// The id after `#` in an href, decoded.
fn fragment(href: &str) -> Option<String> {
    href.split_once('#')
        .map(|(_, f)| percent_decode(f))
        .filter(|f| !f.is_empty())
}

pub struct EpubBook {
    zip: ZipArchive,
    pub metadata: Metadata,
    /// Archive paths of the chapters, in reading order.
    pub spine: Vec<String>,
    pub toc: Vec<TocEntry>,
}

/// What the package document (OPF) says: metadata, the manifest, the
/// reading order and where the NCX is.
struct Package {
    metadata: Metadata,
    /// id, href, media type, properties.
    manifest: Vec<(String, String, String, String)>,
    spine_ids: Vec<String>,
    ncx_id: Option<String>,
    /// The OPF's own folder, which its hrefs are relative to.
    dir: String,
}

impl Package {
    fn resolve(&self, href: &str) -> String {
        join_path(&self.dir, &percent_decode(href))
    }
}

/// Reads the package document. The OPF is never encrypted, even in books
/// with DRM, so this works for every EPUB.
fn read_package(zip: &ZipArchive) -> Result<Package> {
    // A missing file here is a damaged book, not a bad index.
    let missing = |e: Error, what: &str| match e {
        Error::OutOfRange => Error::malformed(format!("EPUB has no {what}")),
        e => e,
    };
    let container = zip
        .read_string_limited("META-INF/container.xml", SMALL_FILE)
        .map_err(|e| missing(e, "container.xml"))?;
    let opf_path = Tokenizer::new(&container)
        .find_map(|t| match t {
            Token::Start { name, attrs, .. } if name == "rootfile" => attr(&attrs, "full-path"),
            _ => None,
        })
        .ok_or_else(|| Error::malformed("EPUB has no package document"))?;
    let dir = parent_dir(&opf_path);
    let opf = zip
        .read_string_limited(&opf_path, PACKAGE_FILE)
        .map_err(|e| missing(e, "package document"))?;

    let mut metadata = Metadata::default();
    let mut manifest: Vec<(String, String, String, String)> = Vec::new();
    let mut spine_ids: Vec<String> = Vec::new();
    let mut ncx_id: Option<String> = None;
    let mut current_meta: Option<&'static str> = None;
    let mut cover_id: Option<String> = None;

    for tok in Tokenizer::new(&opf) {
        match tok {
            Token::Start { name, attrs, .. } => match name.as_str() {
                "title" => current_meta = Some("title"),
                "creator" => current_meta = Some("creator"),
                "language" => current_meta = Some("language"),
                "publisher" => current_meta = Some("publisher"),
                // EPUB 2: <meta name="cover" content="item-id"/>.
                "meta" => {
                    if attr(&attrs, "name").as_deref() == Some("cover") {
                        cover_id = attr(&attrs, "content");
                    }
                    current_meta = None;
                }
                "item" => {
                    let get = |k| attr(&attrs, k).unwrap_or_default();
                    manifest.push((get("id"), get("href"), get("media-type"), get("properties")));
                }
                "spine" => ncx_id = attr(&attrs, "toc"),
                "itemref" => {
                    if attr(&attrs, "linear").as_deref() != Some("no")
                        && let Some(id) = attr(&attrs, "idref")
                    {
                        spine_ids.push(id);
                    }
                }
                _ => current_meta = None,
            },
            Token::Text(t) => {
                if let Some(field) = current_meta.take() {
                    let v = t.trim().to_string();
                    if !v.is_empty() {
                        if field == "creator" {
                            metadata.creators.push(v.clone());
                        }
                        let slot = match field {
                            "title" => &mut metadata.title,
                            "creator" => &mut metadata.creator,
                            "publisher" => &mut metadata.publisher,
                            _ => &mut metadata.language,
                        };
                        slot.get_or_insert(v);
                    }
                }
            }
            Token::End { .. } => current_meta = None,
        }
    }

    // Cover: EPUB 3 `properties="cover-image"`, else EPUB 2's meta, else
    // an image item whose id or name says cover.
    let is_image = |m: &&(String, String, String, String)| m.2.starts_with("image/");
    metadata.cover = manifest
        .iter()
        .find(|m| m.3.split_whitespace().any(|p| p == "cover-image"))
        .or_else(|| {
            cover_id
                .as_ref()
                .and_then(|id| manifest.iter().find(|m| &m.0 == id))
                .filter(is_image)
        })
        .or_else(|| {
            manifest.iter().filter(is_image).find(|m| {
                m.0.to_ascii_lowercase().contains("cover")
                    || m.1.to_ascii_lowercase().contains("cover")
            })
        })
        .map(|m| join_path(&dir, &percent_decode(&m.1)));
    Ok(Package {
        metadata,
        manifest,
        spine_ids,
        ncx_id,
        dir,
    })
}

/// An EPUB looked at without being opened: its metadata and whether it
/// is protected, read from the package document and `META-INF` only.
pub struct EpubPeek {
    zip: ZipArchive,
    pub metadata: Metadata,
    /// DRM: the book's text is encrypted (see [`EpubBook::open`]).
    pub protected: bool,
    /// Archive paths `encryption.xml` lists, fonts included.
    encrypted: Vec<String>,
}

impl EpubPeek {
    pub fn new(source: Source) -> Result<Self> {
        source.advise_random();
        let zip = ZipArchive::open(source)?;
        let (protected, encrypted) = encryption(&zip);
        let metadata = read_package(&zip)?.metadata;
        Ok(Self {
            zip,
            metadata,
            protected,
            encrypted,
        })
    }

    /// Whether the book names a cover that is not encrypted.
    pub fn has_readable_cover(&self) -> bool {
        self.metadata
            .cover
            .as_ref()
            .is_some_and(|c| !self.encrypted.contains(c) && self.zip.contains(c))
    }

    /// The cover image's bytes, when the book names one and it is not
    /// encrypted.
    pub fn cover_bytes(&self) -> Option<Vec<u8>> {
        if !self.has_readable_cover() {
            return None;
        }
        self.zip.read(self.metadata.cover.as_deref()?).ok()
    }
}

impl EpubBook {
    pub fn open(source: Source) -> Result<Self> {
        source.advise_random();
        let zip = ZipArchive::open(source)?;
        if encryption(&zip).0 {
            return Err(Error::Protected);
        }
        let package = read_package(&zip)?;
        let manifest = &package.manifest;
        let spine = package
            .spine_ids
            .iter()
            .filter_map(|id| manifest.iter().find(|m| &m.0 == id))
            .map(|m| package.resolve(&m.1))
            .collect();

        // Table of contents: EPUB 3 nav document, else EPUB 2 NCX.
        let nav = manifest
            .iter()
            .find(|m| m.3.split_whitespace().any(|p| p == "nav"));
        let ncx = package
            .ncx_id
            .as_ref()
            .and_then(|id| manifest.iter().find(|m| &m.0 == id))
            .or_else(|| manifest.iter().find(|m| m.2 == "application/x-dtbncx+xml"));
        let toc = if let Some(nav) = nav {
            let path = package.resolve(&nav.1);
            zip.read_string_limited(&path, PACKAGE_FILE)
                .map(|s| parse_nav(&s, &parent_dir(&path)))
                .unwrap_or_default()
        } else if let Some(ncx) = ncx {
            let path = package.resolve(&ncx.1);
            zip.read_string_limited(&path, PACKAGE_FILE)
                .map(|s| parse_ncx(&s, &parent_dir(&path)))
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        Ok(Self {
            zip,
            metadata: package.metadata,
            spine,
            toc,
        })
    }

    pub fn chapter_count(&self) -> usize {
        self.spine.len()
    }

    /// Where a link in chapter `chapter` leads: the spine chapter of its
    /// file and the id after `#`. None for a file outside the spine.
    pub fn resolve_href(&self, chapter: usize, href: &str) -> Option<(usize, Option<String>)> {
        let (file, frag) = match href.split_once('#') {
            Some((f, id)) => (f, Some(percent_decode(id)).filter(|i| !i.is_empty())),
            None => (href, None),
        };
        if file.is_empty() {
            return (chapter < self.spine.len()).then_some((chapter, frag));
        }
        let here = self.spine.get(chapter)?;
        let path = join_path(&parent_dir(here), &percent_decode(file));
        let target = self.spine.iter().position(|p| *p == path)?;
        Some((target, frag))
    }

    /// Inflates and parses one chapter.
    pub fn chapter(&self, index: usize) -> Result<Document> {
        let path = self.spine.get(index).ok_or(Error::OutOfRange)?;
        let html = self.zip.read_string(path)?;
        let dir = parent_dir(path);
        let css: Vec<String> = linked_stylesheets(&html)
            .iter()
            .filter_map(|href| {
                self.zip
                    .read_string(&join_path(&dir, &percent_decode(href)))
                    .ok()
            })
            .collect();
        let css_refs: Vec<&str> = css.iter().map(String::as_str).collect();
        let mut doc = Document::from_html_with_css(&html, &css_refs);
        if doc.lang.is_none() {
            doc.lang = self.metadata.language.clone();
        }
        Ok(doc)
    }

    /// Searches the whole book chapter by chapter, lazily: each chapter is
    /// only inflated and parsed when the iterator reaches it, so the caller
    /// can show the first hits at once and stop at any time.
    pub fn search<'a>(&'a self, query: &'a str) -> impl Iterator<Item = (usize, Match)> + 'a {
        (0..self.chapter_count()).flat_map(move |i| {
            self.chapter(i)
                .map(|doc| find_all(&doc, query))
                .unwrap_or_default()
                .into_iter()
                .map(move |m| (i, m))
        })
    }

    /// The images of one chapter, resolved relative to that chapter's
    /// location in the book. Pass this to layout and painting.
    pub fn chapter_images(&self, index: usize) -> ChapterImages<'_> {
        ChapterImages {
            book: self,
            dir: self
                .spine
                .get(index)
                .map(|p| parent_dir(p))
                .unwrap_or_default(),
        }
    }

    /// The cover image's bytes (PNG or JPEG), if the book has one.
    pub fn cover_bytes(&self) -> Option<Vec<u8>> {
        self.metadata
            .cover
            .as_deref()
            .and_then(|p| self.zip.read(p).ok())
    }

    /// Uncompressed size of each chapter's file, a cheap measure of how much
    /// text it holds (for progress through the book).
    pub fn chapter_sizes(&self) -> Vec<u64> {
        self.spine
            .iter()
            .map(|p| {
                self.zip
                    .entries()
                    .iter()
                    .find(|e| &e.name == p)
                    .map_or(1, |e| e.size.max(1))
            })
            .collect()
    }

    /// Raw bytes of any file in the book (images, CSS, fonts).
    pub fn resource(&self, path: &str) -> Result<Vec<u8>> {
        self.zip.read(path)
    }
}

/// Image access for one chapter; see [`EpubBook::chapter_images`].
pub struct ChapterImages<'a> {
    book: &'a EpubBook,
    dir: String,
}

impl ImageProvider for ChapterImages<'_> {
    fn bytes(&self, src: &str) -> Option<Vec<u8>> {
        if src.starts_with("data:") || src.contains("://") {
            return None;
        }
        self.book
            .zip
            .read(&join_path(&self.dir, &percent_decode(src)))
            .ok()
    }
}

/// Whether the book has DRM, and the archive paths `encryption.xml`
/// lists. Font obfuscation (IDPF and Adobe) "encrypts" embedded fonts
/// only; the text is readable. Anything else in `encryption.xml`, or an
/// Adobe `rights.xml`, means real DRM.
fn encryption(zip: &ZipArchive) -> (bool, Vec<String>) {
    const FONT_OBFUSCATION: [&str; 2] = [
        "http://www.idpf.org/2008/embedding",
        "http://ns.adobe.com/pdf/enc#RC",
    ];
    let mut protected = zip.contains("META-INF/rights.xml");
    let mut paths = Vec::new();
    let Ok(xml) = zip.read_string_limited("META-INF/encryption.xml", SMALL_FILE) else {
        return (protected, paths);
    };
    let mut algorithm: Option<String> = None;
    for tok in Tokenizer::new(&xml) {
        match tok {
            Token::Start { name, .. } if name == "encrypteddata" => algorithm = None,
            Token::Start { name, attrs, .. } if name == "encryptionmethod" => {
                algorithm = attr(&attrs, "algorithm")
            }
            Token::Start { name, attrs, .. } if name == "cipherreference" => {
                let uri = attr(&attrs, "uri").unwrap_or_default();
                let lower = uri.to_ascii_lowercase();
                let is_font = [".ttf", ".otf", ".woff", ".woff2"]
                    .iter()
                    .any(|e| lower.ends_with(e));
                let obfuscation = algorithm
                    .as_deref()
                    .is_some_and(|a| FONT_OBFUSCATION.contains(&a));
                if !(obfuscation && is_font) {
                    protected = true;
                }
                // URIs are relative to the container's root.
                paths.push(join_path("", &percent_decode(&uri)));
            }
            _ => {}
        }
    }
    (protected, paths)
}

fn attr(attrs: &[(String, String)], key: &str) -> Option<String> {
    attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
}

fn parent_dir(path: &str) -> String {
    match path.rfind('/') {
        Some(i) => path[..=i].to_string(),
        None => String::new(),
    }
}

/// Joins a relative href onto a directory and normalises `..` and `.`.
fn join_path(dir: &str, href: &str) -> String {
    let href = href.split('#').next().unwrap_or("");
    let full = if href.starts_with('/') {
        href.trim_start_matches('/').to_string()
    } else {
        format!("{dir}{href}")
    };
    let mut parts: Vec<&str> = Vec::new();
    for p in full.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    parts.join("/")
}

fn percent_decode(s: &str) -> String {
    if !s.contains('%') {
        return s.to_string();
    }
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        // Bytes, not string slices: a '%' before a multi-byte letter must
        // not split it (found by fuzzing).
        let hex = |k: usize| b.get(k).and_then(|&c| (c as char).to_digit(16));
        if b[i] == b'%'
            && let (Some(hi), Some(lo)) = (hex(i + 1), hex(i + 2))
        {
            out.push((hi * 16 + lo) as u8);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_nav(html: &str, dir: &str) -> Vec<TocEntry> {
    let mut out = Vec::new();
    let mut in_toc = false;
    let mut nav_depth = 0u32;
    let mut list_depth = 0u8;
    let mut href: Option<String> = None;
    let mut title = String::new();
    for tok in Tokenizer::new(html) {
        match tok {
            Token::Start { name, attrs, .. } => match name.as_str() {
                "nav" => {
                    nav_depth += 1;
                    if attr(&attrs, "type").as_deref() == Some("toc") {
                        in_toc = true;
                    }
                }
                "ol" if in_toc => list_depth += 1,
                "a" if in_toc => {
                    href = attr(&attrs, "href");
                    title.clear();
                }
                _ => {}
            },
            Token::Text(t) if href.is_some() => title.push_str(&t),
            Token::End { name } => match name.as_str() {
                "a" => {
                    if let Some(h) = href.take() {
                        out.push(TocEntry {
                            title: title.split_whitespace().collect::<Vec<_>>().join(" "),
                            href: join_path(dir, &percent_decode(&h)),
                            fragment: fragment(&h),
                            depth: list_depth.saturating_sub(1),
                        });
                    }
                }
                "ol" if in_toc => list_depth = list_depth.saturating_sub(1),
                "nav" => {
                    nav_depth = nav_depth.saturating_sub(1);
                    if nav_depth == 0 {
                        in_toc = false;
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
    out
}

fn parse_ncx(xml: &str, dir: &str) -> Vec<TocEntry> {
    let mut out = Vec::new();
    let mut depth = 0u8;
    let mut in_label = false;
    let mut title = String::new();
    for tok in Tokenizer::new(xml) {
        match tok {
            Token::Start { name, attrs, .. } => match name.as_str() {
                "navpoint" => {
                    depth += 1;
                    title.clear();
                }
                "text" => in_label = true,
                "content" => {
                    if let Some(src) = attr(&attrs, "src") {
                        out.push(TocEntry {
                            title: title.trim().to_string(),
                            href: join_path(dir, &percent_decode(&src)),
                            fragment: fragment(&src),
                            depth: depth.saturating_sub(1),
                        });
                    }
                }
                _ => {}
            },
            Token::Text(t) if in_label => title.push_str(&t),
            Token::End { name } => match name.as_str() {
                "text" => in_label = false,
                "navpoint" => depth = depth.saturating_sub(1),
                _ => {}
            },
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths() {
        assert_eq!(
            join_path("OEBPS/", "Text/ch1.xhtml#x"),
            "OEBPS/Text/ch1.xhtml"
        );
        assert_eq!(
            join_path("OEBPS/Text/", "../Images/a.png"),
            "OEBPS/Images/a.png"
        );
        assert_eq!(percent_decode("a%20b.xhtml"), "a b.xhtml");
    }

    fn zip_with(files: &[(&str, &str)]) -> ZipArchive {
        ZipArchive::open(Source::from_vec(zip_bytes(files))).unwrap()
    }

    #[test]
    fn percent_decoding_keeps_letters_whole() {
        // Found by fuzzing: a '%' before a multi-byte letter panicked.
        assert_eq!(percent_decode("a%\u{e9}b"), "a%\u{e9}b");
        assert_eq!(percent_decode("%e0%a6%95"), "\u{995}");
        // A code at the very end is decoded too.
        assert_eq!(percent_decode("x%41"), "xA");
        assert_eq!(percent_decode("x%4"), "x%4");
    }

    fn zip_bytes(files: &[(&str, &str)]) -> Vec<u8> {
        // A stored (uncompressed) zip, written by hand.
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

    fn book(opf_metadata: &str, manifest: &str) -> EpubBook {
        let container = r#"<container><rootfiles><rootfile full-path="OEBPS/content.opf"/></rootfiles></container>"#;
        let opf = format!(
            r#"<package version="3.0"><metadata>{opf_metadata}</metadata>
            <manifest>{manifest}<item id="c1" href="ch1.xhtml" media-type="application/xhtml+xml"/></manifest>
            <spine><itemref idref="c1"/></spine></package>"#
        );
        let bytes = zip_bytes(&[
            ("mimetype", "application/epub+zip"),
            ("META-INF/container.xml", container),
            ("OEBPS/content.opf", &opf),
            ("OEBPS/ch1.xhtml", "<html><body><p>এক</p></body></html>"),
            ("OEBPS/img/c.png", "not really a png"),
        ]);
        EpubBook::open(Source::from_vec(bytes)).unwrap()
    }

    #[test]
    fn metadata_authors_publisher_and_cover() {
        // EPUB 3: properties="cover-image"; two authors.
        let b = book(
            "<dc:title>বই</dc:title><dc:creator>এক</dc:creator><dc:creator>দুই</dc:creator>\
             <dc:publisher>প্রকাশক</dc:publisher><dc:language>bn</dc:language>",
            r#"<item id="x" href="img/c.png" media-type="image/png" properties="cover-image"/>"#,
        );
        assert_eq!(b.metadata.creators, ["এক", "দুই"]);
        assert_eq!(b.metadata.creator.as_deref(), Some("এক"));
        assert_eq!(b.metadata.publisher.as_deref(), Some("প্রকাশক"));
        assert_eq!(b.metadata.cover.as_deref(), Some("OEBPS/img/c.png"));
        assert_eq!(b.cover_bytes().as_deref(), Some(&b"not really a png"[..]));
        // EPUB 2: <meta name="cover" content="id"/>.
        let b = book(
            r#"<meta name="cover" content="pic"/>"#,
            r#"<item id="pic" href="img/c.png" media-type="image/png"/>"#,
        );
        assert_eq!(b.metadata.cover.as_deref(), Some("OEBPS/img/c.png"));
        // No cover named and no image called cover: none.
        let b = book(
            "",
            r#"<item id="pic" href="img/c.png" media-type="image/png"/>"#,
        );
        assert_eq!(b.metadata.cover, None);
        assert_eq!(b.chapter_sizes().len(), 1);
    }

    fn is_drm_protected(z: &ZipArchive) -> bool {
        encryption(z).0
    }

    #[test]
    fn font_obfuscation_is_not_drm() {
        let enc = |alg: &str, uri: &str| {
            format!(
                r#"<encryption><EncryptedData><EncryptionMethod Algorithm="{alg}"/>
                <CipherData><CipherReference URI="{uri}"/></CipherData></EncryptedData></encryption>"#
            )
        };
        let idpf = enc("http://www.idpf.org/2008/embedding", "OEBPS/Misc/Font.otf");
        let z = zip_with(&[("META-INF/encryption.xml", &idpf)]);
        assert!(z.read_string("META-INF/encryption.xml").is_ok());
        assert!(!is_drm_protected(&z));
        assert_eq!(encryption(&z).1, ["OEBPS/Misc/Font.otf"]);
        let adept = enc(
            "http://www.w3.org/2001/04/xmlenc#aes128-cbc",
            "OEBPS/Text/ch1.xhtml",
        );
        assert!(is_drm_protected(&zip_with(&[(
            "META-INF/encryption.xml",
            &adept
        )])));
        assert!(is_drm_protected(&zip_with(&[(
            "META-INF/rights.xml",
            "<rights/>"
        )])));
        assert!(!is_drm_protected(&zip_with(&[(
            "mimetype",
            "application/epub+zip"
        )])));
    }

    #[test]
    fn opens_fixture() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/indic-sample.epub"
        );
        let book = EpubBook::open(Source::open(path).unwrap()).unwrap();
        assert_eq!(book.metadata.language.as_deref(), Some("bn"));
        assert!(book.chapter_count() >= 3);
        assert!(!book.toc.is_empty());
        let ch = book.chapter(0).unwrap();
        assert!(ch.blocks.iter().any(|b| b.text.contains("ক্ষ")));
        // The linked stylesheet centres headings and indents paragraphs.
        assert_eq!(ch.blocks[0].style.align, Some(akkhor_flow::Align::Center));
        assert_eq!(ch.blocks[1].style.indent, Some(1.5));
        // ক্ষ is in the Bangla chapter (several times) and in the English one.
        let hits: Vec<_> = book.search("ক্ষ").collect();
        assert!(hits.iter().any(|(c, _)| *c == 0));
        assert!(hits.iter().any(|(c, _)| *c == 2));
        assert!(book.search("उज्ज्वल").any(|(c, _)| c == 1));
        // The English chapter has a picture, resolved relative to the chapter.
        let ch3 = book.chapter(2).unwrap();
        let img = ch3.blocks.iter().find(|b| b.image.is_some()).unwrap();
        assert_eq!(
            book.chapter_images(2).size(img.image.as_deref().unwrap()),
            Some((600, 300))
        );
    }
}
