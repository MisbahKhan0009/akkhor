# Password-protected PDFs

Made from `../write/inherited.pdf` with qpdf (see `scripts/make_password_corpus.sh`):

| File | User password | Owner password | Encryption |
|---|---|---|---|
| `user-aes256.pdf` | `user123` | `owner456` | AES-256 |
| `user-rc4.pdf` | `user123` | `owner456` | RC4 128 |
| `owner-only.pdf` | none | `owner456` | AES-256 (opens without a password) |
