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

/// The largest width or height, in pixels, of any header, frame or
/// start-of-frame marker in an accepted image.
pub const MAX_SIDE: u32 = 8_192;

/// The most pixels any header, frame or start-of-frame marker may declare.
/// At this size a browser needs about 100 MB to decode the image.
pub const MAX_PIXELS: u64 = 25_000_000;

/// The most chunks, segments or blocks an accepted image may hold, so the walk
/// over a file is bounded.
pub const MAX_PARTS: usize = 10_000;

/// Recognizes a file's type with [`image_kind`] and walks it from its first
/// part to its end marker, refusing a file that cannot be walked to its end,
/// an animated image, a width or height outside 1 to [`MAX_SIDE`] or more than
/// [`MAX_PIXELS`] in any header, frame or start-of-frame marker, and a file
/// with more than [`MAX_PARTS`] parts. Bytes after the end marker, or after a
/// WebP's RIFF size, are allowed here; rebuilding a file drops them. No pixel
/// data is decoded.
pub fn check_image(bytes: &[u8]) -> Result<ImageKind, String> {
    let kind = image_kind(bytes)?;
    match kind {
        ImageKind::Png => walk_png(bytes),
        ImageKind::Jpeg => walk_jpeg(bytes),
        ImageKind::Gif => walk_gif(bytes),
        ImageKind::Webp => walk_webp(bytes),
    }?;
    Ok(kind)
}

fn check_size(what: &str, width: u32, height: u32) -> Result<(), String> {
    if !(1..=MAX_SIDE).contains(&width) || !(1..=MAX_SIDE).contains(&height) {
        return Err(format!(
            "{what} declares {width} by {height} pixels; each side must be 1 to {MAX_SIDE}"
        ));
    }
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(format!(
            "{what} declares {width} by {height} pixels, more than {MAX_PIXELS} pixels"
        ));
    }
    Ok(())
}

fn count_part(parts: &mut usize, kind: &str) -> Result<(), String> {
    *parts += 1;
    if *parts > MAX_PARTS {
        return Err(format!("{kind} holds more than {MAX_PARTS} parts"));
    }
    Ok(())
}

fn be16(b: &[u8], at: usize) -> u32 {
    u32::from(b[at]) << 8 | u32::from(b[at + 1])
}

fn be32(b: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn le16(b: &[u8], at: usize) -> u32 {
    u32::from(b[at]) | u32::from(b[at + 1]) << 8
}

fn le24(b: &[u8], at: usize) -> u32 {
    u32::from(b[at]) | u32::from(b[at + 1]) << 8 | u32::from(b[at + 2]) << 16
}

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// Walks a PNG's chunks to `IEND`. The first chunk must be a 13-byte `IHDR`.
fn walk_png(b: &[u8]) -> Result<(), String> {
    let mut at = 8;
    let mut parts = 0;
    loop {
        if b.len() - at < 8 {
            return Err("PNG ends before its IEND chunk".to_string());
        }
        let len = be32(b, at);
        if len > 0x7fff_ffff || (len as usize).saturating_add(12) > b.len() - at {
            return Err(format!(
                "PNG chunk at offset {at} declares {len} data bytes, past the end of the file"
            ));
        }
        let len = len as usize;
        let tag = &b[at + 4..at + 8];
        let data = &b[at + 8..at + 8 + len];
        count_part(&mut parts, "PNG")?;
        if parts == 1 {
            if tag != b"IHDR" || len != 13 {
                return Err("PNG does not begin with a 13-byte IHDR chunk".to_string());
            }
            check_size("PNG header", be32(data, 0), be32(data, 4))?;
        } else if tag == b"IHDR" {
            return Err("PNG holds a second IHDR chunk".to_string());
        }
        if tag == b"acTL" {
            return Err("PNG is animated (it holds an acTL chunk)".to_string());
        }
        at += 12 + len;
        if tag == b"IEND" {
            return Ok(());
        }
    }
}

/// Walks a JPEG's segments to its end-of-image marker, stepping over the
/// entropy-coded data after each start-of-scan marker.
fn walk_jpeg(b: &[u8]) -> Result<(), String> {
    let mut at = 2;
    let mut parts = 0;
    let mut frames = 0;
    loop {
        // A marker is 0xFF, any number of 0xFF fill bytes, then a code.
        if at >= b.len() || b[at] != 0xff {
            return Err(format!(
                "JPEG has no marker at offset {at} where one must begin"
            ));
        }
        while at < b.len() && b[at] == 0xff {
            at += 1;
        }
        if at >= b.len() {
            return Err("JPEG ends before its end-of-image marker".to_string());
        }
        let code = b[at];
        at += 1;
        count_part(&mut parts, "JPEG")?;
        match code {
            0xd9 => return Ok(()),
            0xd8 => return Err("JPEG holds a second start-of-image marker".to_string()),
            0x00 | 0x01 | 0xd0..=0xd7 => {
                return Err(format!("JPEG holds marker {code:#04x} outside scan data"));
            }
            _ => {}
        }
        if b.len() - at < 2 {
            return Err("JPEG ends inside a segment's length".to_string());
        }
        let len = be16(b, at) as usize;
        if len < 2 || len > b.len() - at {
            return Err(format!(
                "JPEG segment {code:#04x} at offset {at} declares a length past the end of the file"
            ));
        }
        let data = &b[at + 2..at + len];
        at += len;
        match code {
            0xc0..=0xc2 => {
                frames += 1;
                if frames > 1 {
                    return Err("JPEG holds more than one start-of-frame marker".to_string());
                }
                if data.len() < 6 {
                    return Err("JPEG start-of-frame segment is too short".to_string());
                }
                let height = be16(data, 1);
                let width = be16(data, 3);
                if height == 0 {
                    return Err(
                        "JPEG start of frame declares a height of 0, to be set later by DNL"
                            .to_string(),
                    );
                }
                check_size("JPEG start of frame", width, height)?;
            }
            0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf => {
                return Err(format!(
                    "JPEG start of frame {code:#04x} is not baseline, extended or progressive"
                ));
            }
            0xdc => return Err("JPEG holds a DNL marker".to_string()),
            0xda => {
                if frames == 0 {
                    return Err("JPEG scan begins before its start of frame".to_string());
                }
                // Scan data runs to the next 0xFF that is not a stuffed 0x00
                // or a restart marker.
                loop {
                    match b[at..].iter().position(|&x| x == 0xff) {
                        None => return Err("JPEG ends inside scan data".to_string()),
                        Some(i) => at += i,
                    }
                    match b.get(at + 1) {
                        None => return Err("JPEG ends inside scan data".to_string()),
                        Some(0x00 | 0xd0..=0xd7 | 0xff) => at += 1,
                        Some(_) => break,
                    }
                }
            }
            _ => {}
        }
    }
}

/// Skips GIF data sub-blocks, each a length byte and that many bytes, up to
/// the zero-length block that ends them. Returns the offset after it.
fn skip_gif_sub_blocks(b: &[u8], mut at: usize) -> Result<usize, String> {
    loop {
        let Some(&n) = b.get(at) else {
            return Err("GIF ends inside a block's data".to_string());
        };
        at += 1 + usize::from(n);
        if n == 0 {
            return Ok(at);
        }
        if at > b.len() {
            return Err("GIF ends inside a block's data".to_string());
        }
    }
}

/// Walks a GIF's blocks to its trailer. A still GIF holds one image, and that
/// image lies inside the logical screen.
fn walk_gif(b: &[u8]) -> Result<(), String> {
    if b.len() < 13 {
        return Err("GIF ends inside its screen descriptor".to_string());
    }
    let (screen_w, screen_h) = (le16(b, 6), le16(b, 8));
    check_size("GIF screen", screen_w, screen_h)?;
    let mut at = 13;
    if b[10] & 0x80 != 0 {
        at += 3 << ((b[10] & 7) + 1);
    }
    let mut parts = 0;
    let mut images = 0;
    loop {
        let Some(&intro) = b.get(at) else {
            return Err("GIF ends before its trailer".to_string());
        };
        count_part(&mut parts, "GIF")?;
        match intro {
            0x3b => return Ok(()),
            0x21 => {
                if b.len() - at < 2 {
                    return Err("GIF ends inside an extension".to_string());
                }
                at = skip_gif_sub_blocks(b, at + 2)?;
            }
            0x2c => {
                images += 1;
                if images > 1 {
                    return Err("GIF is animated (it holds more than one image)".to_string());
                }
                if b.len() - at < 10 {
                    return Err("GIF ends inside an image descriptor".to_string());
                }
                let (left, top) = (le16(b, at + 1), le16(b, at + 3));
                let (w, h) = (le16(b, at + 5), le16(b, at + 7));
                check_size("GIF image", w, h)?;
                if left + w > screen_w || top + h > screen_h {
                    return Err(format!(
                        "GIF image of {w} by {h} pixels at {left},{top} lies outside its {screen_w} by {screen_h} screen"
                    ));
                }
                let packed = b[at + 9];
                at += 10;
                if packed & 0x80 != 0 {
                    at += 3 << ((packed & 7) + 1);
                }
                // The LZW minimum code size, then the image data.
                at = skip_gif_sub_blocks(b, at + 1)?;
            }
            _ => {
                return Err(format!(
                    "GIF holds block {intro:#04x} at offset {at}, which is not an extension, image or trailer"
                ));
            }
        }
    }
}

/// Walks a WebP's chunks inside its RIFF size. A still WebP holds one `VP8 `
/// or `VP8L` bitstream, and when a `VP8X` chunk comes first the bitstream's
/// size equals its canvas.
fn walk_webp(b: &[u8]) -> Result<(), String> {
    let riff = le32(b, 4) as usize;
    if riff < 4 || riff > b.len() - 8 {
        return Err("WebP RIFF size runs past the end of the file".to_string());
    }
    let end = 8 + riff;
    let mut at = 12;
    let mut parts = 0;
    let mut canvas = None;
    let mut bitstream = false;
    while at < end {
        if end - at < 8 {
            return Err("WebP ends inside a chunk header".to_string());
        }
        let tag = &b[at..at + 4];
        let len = le32(b, at + 4) as usize;
        if len > end - at - 8 {
            return Err(format!(
                "WebP chunk at offset {at} declares {len} data bytes, past the RIFF size"
            ));
        }
        let data = &b[at + 8..at + 8 + len];
        count_part(&mut parts, "WebP")?;
        let first = parts == 1;
        match tag {
            b"VP8X" => {
                if !first {
                    return Err("WebP VP8X chunk is not the first chunk".to_string());
                }
                if len < 10 {
                    return Err("WebP VP8X chunk is too short".to_string());
                }
                if data[0] & 0x02 != 0 {
                    return Err("WebP is animated (its VP8X animation flag is set)".to_string());
                }
                let size = (le24(data, 4) + 1, le24(data, 7) + 1);
                check_size("WebP canvas", size.0, size.1)?;
                canvas = Some(size);
            }
            b"ANIM" | b"ANMF" => {
                return Err("WebP is animated (it holds an ANIM or ANMF chunk)".to_string());
            }
            b"VP8 " | b"VP8L" => {
                if bitstream {
                    return Err("WebP holds more than one image bitstream".to_string());
                }
                if !first && canvas.is_none() {
                    return Err("WebP image bitstream follows a chunk other than VP8X".to_string());
                }
                bitstream = true;
                let size = if tag == b"VP8 " {
                    if len < 10 || data[3..6] != [0x9d, 0x01, 0x2a] {
                        return Err("WebP VP8 chunk has no key frame header".to_string());
                    }
                    (le16(data, 6) & 0x3fff, le16(data, 8) & 0x3fff)
                } else {
                    if len < 5 || data[0] != 0x2f {
                        return Err("WebP VP8L chunk has no signature".to_string());
                    }
                    let bits = le32(data, 1);
                    ((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1)
                };
                check_size("WebP image", size.0, size.1)?;
                if let Some(c) = canvas
                    && c != size
                {
                    return Err(format!(
                        "WebP image of {} by {} pixels does not match its {} by {} canvas",
                        size.0, size.1, c.0, c.1
                    ));
                }
            }
            _ if first => {
                return Err("WebP does not begin with a VP8, VP8L or VP8X chunk".to_string());
            }
            _ => {}
        }
        // Each chunk's data is padded to an even length.
        at += 8 + len + (len & 1);
    }
    if !bitstream {
        return Err("WebP holds no VP8 or VP8L image bitstream".to_string());
    }
    Ok(())
}
