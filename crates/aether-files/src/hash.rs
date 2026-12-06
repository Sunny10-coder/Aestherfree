//! Streaming file hashing used by duplicate detection, comparison and "copy and
//! verify". SHA-256 in 1 MiB chunks keeps memory flat for multi-gigabyte files.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use sha2::{Digest, Sha256};

pub const CHUNK: usize = 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileHash {
    pub sha256: String,
    pub bytes: u64,
}

/// Hash a file, reading it in fixed-size chunks.
pub fn hash_file(path: &Path) -> io::Result<FileHash> {
    let mut f = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; CHUNK];
    let mut total = 0u64;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total += n as u64;
    }
    Ok(FileHash {
        sha256: hex(&hasher.finalize()),
        bytes: total,
    })
}

pub fn hash_bytes(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex(&hasher.finalize())
}

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(s, "{b:02x}");
    }
    s
}

/// Compare two files by length first (cheap) and then by content.
pub fn files_equal(a: &Path, b: &Path) -> io::Result<bool> {
    let (ma, mb) = (std::fs::metadata(a)?, std::fs::metadata(b)?);
    if ma.len() != mb.len() {
        return Ok(false);
    }
    if ma.len() == 0 {
        return Ok(true);
    }
    let (mut fa, mut fb) = (File::open(a)?, File::open(b)?);
    let mut ba = vec![0u8; CHUNK];
    let mut bb = vec![0u8; CHUNK];
    loop {
        let na = fa.read(&mut ba)?;
        let nb = fb.read(&mut bb)?;
        if na != nb {
            return Ok(false);
        }
        if na == 0 {
            return Ok(true);
        }
        if ba[..na] != bb[..nb] {
            return Ok(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("aether-hash-{}-{name}", std::process::id()))
    }

    #[test]
    fn known_sha256_vectors() {
        assert_eq!(
            hash_bytes(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hash_bytes(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn hashes_match_for_identical_files_and_differ_otherwise() {
        let a = tmp("a.bin");
        let b = tmp("b.bin");
        std::fs::write(&a, vec![7u8; 2 * CHUNK + 123]).unwrap();
        std::fs::write(&b, vec![7u8; 2 * CHUNK + 123]).unwrap();
        let ha = hash_file(&a).unwrap();
        let hb = hash_file(&b).unwrap();
        assert_eq!(ha, hb);
        assert_eq!(ha.bytes, (2 * CHUNK + 123) as u64);
        assert!(files_equal(&a, &b).unwrap());

        let mut data = vec![7u8; 2 * CHUNK + 123];
        data[CHUNK + 5] = 8;
        std::fs::write(&b, &data).unwrap();
        assert!(!files_equal(&a, &b).unwrap());
        assert_ne!(hash_file(&a).unwrap(), hash_file(&b).unwrap());
        let _ = std::fs::remove_file(&a);
        let _ = std::fs::remove_file(&b);
    }

    #[test]
    fn different_lengths_short_circuit() {
        let a = tmp("len-a.txt");
        let b = tmp("len-b.txt");
        std::fs::write(&a, b"short").unwrap();
        std::fs::write(&b, b"longer").unwrap();
        assert!(!files_equal(&a, &b).unwrap());
        let _ = std::fs::remove_file(&a);
        let _ = std::fs::remove_file(&b);
    }

    #[test]
    fn missing_file_is_an_error() {
        assert!(hash_file(Path::new("/nonexistent/aether-file")).is_err());
    }
}
