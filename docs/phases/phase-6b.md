# Phase 6b: what the app's screens need from the engine

Status: in progress (plan detailed 2026-12-01), done after Phase 6's
formats and before the reader app. Source: the finished screen spec (`akkhor-reader-screen-spec.md`
in the claude.ai project, 79 boards) and the design answers, read board by
board for anything the app would have to ask the engine and cannot today.
Done here, the app is written once; after it, interface changes are
additions only.

## Gaps found in the screen spec

| Board | The screen needs | Today |
|---|---|---|
| S05 Appearance | line spacing, margins, font family, justify (left-aligned by default), hyphenation on or off, all in the layout | layout takes width, height and font size; justify is on by default |
| Design answers | links drawn in the link colour with an underline, and a tap on a link goes to its target (footnotes, internal links) | links and anchors are dropped when a chapter is read |
| R08 Figure zoom | which picture a tap hit, its full-size pixels, sharing it as an image | pictures are drawn, not reported |
| X12 TalkBack | one node per paragraph on a screen: its box and text | nothing per paragraph |
| R03, S03, N02 | the table of contents for every format, each entry with a locator and its progress (side bar knots, contents sheet, notes grouped by chapter) | `outlineTitles` and `outlineLevelsAndPages` give PDF pages or chapter numbers |
| X01 DRM, X03 Unsupported, O04 scan | title, author and cover of a protected or not-yet-supported book, and its format, without opening it | opening fails; nothing is returned |
| X02 Damaged, X10 Password | the kind of failure (damaged, protected, password needed, wrong password, unsupported, missing), as a code | `lastError` is an English sentence |
| X10 Password | opening a PDF with a user password | not offered |
| X04, X06, X11 | a fingerprint of a file, to relink a moved file and spot duplicates and changed files | none |
| X11 File changed | finding a stored quote again (text plus a little context) as a locator range | search finds words, not a quote with context |
| S08 Page range | the size of the PDF that chosen pages will make, before making it | none |
| S14 PDF export | real progress while writing, and stopping it (the partial file removed) | `pdfWritePages` runs to the end in one call |
| T07 About | the engine's version | none |
| S11 Go to page, R01 footer | page numbers for EPUB-like books ("EPUB pages are layout pages"), counted in the background | `layoutChapter` replaces the chapter on screen, so counting would disturb it |
| R01 Reader (review of Phase 6, finding 11) | the first screen of any book quickly, whatever its chapters | `layoutChapter` lays a whole chapter out first: a 2.6 MB single-chapter book takes about 0.4 s on the VM, likely over a second on a phone |

## How the interface changes

No app exists yet, so 6b reshapes a few calls rather than adding twins,
and `apiVersion` becomes **2** (an app built against 1 refuses to run).
After 6b, changes are additions only. Locators keep their form
(`akkhor:1/...`): they still name the book's own chapter, block and
offset, so splitting long chapters (6b.11) does not change what a stored
place means.

| Call | Change |
|---|---|
| `openPath(path, password)`, `openFd(fd, name, password)` | password added (null for none) |
| `layoutChapter(handle, chapter, width, height, options)` | font size moves into the options JSON |
| `setThemeColors(code, background, text, link)` | link colour added |
| `registerFontFamily(family, script, path)` | new: fonts the reader's font menu offers |
| `chapterCount`, `layoutChapter`, `search` | count and take reading units (a long chapter's parts, 6b.11); positions and locators still name book chapters |
| `linkAt` kinds | "internal", "external" (http, https, mailto, tel) and "unsupported" (other schemes), after review |
| `outlineTitles`, `outlineLevelsAndPages` | removed, replaced by `outline` |
| `lastErrorKind`, `version`, `peek`, `peekFd`, `renderPeekCover`, `renderPeekCoverFd`, `outline`, `linkAt`, `picturesOnScreen`, `renderPicture`, `paragraphsOnScreen`, `fingerprint`, `fingerprintFd`, `findQuote`, `chapterOfLocator`, `chapterScreenCount`, `pdfEstimateSize`, `pdfWriteStart`, `pdfWriteNext`, `pdfWriteCancel` | new |

## 6b.1 Layout options

`layoutChapter(handle, chapter, width, height, options)`; `options` is a
JSON object, every field optional (unknown fields ignored, so later
additions never change the call):

| Field | Meaning | Default |
|---|---|---|
| `text_size` | body text, px | 46 |
| `line_height` | multiple of the text size | 1.7 |
| `margin_left`, `margin_right`, `margin_top`, `margin_bottom` | px | 72, 72, 96, 96 |
| `paragraph_gap` | em | 0.6 |
| `indent` | first-line indent in em, overriding the book's CSS when set | the book's |
| `justify` | bool | **false** (the design's default) |
| `hyphenate` | bool (English only, as before) | true |
| `font` | a family registered with `registerFontFamily` | the script's default font |

Changing any option keeps the place (locators don't depend on layout).
`LayoutOptions` in `akkhor-flow` gains `margin_left/right`, `indent`,
`hyphenate`, `family`; `justify` defaults to false. `FontSet` gains
families: per family a font per script, falling back to the default
font for scripts the family lacks.

Tests: every option changes the layout as expected (justify off leaves
ragged right edges; margins move the lines; a family's glyphs are used
for its script and the default for others); the place survives every
change.

## 6b.2 Links and anchors

- **Model:** `Block` gains `links: Vec<LinkSpan { start, end, href }>`;
  `Document` gains `anchors: Vec<(id, Position)>` (from `id` and
  `name` attributes, kept in document order).
- **Formats:** EPUB `href` (relative path plus fragment) resolves to a
  chapter; MOBI 7 `filepos` links resolve to an anchor placed at that
  text offset; KF8 `kindle:pos:fid:...:off:...` resolves through the
  fragment table; FB2 `l:href="#id"` resolves to the section or note
  with that id. `FlowBook` gains `resolve_link(chapter, href) ->
  Option<Target>` (chapter plus anchor) and `notes_of(...)` where the
  format marks notes (FB2 notes body, EPUB `epub:type="noteref"`).
- **Drawing:** glyphs in a link are drawn in the theme's link colour
  with a 1 px underline 3 px below the baseline (`setThemeColors` takes
  the link colour).
- **`linkAt(handle, screen, x, y)`** → JSON or null: `{"kind":
  "internal"|"external", "locator": "...", "url": "...", "start": "...",
  "end": "...", "note": "text or null"}`. `note` is the target's text
  (up to 1,000 characters) when the target is a note, for a pop-up.

Tests: the format corpus gets a footnote and a cross-reference in each
source EPUB (regenerated through Calibre, so MOBI 7, AZW3 and FB2 carry
them too); every format's link lands on the right block; external URLs
stay URLs; link pixels are drawn in the link colour.

## 6b.3 Pictures on a screen

- `picturesOnScreen(handle, screen)` → JSON list: `{"id", "box": [l, t,
  r, b], "width_px", "height_px", "alt", "kind": "image"|"table"}`;
  `width_px`/`height_px` is the picture's own size (for a PDF region,
  at 2x), so the app can size a full-resolution bitmap.
- `renderPicture(handle, screen, id, bitmap)` draws the whole picture
  into the bitmap at the bitmap's size (zoom renders a bigger bitmap).
  Works for EPUB, MOBI and FB2 images and for PDF reflow regions
  (tables and figures).

Tests: ids and boxes match the drawn screen; a rendered picture equals
its decoded source at its own size; PDF regions render sharp at 3x.

Built: `id` is the picture's block in its book chapter, so it holds for
any layout. `renderPicture` keeps the picture's shape inside the bitmap
(top left) and returns the drawn size as `(width shl 32) or height`. A
wide PDF table is marked in its image source (`pdf:...#table`).

## 6b.4 Paragraphs for TalkBack

`paragraphsOnScreen(handle, screen)` → JSON list in reading order:
`{"start", "end" (locators), "text", "box": [l, t, r, b], "kind":
"paragraph"|"heading"|"quote"|"list"|"picture", "level"}`; a paragraph
cut by the screen edge gives only the part on this screen; a picture's
text is its alt text.

## 6b.5 Contents for every format

`outline(handle)` → JSON list: `{"title", "level", "locator",
"progress"}`, in book order. PDF: its outline (page locators; the app
converts for Reflow); EPUB: nav or NCX; MOBI and AZW3: their NCX;
FB2: its sections; CBZ: ComicInfo bookmarks, else empty. A book without
a contents list gets its headings (h1 and h2) as entries. `progress`
lets the side bar place knots and N02 put notes under the right header
(the last entry whose progress is at or before the note's).

Built: the format-independent part is `Reading::outline` in the `akkhor`
crate. EPUB links keep their `#id`, which places an entry inside its
chapter; an entry sharing a chapter with the one before is placed at the
heading with its title (MOBI and FB2 lists name only chapters). A PDF
outline entry without a target takes the next entry's place. A PDF
without an outline gives no entries: its headings would mean reading
every page.

## 6b.6 Looking without opening

`peek(path)`, `peekFd(fd, name)` → JSON: `{"format", "supported",
"protected", "password", "title", "authors", "language", "has_cover",
"error"}`, never opening the book's content: an EPUB's OPF (readable
even with Adobe DRM), a Kindle file's EXTH, a PDF's info dictionary
(trailer only), a comic's ComicInfo; KFX, Topaz, CBR, CB7 by name;
`error` is the error kind (6b.7) for damaged files.
`renderPeekCover(path, bitmap)` draws the cover if it is not encrypted
(an EPUB cover not listed in `encryption.xml`; a Kindle cover record).

## 6b.7 Errors as codes, passwords

`lastErrorKind()` → 0 none, 1 damaged, 2 protected (DRM), 3 password
needed, 4 wrong password, 5 unsupported, 6 not found, 7 out of range, 8
cancelled, 9 unknown format, 10 I/O, 11 invalid argument, 12 internal. `Error` in `akkhor-core` gains
`PasswordNeeded`, `WrongPassword` and `Cancelled`; every call that sets
`lastError` sets the kind. PDFs with a user password open with
`openPath(path, password)` (hayro-syntax supports it); owner-only
passwords open silently, as now. Encrypted PDFs still refuse page
export (kind 2).

## 6b.8 Fingerprints and quotes

- `fingerprint(path)`, `fingerprintFd(fd)` → 16 hex digits: FNV-1a 64
  over the size and the first and the last 64 KB (a PDF's `/ID` was
  dropped after review: it lies inside those bytes). Regular files only.
  Under 1 ms a file, so a library scan can afford it.
- `findQuote(handle, quote, before, after)` → JSON `{"start", "end"}` or
  null: every place the quote occurs (Indic folding as search does), the
  one whose surrounding text best matches `before` and `after`; with
  empty context, only a unique match counts.

## 6b.9 PDF export with progress

- `pdfEstimateSize(handle, pages)` → bytes (the objects the pages use,
  counted once).
- `pdfWriteStart(handle, pages, path)` → an id (0 and kind 2 for
  encrypted PDFs); `pdfWriteNext(id)` → progress 0 to 1 after writing a
  few pages (1 when the file is complete, -1 on error);
  `pdfWriteCancel(id)` stops and deletes the partial file.
  `pdfWritePages` stays for small ranges. The writer becomes a state
  machine (copy objects page by page, then write the trailer).

## 6b.10 Version

`version()` → `"0.1.0 (abc1234)"`: the crate version and the commit
(from `GITHUB_SHA` on CI, `git` locally, `unknown` otherwise).

## 6b.11 Long chapters in parts

- A chapter whose source is over 96 KB is laid out in parts of about
  64 KB of text. The number of parts comes from the chapter's size in
  the file, so it is known at open without reading any chapter; inside
  the chapter, the cut points are chosen from its text (paragraph starts
  nearest to equal shares; inside a paragraph, at a space, only when a
  paragraph is longer than a part).
- `chapterCount` and `layoutChapter` count parts; locators, progress,
  search, `textOfRange` and the outline keep naming the book's own
  chapters. `chapterOfLocator(handle, locator)` gives the part to lay
  out for a place.
- `chapterScreenCount(handle, chapter, width, height, options)` lays out
  a part without disturbing the one shown and returns its screens, so
  the app can count the book's pages in the background (S11 "EPUB pages
  are layout pages", R01's footer).
- TXT counts its text exactly (one document); PDF reflow keeps its page
  chapters.

Target: the first screen of the 2.6 MB single-chapter Bangla book under
50 ms on the VM, memory added under 20 MB; locators, progress and search
results identical with and without parts.

## Order and who does it

1. 6b.7 errors and 6b.10 version (small, used by everything after).
2. 6b.1 layout options and families (the call every later test uses).
3. 6b.11 parts (touches the reading layer everything else stands on).
4. 6b.2 links: model and EPUB first; then MOBI and FB2 targets, which a
   second agent can do in its own worktree while 6b.3 to 6b.5 go on.
5. 6b.3 pictures, 6b.4 paragraphs, 6b.5 outline.
6. 6b.6 peek, 6b.8 fingerprints and quotes, 6b.9 export.
7. Native.kt, API doc, JVM test for every call; an independent review by
   an agent that has not seen the work; fixes; phone run (`[phone]`).

The VM has two cores, so parallel agents help only where one waits on
the other (review, reading specs), not for compiling.

## Done when

- [x] Layout options (justify off by default, margins, line height, font family, hyphenation)
- [x] Links: kept, drawn in the link colour with an underline, `linkAt` with targets and note text
- [x] Pictures on a screen, drawn full size
- [x] Paragraphs on a screen for TalkBack
- [x] One outline call for every format, with locators and progress (PDFs without an outline give none)
- [x] `peek` for protected, unsupported and damaged files (EPUB and Kindle DRM with title and cover, PDF passwords, KFX, Topaz, CBR, CB7 by bytes or name; `tests/corpus/peek`)
- [x] Error codes; PDF passwords (owner passwords of RC4 PDFs not accepted: hayro checks only the user password there)
- [x] Fingerprints; `findQuote` (reflowed books in book chapters, quotes across paragraphs; PDFs in page text)
- [x] PDF export estimate (exact), progress and cancel (the writer steps a few pages at a time; `pdfWritePages` is the same writer run to the end)
- [x] `version()`
- [x] Long chapters split into parts; locators, progress, search and contents follow; `chapterOfLocator`, `chapterScreenCount` (2.6 MB text: open plus first screen 26 ms on the VM)
- [x] `apiVersion` 2; the interface table above matches Native.kt (74 calls)
- [x] Native.kt, JVM test and API doc cover every new call; two independent reviews (`docs/reviews/phase-6b.md`) and their fixes
- [ ] CI green; phone run recorded
