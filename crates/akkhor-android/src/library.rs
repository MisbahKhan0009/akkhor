//! Phase 6b calls for the library and sharing: a look at a file without
//! opening it (`peek`), its fingerprint, finding a stored quote again, and
//! PDF export a few pages at a time with progress and cancel
//! (`docs/api/android.md` lists every call and its result).

#![allow(unused_imports)]

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use jni_sys::{JNIEnv, jclass, jfloat, jint, jlong, jobject, jstring};

use super::{Fail, LockedBitmap, guard, jstr, new_jstring, with_handle};

// --- 6b.6 looking without opening ----------------------------------------

/// What a file is, without opening the book, as JSON {format, supported,
/// protected, password, title, authors, language, has_cover, error}.
/// Null only when the file cannot be read at all (lastErrorKind 6 or 10).
#[cfg(feature = "flow")]
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_dev_akkhor_Native_peek(
    env: *mut JNIEnv,
    _: jclass,
    path: jstring,
) -> jstring {
    guard(std::ptr::null_mut(), || unsafe {
        let path = jstr(env, path).ok_or("path is null")?;
        let p = akkhor::peek::peek(&path)?;
        new_jstring(env, &p.to_json())
    })
}

/// [`peek`](Java_dev_akkhor_Native_peek) for a file descriptor; `name`
/// (the file's display name) helps recognise containers by extension.
/// The descriptor is duplicated: the caller may close its own.
#[cfg(feature = "flow")]
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_dev_akkhor_Native_peekFd(
    env: *mut JNIEnv,
    _: jclass,
    fd: jint,
    name: jstring,
) -> jstring {
    guard(std::ptr::null_mut(), || unsafe {
        let name = jstr(env, name);
        let source = super::source_of_fd(fd)?;
        let p = akkhor::peek::peek_source(source, name.as_deref());
        new_jstring(env, &p.to_json())
    })
}

/// Draws the cover of a book that may not open (DRM, a password) fitted
/// into `bitmap`, as renderCover does: an EPUB cover that is not
/// encrypted, a Kindle book's cover record, else the opened book's cover.
/// (width shl 32) or height; 0 when there is none to draw; -1 on error.
#[cfg(feature = "flow")]
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_dev_akkhor_Native_renderPeekCover(
    env: *mut JNIEnv,
    _: jclass,
    path: jstring,
    bitmap: jobject,
) -> jlong {
    guard(-1, || {
        let path = unsafe { jstr(env, path) }.ok_or("path is null")?;
        let mut bmp = unsafe { LockedBitmap::lock(env, bitmap)? };
        let cover = akkhor::peek::peek_cover_path(&path, bmp.width, bmp.height)?;
        crate::app::draw_cover(&mut bmp, cover)
    })
}

/// [`renderPeekCover`](Java_dev_akkhor_Native_renderPeekCover) for a
/// descriptor (a book from the system file picker); `name` helps tell the
/// format. The descriptor stays the caller's to close.
#[cfg(feature = "flow")]
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_dev_akkhor_Native_renderPeekCoverFd(
    env: *mut JNIEnv,
    _: jclass,
    fd: jint,
    name: jstring,
    bitmap: jobject,
) -> jlong {
    guard(-1, || {
        let name = unsafe { jstr(env, name) };
        let source = unsafe { super::source_of_fd(fd)? };
        let mut bmp = unsafe { LockedBitmap::lock(env, bitmap)? };
        let cover = akkhor::peek::peek_cover(source, name.as_deref(), bmp.width, bmp.height);
        crate::app::draw_cover(&mut bmp, cover)
    })
}

// --- 6b.8 fingerprints and quotes --------------------------------------

/// The file's fingerprint: 16 lowercase hex digits. Null on error.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_dev_akkhor_Native_fingerprint(
    env: *mut JNIEnv,
    _: jclass,
    path: jstring,
) -> jstring {
    guard(std::ptr::null_mut(), || unsafe {
        let path = jstr(env, path).ok_or("path is null")?;
        let f = akkhor::fingerprint::of_path(&path)?;
        new_jstring(env, &akkhor::fingerprint::to_hex(f))
    })
}

/// [`fingerprint`](Java_dev_akkhor_Native_fingerprint) of a file
/// descriptor, read without moving its position.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_dev_akkhor_Native_fingerprintFd(
    env: *mut JNIEnv,
    _: jclass,
    fd: jint,
) -> jstring {
    guard(std::ptr::null_mut(), || unsafe {
        let file = super::file_of_fd(fd)?;
        let f = akkhor::fingerprint::of_file(&file)?;
        new_jstring(env, &akkhor::fingerprint::to_hex(f))
    })
}

/// Where a stored quote is now, as JSON {start, end} (locators), or null
/// when it is not found or the context does not single one place out
/// (then lastErrorKind is 0; a failure sets it as usual).
#[cfg(feature = "flow")]
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_dev_akkhor_Native_findQuote(
    env: *mut JNIEnv,
    _: jclass,
    h: jlong,
    quote: jstring,
    before: jstring,
    after: jstring,
) -> jstring {
    guard(std::ptr::null_mut(), || unsafe {
        let quote = jstr(env, quote).ok_or("quote is null")?;
        let before = jstr(env, before).unwrap_or_default();
        let after = jstr(env, after).unwrap_or_default();
        let found = crate::app::with_reading(h, |b, r| {
            akkhor::quote::find_quote(b, r, &quote, &before, &after).map_err(Fail::from)
        })?;
        match found {
            Some(q) => new_jstring(env, &q.to_json()),
            None => {
                super::clear_failure();
                Ok(std::ptr::null_mut())
            }
        }
    })
}

// --- 6b.9 PDF export ------------------------------------------------------

/// Pages from a Java int array: 0-based, none negative.
#[cfg(feature = "pdf-write")]
unsafe fn pages_of(env: *mut JNIEnv, pages: jni_sys::jintArray) -> Result<Vec<usize>, Fail> {
    if pages.is_null() {
        return Err("pages is null".into());
    }
    let chosen = unsafe {
        let len = (**env).GetArrayLength.ok_or("JNI")?;
        let n = len(env, pages).max(0) as usize;
        let get = (**env).GetIntArrayRegion.ok_or("JNI")?;
        let mut v = vec![0 as jint; n];
        get(env, pages, 0, n as jint, v.as_mut_ptr());
        v
    };
    if chosen.iter().any(|&p| p < 0) {
        return Err("a page number is negative".into());
    }
    Ok(chosen.into_iter().map(|p| p as usize).collect())
}

/// Runs `f` on the open PDF `h`.
#[cfg(feature = "pdf-write")]
fn with_pdf<T>(
    h: jlong,
    f: impl FnOnce(&akkhor::pdf::PdfDocument) -> Result<T, Fail>,
) -> Result<T, Fail> {
    with_handle(h, |hd| {
        #[allow(irrefutable_let_patterns)]
        let akkhor::Book::Pdf(pdf) = &hd.book else {
            return Err("not a PDF".into());
        };
        f(pdf)
    })
}

/// Chosen pages (0-based, in that order) of an open PDF saved as a new PDF
/// at `path`; returns the bytes written, or -1 (encrypted file, a page out
/// of range, a write failure; see lastError).
#[cfg(feature = "pdf-write")]
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_dev_akkhor_Native_pdfWritePages(
    env: *mut JNIEnv,
    _: jclass,
    h: jlong,
    pages: jni_sys::jintArray,
    path: jstring,
) -> jlong {
    guard(-1, || {
        let path = unsafe { jstr(env, path) }.ok_or("no path")?;
        let chosen = unsafe { pages_of(env, pages)? };
        let bytes = with_pdf(h, |pdf| pdf.write_pages(&chosen).map_err(Fail::from))?;
        // Written beside, then moved in: a failed write leaves no half file.
        let part = format!("{path}.part");
        std::fs::write(&part, &bytes).map_err(Fail::from)?;
        std::fs::rename(&part, &path).map_err(Fail::from)?;
        Ok(bytes.len() as jlong)
    })
}

/// The size in bytes of the PDF the chosen pages make (exact: every
/// object they use, counted once); -1 on error (kind 2 for an encrypted
/// PDF, 7 for a page out of range).
#[cfg(feature = "pdf-write")]
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_dev_akkhor_Native_pdfEstimateSize(
    env: *mut JNIEnv,
    _: jclass,
    h: jlong,
    pages: jni_sys::jintArray,
) -> jlong {
    guard(-1, || {
        let chosen = unsafe { pages_of(env, pages)? };
        let size = with_pdf(h, |pdf| pdf.write_size(&chosen).map_err(Fail::from))?;
        Ok(size as jlong)
    })
}

/// A PDF export being written: its book, the writer, and the file it
/// fills (`path.part`, moved to `path` when complete).
#[cfg(feature = "pdf-write")]
struct Export {
    book: jlong,
    writer: akkhor::pdf::PageWriter,
    file: Option<std::fs::File>,
    part: String,
    path: String,
}

#[cfg(feature = "pdf-write")]
impl Export {
    /// Closes and deletes the partial file.
    fn discard(&mut self) {
        self.file = None;
        let _ = std::fs::remove_file(&self.part);
    }
}

/// Pages copied per `pdfWriteNext`, and the output that ends a step early.
#[cfg(feature = "pdf-write")]
const STEP_PAGES: usize = 8;
#[cfg(feature = "pdf-write")]
const STEP_BYTES: usize = 4 << 20;

/// Exports in progress by id, with their book's handle (read without
/// locking the export, so closing a book never waits on the table).
#[cfg(feature = "pdf-write")]
type Running = (
    jlong,
    Arc<std::sync::atomic::AtomicBool>,
    Arc<Mutex<Export>>,
);
#[cfg(feature = "pdf-write")]
static EXPORTS: Mutex<BTreeMap<jlong, Running>> = Mutex::new(BTreeMap::new());
#[cfg(feature = "pdf-write")]
static NEXT_EXPORT: AtomicI64 = AtomicI64::new(1);

/// Part files being filled by a live export.
#[cfg(feature = "pdf-write")]
static WRITING: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Whether a live export is filling `part`; if not, claims it.
#[cfg(feature = "pdf-write")]
fn exports_writing(part: &str) -> bool {
    let mut w = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    if w.iter().any(|p| p == part) {
        return true;
    }
    w.push(part.to_string());
    false
}

/// Gives up the claim on a part file.
#[cfg(feature = "pdf-write")]
fn release(part: &str) {
    let mut w = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    w.retain(|p| p != part);
}

#[cfg(feature = "pdf-write")]
impl Drop for Export {
    fn drop(&mut self) {
        release(&self.part);
    }
}

#[cfg(feature = "pdf-write")]
fn exports() -> std::sync::MutexGuard<'static, BTreeMap<jlong, Running>> {
    EXPORTS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Starts writing the chosen pages (0-based, in that order) as a new PDF
/// at `path`; its id, or 0 on error (kind 2 for an encrypted PDF, 7 for a
/// page out of range, 10 when the file cannot be made). Nothing is
/// copied until pdfWriteNext.
#[cfg(feature = "pdf-write")]
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_dev_akkhor_Native_pdfWriteStart(
    env: *mut JNIEnv,
    _: jclass,
    h: jlong,
    pages: jni_sys::jintArray,
    path: jstring,
) -> jlong {
    guard(0, || {
        let path = unsafe { jstr(env, path) }.ok_or("no path")?;
        let chosen = unsafe { pages_of(env, pages)? };
        let writer = with_pdf(h, |pdf| pdf.page_writer(&chosen).map_err(Fail::from))?;
        let part = format!("{path}.part");
        // A part file left by a killed run is replaced; one that another
        // export is filling right now is not shared.
        if exports_writing(&part) {
            return Err(Fail::new(
                akkhor::ErrorKind::InvalidArgument,
                "another export is writing to this path",
            ));
        }
        let file = match std::fs::File::create(&part) {
            Ok(f) => f,
            Err(e) => {
                release(&part);
                return Err(Fail::from(e));
            }
        };
        let id = NEXT_EXPORT.fetch_add(1, Ordering::Relaxed);
        let export = Export {
            book: h,
            writer,
            file: Some(file),
            part,
            path,
        };
        exports().insert(
            id,
            (
                h,
                Arc::new(std::sync::atomic::AtomicBool::new(false)),
                Arc::new(Mutex::new(export)),
            ),
        );
        Ok(id)
    })
}

/// Writes a few more pages: progress 0 to 1, 1 once the file is complete
/// at its path (the export is then over), -1 on error (the partial file is
/// deleted and the export is over).
#[cfg(feature = "pdf-write")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_akkhor_Native_pdfWriteNext(
    _: *mut JNIEnv,
    _: jclass,
    id: jlong,
) -> jfloat {
    guard(-1.0, || {
        let (_, cancelled, export) = exports()
            .get(&id)
            .cloned()
            .ok_or("no such export (finished or cancelled)")?;
        // The export's own lock, never held while waiting for the table's
        // (the table's lock is taken only briefly, with no export locked
        // by its holder).
        let mut e = export.lock().unwrap_or_else(|e| e.into_inner());
        let step = (|| -> Result<bool, Fail> {
            let book = e.book;
            let done = with_pdf(book, |pdf| {
                pdf.write_step(&mut e.writer, STEP_PAGES, STEP_BYTES)
                    .map_err(Fail::from)
            })?;
            let bytes = e.writer.take_output();
            let file = e.file.as_mut().ok_or("export cancelled")?;
            std::io::Write::write_all(file, &bytes)?;
            if done {
                file.sync_all()?;
                e.file = None;
                std::fs::rename(&e.part, &e.path)?;
            }
            Ok(done)
        })();
        // Cancelled while this step ran: nothing is kept, even a file the
        // step has just finished.
        if cancelled.load(Ordering::Relaxed) {
            e.discard();
            if matches!(step, Ok(true)) {
                let _ = std::fs::remove_file(&e.path);
            }
            exports().remove(&id);
            return Err(Fail::new(akkhor::ErrorKind::Cancelled, "export cancelled"));
        }
        match step {
            Ok(done) => {
                if done {
                    exports().remove(&id);
                    return Ok(1.0);
                }
                // Below 1 until the file is complete.
                Ok(e.writer.progress().min(0.999))
            }
            Err(f) => {
                e.discard();
                exports().remove(&id);
                Err(f)
            }
        }
    })
}

/// Stops an export and deletes its partial file. Harmless for a finished
/// or unknown id.
#[cfg(feature = "pdf-write")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_akkhor_Native_pdfWriteCancel(_: *mut JNIEnv, _: jclass, id: jlong) {
    guard((), || {
        let removed = exports().remove(&id);
        if let Some((_, cancelled, export)) = removed {
            // A step running on another thread sees the flag when it ends
            // and cleans up; cancelling never waits for it.
            cancelled.store(true, Ordering::Relaxed);
            if let Ok(mut e) = export.try_lock() {
                e.discard();
            }
        }
        Ok(())
    })
}

/// Exports of a closed book are stopped and their partial files deleted.
pub fn forget_jobs(h: jlong) {
    #[cfg(feature = "pdf-write")]
    {
        let gone: Vec<_> = {
            let mut all = exports();
            let ids: Vec<jlong> = all
                .iter()
                .filter(|(_, (book, _, _))| *book == h)
                .map(|(id, _)| *id)
                .collect();
            ids.iter().filter_map(|id| all.remove(id)).collect()
        };
        for (_, cancelled, export) in gone {
            cancelled.store(true, Ordering::Relaxed);
            if let Ok(mut e) = export.try_lock() {
                e.discard();
            }
        }
    }
    let _ = h;
}
