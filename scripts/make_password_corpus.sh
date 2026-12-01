#!/bin/sh
# Password-protected test PDFs (tests/corpus/password) from a corpus PDF.
set -e
cd "$(dirname "$0")/.."
src=tests/corpus/write/inherited.pdf
out=tests/corpus/password
qpdf --encrypt --user-password=user123 --owner-password=owner456 --bits=256 -- $src $out/user-aes256.pdf
qpdf --allow-weak-crypto --encrypt --user-password=user123 --owner-password=owner456 --bits=128 --use-aes=n -- $src $out/user-rc4.pdf
qpdf --encrypt --user-password= --owner-password=owner456 --bits=256 -- $src $out/owner-only.pdf
