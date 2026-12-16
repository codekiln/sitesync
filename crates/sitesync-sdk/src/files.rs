//! Uploaded files: decoding the bytes an adapter sends and checking their hash.
//!
//! An adapter sends each uploaded file as standard base64 with padding
//! (RFC 4648, section 4) beside the SHA-256 of the decoded bytes. The decoder
//! accepts only the canonical form: the 64-letter alphabet, a length that is a
//! multiple of four, `=` only as the last one or two characters, and zero bits
//! in the unused part of the last character. Every other string is refused, so
//! one file has exactly one encoding.

use crate::digest::{hex, sha256};

/// The value of each byte in the standard alphabet, or 255 for a byte outside it.
const VALUES: [u8; 256] = {
    let mut table = [255u8; 256];
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut i = 0;
    while i < 64 {
        table[alphabet[i] as usize] = i as u8;
        i += 1;
    }
    table
};

/// Decodes standard base64 with padding, refusing any non-canonical string.
pub fn decode_base64(text: &str) -> Result<Vec<u8>, String> {
    let input = text.as_bytes();
    if !input.len().is_multiple_of(4) {
        return Err(format!(
            "base64 length {} is not a multiple of 4; padding is required",
            input.len()
        ));
    }
    let mut out = Vec::with_capacity(input.len() / 4 * 3);
    let quads = input.len() / 4;
    for (q, quad) in input.as_chunks::<4>().0.iter().enumerate() {
        let last = q + 1 == quads;
        let pad = if last {
            match (quad[2], quad[3]) {
                (b'=', b'=') => 2,
                (_, b'=') => 1,
                _ => 0,
            }
        } else {
            0
        };
        let mut v = [0u8; 4];
        for (i, &c) in quad[..4 - pad].iter().enumerate() {
            v[i] = VALUES[c as usize];
            if v[i] == 255 {
                let at = q * 4 + i;
                return Err(if c == b'=' {
                    format!("base64 padding at position {at} is not at the end")
                } else {
                    format!(
                        "base64 holds a character outside the standard alphabet at position {at}"
                    )
                });
            }
        }
        let n = (u32::from(v[0]) << 18)
            | (u32::from(v[1]) << 12)
            | (u32::from(v[2]) << 6)
            | u32::from(v[3]);
        match pad {
            0 => out.extend_from_slice(&[(n >> 16) as u8, (n >> 8) as u8, n as u8]),
            1 => {
                if n & 0xff != 0 {
                    return Err("base64 has unused bits set before its padding".to_string());
                }
                out.extend_from_slice(&[(n >> 16) as u8, (n >> 8) as u8]);
            }
            _ => {
                if n & 0xffff != 0 {
                    return Err("base64 has unused bits set before its padding".to_string());
                }
                out.push((n >> 16) as u8);
            }
        }
    }
    Ok(out)
}

/// Lowercase hexadecimal SHA-256 of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&sha256(bytes))
}

/// True when `text` is 64 lowercase hexadecimal digits, the form a file's
/// SHA-256 takes in a pull answer and in a file name.
pub fn is_sha256_hex(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Decodes `base64` and checks that the bytes hash to `sha256`, which must be
/// 64 lowercase hexadecimal digits. Returns the decoded bytes.
pub fn decode_checked(base64: &str, sha256: &str) -> Result<Vec<u8>, String> {
    if !is_sha256_hex(sha256) {
        return Err("sha256 is not 64 lowercase hexadecimal digits".to_string());
    }
    let bytes = decode_base64(base64)?;
    let actual = sha256_hex(&bytes);
    if actual != sha256 {
        return Err(format!(
            "file bytes hash to {actual}, not the sha256 the adapter sent"
        ));
    }
    Ok(bytes)
}

/// The image types the core accepts for an uploaded file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageKind {
    Png,
    Jpeg,
    Gif,
    Webp,
}

impl ImageKind {
    /// The extension a file of this type is written with.
    pub fn extension(self) -> &'static str {
        match self {
            ImageKind::Png => "png",
            ImageKind::Jpeg => "jpg",
            ImageKind::Gif => "gif",
            ImageKind::Webp => "webp",
        }
    }
}

/// Recognizes a file's type from its first bytes alone: the PNG signature,
/// the JPEG start-of-image marker followed by the first byte of a marker,
/// `GIF87a` or `GIF89a`, or a RIFF header whose form type is `WEBP`. Whatever
/// type a host or a row reports is ignored. Every other file is refused, SVG
/// and HTML included.
pub fn image_kind(bytes: &[u8]) -> Result<ImageKind, String> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Ok(ImageKind::Png)
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Ok(ImageKind::Jpeg)
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Ok(ImageKind::Gif)
    } else if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        Ok(ImageKind::Webp)
    } else {
        Err("file does not begin with the signature of PNG, JPEG, GIF or WebP".to_string())
    }
}
