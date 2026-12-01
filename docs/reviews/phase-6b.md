# Review: Phase 6b, first half (parts, links, pictures, paragraphs, outline)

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
| 11 | Open. Documented: a linked picture is not reported yet. |
| 12 | Documented in the API doc (clamping at unit edges, search across a cut). |
| 13 | In part. The space search window is 4 KB; pictures are never cut. Snapping a rare fallback cut to a cluster boundary is left for Phase 7. |
| 14 | Open, for the app phase that adds figure zoom (A5): draw straight into the bitmap and cap the size. |
| 15 | Documented: call `outline` once per open. |
| 16 | Fixed (wording of `rectsOfRange`, `chapterScreenCount`, `count`, and the plan's version example). |
| 17 | Fixed. The build script asks git for its paths, so worktrees work. |

The second half of 6b (peek, fingerprints, quotes, PDF export) has its
own review below once written.
