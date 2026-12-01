// Calls every kind of engine function through JNI from a plain JVM, against
// the host build of libakkhor, with the declarations generated from
// android/Native.kt. A mismatched signature or a crash fails CI here, not
// in the app. Bitmaps exist only on Android: render calls must fail cleanly.
//
//   cargo build -p akkhor-android
//   python3 scripts/check_native.py --java /tmp/jni
//   javac -encoding UTF-8 -d /tmp/jni /tmp/jni/dev/akkhor/Native.java android/test/NativeTest.java
//   java -Djava.library.path=target/debug -cp /tmp/jni NativeTest

import dev.akkhor.Native;

public class NativeTest {
    static int failures = 0;

    static void check(boolean ok, String what) {
        if (!ok) {
            failures++;
            System.out.println("FAIL " + what + " (lastError: " + Native.lastError() + ")");
        }
    }

    static double field(String json, String key) {
        int i = json.indexOf("\"" + key + "\":");
        if (i < 0) return Double.NaN;
        int s = i + key.length() + 3, e = s;
        while (e < json.length() && "0123456789.-".indexOf(json.charAt(e)) >= 0) e++;
        return Double.parseDouble(json.substring(s, e));
    }

    public static void main(String[] args) throws Exception {
        String root = args.length > 0 ? args[0] : ".";
        check(Native.apiVersion() == Native.API_VERSION, "apiVersion");
        check(String.valueOf(Native.version()).matches("\\d+\\.\\d+\\.\\d+ \\(\\w+\\)"), "version: " + Native.version());

        // Errors are values, never crashes.
        check(Native.format(999_999) == -1, "format of a bad handle");
        check(Native.lastError() != null, "lastError after a failure");
        Native.close(999_999);
        check(Native.openPath(root + "/no/such/file.epub", null) == 0, "opening a missing file");
        check(Native.lastErrorKind() == 6, "kind: not found, " + Native.lastErrorKind());
        check(Native.format(999_999) == -1 && Native.lastErrorKind() == 11, "kind: invalid argument");

        // PDFs with a user password.
        String secret = root + "/tests/corpus/password/user-aes256.pdf";
        check(Native.openPath(secret, null) == 0 && Native.lastErrorKind() == 3, "kind: password needed");
        check(Native.openPath(secret, "nope") == 0 && Native.lastErrorKind() == 4, "kind: wrong password");
        long opened = Native.openPath(secret, "user123");
        check(opened != 0 && Native.count(opened) == 3, "opened with its password");
        Native.close(opened);
        check(Native.info(999_999) == null, "info of a bad handle");
        check(Native.clampLocator(999_999, "not a locator") == null, "a bad locator");

        // Cache folder: made if missing, stale tables removed, set once.
        java.io.File cache = java.nio.file.Files.createTempDirectory("akkhor-cache").toFile();
        java.io.File stale = new java.io.File(cache, "akkhor-0000000000000000-deep1-0000000000000000.bin");
        check(stale.createNewFile(), "a stale table");
        java.io.File foreign = new java.io.File(cache, "someone-else.bin");
        check(foreign.createNewFile(), "a file that is not ours");
        check(Native.setCacheDir(cache.getPath()), "setCacheDir");
        check(!stale.exists(), "stale tables removed");
        check(foreign.exists(), "other files kept");
        check(!Native.setCacheDir(root), "setCacheDir only once");

        Native.registerFont("Latn", root + "/fonts/NotoSerif-Regular.ttf");
        Native.registerFont("Beng", root + "/fonts/NotoSerifBengali-Regular.ttf");
        Native.registerFont("Deva", root + "/fonts/NotoSerifDevanagari-Regular.ttf");
        check(Native.setThemeColors(16, 0xFFF7F3EA, 0xFF221F1A, 0xFF9A4A00) == 0, "an app theme");
        check(Native.setThemeColors(5, 0, 0, 0) == -1, "built-in theme codes are not the app's");

        // EPUB: info, chapters, layout, locators, ranges, sentences, search.
        long h = Native.openPath(root + "/tests/fixtures/indic-sample.epub", null);
        check(h != 0, "open EPUB");
        check(Native.format(h) == 1, "EPUB format");
        String info = Native.info(h);
        check(info != null && info.contains("\"title\":\"অক্ষর: একটি নমুনা বই\""), "EPUB info: " + info);
        check(Native.chapterCount(h) == 3, "chapterCount");
        Native.registerFontFamily("Serif2", "Latn", root + "/fonts/NotoSerif-Regular.ttf");
        int screens = Native.layoutChapter(h, 0, 720, 900, "{\"text_size\": 40}");
        check(screens > 1, "layoutChapter: " + screens);
        check(Native.layoutChapter(h, 0, 720, 900, null) >= 1, "layoutChapter, default options");
        int big = Native.layoutChapter(h, 0, 720, 900, "{\"text_size\": 80, \"line_height\": 2.2, \"justify\": true, \"font\": \"Serif2\"}");
        check(big > screens, "bigger text, more screens: " + big + " vs " + screens);
        check(Native.layoutChapter(h, 0, 720, 900, "not json") == -1 && Native.lastErrorKind() == 11, "bad options");
        check(Native.layoutChapter(h, 0, 720, 900, "{\"text_size\": 40}") == screens, "back to the same layout");
        String second = Native.locatorOfScreen(h, 1);
        check(second != null && second.startsWith("akkhor:1/c0/"), "locatorOfScreen: " + second);
        check(Native.screenOfLocator(h, second) == 1, "screenOfLocator");
        check(Native.screenOfLocator(h, "akkhor:1/c2/b0/o0") == -1, "a place in another chapter");
        String start = "akkhor:1/c0/b0/o0";
        String text = Native.textOfRange(h, start, second);
        check(text != null && text.startsWith("প্রথম অধ্যায়"), "textOfRange: " + text);
        float[] rects = Native.rectsOfRange(h, 0, start, second);
        check(rects != null && rects.length > 0 && rects.length % 4 == 0, "rectsOfRange");
        String mid = Native.locatorAtProgress(h, 0.5);
        double p = Native.progressOf(h, mid);
        check(Math.abs(p - 0.5) < 0.01, "progress round trip: " + p);
        check(Native.clampLocator(h, "akkhor:1/c99/b0/o0").startsWith("akkhor:1/c2/"), "clamp past the end");
        String sentences = Native.sentences(h, start, 3);
        check(sentences != null && sentences.startsWith("[{\"start\":"), "sentences: " + sentences);

        long s = Native.searchStart(h, "অক্ষর");
        check(s != 0, "searchStart");
        int hits = 0;
        while (true) {
            String batch = Native.searchNext(s, 2);
            check(batch != null, "searchNext");
            if (batch == null) break;
            hits += batch.split("\"snippet\"").length - 1;
            if (batch.contains("\"done\":true")) break;
        }
        check(hits >= 2, "search hits: " + hits);
        check(Native.searchNext(s, 2) == null, "a finished search is gone");
        Native.searchCancel(s);

        // Contents, pictures and paragraphs on a screen.
        String contents = Native.outline(h);
        check(contents != null && contents.startsWith("[{\"title\":\"প্রথম অধ্যায়")
              && contents.contains("\"locator\":\"akkhor:1/c2/b0/o0\"") && contents.contains("\"progress\":"),
              "outline: " + contents);
        int pictureScreens = Native.layoutChapter(h, 2, 720, 900, "{\"text_size\": 40}");
        String pictures = "[]";
        int onScreen = -1;
        for (int i = 0; i < pictureScreens && pictures.equals("[]"); i++) {
            pictures = Native.picturesOnScreen(h, i);
            onScreen = i;
        }
        check(pictures != null && pictures.contains("\"width_px\":600") && pictures.contains("\"height_px\":300")
              && pictures.contains("\"kind\":\"image\"") && pictures.contains("\"box\":["), "picturesOnScreen: " + pictures);
        int pictureId = (int) field(pictures, "id");
        check(Native.renderPicture(h, onScreen, pictureId, new Object()) == -1, "a picture needs an Android bitmap");
        check(Native.renderPicture(h, onScreen, 9999, new Object()) == -1 && Native.lastErrorKind() == 11, "no such picture");
        check(Native.picturesOnScreen(h, 999) == null && Native.lastErrorKind() == 7, "pictures of a screen out of range");
        String paragraphs = Native.paragraphsOnScreen(h, 0);
        check(paragraphs != null && paragraphs.startsWith("[{\"start\":\"akkhor:1/c2/b0/o0\"")
              && paragraphs.contains("\"kind\":\"heading\"") && paragraphs.contains("\"level\":"), "paragraphsOnScreen: " + paragraphs);
        String pictureParagraphs = Native.paragraphsOnScreen(h, onScreen);
        check(pictureParagraphs != null && pictureParagraphs.contains("\"kind\":\"picture\""), "a picture is a paragraph: " + pictureParagraphs);
        check(Native.paragraphsOnScreen(h, -1) == null, "paragraphs of a bad screen");
        check(Native.outline(999_999) == null, "outline of a bad handle");
        check(Native.layoutChapter(h, 0, 720, 900, "{\"text_size\": 40}") == screens, "chapter 0 again");

        // The same book from several threads at once.
        final long book = h;
        Thread[] ts = new Thread[6];
        final int[] bad = {0};
        for (int i = 0; i < ts.length; i++) {
            ts[i] = new Thread(() -> {
                for (int k = 0; k < 20; k++) {
                    if (Native.info(book) == null) bad[0]++;
                    long id = Native.searchStart(book, "শব্দ");
                    if (Native.searchNext(id, 5) == null) bad[0]++;
                    Native.searchCancel(id);
                    if (Native.progressOf(book, "akkhor:1/c1/b0/o0") < 0) bad[0]++;
                }
            });
            ts[i].start();
        }
        for (Thread t : ts) t.join();
        check(bad[0] == 0, "calls from several threads: " + bad[0] + " failed");

        // Closing a book while other threads search it: no deadlock, and
        // their calls end in plain errors.
        long other = Native.openPath(root + "/tests/fixtures/indic-sample.epub", null);
        Thread[] searchers = new Thread[4];
        for (int i = 0; i < searchers.length; i++) {
            searchers[i] = new Thread(() -> {
                for (int k = 0; k < 200; k++) {
                    long id = Native.searchStart(other, "অ");
                    while (id != 0) {
                        String b = Native.searchNext(id, 1);
                        if (b == null || b.contains("\"done\":true")) break;
                    }
                }
            });
            searchers[i].start();
        }
        Thread.sleep(20);
        Native.close(other);
        for (Thread t : searchers) {
            t.join(20_000);
            check(!t.isAlive(), "a search thread is stuck after close");
        }
        Native.close(h);
        check(Native.info(h) == null, "info after close");
        Native.close(h);

        // Links: a footnote pops up its text, a cross-reference leads home.
        long lk = Native.openPath(root + "/tests/corpus/formats/src/en.epub", null);
        String noteLink = null, backLink = null;
        for (int ch = 0; ch < Native.chapterCount(lk); ch++) {
        int screensLk = Native.layoutChapter(lk, ch, 720, 1400, "{\"text_size\": 30}");
        for (int sc = 0; sc < screensLk; sc++) {
            for (int yy = 0; yy < 1400; yy += 6) {
                for (int xx = 0; xx < 720; xx += 12) {
                    String l = Native.linkAt(lk, sc, xx, yy);
                    if (l == null) continue;
                    if (l.contains("People believe")) noteLink = l;
                    else if (l.contains("\"note\":null")) backLink = l;
                }
            }
        }
        }
        check(noteLink != null && noteLink.contains("\"kind\":\"internal\""), "linkAt: a footnote");
        check(backLink != null && backLink.contains("\"locator\":\"akkhor:1/c0/b0/o0\""), "linkAt: back to chapter one: " + backLink);
        Native.layoutChapter(lk, 0, 720, 1400, null);
        check(Native.linkAt(lk, 0, 1, 1) == null, "no link in the margin");
        Native.close(lk);

        // A long text file: one chapter read in parts (units).
        java.io.File longTxt = java.io.File.createTempFile("akkhor-long", ".txt");
        StringBuilder sb = new StringBuilder();
        while (sb.length() < 900_000) sb.append("আমার সোনার বাংলা, আমি তোমায় ভালোবাসি। The quick brown fox.\n\n");
        java.nio.file.Files.write(longTxt.toPath(), sb.toString().getBytes("UTF-8"));
        long lt = Native.openPath(longTxt.getPath(), null);
        int units = Native.chapterCount(lt);
        check(units > 5, "a long chapter in parts: " + units);
        int mid2 = units / 2;
        check(Native.layoutChapter(lt, mid2, 720, 900, null) > 0, "layout a middle part");
        String partStart = Native.locatorOfScreen(lt, 0);
        check(partStart != null && partStart.startsWith("akkhor:1/c0/") && !partStart.equals("akkhor:1/c0/b0/o0"),
              "a part's places are chapter places: " + partStart);
        check(Native.chapterOfLocator(lt, partStart) == mid2, "chapterOfLocator: " + Native.chapterOfLocator(lt, partStart));
        check(Native.screenOfLocator(lt, partStart) == 0, "screenOfLocator in a part");
        check(Native.screenOfLocator(lt, "akkhor:1/c0/b0/o0") == -1, "a place in another part");
        check(Native.chapterOfLocator(lt, "akkhor:1/c0/b0/o0") == 0, "the first part");
        check(Native.chapterOfLocator(lt, "akkhor:1/p0/o0") == -1, "a page place has no unit");
        check(Native.chapterScreenCount(lt, mid2 + 1, 720, 900, null) > 0, "chapterScreenCount");
        check(Native.locatorOfScreen(lt, 0).equals(partStart), "counting left the layout alone");
        long[] found = Native.search(lt, mid2, "fox");
        check(found.length > 0 && (found[0] >> 32) > 0, "search in a part gives chapter positions");
        Native.close(lt);
        longTxt.delete();

        // PDF: info, places in both views, page text; drawing needs Android.
        long pdf = Native.openPath(root + "/tests/corpus/books/pdf/bn.chrome.two.pdf", null);
        check(pdf != 0 && Native.format(pdf) == 0, "open PDF");
        String pinfo = Native.info(pdf);
        check(pinfo != null && pinfo.contains("\"format\":\"pdf\"") && field(pinfo, "text_quality") >= 0.98,
              "PDF info: " + pinfo);
        String flow = Native.convertLocator(pdf, "akkhor:1/p1/o200");
        check(flow != null && flow.startsWith("akkhor:1/c"), "page place to reflow place: " + flow);
        check(Native.convertLocator(pdf, flow) != null, "and back");
        check(Native.pdfPageText(pdf, 0) != null, "pdfPageText");
        check(Native.renderPageTile(pdf, 0, 1f, 0, 0, new Object(), 16) < 0, "drawing needs an Android bitmap");
        check(Native.renderCover(pdf, new Object()) == -1, "cover needs an Android bitmap");
        String pdfContents = Native.outline(pdf);
        check("[]".equals(pdfContents), "a PDF without an outline: " + pdfContents);
        // Two pages, last first, as a new PDF that reads the same.
        String out = System.getProperty("java.io.tmpdir") + "/akkhor-copy.pdf";
        check(Native.pdfWritePages(pdf, new int[] {1, 0}, out) > 1000, "pdfWritePages");
        long copy = Native.openPath(out, null);
        check(copy != 0 && Native.format(copy) == 0, "open the copy");
        check(Native.pdfPageText(pdf, 1).equals(Native.pdfPageText(copy, 0)), "the copy's text");
        Native.close(copy);
        check(Native.pdfWritePages(pdf, new int[] {7}, out) == -1, "a page out of range");
        check(Native.pdfWritePages(pdf, new int[] {-1}, out) == -1, "a negative page");
        check(Native.pdfWritePages(pdf, null, out) == -1 && Native.lastErrorKind() == 11, "no pages");
        // Export with progress: the size is known first, the file comes a
        // few pages at a time, and a stopped export leaves nothing.
        int[] many = new int[20];
        for (int i = 0; i < many.length; i++) many[i] = i % 2;
        long expected = Native.pdfEstimateSize(pdf, many);
        check(expected > 1000, "pdfEstimateSize: " + expected);
        check(Native.pdfEstimateSize(pdf, new int[] {1, 0}) == new java.io.File(out).length(), "the estimate of a written copy");
        String exported = System.getProperty("java.io.tmpdir") + "/akkhor-export.pdf";
        new java.io.File(exported).delete();
        long export = Native.pdfWriteStart(pdf, many, exported);
        check(export != 0, "pdfWriteStart");
        float progress = 0, last = 0;
        int steps = 0;
        while (export != 0 && steps < 100) {
            progress = Native.pdfWriteNext(export);
            steps++;
            check(progress >= last && progress <= 1, "progress goes up: " + progress);
            if (progress < 0 || progress >= 1) break;
            check(new java.io.File(exported + ".part").exists() && !new java.io.File(exported).exists(),
                  "a partial file while writing");
            last = progress;
        }
        check(progress == 1f && steps >= 3, "pdfWriteNext to the end: " + progress + " after " + steps);
        check(new java.io.File(exported).length() == expected, "the estimate is the size: "
              + new java.io.File(exported).length() + " vs " + expected);
        long reread = Native.openPath(exported, null);
        check(reread != 0 && Native.count(reread) == 20, "the export opens");
        Native.close(reread);
        check(Native.pdfWriteNext(export) == -1 && Native.lastErrorKind() == 11, "a finished export is gone");
        String stopped = System.getProperty("java.io.tmpdir") + "/akkhor-stopped.pdf";
        long export2 = Native.pdfWriteStart(pdf, many, stopped);
        float first = Native.pdfWriteNext(export2);
        check(first > 0 && first < 1 && new java.io.File(stopped + ".part").exists(), "a first step: " + first);
        Native.pdfWriteCancel(export2);
        check(!new java.io.File(stopped + ".part").exists() && !new java.io.File(stopped).exists(),
              "pdfWriteCancel deletes the partial file");
        Native.pdfWriteCancel(export2);
        check(Native.pdfWriteStart(pdf, new int[] {9}, stopped) == 0 && Native.lastErrorKind() == 7, "export: a page out of range");
        check(Native.pdfEstimateSize(pdf, null) == -1 && Native.lastErrorKind() == 11, "estimate: no pages");
        // Closing the book stops its exports.
        long export3 = Native.pdfWriteStart(pdf, many, stopped);
        Native.pdfWriteNext(export3);
        Native.close(pdf);
        check(!new java.io.File(stopped + ".part").exists(), "close stops an export");
        check(Native.pdfWriteNext(export3) == -1, "an export of a closed book");
        long locked = Native.openPath(root + "/tests/corpus/write/encrypted.pdf", null);
        check(locked != 0, "an encrypted PDF with an empty password opens");
        check(Native.pdfWritePages(locked, new int[] {0}, out) == -1, "but is not copied");
        check(String.valueOf(Native.lastError()).contains("protected"), "lastError: " + Native.lastError());
        check(Native.lastErrorKind() == 2, "kind: protected");
        check(Native.pdfWriteStart(locked, new int[] {0}, out) == 0 && Native.lastErrorKind() == 2, "nor exported");
        check(Native.pdfEstimateSize(locked, new int[] {0}) == -1 && Native.lastErrorKind() == 2, "nor measured");
        Native.close(locked);

        // Read aloud: a word inside a sentence as a place.
        check("akkhor:1/c0/b1/o13".equals(Native.locatorInText("akkhor:1/c0/b1/o0", "ভাষা আমাদের", 5)),
              "locatorInText: " + Native.locatorInText("akkhor:1/c0/b1/o0", "ভাষা আমাদের", 5));
        check(Native.locatorInText("nonsense", "x", 0) == null, "locatorInText of a bad locator");

        // Kindle, FictionBook and comics through the same calls.
        String[][] books = {
            {"tests/corpus/formats/bn.azw3", "3", "\"format\":\"mobi\""},
            {"tests/corpus/formats/bn.kf7.mobi", "3", "\"format\":\"mobi\""},
            {"tests/corpus/formats/rich.bn.fb2", "4", "\"series\":\"অক্ষর সিরিজ\""},
        };
        for (String[] b : books) {
            long k = Native.openPath(root + "/" + b[0], null);
            check(k != 0 && Native.format(k) == Integer.parseInt(b[1]), "open " + b[0]);
            String kinfo = Native.info(k);
            check(kinfo != null && kinfo.contains(b[2]) && kinfo.contains("\"has_cover\":true"), b[0] + ": " + kinfo);
            check(Native.chapterCount(k) >= 3, b[0] + " chapters");
            check(Native.layoutChapter(k, 1, 720, 900, "{\"text_size\": 40}") >= 1, b[0] + " layout");
            String t = Native.textOfRange(k, "akkhor:1/c1/b0/o0", "akkhor:1/c1/b1/o0");
            check(t != null && !t.isBlank(), b[0] + " text: " + t);
            long ks = Native.searchStart(k, "নদী");
            String kb = Native.searchNext(ks, 50);
            check(kb != null && kb.contains("\"snippet\""), b[0] + " search: " + kb);
            String kc = Native.outline(k);
            check(kc != null && kc.contains("\"locator\":\"akkhor:1/c1/b0/o0\""), b[0] + " outline: " + kc);
            check(Native.paragraphsOnScreen(k, 0) != null, b[0] + " paragraphs");
            check(Native.picturesOnScreen(k, 0) != null, b[0] + " pictures");
            Native.searchCancel(ks);
            Native.close(k);
        }
        long comic = Native.openPath(root + "/tests/corpus/formats/manga.cbz", null);
        check(comic != 0 && Native.format(comic) == 5, "open comic");
        String cinfo = Native.info(comic);
        check(cinfo != null && cinfo.contains("\"direction\":\"rtl\"") && cinfo.contains("\"length\":3"), "comic info: " + cinfo);
        check(Native.count(comic) == 3 && Native.pageWidth(comic, 0) == 600f, "comic pages");
        check(Native.renderPageTile(comic, 0, 1f, 0, 0, new Object(), 0) < 0, "comic drawing needs a bitmap");
        check(Math.abs(Native.progressOf(comic, "akkhor:1/p2/o0") - 2.0 / 3) < 1e-9, "comic progress");
        check("akkhor:1/p1/o0".equals(Native.locatorAtProgress(comic, 0.5)), "comic scrubber");
        String bookmarks = Native.outline(comic);
        check(bookmarks != null && bookmarks.contains("\"title\":\"Part Two\",\"level\":0,\"locator\":\"akkhor:1/p1/o0\""),
              "comic bookmarks: " + bookmarks);
        Native.close(comic);
        // A RAR comic is named, not opened.
        java.nio.file.Path rar = java.nio.file.Files.createTempFile("akkhor", ".cbz");
        java.nio.file.Files.write(rar, "Rar!\u001a\u0007\u0000 not a zip".getBytes("ISO-8859-1"));
        check(Native.openPath(rar.toString(), null) == 0, "a RAR comic does not open");
        check(String.valueOf(Native.lastError()).contains("CBR"), "lastError names it: " + Native.lastError());
        check(Native.lastErrorKind() == 5, "kind: unsupported");
        java.nio.file.Files.delete(rar);

        // A look at files without opening them (6b.6).
        String drm = Native.peek(root + "/tests/corpus/peek/adobe-drm.epub");
        check(drm != null && drm.contains("\"protected\":true") && drm.contains("\"title\":\"The River Village\"")
              && drm.contains("\"has_cover\":true") && drm.contains("\"error\":2"), "peek: a DRM EPUB: " + drm);
        String kindle = Native.peek(root + "/tests/corpus/peek/drm.azw3");
        check(kindle != null && kindle.contains("\"format\":\"mobi\"") && kindle.contains("\"protected\":true"), "peek: Kindle DRM: " + kindle);
        String needsPassword = Native.peek(secret);
        check(needsPassword != null && needsPassword.contains("\"password\":true") && needsPassword.contains("\"error\":3"),
              "peek: a password: " + needsPassword);
        String damaged = Native.peek(root + "/tests/corpus/peek/damaged.epub");
        check(damaged != null && damaged.contains("\"error\":1"), "peek: damaged: " + damaged);
        String fine = Native.peek(root + "/tests/corpus/formats/manga.cbz");
        check(fine != null && fine.contains("\"supported\":true") && fine.contains("\"error\":0"), "peek: a comic: " + fine);
        java.nio.file.Path kfx = java.nio.file.Files.createTempFile("akkhor", ".azw");
        java.nio.file.Files.write(kfx, "CONT\u0002\u0000 not readable".getBytes("ISO-8859-1"));
        String unsupported = Native.peek(kfx.toString());
        check(unsupported != null && unsupported.contains("\"format\":\"kfx\"") && unsupported.contains("\"supported\":false")
              && unsupported.contains("\"error\":5"), "peek: KFX: " + unsupported);
        java.nio.file.Files.delete(kfx);
        check(Native.peek(root + "/no/such/book.epub") == null && Native.lastErrorKind() == 6, "peek: a missing file");
        check(Native.peek(null) == null && Native.lastErrorKind() == 11, "peek: null");
        check(Native.peekFd(-1, "x.epub") == null && Native.lastErrorKind() == 11, "peekFd: no descriptor");
        check(Native.peekFd(987_654, "x.epub") == null && Native.lastErrorKind() == 10, "peekFd: a closed descriptor");
        check(Native.openFd(-1, "x.epub", null) == 0 && Native.lastErrorKind() == 11, "openFd: no descriptor");
        check(Native.renderPeekCover(root + "/tests/corpus/peek/adobe-drm.epub", new Object()) == -1,
              "a peek cover needs an Android bitmap");
        check(Native.renderPeekCoverFd(-1, "x.epub", new Object()) == -1 && Native.lastErrorKind() == 11,
              "renderPeekCoverFd: no descriptor");

        // Fingerprints and quotes (6b.8).
        String fp = Native.fingerprint(root + "/tests/corpus/formats/src/en.epub");
        check(fp != null && fp.matches("[0-9a-f]{16}"), "fingerprint: " + fp);
        java.nio.file.Path moved = java.nio.file.Files.createTempFile("akkhor-moved", ".epub");
        java.nio.file.Files.copy(java.nio.file.Paths.get(root + "/tests/corpus/formats/src/en.epub"), moved,
                                 java.nio.file.StandardCopyOption.REPLACE_EXISTING);
        check(fp != null && fp.equals(Native.fingerprint(moved.toString())), "a moved file keeps its fingerprint");
        java.nio.file.Files.delete(moved);
        check(!String.valueOf(fp).equals(Native.fingerprint(root + "/tests/corpus/formats/src/bn.epub")), "another book, another fingerprint");
        check(Native.fingerprint(root + "/no/such/file") == null && Native.lastErrorKind() == 6, "fingerprint of a missing file");
        check(Native.fingerprintFd(-1) == null && Native.lastErrorKind() == 11, "fingerprintFd: no descriptor");
        check(Native.fingerprintFd(987_654) == null && Native.lastErrorKind() == 10, "fingerprintFd: a closed descriptor");
        long qb = Native.openPath(root + "/tests/fixtures/indic-sample.epub", null);
        String quote = Native.findQuote(qb, "প্রথম অধ্যায়", null, null);
        check(quote != null && quote.startsWith("{\"start\":\"akkhor:1/c0/b0/o0\",\"end\":\"akkhor:1/c0/b0/o"), "findQuote: " + quote);
        check(Native.format(999_999) == -1, "a failure first");
        check(Native.findQuote(qb, "এই কথা বইয়ে নেই", "", "") == null && Native.lastErrorKind() == 0, "a quote not in the book");
        check(Native.findQuote(999_999, "x", "", "") == null && Native.lastErrorKind() == 11, "findQuote of a bad handle");
        Native.close(qb);

        // Strings: UTF-8 bytes against UTF-16 units.
        check(Native.utf16Offset("আ😀b", 7) == 3, "utf16Offset");
        check(Native.utf8Offset("আ😀b", 3) == 7, "utf8Offset");

        if (failures > 0) {
            System.out.println(failures + " failures");
            System.exit(1);
        }
        System.out.println("NativeTest: all calls behaved");
    }
}
