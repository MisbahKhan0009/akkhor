//! A file's fingerprint (Phase 6b.8): 64 bits that tell a library whether
//! two files are the same book (a moved file, a duplicate) or a book has
//! changed, without reading the whole file. Two reads of 64 KB, well under
//! a millisecond.
//!
//! FNV-1a 64 over, in order: the file's size as 8 bytes (little endian),
//! then the whole file when it is at most 128 KB, else its first and its
//! last 64 KB. Shown as 16 lowercase hex digits. Simple on purpose, so
//! another program (a desktop sync) can compute the same value. Only
//! regular files have one: a pipe has no size to trust.

use std::fs::File;
use std::path::Path;

const SPAN: usize = 64 << 10;
const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const PRIME: u64 = 0x0000_0100_0000_01b3;

struct Fnv(u64);

impl Fnv {
    fn feed(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(PRIME);
        }
    }
}

/// The fingerprint of a file's bytes, all in memory.
pub fn of_bytes(bytes: &[u8]) -> u64 {
    let size = bytes.len();
    if size <= 2 * SPAN {
        finish(size as u64, bytes, &[])
    } else {
        finish(size as u64, &bytes[..SPAN], &bytes[size - SPAN..])
    }
}

/// The fingerprint of an open file, read with two positioned reads (the
/// file's own position is left alone, so a descriptor another part of the
/// app is reading is not disturbed).
pub fn of_file(file: &File) -> std::io::Result<u64> {
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "not a regular file (a pipe or socket has no size to fingerprint)",
        ));
    }
    let size = meta.len();
    if size <= 2 * SPAN as u64 {
        let mut all = vec![0; size as usize];
        read_at(file, &mut all, 0)?;
        return Ok(finish(size, &all, &[]));
    }
    let mut head = vec![0; SPAN];
    let mut tail = vec![0; SPAN];
    read_at(file, &mut head, 0)?;
    read_at(file, &mut tail, size - SPAN as u64)?;
    Ok(finish(size, &head, &tail))
}

/// The fingerprint of the file at `path`.
pub fn of_path(path: impl AsRef<Path>) -> std::io::Result<u64> {
    of_file(&File::open(path)?)
}

/// 16 lowercase hex digits.
pub fn to_hex(fingerprint: u64) -> String {
    format!("{fingerprint:016x}")
}

#[cfg(unix)]
fn read_at(file: &File, buf: &mut [u8], at: u64) -> std::io::Result<()> {
    use std::os::unix::fs::FileExt;
    file.read_exact_at(buf, at)
}

#[cfg(not(unix))]
fn read_at(mut file: &File, buf: &mut [u8], at: u64) -> std::io::Result<()> {
    use std::io::{Read, Seek, SeekFrom};
    file.seek(SeekFrom::Start(at))?;
    file.read_exact(buf)
}

/// `head` is the whole file when `tail` is empty.
fn finish(size: u64, head: &[u8], tail: &[u8]) -> u64 {
    let mut h = Fnv(OFFSET);
    h.feed(&size.to_le_bytes());
    h.feed(head);
    h.feed(tail);
    h.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fnv_matches_the_reference() {
        // FNV-1a 64 of "a" and of "foobar", from the published test vectors.
        let mut h = Fnv(OFFSET);
        h.feed(b"a");
        assert_eq!(h.0, 0xaf63_dc4c_8601_ec8c);
        let mut h = Fnv(OFFSET);
        h.feed(b"foobar");
        assert_eq!(h.0, 0x8594_4171_f739_67e8);
    }

    #[cfg(unix)]
    #[test]
    fn pipes_have_no_fingerprint() {
        let (reader, mut writer) = std::io::pipe().unwrap();
        use std::io::Write;
        writer.write_all(b"some book").unwrap();
        drop(writer);
        let file = File::from(std::os::fd::OwnedFd::from(reader));
        assert!(of_file(&file).is_err());
    }

    #[test]
    fn a_change_anywhere_it_reads_changes_it() {
        let mut big = vec![7u8; 300_000];
        let base = of_bytes(&big);
        assert_eq!(to_hex(base).len(), 16);
        big[10] = 8;
        let head = of_bytes(&big);
        big[10] = 7;
        big[299_000] = 8;
        let tail = of_bytes(&big);
        big[299_000] = 7;
        big[150_000] = 8; // the middle is not read
        let middle = of_bytes(&big);
        big.push(7);
        let longer = of_bytes(&big);
        assert!(base != head && base != tail && head != tail);
        assert_eq!(base, middle);
        assert!(longer != middle);
        assert!(of_bytes(b"abc") != of_bytes(b"abd"));
    }
}
