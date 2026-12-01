# Akkhor on Android: the interface

The engine is `libakkhor.so` (built by CI for arm64-v8a, armeabi-v7a and
x86_64) and one Kotlin file, [`android/Native.kt`](../../android/Native.kt),
which the app copies as-is. This page explains how the calls fit together.
CI checks every declaration in `Native.kt` against the library
(`scripts/check_native.py`) and calls each one from a JVM
(`android/test/NativeTest.java`).

Interface version: **2** (`Native.apiVersion()`; Phase 6b reshaped a few
calls before any app used them). It changes only when a call changes
meaning or signature; new calls do not change it. An app should
refuse to run with an engine whose version differs from `Native.API_VERSION`.

## Rules for every call

- **Threads:** any call may come from any thread. Calls on one open book
  run one at a time; calls on different books run in parallel. A long PDF
  render on a book delays a hit test on the same book: `cancelRendering`
  stops a batch of tiles before its next tile.
- **Errors:** calls return `null`, `-1` or `0` as their documentation says;
  `lastErrorKind()` (per thread) says what kind of failure it was and
  `lastError()` says it in words. A damaged or hostile file never crashes
  the app: panics are caught at the boundary.

  | Kind | Meaning | Screen |
  |---|---|---|
  | 1 | damaged | X02 |
  | 2 | protected (DRM), never opened | X01 |
  | 3 | password needed | X10 |
  | 4 | wrong password | X10, shake |
  | 5 | unsupported (KFX, Topaz, CBR, CB7, a switched-off format) | X03 |
  | 6 | not found | X04 |
  | 7 | out of range | |
  | 8 | cancelled | |
  | 9 | unknown format | X03 |
  | 10 | I/O (permission, storage) | X05 |
  | 11 | invalid argument (null, closed handle, bad locator) | a bug in the app |
  | 12 | internal (a caught engine bug) | X02 |

- **Handles:** `openPath(path, password)` or `openFd(fd, name, password)`
  give a `Long` handle; `close` frees it. `password` is null except for a
  PDF with a user password (kind 3 asks for it, kind 4 says it was wrong;
  owner-only passwords open without one). For RC4-encrypted (older) PDFs
  only the user password works, not the owner password.
  Handles are never reused, so a call with a closed handle is a plain error.
  `close` while another thread is in a call on that book lets the call
  finish first. Closing a book drops its searches.
- **Text offsets:** engine offsets are UTF-8 bytes. Kotlin strings count
  UTF-16 units: convert with `utf16Offset` and `utf8Offset`. Search
  snippets already give their match in UTF-16 units.
- **JSON:** calls that return structured data return one JSON string. New
  fields may appear in later versions; ignore fields you do not know.

## Start-up

```kotlin
check(Native.apiVersion() == Native.API_VERSION)
val engine = Native.version()          // "0.1.0 (abc1234)", for About
// Tables built from the fonts below (tens of ms each) are kept here and
// read back in a few ms on later starts. Old ones are removed.
Native.setCacheDir(context.cacheDir.resolve("akkhor").path)
// The phone's fonts: used for drawing, and to read PDFs that embed
// stripped copies of them.
Native.registerFont("Latn", "/system/fonts/NotoSerif-Regular.ttf")
Native.registerFont("Beng", "/system/fonts/NotoSerifBengali-Regular.ttf")
Native.registerFont("Deva", "/system/fonts/NotoSerifDevanagari-Regular.ttf")
Native.registerStandardFont("Helvetica", "/system/fonts/Roboto-Regular.ttf")
// The design's reading colours (ARGB), then pass 16, 17, ... as `theme`.
Native.setThemeColors(16, 0xFFF7F3EA.toInt(), 0xFF221F1A.toInt())
```

Built-in themes: 0 paper, 1 sepia, 2 dusk, 3 night, 4 original (PDF
colours untouched). Codes 16 to 63 are the app's.

## The library

`info(handle)` returns:

```json
{"format":"pdf","title":"নদীর ধারে একটি গ্রাম","authors":[],"language":"bn",
 "language_guessed":true,"publisher":null,"length":4,"has_cover":true,
 "reflowable":true,"text_quality":1.0000,"needs_fonts":false,"bijoy":false}
```

| Field | Meaning |
|---|---|
| `title` | from the book; for PDFs without one (or with a file name as title), the largest line of the first page; for text files, the first line. `null`: show the file name |
| `authors`, `publisher` | from the book (EPUB metadata, PDF document info) |
| `language` | from the book, else guessed from the script of the first text (`language_guessed`) |
| `length` | PDF pages, EPUB chapters, 1 for a text file |
| `has_cover` | EPUBs that name a cover image; every PDF (its first page) |
| `reflowable` | EPUB and text always; PDFs with real text (not scans) |
| `text_quality`, `needs_fonts` | PDFs with Bangla or Devanagari text: how sure the text is (0 to 1). `needs_fonts` when below 0.98: some conjuncts cannot be read without the book's font; offer the free font pack |
| `bijoy` | a text file typed in Bijoy, shown converted to Unicode |

`renderCover(handle, bitmap)` draws the cover fitted into the bitmap (top
left) and returns `(width shl 32) or height` of what it drew, or `0` when
there is no cover (draw a placeholder). Info and cover take under 50 ms a
book once the engine is warm; the first PDF of a session also reads the
reference fonts once (a few hundred ms).

## Files the library has not opened

`peek(path)` and `peekFd(fd, name)` say what a file is without opening the
book: for a library scan, and for the screens that explain why a book
cannot be read.

```json
{"format":"epub","supported":true,"protected":true,"password":false,
 "title":"The River Village","authors":["Akkhor Test"],"language":"en",
 "has_cover":true,"error":2}
```

| Field | Meaning |
|---|---|
| `format` | `pdf`, `epub`, `mobi`, `fb2`, `cbz`, `txt`; or `kfx`, `topaz`, `cbr`, `cb7`, which are named but not read; `null` for a file the engine does not know |
| `supported` | false: X03 (not supported). A `.cbr` that is really a zip is a `cbz` and opens |
| `protected` | DRM: X01. Title, authors and cover still come when the book has them |
| `password` | a PDF with a user password: X10, then `openPath(path, password)` |
| `has_cover` | `renderPeekCover` can draw a cover (an encrypted cover is not drawn) |
| `error` | the `lastErrorKind` opening the file would give: 0 when it opens, 1 damaged (X02), 2 protected, 3 password, 5 unsupported, 9 unknown |

Only what describes the book is read: an EPUB's package document (readable
even with Adobe DRM), a Kindle book's headers and EXTH records, a PDF's
trailer and information dictionary (so a PDF without a title in it gives
`null` here, while `info` looks at its first page), a comic's ComicInfo,
an FB2's description, a text file's first lines. KFX, Topaz, CBR and CB7
are known by their first bytes, or by their name (`.kfx`, `.tpz`,
`.azw1`, `.cbr`, `.cb7`) when the bytes say nothing clearer, so pass
`name` to `peekFd`. `peek` gives null only when the file cannot be read
at all (kind 6 not found, 10 I/O).

`renderPeekCover(path, bitmap)` draws the cover as `renderCover` does,
for books that may not open: an EPUB cover not listed in
`encryption.xml`, a Kindle book's cover record (never encrypted), and
otherwise the cover of the opened book (a PDF's first page, which needs
its password). It returns 0 when there is none to draw.
`renderPeekCoverFd(fd, name, bitmap)` does the same for a descriptor.

**Fingerprints.** `fingerprint(path)` and `fingerprintFd(fd)` give 16
hex digits that name a file's content: store them with the book to find
it again after a move (X04), to spot a duplicate (X06), and to see that a
file changed (X11). They hash (FNV-1a 64) the size, the first and the
last 64 KB (the whole file up to 128 KB): two reads, well under a
millisecond, so a library scan can fingerprint every file. A change in
the middle of a big file alone is not seen; a PDF saved again by an
editor changes its end, so it is. `fingerprintFd` leaves the
descriptor's read position alone. A negative descriptor is kind 11, a
closed one kind 10, and a descriptor that is not a regular file (a pipe
from a streaming provider) kind 10: copy such a book to a file first.

## Layout options

`options` is a JSON object; every field is optional and unknown fields are
ignored, so later versions can add some without changing the call.

| Field | Meaning | Default |
|---|---|---|
| `text_size` | body text, px | 46 |
| `line_height` | multiple of the text size | 1.7 |
| `margin_left`, `margin_right`, `margin_top`, `margin_bottom` | px | 72, 72, 96, 96 |
| `paragraph_gap` | em | 0.6 |
| `indent` | first-line indent of paragraphs, em | the book's |
| `justify` | both edges straight | false |
| `hyphenate` | English words at line ends (other scripts never) | true |
| `font` | a family registered with `registerFontFamily` | the `registerFont` fonts |

```kotlin
Native.registerFontFamily("Literata", "Latn", literataPath)
Native.registerFontFamily("Hind Siliguri", "Beng", hindPath)
val screens = Native.layoutChapter(book, chapter, w, h,
    """{"text_size": 52, "line_height": 1.6, "justify": false, "font": "Literata"}""")
```

A family covers only the scripts registered for it; the others use the
`registerFont` fonts. Changing any option keeps the place (locators don't
depend on layout): save `locatorOfScreen`, lay out again, then
`screenOfLocator`.

## Reading and saving the place

Two views:

- **Page view** (PDF and comics): `renderPageTile` / `renderPageTiles` draw tiles of a
  page at any zoom; `pdfHitTest`, `pdfWordAt`, `pdfSelectionRects`,
  `pdfTextBetween`, `pdfSearch` work on its text.
- **Reflowed text** (EPUB, TXT, MOBI, FB2, PDF "Reflow"):
  `layoutChapter(handle, chapter, width, height, options)` lays out one
  reading unit into screens;
  `renderFlowPage` draws a screen; `hitTest`, `wordAt`, `selectionRects`,
  `textBetween` work on the laid-out unit, `search` on any unit.
  `chapterCount` gives the units.

**Units.** A unit is a chapter, or a part of one too long to lay out
quickly: a chapter over 96 KB is cut into equal parts at paragraph starts
(inside a paragraph, at a space, only when one paragraph is longer than a
part). A 2.6 MB text file is about 27 units and its first screen comes
in one part's time. Locators and packed positions still name book
chapters, so a place saved before a split opens in the same spot;
`chapterOfLocator` gives the unit to lay out for a place. Positions
given to `wordAt`, `selectionRects` and `textBetween` that fall outside
the laid-out unit are moved to its nearest edge. A cut falls inside a
paragraph only when one paragraph is longer than a part; there, `search`
on one unit misses a phrase that crosses the cut (the whole-book search
does not).
`chapterScreenCount(handle, chapter, width, height, options)` counts a
unit's screens without changing the laid-out one, for page numbers
across the book. Calls on one handle take turns, so count on a second
handle (`openPath` the same file again) on a background thread: the
reader's handle never waits for the count.

**Locators** are the one value to store for a place:
`akkhor:1/c3/b12/o340` in reflowed text, `akkhor:1/p7/o0` on a PDF page.
They do not depend on layout, so a saved place survives font size, screen
size and theme changes.

```kotlin
// Save: where the current screen starts.
val place = Native.locatorOfScreen(book, screen)
// Restore: lay out its unit, then find its screen.
Native.layoutChapter(book, Native.chapterOfLocator(book, place), w, h, options)
val screen = Native.screenOfLocator(book, place)
// Scrubber and "time left".
val progress = Native.progressOf(book, place)        // 0 to 1
val there = Native.locatorAtProgress(book, 0.42)
// PDF: switch views at the same place.
val inReflow = Native.convertLocator(book, "akkhor:1/p7/o120")
```

`clampLocator` brings any stored locator inside the book (a place past the
end opens at the end). Progress counts EPUB chapters by their size and PDF
chapters by their pages, places inside a chapter by text.

## Links and footnotes

Links in reflowed text are drawn in the theme's link colour (the fourth
value of `setThemeColors`) with a thin underline. On a tap, ask
`linkAt(handle, screen, x, y)`; it gives null or

```json
{"kind": "internal", "locator": "akkhor:1/c4/b2/o0", "url": null,
 "start": "akkhor:1/c0/b5/o120", "end": "akkhor:1/c0/b5/o121",
 "note": "1 People believe the banyan tree is two hundred years old."}
```

- `kind` "external": open `url` (http, https, mailto, tel) outside the
  book. "unsupported": another scheme (`javascript:`, `file:`,
  `content:`, `intent:`), not to be opened. "internal": go to `locator`
  (null when the target is missing).
- `note` is set when the link is a footnote: the target's text, up to
  1,000 characters, for a pop-up instead of a jump. A link is a footnote
  when the book marks it (EPUB `epub:type="noteref"`, FB2 notes), when
  its target is marked as a note, or when its text is a short marker
  such as `12`, `[3]` or `*` and it leads to a place found in the book
  that is not a heading.
- A tap on a linked picture reports its link too (its `start` and `end`
  cover the picture's alt text).
- Every format resolves its own links: EPUB file paths and ids, MOBI 7
  `filepos`, AZW3 `kindle:pos` and FB2 ids. Calibre's FB2 writer drops
  links, so FB2 files made by Calibre have none.

## Contents

`outline(handle)` gives the table of contents of any book, in book order:

```json
[{"title":"প্রথম অধ্যায়: সকাল","level":0,"locator":"akkhor:1/c0/b0/o0","progress":0},
 {"title":"দ্বিতীয় অধ্যায়: হাট","level":0,"locator":"akkhor:1/c1/b0/o0","progress":0.3667}]
```

| Book | Entries |
|---|---|
| PDF | its outline; page locators (`convertLocator` for the Reflow view). An entry with no target takes the next entry's place |
| EPUB | its nav, else its NCX; an `#id` in a link places the entry inside its chapter |
| MOBI, AZW3 | its NCX |
| FB2 | its section titles |
| CBZ | ComicInfo bookmarks (`<Page Image="4" Bookmark="..."/>`) |
| no list | the h1 and h2 headings of a reflowable book (level 0 and 1) |

An entry that shares its chapter with the one before and has no `#id` is
placed at the heading with its title. A PDF without an outline gives
`[]`: finding its headings would mean reading every page. `progress` is
what `progressOf` gives for the locator, written in full so the two
compare exactly: put knots on the side bar with it, and file a note
under the last entry whose progress is at or before the note's. Call
`outline` once per open and keep the list: it reads the chapters it
names.

## Highlights, notes, copy and quote cards

A range is two locators. `textOfRange(handle, start, end)` gives its text
across chapters or pages; `rectsOfRange(handle, screen, start, end)` gives
the boxes to paint on a screen of the laid-out unit (pixels) or on the
PDF page (points). Boxes always cover whole syllables. A range saved in one
view can be shown in the other with `convertLocator` on both ends.

**Finding a quote again.** When a file changed (X11) a stored locator may
point at other text. `findQuote(handle, quote, before, after)` looks for
the highlight's text and gives `{"start", "end"}` locators, or null:

```kotlin
// Stored with the highlight: its text, and some 40 characters before and
// after it (from textOfRange of its paragraph, say).
val text = Native.textOfRange(book, start, end)
// Later, in the changed file:
val now = Native.findQuote(book, text, before, after)   // {"start","end"} or null
```

Every place the quote occurs counts (Indic spellings fold as in search;
line breaks in the quote match paragraph breaks, so a quote may cross
paragraphs, not chapters or pages). The place whose text before and after
matches `before` and `after` furthest wins (characters matched outwards
from the quote). A quote found once is returned whatever its context;
with no context, only such a unique match counts; a tie gives null. Null
for "not found" leaves `lastErrorKind` at 0. Reflowed books give reflow
places; PDFs give page places (`convertLocator` for the Reflow view);
comics have no text. It reads every chapter or page, so call it on a
background thread.

## Pictures and zoom

`picturesOnScreen(handle, screen)` lists the pictures on a screen of the
laid-out unit:

```json
[{"id":12,"box":[160,420.5,560,620.5],"width_px":600,"height_px":300,
  "alt":"A river at dusk","kind":"image"}]
```

`box` is where the picture is drawn (pixels: left, top, right, bottom), so
a tap inside it opens the figure view. `width_px` and `height_px` are the
picture's own size (a PDF region at 2 pixels a point). `kind` is
`"table"` for a wide PDF table drawn as a picture. `id` is the picture's
block in its chapter: it stays the same for any layout of that chapter.

```kotlin
val bmp = Bitmap.createBitmap(pic.widthPx * zoom, pic.heightPx * zoom, Bitmap.Config.ARGB_8888)
val drawn = Native.renderPicture(book, screen, pic.id, bmp)   // -1 on error
val w = (drawn shr 32).toInt(); val h = drawn.toInt()
```

`renderPicture` draws the whole picture fitted into the bitmap (top left,
its shape kept, the rest cleared) at the bitmap's size. A book picture is
decoded and scaled; a PDF region is drawn from the page at the scale the
bitmap needs, so 3x zoom is as sharp as the page. Use the drawn size to
crop or share it.

## TalkBack

`paragraphsOnScreen(handle, screen)` gives one node per paragraph on a
screen, in reading order:

```json
[{"start":"akkhor:1/c0/b0/o0","end":"akkhor:1/c0/b0/o70","text":"প্রথম অধ্যায়: অক্ষরের কথা",
  "box":[72,96,648,174.2],"kind":"heading","level":1}]
```

`kind` is `paragraph`, `heading` (`level` 1 to 6; 0 for the others),
`quote`, `list` or `picture`. A paragraph cut by the screen's edge gives
only the part on this screen (its `start` or `end` is where the screen
cuts it). A picture's `text` is its alt text. `box` covers the
paragraph's lines on this screen; give it to the node's bounds.

## Read aloud

`sentences(handle, from, count)` returns the next sentences from a place:

```json
[{"start":"akkhor:1/c0/b1/o0","end":"akkhor:1/c0/b1/o58","text":"ভাষা আমাদের পরিচয়ের সবচেয়ে গভীর চিহ্ন।"}]
```

Sentences end at `.`, `?`, `!`, `।` and `॥` (not at abbreviations such as
"Dr." or initials) and never cross a paragraph or heading. Speak `text`
with Android's `TextToSpeech`; its `onRangeStart` gives UTF-16 ranges
inside `text`, and `locatorInText(sentence.start, text, offset)` turns
each end into a locator, so `rectsOfRange` highlights the word being
read. PDF page places are read in the
reflowed text (without running headers).

## Search

```kotlin
val id = Native.searchStart(book, query)
while (true) {
    val batch = Native.searchNext(id, 20) ?: break   // JSON
    show(batch)                                       // hits, done, searched
    if (batch.contains("\"done\":true")) break
}
Native.searchCancel(id)   // when the user leaves; harmless after done
```

Each hit: `start`, `end` (locators), `snippet`, `match_start`,
`match_end` (UTF-16 units in the snippet), `at` (chapter or page),
`in_picture` (the text is in a picture: a wide table or a label; show the
picture, not a highlight). Hits come in book order; `searched` (0 to 1) is
how much of the book has been looked at. EPUBs and text files are searched
by chapter in reflowed text; PDFs by page in page text, so their hits are
page places (`convertLocator` for the reflow view). Indic spellings fold
(nukta letters, split vowels, ৎ, ZWJ/ZWNJ), and a word split by a line-end
hyphen is found.

## Sharing pages of a PDF

`pdfWritePages(handle, pages, path)` saves chosen pages (0-based, in the
given order) as a new PDF, for "share this chapter" or "send these pages".
Each page is copied with everything it uses, streams untouched, so its
text stays selectable and the file is about the size of what the pages
use (11 pages of a 41 MB book: 2.5 MB, 30 ms). Highlights, notes and
drawn form fields come along; links and the outline do not. Encrypted
PDFs are refused (kind 2), even those that open without a password. Write
to the app's cache directory, then share the file.

For a chosen range (S08) `pdfEstimateSize(handle, pages)` gives the size
of the file in bytes before it is made. It is exact: the writer runs
without copying stream data, counting every object the pages use once.

For more than a few pages (S14), write with progress:

```kotlin
val id = Native.pdfWriteStart(book, pages, path)   // 0: see lastErrorKind (2 encrypted)
while (true) {
    val p = Native.pdfWriteNext(id)                // a few pages a call
    if (p < 0) { showError(); break }              // the partial file is gone
    progress.value = p
    if (p >= 1f) { share(path); break }            // complete, at `path`
    if (cancelled) { Native.pdfWriteCancel(id); break }
}
```

Each `pdfWriteNext` copies up to 8 pages (fewer when they make over 4 MB)
into `path.part` and returns the share of pages done, below 1 until the
file is complete; the call that ends it moves the file to `path` and
returns 1, and the export is then over (another `pdfWriteNext` is kind
11). `pdfWriteCancel` stops an export and deletes its partial file;
closing the book does the same for its exports. Call `pdfWriteNext` off
the UI thread: it holds the book while it copies.

## Memory

`trimMemory(handle)` frees caches (a PDF's fonts, page content and
images; a comic's decoded page; the glyphs and pictures kept for
reflowed screens) and returns 0, or -1 on error: call it from
`onTrimMemory`. Every cache has a
byte budget; a 308 MB, 2,000-page PDF stays near 30 MB.
