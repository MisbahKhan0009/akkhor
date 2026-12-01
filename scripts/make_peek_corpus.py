#!/usr/bin/env python3
"""Makes tests/corpus/peek: protected and damaged books for `peek`
(Phase 6b.6), made from the formats corpus (our own text and pictures).

  python3 scripts/make_peek_corpus.py

| File | What it is |
|---|---|
| adobe-drm.epub | Adobe DRM: rights.xml, chapters listed in encryption.xml (their bytes scrambled), cover not listed |
| drm-cover.epub | the same, with the cover encrypted too |
| fonts-only.epub | only an embedded font obfuscated: not DRM |
| damaged.epub | the first half of an EPUB: no central directory |
| no-package.epub | a zip with the EPUB mimetype but no container.xml |
| drm.azw3 | a KF8 book with the encryption field set (Kindle DRM) |
| drm.kf7.mobi | a MOBI 7 book with the encryption field set |
| damaged.mobi | the first 120 bytes of a MOBI: the record list runs past the end |

KFX, Topaz, CBR and CB7 need only their first bytes; the tests make them.
Output is deterministic: zip entries keep a fixed date.
"""
import os, struct, zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SRC = os.path.join(ROOT, "tests/corpus/formats")
OUT = os.path.join(ROOT, "tests/corpus/peek")
DATE = (2026, 12, 1, 0, 0, 0)

AES = "http://www.w3.org/2001/04/xmlenc#aes128-cbc"
IDPF_FONT = "http://www.idpf.org/2008/embedding"


def encryption_xml(entries):
    out = ['<?xml version="1.0" encoding="UTF-8"?>',
           '<encryption xmlns="urn:oasis:names:tc:opendocument:xmlns:container"'
           ' xmlns:enc="http://www.w3.org/2001/04/xmlenc#">']
    for uri, algorithm in entries:
        out.append(f'<enc:EncryptedData><enc:EncryptionMethod Algorithm="{algorithm}"/>'
                   f'<enc:CipherData><enc:CipherReference URI="{uri}"/></enc:CipherData>'
                   '</enc:EncryptedData>')
    out.append('</encryption>')
    return "\n".join(out)


def scramble(data):
    # Not real encryption: bytes no reader can make sense of, as DRM gives.
    return bytes((b * 7 + 13 + i) & 0xFF for i, b in enumerate(data))


def write_zip(path, entries):
    with zipfile.ZipFile(path, "w") as z:
        for name, data, method in entries:
            info = zipfile.ZipInfo(name, DATE)
            info.compress_type = method
            z.writestr(info, data)


def epub_entries(src):
    z = zipfile.ZipFile(src)
    return [(i.filename, z.read(i.filename), i.compress_type) for i in z.infolist()]


def drm_epub(name, encrypt_cover):
    entries = epub_entries(os.path.join(SRC, "src/en.epub"))
    locked = [n for n, _, _ in entries if n.endswith(".xhtml") and "nav" not in n]
    if encrypt_cover:
        locked.append("OEBPS/images/cover.png")
    out = []
    for n, data, method in entries:
        out.append((n, scramble(data) if n in locked else data, method))
    out.insert(2, ("META-INF/rights.xml",
                   b'<?xml version="1.0"?><adept:rights xmlns:adept="http://ns.adobe.com/adept"/>',
                   zipfile.ZIP_DEFLATED))
    out.insert(3, ("META-INF/encryption.xml",
                   encryption_xml([(n, AES) for n in locked]).encode(), zipfile.ZIP_DEFLATED))
    write_zip(os.path.join(OUT, name), out)


def fonts_only_epub():
    entries = epub_entries(os.path.join(SRC, "src/en.epub"))
    font = os.path.join(ROOT, "tests/fonts/Mukta-Regular.ttf")
    entries.append(("OEBPS/fonts/body.ttf", scramble(open(font, "rb").read()[:4096]),
                    zipfile.ZIP_DEFLATED))
    entries.insert(2, ("META-INF/encryption.xml",
                       encryption_xml([("OEBPS/fonts/body.ttf", IDPF_FONT)]).encode(),
                       zipfile.ZIP_DEFLATED))
    write_zip(os.path.join(OUT, "fonts-only.epub"), entries)


def damaged_epub():
    data = open(os.path.join(SRC, "src/en.epub"), "rb").read()
    open(os.path.join(OUT, "damaged.epub"), "wb").write(data[: len(data) // 2])
    write_zip(os.path.join(OUT, "no-package.epub"),
              [("mimetype", b"application/epub+zip", zipfile.ZIP_STORED),
               ("OEBPS/ch0.xhtml", b"<html><body><p>x</p></body></html>", zipfile.ZIP_DEFLATED)])


def record0(data):
    """Offset of record 0 in a Palm database."""
    return struct.unpack(">I", data[78:82])[0]


def drm_mobi(src, name):
    data = bytearray(open(os.path.join(SRC, src), "rb").read())
    r0 = record0(data)
    data[r0 + 12:r0 + 14] = struct.pack(">H", 2)
    open(os.path.join(OUT, name), "wb").write(bytes(data))


def main():
    os.makedirs(OUT, exist_ok=True)
    drm_epub("adobe-drm.epub", False)
    drm_epub("drm-cover.epub", True)
    fonts_only_epub()
    damaged_epub()
    drm_mobi("en.azw3", "drm.azw3")
    drm_mobi("en.kf7.mobi", "drm.kf7.mobi")
    data = open(os.path.join(SRC, "en.kf7.mobi"), "rb").read()
    open(os.path.join(OUT, "damaged.mobi"), "wb").write(data[:120])
    for f in sorted(os.listdir(OUT)):
        print(f, os.path.getsize(os.path.join(OUT, f)))


if __name__ == "__main__":
    main()
