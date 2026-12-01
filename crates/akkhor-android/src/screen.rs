//! Phase 6b calls about a laid-out screen and the whole book: the pictures
//! on a screen and drawing one full size (6b.3), the paragraphs on a
//! screen for TalkBack (6b.4), and the table of contents of any book
//! (6b.5). Results are JSON strings (`docs/api/android.md`).

use akkhor::ErrorKind;
use akkhor::flow::Page;
use jni_sys::{JNIEnv, jclass, jint, jlong, jobject, jstring};

use super::{Fail, FlowState, Handle, LockedBitmap, flow_images, guard, new_jstring, with_handle};

/// Screen `screen` of the laid-out unit.
fn page_of(flow: &FlowState, screen: jint) -> Result<&Page, Fail> {
    usize::try_from(screen)
        .ok()
        .and_then(|s| flow.pages.get(s))
        .ok_or_else(|| Fail::new(ErrorKind::OutOfRange, "screen out of range"))
}

/// The pictures on screen `screen` of the laid-out unit, as a JSON array
/// of {id, box: [l, t, r, b], width_px, height_px, alt, kind}. `kind` is
/// "image", or "table" for a wide PDF table shown as a picture.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_dev_akkhor_Native_picturesOnScreen(
    env: *mut JNIEnv,
    _: jclass,
    h: jlong,
    screen: jint,
) -> jstring {
    guard(std::ptr::null_mut(), || {
        let json = with_handle(h, |hd| {
            let flow = hd.flow.as_ref().ok_or("call layoutChapter first")?;
            let page = page_of(flow, screen)?;
            let images = flow_images(&hd.book, flow.chapter);
            let pictures = akkhor::screen::pictures_on_screen(&flow.part, page, images.as_deref());
            Ok(akkhor::json::array(pictures.iter().map(|p| p.to_json())))
        })?;
        unsafe { new_jstring(env, &json) }
    })
}

/// Draws the whole picture `id` of screen `screen` fitted into `bitmap`
/// (top left, its shape kept, the rest cleared) at the bitmap's size: a
/// bigger bitmap is a sharper picture (PDF regions are drawn from the page
/// at the scale they need). Returns (width shl 32) or height of what was
/// drawn, -1 on error.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_dev_akkhor_Native_renderPicture(
    env: *mut JNIEnv,
    _: jclass,
    h: jlong,
    screen: jint,
    id: jint,
    bitmap: jobject,
) -> jlong {
    guard(-1, || {
        with_handle(h, |hd| {
            let flow = hd.flow.as_ref().ok_or("call layoutChapter first")?;
            let page = page_of(flow, screen)?;
            let picture = akkhor::screen::pictures_on_screen(&flow.part, page, None)
                .into_iter()
                .find(|p| i64::try_from(p.id).ok() == Some(i64::from(id)))
                .ok_or_else(|| Fail::from(format!("no picture {id} on screen {screen}")))?;
            let images = flow_images(&hd.book, flow.chapter).ok_or_else(|| {
                Fail::new(ErrorKind::Damaged, "the book's pictures can't be read")
            })?;
            let mut bmp = unsafe { LockedBitmap::lock(env, bitmap) }?;
            let (bw, bh) = (bmp.width, bmp.height);
            let drawn = akkhor::screen::render_picture(images.as_ref(), &picture.src, bw, bh)
                .ok_or_else(|| Fail::new(ErrorKind::Damaged, "the picture can't be read"))?;
            let out = bmp.pixels()?;
            let n = drawn.rgba.len().min(out.len());
            out[..n].copy_from_slice(&drawn.rgba[..n]);
            Ok((jlong::from(drawn.width) << 32) | jlong::from(drawn.height))
        })
    })
}

/// The paragraphs on screen `screen` of the laid-out unit, in reading
/// order, as a JSON array of {start, end, text, box: [l, t, r, b], kind,
/// level}: only the part a screen shows of a paragraph it cuts; a
/// picture's text is its alt text.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_dev_akkhor_Native_paragraphsOnScreen(
    env: *mut JNIEnv,
    _: jclass,
    h: jlong,
    screen: jint,
) -> jstring {
    guard(std::ptr::null_mut(), || {
        let json = with_handle(h, |hd| {
            let flow = hd.flow.as_ref().ok_or("call layoutChapter first")?;
            let page = page_of(flow, screen)?;
            let paragraphs = akkhor::screen::paragraphs_on_screen(flow.chapter, &flow.part, page);
            Ok(akkhor::json::array(paragraphs.iter().map(|p| p.to_json())))
        })?;
        unsafe { new_jstring(env, &json) }
    })
}

/// The table of contents of any book, in book order, as a JSON array of
/// {title, level, locator, progress}.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_dev_akkhor_Native_outline(
    env: *mut JNIEnv,
    _: jclass,
    h: jlong,
) -> jstring {
    guard(std::ptr::null_mut(), || {
        let json = with_handle(h, |hd: &mut Handle| {
            let Handle { book, reading, .. } = hd;
            let reading = reading.get_or_insert_with(|| akkhor::Reading::new(book));
            let entries = reading.outline(book).map_err(Fail::from)?;
            Ok(akkhor::json::array(entries.iter().map(|e| e.to_json())))
        })?;
        unsafe { new_jstring(env, &json) }
    })
}
