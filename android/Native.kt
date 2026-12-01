// The Akkhor engine's interface for Android apps: copy this file into the
// app as-is. Every call is listed in docs/api/android.md with its errors.
// CI checks each declaration against the engine (scripts/check_native.py)
// and calls them all from a JVM (android/test/NativeTest.java).
//
// Threads: any call may come from any thread. Calls on one open book run
// one at a time (a long render delays a hit test on the same book; stop it
// with cancelRendering); calls on different books run in parallel.
// Errors: calls return null, -1 or 0 as documented; lastErrorKind() says
// what kind of failure it was and lastError() says it in words. A bad file
// never crashes the app.

package dev.akkhor

import android.graphics.Bitmap

object Native {
    init { System.loadLibrary("akkhor") }

    /** The interface version this file was written for. */
    const val API_VERSION = 2

    // --- engine --------------------------------------------------------

    /** The engine's interface version; refuse an engine that differs. */
    external fun apiVersion(): Int

    /** Why the last call on this thread failed, in words. */
    external fun lastError(): String?

    /** What kind of failure the last one on this thread was: 0 none,
     *  1 damaged, 2 protected (DRM), 3 password needed, 4 wrong password,
     *  5 unsupported, 6 not found, 7 out of range, 8 cancelled, 9 unknown
     *  format, 10 I/O, 11 invalid argument, 12 internal. */
    external fun lastErrorKind(): Int

    /** The engine's version and commit, for About: "0.1.0 (abc1234)". */
    external fun version(): String?

    /** The app's cache folder (`context.cacheDir`). Tables the engine
     *  builds from registered fonts are kept there. Call once, before
     *  registerFont. False if the folder can't be made or one is set. */
    external fun setCacheDir(path: String): Boolean

    /** A font for a script ("Latn", "Beng", "Deva", "Guru", "Gujr", "Orya",
     *  "Taml", "Telu", "Knda", "Mlym"); also used to read PDFs that embed
     *  stripped copies of it. Register the phone's fonts at start-up. */
    external fun registerFont(script: String, path: String)

    /** A font of a named family for the reader's font menu; the layout
     *  options' `font` field chooses it. Scripts it lacks use the
     *  registerFont fonts. Register before the first layout. */
    external fun registerFontFamily(family: String, script: String, path: String)

    /** One of the 14 standard PDF fonts ("Helvetica", "Times-Roman",
     *  "Courier", ...) for PDFs that use it without embedding it. */
    external fun registerStandardFont(name: String, path: String)

    /** The app's own reading colours for theme `code` (16 to 63), ARGB:
     *  page, text and links (underlined in reflowed text). Render calls
     *  then take that code. Built in: 0 paper, 1 sepia, 2 dusk, 3 night,
     *  4 original (PDF colours untouched). 0 or -1. */
    external fun setThemeColors(code: Int, background: Int, text: Int, link: Int): Int

    // --- books ---------------------------------------------------------

    /** Opens a file; a handle, 0 on failure. `password` opens a PDF with
     *  a user password (null for none; lastErrorKind 3 asks for one, 4 says
     *  it was wrong). Owner-only passwords never need one. */
    external fun openPath(path: String, password: String?): Long

    /** Opens a file descriptor (ContentResolver.openFileDescriptor), as
     *  openPath. The descriptor is duplicated: the caller may close its own. */
    external fun openFd(fd: Int, name: String?, password: String?): Long

    /** Closes a book; harmless twice. A call still running ends first. */
    external fun close(handle: Long)

    /** 0 PDF, 1 EPUB, 2 TXT, 3 MOBI (AZW, AZW3, PalmDOC), 4 FB2,
     *  5 CBZ (comic); -1 on error. PDF and CBZ are page books (page view);
     *  the others are reflowable (layoutChapter). */
    external fun format(handle: Long): Int

    /** PDF and comic pages; the book's own chapters for reflowable books
     *  (1 for TXT). Reading units are chapterCount. */
    external fun count(handle: Long): Int

    /** The book's description as JSON: {format, title, authors[],
     *  language, language_guessed, publisher, length, has_cover,
     *  reflowable, text_quality, needs_fonts, bijoy}. */
    external fun info(handle: Long): String?

    /** Draws the cover fitted into `bitmap` (top left, rest cleared).
     *  Returns (width shl 32) or height of what was drawn; 0 when the book
     *  has no cover (draw a placeholder); -1 on error. */
    external fun renderCover(handle: Long, bitmap: Bitmap): Long

    // --- library: files looked at, not opened -----------------------

    /** What a file is without opening the book, JSON {format, supported,
     *  protected, password, title, authors[], language, has_cover, error}:
     *  for a library scan and the X01 (protected), X03 (supported false),
     *  X02 (damaged) and X10 (password) screens. `error` is the
     *  lastErrorKind opening would give, 0 when the book opens. Reads only
     *  the book's description (EPUB package, Kindle headers, PDF info,
     *  ComicInfo). Null only when the file can't be read (kind 6 or 10). */
    external fun peek(path: String): String?

    /** peek for a file descriptor; `name` (the display name) helps
     *  recognise KFX, Topaz, CBR and CB7 by extension. */
    external fun peekFd(fd: Int, name: String?): String?

    /** Draws the cover of a book that may not open (DRM, password),
     *  as renderCover: an EPUB cover that is not encrypted, a Kindle
     *  cover record, else the book's own cover. (width shl 32) or height;
     *  0 when there is none to draw; -1 on error. The Fd form is for a
     *  book from the system file picker; `name` helps tell its format. */
    external fun renderPeekCover(path: String, bitmap: Bitmap): Long
    external fun renderPeekCoverFd(fd: Int, name: String?, bitmap: Bitmap): Long

    /** 16 hex digits naming the file's content (size, first and last
     *  64 KB): relink a moved file, spot duplicates and changed files.
     *  Under 1 ms. Regular files only (a pipe is kind 10). Null on error. */
    external fun fingerprint(path: String): String?

    /** fingerprint of a descriptor; its read position is left alone. */
    external fun fingerprintFd(fd: Int): String?

    /** The table of contents of any book, in book order, JSON [{title,
     *  level, locator, progress}]: a PDF's outline (page locators;
     *  convertLocator for Reflow), an EPUB's nav or NCX, a Kindle book's
     *  NCX, an FB2's sections, a comic's ComicInfo bookmarks; h1 and h2
     *  headings when a reflowable book has no list. [] when there is
     *  none. A note belongs under the last entry whose progress is at or
     *  before its own. */
    external fun outline(handle: Long): String?

    /** Frees caches (PDF content, comic page, reflow glyphs and
     *  pictures); call from onTrimMemory. 0, or -1 on error. */
    external fun trimMemory(handle: Long): Int

    // --- Page view: PDF and comics (CBZ) -----------------------------

    /** Page size: PDF points, comic pixels. */
    external fun pageWidth(handle: Long, page: Int): Float
    external fun pageHeight(handle: Long, page: Int): Float

    /** Draws the tile of `page` at `scale` (pixels per point, or per comic
     *  pixel) whose top left is (x, y), the bitmap's size. 0 on success.
     *  Thumbnails: scale = side / max(pageWidth, pageHeight). Comics keep
     *  their colours (85% brightness on dark themes). */
    external fun renderPageTile(handle: Long, page: Int, scale: Float,
                                x: Int, y: Int, bitmap: Bitmap, theme: Int): Int

    /** Several tiles of one page, sharing its fonts and images; returns
     *  how many were drawn (cancelRendering stops before the next). */
    external fun renderPageTiles(handle: Long, page: Int, scale: Float,
                                 bitmaps: Array<Bitmap>, xs: IntArray, ys: IntArray,
                                 theme: Int): Int
    external fun cancelRendering(handle: Long)

    /** Page text, positions as Longs: (page shl 32) or byte offset, boxes
     *  in PDF points, snapped to syllables. */
    external fun pdfPageText(handle: Long, page: Int): String?
    external fun pdfHitTest(handle: Long, page: Int, x: Float, y: Float): Long
    external fun pdfWordAt(handle: Long, pos: Long): LongArray
    external fun pdfSelectionRects(handle: Long, start: Long, end: Long): FloatArray
    external fun pdfTextBetween(handle: Long, start: Long, end: Long): String?
    external fun pdfSearch(handle: Long, page: Int, query: String): LongArray

    /** Chosen pages (0-based, in this order) saved as a new PDF at [path]
     *  (share a chapter or a few pages). Each page keeps everything it uses,
     *  so its text stays selectable; links, form fields' links to other
     *  pages and the outline are left out. Returns the bytes written, or -1:
     *  encrypted PDFs are refused (lastError says so), as are pages out of
     *  range. Write to the app's cache, then share the file. */
    external fun pdfWritePages(handle: Long, pages: IntArray, path: String): Long

    /** The exact size in bytes of the PDF these pages make (every object
     *  they use, counted once), for the page range screen; -1 on error
     *  (kind 2 encrypted, 7 a page out of range). It walks every object
     *  of the pages (about as long as writing them): call it on a
     *  background thread, debounced while the range is being chosen. */
    external fun pdfEstimateSize(handle: Long, pages: IntArray): Long

    /** Starts writing pages as a new PDF at [path], with progress; an
     *  export id, 0 on error (kind 2 for an encrypted PDF). */
    external fun pdfWriteStart(handle: Long, pages: IntArray, path: String): Long

    /** Writes a few more pages: progress 0 to 1; 1 when the file is
     *  complete at its path (the export is over); -1 on error (the
     *  partial file is deleted). Call it again until 1, off the UI thread. */
    external fun pdfWriteNext(export: Long): Float

    /** Stops an export and deletes its partial file; harmless after 1.
     *  Never waits: a step running on another thread ends, sees the cancel
     *  and deletes what it wrote, even a file it has just finished. */
    external fun pdfWriteCancel(export: Long)

    // --- reflowed text (EPUB, TXT, PDF reflow) -------------------------

    /** Reading units, the `chapter` of the calls below: the book's
     *  chapters, a chapter too long to lay out quickly cut into parts (a
     *  big text file is many), a PDF's reflow chapters. Locators still
     *  name book chapters; chapterOfLocator says which unit shows one. */
    external fun chapterCount(handle: Long): Int

    /** Lays out unit `chapter` for a screen of width × height pixels;
     *  the number of screens, < 0 on error. `options` is a JSON object,
     *  every field optional: text_size (px, 46), line_height (× text size,
     *  1.7), margin_left/right/top/bottom (px, 72/72/96/96), paragraph_gap
     *  (em, 0.6), indent (em; the book's when absent), justify (false),
     *  hyphenate (true), font (a registerFontFamily family). The place
     *  survives any change: locators don't depend on layout. */
    external fun layoutChapter(handle: Long, chapter: Int, width: Int, height: Int,
                               options: String?): Int
    external fun renderFlowPage(handle: Long, page: Int, bitmap: Bitmap, theme: Int): Int

    /** Screens unit `chapter` takes with these options, without changing
     *  the laid-out unit: page numbers for the whole book. Calls on one
     *  handle take turns, so count on a second handle (openPath the same
     *  file again) on a background thread. < 0 on error. */
    external fun chapterScreenCount(handle: Long, chapter: Int, width: Int, height: Int,
                                    options: String?): Int

    /** The pictures on screen `screen` of the laid-out unit, JSON [{id,
     *  box: [l, t, r, b], width_px, height_px, alt, kind}]: `box` in
     *  pixels, `width_px` x `height_px` the picture's own size (a PDF
     *  region at 2x), `kind` "image" or "table" (a wide PDF table drawn
     *  as a picture). For R08: a tap inside a box opens that picture. */
    external fun picturesOnScreen(handle: Long, screen: Int): String?

    /** Draws the whole picture `id` of screen `screen` fitted into
     *  `bitmap` (top left, its shape kept, the rest cleared) at the
     *  bitmap's size: for zoom, use a bigger bitmap (PDF regions are
     *  drawn from the page at that scale, so 3x stays sharp). Keep the
     *  bitmap to about the screen's size times the zoom, at most 4096 px
     *  a side. Returns (width shl 32) or height of what was drawn; -1 on
     *  error. */
    external fun renderPicture(handle: Long, screen: Int, id: Int, bitmap: Bitmap): Long

    /** The paragraphs on screen `screen`, in reading order, JSON [{start,
     *  end, text, box: [l, t, r, b], kind, level}]: one TalkBack node
     *  each. `kind` is "paragraph", "heading" (`level` 1 to 6), "quote",
     *  "list" or "picture" (its text is the alt text); a paragraph cut by
     *  the screen's edge gives only the part on this screen. */
    external fun paragraphsOnScreen(handle: Long, screen: Int): String?

    /** Positions as Longs: (block shl 32) or byte offset in the book
     *  chapter (as in a locator), snapped to syllables. hitTest, wordAt,
     *  selectionRects and textBetween work on the laid-out unit; search
     *  searches unit `chapter`. */
    external fun hitTest(handle: Long, page: Int, x: Float, y: Float): Long
    external fun wordAt(handle: Long, pos: Long): LongArray

    /** The link under (x, y) on a screen of the laid-out unit, or null:
     *  {"kind": "internal"|"external"|"unsupported", "locator", "url",
     *  "start", "end", "note"}. `locator` is where an internal link leads
     *  (null when the target is not in the book), `url` an http, https,
     *  mailto or tel address ("unsupported" for other schemes, which the
     *  app should not open), `start`/
     *  `end` the link's own text, `note` the target's text (up to 1,000
     *  characters) when the link is a footnote, for a pop-up. Taps within
     *  24 px of a link on its line count, and taps on a linked picture. */
    external fun linkAt(handle: Long, page: Int, x: Float, y: Float): String?
    external fun selectionRects(handle: Long, page: Int, start: Long, end: Long): FloatArray
    external fun textBetween(handle: Long, start: Long, end: Long): String?
    external fun search(handle: Long, chapter: Int, query: String): LongArray

    /** PDF reflow chapters and the same place in the other view, as
     *  packed positions (the locator calls below do the same by string). */
    external fun reflowChapterCount(handle: Long): Int
    external fun reflowChapterOfPage(handle: Long, page: Int): Int
    external fun pdfToReflow(handle: Long, chapter: Int, pdfPos: Long): Long
    external fun reflowToPdf(handle: Long, chapter: Int, pos: Long): Long

    // --- locators: the places the app stores -----------------------

    /** Locators are strings, "akkhor:1/c3/b12/o340" (reflowed text) or
     *  "akkhor:1/p7/o0" (a PDF page); they survive font size, screen and
     *  theme changes. The same place inside the book (past the end
     *  becomes the end). */
    external fun clampLocator(handle: Long, locator: String): String?

    /** A PDF place in the other view (page place <-> reflow place). */
    external fun convertLocator(handle: Long, locator: String): String?

    /** How far through the book a place is, 0 to 1; -1 on error. */
    external fun progressOf(handle: Long, locator: String): Double

    /** The reflowed place at `progress` (0 to 1): the scrubber. */
    external fun locatorAtProgress(handle: Long, progress: Double): String?

    /** The unit to lay out to show a reflow place; -1 for a page place
     *  or a bad locator. */
    external fun chapterOfLocator(handle: Long, locator: String): Int

    /** Where a screen of the laid-out unit starts (save this). */
    external fun locatorOfScreen(handle: Long, screen: Int): String?

    /** The screen of the laid-out unit showing a place; -1 when another
     *  unit shows it (chapterOfLocator says which; lay that one out). */
    external fun screenOfLocator(handle: Long, locator: String): Int

    // --- ranges: highlights, notes, copy, quote cards ---------------

    /** The text between two places, across chapters or pages. */
    external fun textOfRange(handle: Long, start: String, end: String): String?

    /** Where a stored quote is now, JSON {start, end}, or null when it
     *  is not in the book or its context doesn't single one place out
     *  (lastErrorKind then 0). `before` and `after` are the text stored
     *  around it; with neither, only a quote found once counts. Indic
     *  spellings fold as in search. Reflowed books give reflow places,
     *  PDFs page places. Up to 200 characters of each context are used.
     *  Reads the whole book: call it on a second handle (openPath the
     *  file again) on a background thread, as for page counts. */
    external fun findQuote(handle: Long, quote: String, before: String?, after: String?): String?

    /** Boxes [x, y, w, h, ...] of a range on screen `screen` of the
     *  laid-out unit (pixels), or on its PDF page (points). */
    external fun rectsOfRange(handle: Long, screen: Int, start: String, end: String): FloatArray?

    // --- read aloud ------------------------------------------------

    /** Up to `count` sentences from a place on, JSON [{start, end, text}].
     *  Android's TextToSpeech reports UTF-16 ranges inside `text`. */
    external fun sentences(handle: Long, from: String, count: Int): String?

    // --- whole-book search -------------------------------------------

    /** Starts a search; its id, 0 on error. */
    external fun searchStart(handle: Long, query: String): Long

    /** Up to `max` more hits, JSON {hits: [{start, end, snippet,
     *  match_start, match_end, at, in_picture}], done, searched}. The
     *  match is in UTF-16 units of the snippet. Null once done. */
    external fun searchNext(search: Long, max: Int): String?

    /** Stops a search; harmless after it is done. */
    external fun searchCancel(search: Long)

    // --- strings ---------------------------------------------------

    /** Engine offsets are UTF-8 bytes; Kotlin strings count UTF-16. */
    external fun utf16Offset(text: String, utf8: Int): Int
    external fun utf8Offset(text: String, utf16: Int): Int

    /** The place [utf16] units into [text], where [text] starts at the
     *  locator [start]: for read aloud, a sentence from [sentences] and the
     *  offset TextToSpeech's onRangeStart reports, so the word being read
     *  can be highlighted with [rectsOfRange]. Null for a bad locator. */
    external fun locatorInText(start: String, text: String, utf16: Int): String?
}
