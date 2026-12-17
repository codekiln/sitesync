//! SHA-256 and the digest of a build folder.
//!
//! SHA-256 follows FIPS 180-4 and is checked against its published test
//! vectors in `tests/digest.rs`. A build folder's digest is SHA-256 over one
//! line per regular file, `<path>\0<hex sha256 of the file>\n`, sorted by the
//! path's bytes, so it depends only on the files' paths and contents.

use std::fs;
use std::path::{Path, PathBuf};

/// The most files a build folder may hold. The walk keeps only a list of
/// paths, so this bounds a short list, not the files' contents.
pub const MAX_FILES: usize = 100_000;
/// The most bytes a build folder may hold in all: 1 GiB, at or above GitHub
/// Pages' 1 GB published-site limit, so sitesync refuses no build that Pages
/// or a ChatGPT Site would take. The walk reads one file at a time, so its
/// memory grows with the largest file, not with this total.
pub const MAX_BYTES: u64 = 1 << 30;

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

const H0: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];

/// A SHA-256 computation that takes input in pieces.
#[derive(Clone)]
pub struct Sha256 {
    state: [u32; 8],
    block: [u8; 64],
    filled: usize,
    length: u64,
}

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256 {
    pub fn new() -> Self {
        Sha256 {
            state: H0,
            block: [0; 64],
            filled: 0,
            length: 0,
        }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.length = self.length.wrapping_add(data.len() as u64);
        if self.filled > 0 {
            let take = (64 - self.filled).min(data.len());
            self.block[self.filled..self.filled + take].copy_from_slice(&data[..take]);
            self.filled += take;
            data = &data[take..];
            if self.filled == 64 {
                let block = self.block;
                self.compress(&block);
                self.filled = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            self.compress(&block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.block[..data.len()].copy_from_slice(data);
            self.filled = data.len();
        }
    }

    pub fn finish(mut self) -> [u8; 32] {
        let bits = self.length.wrapping_mul(8);
        let mut pad = vec![0x80u8];
        let rest = (self.filled + 1) % 64;
        let zeros = if rest <= 56 { 56 - rest } else { 120 - rest };
        pad.extend(std::iter::repeat_n(0u8, zeros));
        pad.extend_from_slice(&bits.to_be_bytes());
        let length = self.length;
        self.update(&pad);
        self.length = length;
        debug_assert_eq!(self.filled, 0);
        let mut out = [0u8; 32];
        for (i, word) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for (i, chunk) in block.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*chunk);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (s, v) in self.state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *s = s.wrapping_add(v);
        }
    }
}

/// SHA-256 of `data`.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(data);
    h.finish()
}

/// Lowercase hexadecimal.
pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(DIGITS[(b >> 4) as usize] as char);
        s.push(DIGITS[(b & 15) as usize] as char);
    }
    s
}

/// The digest of a build folder, as `sha256:<hex>`, and the files it covers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Build {
    pub digest: String,
    /// Paths relative to the folder, with `/` between parts, sorted by bytes.
    pub files: Vec<String>,
}

/// Digest a build folder. Refuses a symbolic link or any other file that is
/// not a regular file or a folder, a path that is not UTF-8 or holds a
/// control character, and a folder over [`MAX_FILES`] or [`MAX_BYTES`].
pub fn digest_folder(root: &Path) -> Result<Build, String> {
    let found = walk_folder(root)?;
    let mut listing = Sha256::new();
    let mut files = Vec::with_capacity(found.len());
    for (rel, path, _) in found {
        let bytes = fs::read(&path).map_err(|e| format!("{rel}: {e}"))?;
        listing.update(rel.as_bytes());
        listing.update(b"\0");
        listing.update(hex(&sha256(&bytes)).as_bytes());
        listing.update(b"\n");
        files.push(rel);
    }
    Ok(Build {
        digest: format!("sha256:{}", hex(&listing.finish())),
        files,
    })
}

/// The files of a build folder and the size of each, sorted by path, with
/// the refusals of [`digest_folder`]. Reads no file.
pub fn list_folder(root: &Path) -> Result<Vec<(String, u64)>, String> {
    Ok(walk_folder(root)?
        .into_iter()
        .map(|(rel, _, len)| (rel, len))
        .collect())
}

fn walk_folder(root: &Path) -> Result<Vec<(String, PathBuf, u64)>, String> {
    let meta = fs::symlink_metadata(root).map_err(|e| format!("{}: {e}", root.display()))?;
    if meta.file_type().is_symlink() {
        return Err(format!(
            "{}: the build folder is a symbolic link",
            root.display()
        ));
    }
    if !meta.is_dir() {
        return Err(format!("{}: not a folder", root.display()));
    }
    let mut found: Vec<(String, PathBuf, u64)> = Vec::new();
    let mut total: u64 = 0;
    walk(root, "", &mut found, &mut total)?;
    found.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    Ok(found)
}

fn walk(
    dir: &Path,
    prefix: &str,
    found: &mut Vec<(String, PathBuf, u64)>,
    total: &mut u64,
) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("{}: {e}", dir.display()))?;
        let name = entry.file_name();
        let name = name
            .to_str()
            .ok_or_else(|| format!("{prefix}: a file name is not UTF-8"))?;
        if name.chars().any(char::is_control) {
            return Err(format!(
                "{prefix}{}: a file name holds a control character",
                name.escape_debug()
            ));
        }
        let rel = format!("{prefix}{name}");
        let ty = entry.file_type().map_err(|e| format!("{rel}: {e}"))?;
        if ty.is_symlink() {
            return Err(format!(
                "{rel}: a symbolic link; a build may hold only regular files"
            ));
        } else if ty.is_dir() {
            walk(&entry.path(), &format!("{rel}/"), found, total)?;
        } else if ty.is_file() {
            let len = entry.metadata().map_err(|e| format!("{rel}: {e}"))?.len();
            *total = total.saturating_add(len);
            if *total > MAX_BYTES {
                return Err(format!("the build holds more than {MAX_BYTES} bytes"));
            }
            found.push((rel, entry.path(), len));
            if found.len() > MAX_FILES {
                return Err(format!("the build holds more than {MAX_FILES} files"));
            }
        } else {
            return Err(format!("{rel}: not a regular file"));
        }
    }
    Ok(())
}
