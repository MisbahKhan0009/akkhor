//! One interface over the reflowable formats (EPUB, MOBI, FB2, text and
//! PDF reflow chapters aside): chapters as documents, their pictures, and
//! how big each chapter is.

use akkhor_core::Result;
use akkhor_flow::Document;
use akkhor_flow::image::ImageProvider;

use crate::Book;

/// A book of reflowable chapters.
pub trait FlowBook {
    fn chapter_count(&self) -> usize;
    /// Chapter `index` as a document.
    fn chapter(&self, index: usize) -> Result<Document>;
    /// The pictures of chapter `index`, if the format has any.
    fn images(&self, index: usize) -> Option<Box<dyn ImageProvider + '_>>;
    /// A size for each chapter (bytes of its source, roughly), for progress
    /// and for cutting long chapters into parts.
    fn chapter_sizes(&self) -> Vec<u64>;
    /// Where an internal link of chapter `chapter` leads: a chapter and
    /// the id after `#`. None when the target is not in the book.
    fn resolve_href(&self, chapter: usize, href: &str) -> Option<(usize, Option<String>)> {
        let _ = (chapter, href);
        None
    }
}

/// `#id` links, found through the book's id map.
#[cfg(any(feature = "mobi", feature = "fb2"))]
fn by_id(
    chapter: usize,
    href: &str,
    find: impl Fn(&str) -> Option<usize>,
) -> Option<(usize, Option<String>)> {
    let (file, id) = href.split_once('#').unwrap_or((href, ""));
    if id.is_empty() {
        return file.is_empty().then_some((chapter, None));
    }
    Some((find(id)?, Some(id.to_string())))
}

#[cfg(feature = "epub")]
impl FlowBook for akkhor_epub::EpubBook {
    fn chapter_count(&self) -> usize {
        self.chapter_count()
    }
    fn resolve_href(&self, chapter: usize, href: &str) -> Option<(usize, Option<String>)> {
        self.resolve_href(chapter, href)
    }
    fn chapter(&self, index: usize) -> Result<Document> {
        self.chapter(index)
    }
    fn images(&self, index: usize) -> Option<Box<dyn ImageProvider + '_>> {
        Some(Box::new(self.chapter_images(index)))
    }
    fn chapter_sizes(&self) -> Vec<u64> {
        self.chapter_sizes()
    }
}

#[cfg(feature = "mobi")]
impl FlowBook for akkhor_mobi::MobiBook {
    fn chapter_count(&self) -> usize {
        self.chapter_count()
    }
    fn resolve_href(&self, chapter: usize, href: &str) -> Option<(usize, Option<String>)> {
        by_id(chapter, href, |id| self.anchor_chapter(id))
    }
    fn chapter(&self, index: usize) -> Result<Document> {
        self.chapter(index)
    }
    fn images(&self, index: usize) -> Option<Box<dyn ImageProvider + '_>> {
        Some(Box::new(self.chapter_images(index)))
    }
    fn chapter_sizes(&self) -> Vec<u64> {
        self.chapter_sizes()
    }
}

#[cfg(feature = "fb2")]
impl FlowBook for akkhor_fb2::Fb2Book {
    fn chapter_count(&self) -> usize {
        self.chapter_count()
    }
    fn resolve_href(&self, chapter: usize, href: &str) -> Option<(usize, Option<String>)> {
        by_id(chapter, href, |id| self.anchor_chapter(id))
    }
    fn chapter(&self, index: usize) -> Result<Document> {
        self.chapter(index)
    }
    fn images(&self, index: usize) -> Option<Box<dyn ImageProvider + '_>> {
        Some(Box::new(self.chapter_images(index)))
    }
    fn chapter_sizes(&self) -> Vec<u64> {
        self.chapter_sizes()
    }
}

#[cfg(feature = "txt")]
impl FlowBook for crate::TextBook {
    fn chapter_count(&self) -> usize {
        1
    }
    fn chapter(&self, index: usize) -> Result<Document> {
        if index == 0 {
            Ok(self.document.clone())
        } else {
            Err(akkhor_core::Error::OutOfRange)
        }
    }
    fn images(&self, _index: usize) -> Option<Box<dyn ImageProvider + '_>> {
        None
    }
    fn chapter_sizes(&self) -> Vec<u64> {
        // The text's length, so a long file is read in parts.
        let len: usize = self.document.blocks.iter().map(|b| b.text.len() + 1).sum();
        vec![len.max(1) as u64]
    }
}

impl Book {
    /// The book as reflowable chapters: EPUB, MOBI, FB2 and text files.
    /// PDFs reflow through [`crate::Reading`]; comics do not reflow.
    pub fn flow(&self) -> Option<&dyn FlowBook> {
        match self {
            #[cfg(feature = "epub")]
            Book::Epub(b) => Some(b),
            #[cfg(feature = "mobi")]
            Book::Mobi(b) => Some(b),
            #[cfg(feature = "fb2")]
            Book::Fb2(b) => Some(b),
            #[cfg(feature = "txt")]
            Book::Text(b) => Some(b),
            #[allow(unreachable_patterns)]
            _ => None,
        }
    }
}
