# Review: Phase 6b

## First half: parts, links, pictures, paragraphs, outline

Date: 2026-12-02. Scope: commits `759e6c0..2fe0038` (6b.7, 6b.10, 6b.1,
6b.11, 6b.3 to 6b.5, 6b.2; the last commit only changes the phone bench).
Focus in this order: long chapters in parts, links, screen calls and
outline, interface consistency, cost, tests. Method: line-by-line reading
against the plan (`docs/phases/phase-6b.md`), `android/Native.kt` and
`docs/api/android.md`; suspicions checked with throwaway tests outside the
repo (debug builds, so timings are relative, not release numbers). Nothing
in the repo was changed.

Severity: 🔴 bug that breaks users (wrong output, crash, hang, abort) · 🟠
should fix in 6b · 🟡 minor or later.

## Evidence

| Check | Result |
|---|---|
| `scripts/check_native.py` | passes: 63 calls in `Native.kt` match the exports; `apiVersion` is 2 in Rust and Kotlin |
| Position mapping across JNI | every call listed in the brief converts with `Part::to_chapter` / `clamp_local`; `unit_of` and `FlowState::shows` agree at cut points (a place at a cut opens the next part) |
| Parts, throwaway test | a 300-paragraph chapter ending in an `<img>` without alt, cut in 3: 0 pictures across the parts (chapter has 1). A chapter that is one picture, cut in 3: bounds all `(0,0)`, 3 empty parts, 1 blank screen each |
| Hostile EPUB, throwaway file | `indic-sample.epub` with each chapter's ZIP64 size set to 2^62: `Reading::new` aborts the process, "memory allocation of 1125899906842632 bytes failed" (SIGABRT, not catchable) |
| MOBI 7 anchors, copy of `filepos_targets` + `anchor_targets` | hostile text of `filepos=N ` with no `<`: 1 MB 24 s, 2 MB 89 s, 4 MB 378 s (quadratic) |
| Outline JSON vs `progressOf` | corpus: 3 of 6 non-zero entries are written rounded up (`0.6149` for 0.614856..., `0.5987`, `0.4193`) |
| Builder probes | linked `<img>` gets no link; `role="note"` targets count as footnotes; nested links and ids in `<head>` behave |
| Chapter reload cost (debug) | 2.6 MB one-section FB2: loading the chapter 72 ms, laying out one part 208 ms; touching the notes chapter then asking `progress` reloads the big one (74 ms) |
| Em dashes | none in the changed docs, `Native.kt` or code comments |

## Findings

| # | Where | Finding | Sev. | Status |
|---|---|---|---|---|
| 1 | `reading.rs:222-223`, `parts.rs:19`, `akkhor-epub/src/lib.rs:268`, `akkhor-core/src/zip.rs:101` | **A hostile EPUB aborts the app.** The number of parts comes from the zip's claimed uncompressed size, which is uncapped (ZIP64 extra field, any u64). `parts_for(2^62)` is about 4.7e13 parts and `units.extend(0..parts)` reserves them up front: allocation failure aborts the process, past `catch_unwind`. It runs on the first `chapterCount`. Even a 32-bit size of 0xFFFFFFFF gives 43,690 units for one short chapter (thousands of blank screens). Weights near u64::MAX also overflow `weights.iter().sum()` (wraps in release, wrong progress). | 🔴 | Confirmed (throwaway EPUB, SIGABRT). Fix: cap the size used for parts and weights (e.g. at the zip reader's `MAX_ENTRY`, 256 MB, or at 1032 x compressed size, deflate's limit) and cap `parts_for` (a few thousand); add the file to the hostile tests. |
| 2 | `parts.rs:35-38`, `parts.rs:166-170` | **The last picture of a split chapter disappears.** A chapter's end is `(last block, text len)`; for a picture without alt text that is `(n-1, 0)`, and `slice` treats an end at offset 0 as "stop before this block", so the last part never contains it. Any chapter over 96 KB (EPUB file size, FB2 or MOBI HTML length) that ends with an alt-less `<img>` or FB2 `<image>` loses that picture on screen. In the extreme, a chapter that is only pictures or markup (an inline SVG, a big picture-only page) gets bounds all `(0,0)`: every part is empty and shows a blank screen, and `unit_of(START)` opens the *last* empty part. Single-part chapters are not affected (`Reading::part` clones the whole document). | 🔴 | Confirmed (throwaway test: 0 of 1 pictures over 3 parts). Fix: make the chapter end exclusive of nothing, e.g. use `Position::new(n, 0)` as the end bound (one past the last block) in `part_bounds`, `Reading::part` and `unit_part`, or have `slice` include block `end.block` when it is the document's last block; give empty-text blocks weight so a picture-only chapter still has distinct cuts, and make `parts_for` never exceed the number of blocks. Test: split chapter ending in an alt-less picture, and a picture-only chapter over 96 KB. |
| 3 | `json.rs:122-127`, `outline.rs:34` | **Notes at a chapter's start are filed under the chapter before.** `outline` writes `progress` with 4 decimals, so half the entries are rounded up; the app is told to file a note "under the last entry whose progress is at or before the note's" and compares against `progressOf`, which is full precision. A highlight starting exactly at a heading (common: users highlight a chapter's title or first line) has `progressOf` = 0.614856... while the entry says 0.6149, so it sorts before that entry. In a 2.6 MB book the window is up to about 130 bytes. | 🟠 | Confirmed on the corpus (bn.epub ch. 3, en.epub ch. 3, en.fb2 ch. 2). Fix: write `progress` at full precision (shortest round-trip `{}` for that field), or tell the app to compare locators, not progress; test the JSON value against `progressOf`. |
| 4 | `akkhor-mobi/src/lib.rs:631-640` (`anchor_targets`), with `filepos_targets` | **Quadratic MOBI 7 open on hostile input.** For every `filepos` target, `raw[..o].iter().rposition('<')` and `rposition('>')` scan back to the nearest bracket; text with many `filepos=` and no `<` makes each scan go to the start. Measured on a copy: 1 MB 24 s, 4 MB 378 s (debug-ish build; release is faster but still quadratic, and MOBI text may be up to 512 MB). It runs when the text is first read (open, `chapterCount`). Real books have tags every few hundred bytes, so this is hostile only. Same pattern, milder: `moved` in `kf7` (line 284) is O(TOC entries x targets). | 🟠 | Confirmed on a copy of the functions. Fix: bound the backward scan (look back at most a few KB for `<`; a tag is never longer), or one forward pass over the sorted targets tracking "inside a tag"; make `moved` a binary search over prefix sums. Add a crafted file to `hostile.rs`. |
| 5 | `akkhor-android/src/lib.rs:987` (`chapterScreenCount`), `reading.rs:196,342`, `links.rs:85` | **Background page counting blocks the reader and thrashes the chapter cache.** The docs say count "on a background thread", "leaving the laid-out unit alone", but the call holds the book's lock while laying out a whole part (about 64 KB of text; 208 ms in a debug build, likely tens of ms on the phone), so a page turn's `renderFlowPage`/`hitTest` waits behind it. It also goes through `Reading`, which keeps one chapter: counting chapter Y evicts the shown chapter X, and the next `progressOf`/`locatorOfScreen`-driven call reloads X (72 ms for the 2.6 MB FB2 in debug), then counting reloads Y. `linkAt` on a footnote does the same (it loads the notes chapter). | 🟠 | Plausible (lock and eviction confirmed in code; reload cost measured). Fix: document counting on a second handle (`openPath` twice), which avoids both; or give `Reading` a two-slot cache (shown chapter pinned) and lay out outside the handle lock from a cloned part. Correct the `Native.kt` and API doc wording either way. |
| 6 | `outline.rs:122`, `outline.rs:369-385`; `akkhor-mobi/src/lib.rs` `kf7`/`kf8` TOC | **MOBI and AZW3 outlines are placed by title only, and a title not found costs a whole-chapter scan per entry.** The NCX gives an exact text position (MOBI 7 `pos`, KF8 fid/offset) but `TocEntry` keeps only the chapter, so entries after the first in a chapter are found by matching titles. When a title is not found, `last_in` resets to `(0,0)`, so the next entry scans from block 1 again, cleaning and lowercasing every block twice. For a one-file Calibre conversion of a 2.6 MB book (the 6b.11 case) with a few hundred entries whose titles differ from the headings, that is hundreds of MB of string work per `outline` call, and every entry lands at the chapter start (all knots at 0). | 🟠 | Plausible (code reading). Fix: insert anchors for NCX positions as for `filepos`/`kindle:pos` and pass them as fragments; keep `last_in` at the last *found* place; compare with titles cleaned once. |
| 7 | `outline.rs:377` | `find_title` also accepts a heading that the title *starts with*: a heading "I" (or "1", "A") matches an entry "Introduction" ("1. The Start"), placing it at the wrong heading. Books with roman-numeral chapter headings hit this. | 🟡 | Plausible. Fix: require the heading to be at least most of the title, or word-boundary prefix only. |
| 8 | `links.rs:46-63`, `model.rs:319,438` | Note heuristics give pop-ups where a jump is meant: numeric cross-references ("see chapter 3", an index's page-number links, a TOC page of chapter numbers), one or two lowercase letters (`in`, `on`), short words made of `ivxlc` (`ill`, `civ`), and targets with ARIA `role="note"` (a callout box, not a footnote) all count as notes. A missing target id falls back to the chapter start, and a marker link then pops up the chapter's first 8 blocks. | 🟡 | Confirmed for `role="note"`; others by reading. Fix: no note when the target is a heading or a chapter start, or when the fragment was not found; drop `note` from the id kinds; keep the letter rule to a single letter. The JSON still carries `locator`, so the app can offer "go to". |
| 9 | `akkhor-mobi/src/lib.rs:562,567,585` (`kindle_pos_anchors`) | O(links^2): the rewrite loop searches the whole link list for each occurrence, and target de-duplication is a linear scan per link. A Kindle book with 10,000 note links and back-links is about 10^8 comparisons at open. `insert + off` is an unchecked add (wraps in release; panics in debug, caught). | 🟡 | Plausible. Fix: a `HashMap` from link text to id and a `HashSet` per file; `checked_add`. |
| 10 | `links.rs:28` | `is_external` accepts any scheme: `javascript:`, `intent:`, `file:`, `content:` reach the app as `kind: "external"`. The API doc says "open `url` (https, mailto and so on)". A hostile book can hand the app a `content://` or `intent:` URL. | 🟡 | Fix: document an allowlist for the app (http, https, mailto, tel), or report other schemes as `kind: "unsupported"`. |
| 11 | `model.rs:361` | A linked picture (`<a href><img/></a>`) becomes an image block with no link, so `linkAt` never reports it (image arrows to the next chapter, picture note markers, a linked cover on a TOC page). | 🟡 | Confirmed by probe. Fix: give image blocks the open link's href, and let `linkAt` check `page.images`. |
| 12 | `akkhor-android/src/lib.rs:1288,1311`, `:1127` | Seams at a cut inside a paragraph (only paragraphs longer than a part, e.g. a text file without blank lines): per-unit `search` misses a phrase that spans the cut; `linkAt`'s `start`/`end` cover only this part's share of a cut link; `textBetween`, `wordAt` and `selectionRects` silently clamp positions outside the unit instead of failing. The whole-book search and `textOfRange` are unaffected. | 🟡 | By reading. Fix: document the clamping; for `search`, overlap the scanned text by the query length at the cut. |
| 13 | `parts.rs:94-110`, `parts.rs:67-80` | `space_near` falls back to any char boundary when no space is within 256 bytes (CJK or a long URL in a >64 KB paragraph), which can cut inside a syllable cluster (a dangling vowel sign at the next part's start). If the fallback cut lands in an image block's alt text, `cut_block` copies the picture into both parts (hostile only). | 🟡 | Plausible. Fix: snap to a grapheme or cluster boundary; never cut image blocks. |
| 14 | `screen.rs:108-149`, `docs/api/android.md` "Pictures and zoom" | `renderPicture` allocates a full bitmap-sized buffer, plus the decoded and resized pictures, then copies into the bitmap: about 3x the bitmap in native memory. The doc's example sizes the bitmap `widthPx * zoom`; a 4000x6000 photo at 3x is an 864 MB bitmap. | 🟡 | Fix: draw straight into the locked bitmap; document a sensible maximum (screen size x zoom, capped). |
| 15 | `outline.rs:341`, API doc "Contents" | `outline` is not cached and re-reads chapters on every call: an EPUB whose TOC uses `#id` fragments (most store and Calibre EPUBs) parses every chapter it names, i.e. the whole book, and a book without a TOC parses all chapters for headings. Fine once per open, slow if the app calls it per screen. | 🟡 | Fix: cache the result in `Reading`, or say in the doc to call it once per open. |
| 16 | `Native.kt:253`, `docs/api/android.md:230`, `Native.kt:169`, `Native.kt:38` | Doc drift: `rectsOfRange` still says "laid-out chapter" (it is the unit); `chapterScreenCount` claims it leaves the laid-out unit alone (see 5); `version()` example says 0.1.0 while the plan says 0.6.0 (the workspace is 0.1.0, so the plan is the stale one); `count()` still says "EPUB chapters, 1 for TXT". | 🟡 | Fix the wording. |
| 17 | `akkhor-android/build.rs:29` | The commit in `version()` goes stale in a git worktree (`.git` is a file there, so no `rerun-if-changed` is printed and only `GITHUB_SHA` triggers a rerun). The plan has agents working in worktrees. | 🟡 | Plausible. Fix: ask `git rev-parse --git-dir` for the paths, or rerun when `GITHUB_SHA` is unset. |

## Test gaps

- Parts are only tested on a text file. No split EPUB, FB2 or MOBI chapter;
  no split chapter with pictures (finding 2), links across a cut, or a
  picture-only chapter.
- No JNI test of a part that starts mid-paragraph for `wordAt`,
  `selectionRects`, `textBetween`, `rectsOfRange`, `paragraphsOnScreen`,
  `picturesOnScreen` and `linkAt` (only `hitTest` on screen 0 and
  `shows`). These map correctly by reading, but nothing pins block 0's
  offset shift.
- No test that `layoutChapter` of every unit, joined, shows the same text
  as the whole chapter (the plan's "identical with and without parts" is
  tested for positions, not for what is drawn).
- No hostile cases for the new code: a huge claimed zip size (finding 1),
  dense `filepos` (finding 4), many `kindle:pos` links (finding 9).
- The outline tests compare `OutlineEntry.progress` (full precision), not
  the JSON the app reads (finding 3).
- The 50 ms first-screen target is measured only for TXT (26 ms). The
  Phase 6 finding it answers was about AZW3, MOBI and FB2, which still parse
  the whole 2.6 MB chapter before the first part (about a third of the
  first-screen work in a debug build); a release number for those formats
  is missing.
- Link tests use the small corpus books, where every `kindle:pos` target
  is in one file near its start; no test of a target in a later skeleton
  file or a fragment past the first.

## Checked and fine

`Part::to_chapter`, `to_local` and `clamp_local` round-trip (including a
first block cut mid-paragraph); `unit_of` and `shows` agree on which part
owns a cut; cuts are on char boundaries and `cut_block` slices only at
them; style spans and links follow a cut; a cut paragraph's second half
gets no indent or top margin. The PDF reflow path is never split and
`chapterScreenCount` puts the kept reflow back. Link offsets in the
builder survive leading-space trimming and multibyte text; nested links
pick the innermost; ids in `<head>` are ignored. Link colour and underline
add no allocation per glyph when a line has no links. JSON shapes of
`linkAt`, `picturesOnScreen`, `paragraphsOnScreen` and `outline` match the
plan and the API doc; picture ids are book-chapter blocks, stable across
layouts. `parse_flat` handles escapes, surrogates and nested values
without panicking. Error kinds and `apiVersion` 2 match the doc.

## Verdict

The parts design is sound and the JNI mapping is consistent everywhere
the brief listed. Two red findings must be fixed before 6b closes, both
small: a hostile EPUB can abort the app through the part count (cap the
size), and a split chapter's final alt-less picture is lost (fix the end
bound). Finding 3 quietly breaks N02's note grouping at chapter starts
and is a one-line fix. Findings 4 to 6 are cost traps worth fixing in 6b:
a quadratic MOBI open on hostile input, background counting that blocks
the reader, and title-only outline placement for Kindle books. The rest
can wait or be documented.

## What was done about each finding

Fixed in `c9593dd` unless noted.

| # | Outcome |
|---|---|
| 1 | Fixed. A zip entry's size is capped at the reader's 256 MB limit and at 1032 times its compressed size; `parts_for` stops at 2048; weight sums saturate. Test: every chapter of an EPUB claiming 4 GB gives under 200 units. |
| 2 | Fixed. A chapter's end is now `(blocks, 0)`, past the last block, in `part_bounds`, `Reading::part` and the PDF path; `clamp_local` keeps positions inside the part. Pictures weigh as a page and are never cut; cuts only move forward, so empty parts come last. Tests: a split chapter ending in an alt-less picture keeps both pictures; a picture-only chapter puts one picture in each part. |
| 3 | Fixed. `progress` is written in full (`Obj::exact`); the outline test reads the JSON back and compares. |
| 4 | Fixed. One forward pass over sorted targets; the page-break look-ahead is bounded; `moved` is a binary search. Test: 4 MB of `filepos=` with no tags in well under a second. |
| 5 | Fixed in part. `Reading` keeps the previous chapter too, so a footnote or a count does not reload the shown chapter. The lock is by design: the docs now say to count on a second handle. |
| 6 | Fixed. MOBI 7 and AZW3 contents entries get anchors at their NCX positions (as links do) and carry them as fragments; a title search starts after the last place found. Test: every Kindle entry in the corpus lands on its heading. |
| 7 | Fixed. A heading must hold at least half of a title it starts. |
| 8 | Fixed. ARIA `note` no longer marks a note; one letter, not two, is a marker; a marker makes a note only when its target is found and is not a heading. |
| 9 | Fixed. Links resolved through a map; targets de-duplicated with a set; `checked_add`. |
| 10 | Fixed. Only http, https, mailto and tel are "external"; other schemes come back as "unsupported". |
| 11 | Fixed after the review (`linkAt` reports a tap on a linked picture). |
| 12 | Documented in the API doc (clamping at unit edges, search across a cut). |
| 13 | In part. The space search window is 4 KB; pictures are never cut. Snapping a rare fallback cut to a cluster boundary is left for Phase 7. |
| 14 | Fixed after the review: pictures are drawn straight into the bitmap; the doc asks for at most 4096 px a side. |
| 15 | Documented: call `outline` once per open. |
| 16 | Fixed (wording of `rectsOfRange`, `chapterScreenCount`, `count`, and the plan's version example). |
| 17 | Fixed. The build script asks git for its paths, so worktrees work. |


## Second half: peek, fingerprints, quotes, PDF export

Date: 2026-12-02. Scope: commit `3dcfbe7` (6b.6, 6b.8, 6b.9), checked
again against `HEAD` (`69dec8a`): the later fix commit `c9593dd` does not
touch peek, fingerprints, quotes or the export, so every finding below
still applies there. Method: line-by-line reading against the plan
(`docs/phases/phase-6b.md` 6b.6, 6b.8, 6b.9), `android/Native.kt` and
`docs/api/android.md`; suspicions checked with throwaway tests in a copy
of the commit under `/tmp` (debug builds, so timings are relative, not
release numbers) and the JVM interface test. Nothing in the repo was
changed.

Severity: 🔴 bug that breaks users (wrong output, crash, hang, abort) · 🟠
should fix in 6b · 🟡 minor or later.

### Evidence

| Check | Result |
|---|---|
| Own tests | `akkhor` `tests/library.rs` 7 of 7 pass; `scripts/check_native.py` passes (73 calls); `NativeTest` "all calls behaved" |
| Hostile peek, throwaway | 10 corpus files (DRM EPUB and Kindle, AZW3, MOBI 7, FB2, CBZ, PDF, AES PDF) cut at 150 lengths plus the first 100 bytes, each with and without a flipped byte: 5,044 `peek_source` + `peek_cover` runs, 0 panics, slowest 0.88 s (debug) |
| Zip bomb, throwaway EPUB | 255 KB file whose `container.xml` inflates to 250 MB: `peek` takes 0.95 s and peak memory rises from 9 MB to 364 MB; reported as a readable EPUB |
| Fingerprint of a pipe | two pipes holding different bytes give the same value, `a8c7f832281a39c5`, which is also the fingerprint of an empty file |
| Fingerprint, path vs fd | same function (`of_file`) for both; position left alone (own test); 128 KB edge consistent between `of_bytes` and `of_file` |
| PDF export, 2000-page PDF | `write_size` 731,123 = bytes written; progress monotonic over 250 steps, ends at exactly 1. Estimate 2.9 s, full write 2.9 s (second run, debug): the estimate costs as much as the copy |
| `findQuote`, 24 MB synthetic EPUB (200 chapters) | unique quote 0.72 s (debug); a common word (48,000 hits) with 40-character context 1.3 s, with 700-character context 14 s |
| Quote offsets | trailing line break, across paragraphs, empty paragraphs between blocks: start and end locators valid and `textOfRange` gives the quote back |
| Big FB2 peek | 40 MB FB2: 45 ms, peak memory +80 MB (the whole file decoded) |
| Protected content | MOBI `text()` refuses when `protected`; EPUB peek reads only `container.xml`, the OPF and `encryption.xml`; `drm-cover.epub` (cover listed as encrypted) gives `has_cover: false` and no cover |
| Export locks | table lock is never held while taking an export lock; no deadlock path found between `pdfWriteNext`, `pdfWriteCancel`, `close` and the book lock |
| Em dashes | none in the changed docs, `Native.kt` or code comments |

### Findings

| # | Where | Finding | Sev. | Status |
|---|---|---|---|---|
| 1 | `fingerprint.rs:43-55` (`of_file`), used by `library.rs:93` (`fingerprintFd`) | **Every non-regular descriptor gets the same fingerprint.** `of_file` trusts `fstat` size; a pipe or socket reports 0, so it hashes nothing and returns the empty-file value. Android `ContentResolver.openFileDescriptor` can hand out pipes (streamed or virtual documents, some cloud and network providers). The app is then told that all such books are one file: X06 marks them as duplicates, and X04 relinks a moved book's notes to the wrong file. No error is raised. | 🟠 | Confirmed (two pipes, different bytes, one value). Fix: fail with kind 10 (or 11) unless `metadata.is_file()`; optionally read a pipe to the end only if the caller asks. Test with `std::io::pipe()`. |
| 2 | `akkhor-epub/src/lib.rs:84,94,396` (`read_package`, `encryption`), `akkhor-core/src/zip.rs:29,167` | **A tiny hostile EPUB makes a library scan allocate about 360 MB.** Peek inflates `container.xml`, the OPF and `encryption.xml` up to the zip reader's 256 MB entry limit (`c9593dd` caps the claimed size at 1032 x compressed, which a 250 KB bomb still meets). Peek runs on every file a scan finds, without the user choosing the book, on a phone with 4 GB shared. An OPF bomb would also be tokenized in full. | 🟠 | Confirmed (255 KB file: 364 MB peak, 0.95 s debug). Fix: a `read_limited(name, max)` for metadata files (8 MB is generous for an OPF; 1 MB for `container.xml` and `encryption.xml`), used by peek and open; add the file to `robustness.rs`. |
| 3 | `library.rs:60-71`, `Native.kt` `renderPeekCover` | **No descriptor version of `renderPeekCover`.** `peek` has `peekFd`, but the cover takes only a path. Books the app gets through the system file picker (content URIs, no path) cannot show their cover on X01 (DRM) or X10 (password) or in a scan of unopened files, which is what 6b.6 is for. | 🟠 | Confirmed by reading. Fix: `renderPeekCoverFd(fd, name, bitmap)` through `source_of_fd` and `peek_cover`; add it to the JVM test. |
| 4 | `quote.rs:41-125`, `library.rs:122` | **`findQuote` scans the whole book under the book's lock, once per quote.** It reads and folds every chapter (or every PDF page's text) while holding the handle lock, so a page turn on the render thread waits for the whole scan, and the reading cache ends on the book's last chapters (the shown chapter is reloaded afterwards). X11 re-anchors every highlight of a changed file, so 200 highlights are 200 full scans. There is no cancel. Context length is also unbounded: each hit folds about 4x the context's bytes, so a long stored context on a common word is very slow. | 🟠 | Confirmed: 0.72 s per quote on a 24 MB EPUB, 14 s for a common word with 700-character context (debug). Fix: a batch call (`findQuotes(handle, json)` that folds each chapter once and checks every quote), or a cached folded text per chapter; cap `before`/`after` at about 200 characters; document "on a second handle" as for page counting. |
| 5 | `library.rs:201` (`pdfEstimateSize`), `write.rs` (`write_size`), `Native.kt` | **The exact estimate costs as much as the export, and the docs invite calling it on the UI thread.** It walks every object of the chosen pages (only stream bytes are skipped) under the book's lock; `Native.kt` says "for the page range screen" with no thread advice, and S08 recomputes it on every range change. | 🟠 | Confirmed: 2,000 pages, estimate 2.9 s, write 2.9 s (debug). Fix: say "off the UI thread, debounce" in `Native.kt` and the API doc; better, keep per-page object sets (or per-object sizes) from the first estimate so later ranges are a union over a cached table. |
| 6 | `library.rs:291-350` (`pdfWriteNext`, `pdfWriteCancel`), `:260-282` (`pdfWriteStart`) | Edge cases leave files behind. (a) A cancel that arrives while the last step runs waits for it; the step has already moved the file to `path`, so the user cancels but a complete file stays. (b) `close` between `with_pdf` and `exports().insert` in `pdfWriteStart` misses the new export: its `.part` stays until the app calls `pdfWriteNext` or `pdfWriteCancel` on an id it may have dropped. (c) A process kill leaves `path.part` forever. (d) Two threads calling `pdfWriteNext` on one id: the second gets -1 "export cancelled" after the first finished. (e) `File::create` truncates an existing `path.part`, so two exports to one path corrupt each other. | 🟡 | By reading. Fix: in cancel, delete `path` too when the export finished under it and the caller cancelled; in start, check the handle is still registered after inserting (or insert under the table lock first); document "delete `*.part` in the export folder at start-up"; open the part file with `create_new`. |
| 7 | `library.rs:348,368`, comment at `:240-241` | `pdfWriteCancel` and `close` wait on the export's lock, so either one blocks for up to a whole step (8 pages or 4 MB plus a disk write). The comment at `:240-241` promises only that closing never waits on the table, but it does wait on the export; `close` and cancel are usually called on the UI thread. | 🟡 | By reading. Fix: an `AtomicBool` cancel flag checked between pages, set without the lock, and delete the part file from the step that sees it; widen the comment to say what close waits for. |
| 8 | `peek.rs:169`, `akkhor-fb2/src/lib.rs:80,88` | FB2 peek opens the whole book: a plain FB2 is decoded in full into a `String`, an FB2.ZIP is inflated in full. The plan and API doc say "an FB2's description". | 🟡 | Confirmed: 40 MB FB2, +80 MB peak. Fix: decode only up to `</description>` (or the first 256 KB) for peek; for FB2.ZIP inflate with a small limit. |
| 9 | `peek.rs:41-53`, `:111-113` | A file of unknown format says `"supported": true` with `"format": null, "error": 9`; an app that checks `supported` for X03 does not show it. An empty file named `.epub` gives kind 9 (unknown), not 1 (damaged). | 🟡 | Confirmed. Fix: `supported = false` for `UnknownFormat`; treat an empty or truncated file whose name names a known format as damaged; update the field table. |
| 10 | `quote.rs:127-139` (`choose`) | A quote found once is returned whatever its context, with no sign of how well it matched. When the highlighted passage was deleted and the same short phrase appears once elsewhere, the highlight silently moves there. | 🟡 | By design (documented); fix: add the matched context characters (or a 0 to 1 score) to the JSON so the app can mark doubtful re-anchors. |
| 11 | `quote.rs:150-158` (`context_score`) | The window is `2n+16` bytes of original text for `n` folded bytes of context; text that folds a lot (soft hyphens in every word, runs of spaces, ZWJ/ZWNJ) can make the window shorter than the context, capping every candidate's score equally and turning a clear winner into a tie (null). | 🟡 | Plausible. Fix: grow the window until the folded lead is at least the context's length (or fold the chapter once and score on folded offsets). |
| 12 | `fingerprint.rs:81-125` | The PDF `/ID` step adds nothing: the ID is looked for only inside the bytes already hashed (last or first 64 KB). It only makes the algorithm harder to reproduce elsewhere (a desktop sync, a server), and the `?` in `pdf_id` stops at the first `/ID` without a closing delimiter instead of trying an earlier one. | 🟡 | By reading. Fix: drop the `/ID` step before any fingerprint is stored by an app (changing it later invalidates stored values), or read `/ID` from the real trailer; fix the doc sentence. |
| 13 | `Native.kt` `peek`, `docs/api/android.md` "Files the library has not opened", `peek.rs:119`, `:229-251` | Doc drift: `peek`/`peekFd` also return null with kind 11 (null path, negative fd); PDF peek is a full `PdfDocument::open`, password key derivation included (236 to 312 ms debug on the AES-256 corpus files), not "trailer only"; peek covers decode up to 40 MP (160 MB of pixels) where `renderCover` stops at 16 MP; `peekFd` without `name` reports an EPUB whose `mimetype` is not first as `cbz`. | 🟡 | Confirmed by reading and timing. Fix the wording; use the 16 MP limit for EPUB and Kindle covers in `peek_cover`. |

### Test gaps

- No hostile metadata test: zip bombs in `container.xml`, the OPF or
  `encryption.xml` (finding 2), and no MOBI with a huge EXTH in the peek
  path; the robustness corpus only covers files that already existed.
- No `fingerprintFd` test on a pipe or socket (finding 1), and no test
  that `fingerprint(path)` equals `fingerprintFd(fd)` for the same file
  through JNI.
- No concurrency tests for the export: `pdfWriteCancel` or `close` on one
  thread while `pdfWriteNext` runs on another, cancel during the last
  step, two `pdfWriteNext` on one id (finding 6).
- No test of `pdfWriteNext` on a write failure (a read-only folder, a
  full disk) showing the part file removed.
- `findQuote`: no test across a picture block, with ties broken by
  partial context, on text with soft hyphens (finding 11), on a PDF quote
  joined across a hyphenated line end, or of its cost on a large book.
- `renderPeekCover` is only called with a non-bitmap in the JVM test;
  the Rust test covers the cover choice, not the drawing.
- `peek` of an unknown or empty file is not checked for `supported`
  (finding 9).

### Verdict

The core logic is sound: peek never reads text or decrypts, it survived
5,044 damaged inputs without a panic, the export state machine writes the
same bytes as the one-shot copy, its estimate is exact, its progress is
monotonic and ends at exactly 1, and quote locators are right in book
chapter terms. Nothing found breaks users outright. Before the interface
is frozen, fix the silent fingerprint of non-regular descriptors (1),
bound metadata reads in peek (2), add `renderPeekCoverFd` (3), and give
quotes and the estimate a cost the app can live with (4, 5); the rest
can follow.


### What was done about each finding

| # | Outcome |
|---|---|
| 1 | Fixed. A fingerprint needs a regular file; a pipe or socket is kind 10. Test with `std::io::pipe`. |
| 2 | Fixed. `container.xml` and `encryption.xml` are read up to 1 MB, the package file, nav and NCX up to 8 MB (`read_string_limited`), at open and at peek. |
| 3 | Fixed. New `renderPeekCoverFd(fd, name, bitmap)`; JVM test for a bad descriptor. |
| 4 | In part. Context is capped at 200 characters a side; the docs say to call `findQuote` on a second handle on a background thread. A batch call for re-anchoring many highlights (X11) is planned with the app's A4 phase, when its shape is known. |
| 5 | Documented: background thread, debounced. A per-page cache is left for the app's A5 phase if the phone shows it is needed. |
| 6 | In part. (e) fixed: a second export to the same path is refused while the first runs. (a) to (d) are documented edge cases for A5; the app deletes stale `*.part` files at start-up. |
| 7 | Fixed after the review: cancel and close set a flag and never wait; the running step cleans up. This also covers 6 (a): a cancel during the last step removes the finished file. |
| 8 | Fixed after the review for plain FB2 (read up to `</description>`, at most 4 MB); a zipped FB2 is still inflated whole. A damaged body is now only seen at open. |
| 9 | Fixed: an unknown format is `supported: false`; an empty or cut file whose name says it is a book (`.epub`, `.pdf` and so on) is kind 1, damaged, in `peek` and at open. |
| 10, 11 | Open, for A4 with the batch call. |
| 12 | Fixed. The PDF `/ID` step is gone before any app stores fingerprints: the value is now FNV-1a 64 of the size and the first and last 64 KB only. |
| 13 | Fixed in part (fingerprint and estimate wording). PDF peek opening the document and the 40 MP cover limit are left for Phase 8. |
