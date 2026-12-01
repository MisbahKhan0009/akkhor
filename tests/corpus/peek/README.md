# Protected and damaged books for `peek`

Made by `scripts/make_peek_corpus.py` from the formats corpus (our own
text and pictures), for Phase 6b.6: a look at a file that cannot be
opened must still say what it is.

| File | What it is |
|---|---|
| `adobe-drm.epub` | Adobe DRM: `rights.xml`, chapters listed in `encryption.xml` (their bytes scrambled), cover not listed |
| `drm-cover.epub` | the same, with the cover encrypted too |
| `fonts-only.epub` | only an embedded font obfuscated: not DRM, opens |
| `damaged.epub` | the first half of an EPUB: no central directory |
| `no-package.epub` | a zip with the EPUB mimetype but no `container.xml` |
| `drm.azw3` | a KF8 book with the encryption field set (Kindle DRM) |
| `drm.kf7.mobi` | a MOBI 7 book with the encryption field set |
| `damaged.mobi` | the first 120 bytes of a MOBI: the record list runs past the end |

KFX, Topaz, CBR and CB7 are recognised by their first bytes (or their
name), so the tests make those files themselves.
