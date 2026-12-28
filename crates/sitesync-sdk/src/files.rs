//! Uploaded files: decoding the bytes an adapter sends and checking their hash.
//!
//! An adapter sends each uploaded file as standard base64 with padding
//! (RFC 4648, section 4) beside the SHA-256 of the decoded bytes. The decoder
//! accepts only the canonical form: the 64-letter alphabet, a length that is a
//! multiple of four, `=` only as the last one or two characters, and zero bits
//! in the unused part of the last character. Every other string is refused, so
//! one file has exactly one encoding.

use crate::digest::{Sha256, hex, sha256};
use crate::manifest::FileType;
use crate::site::quoted;
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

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

/// Encodes `bytes` as standard base64 with padding, the one form
/// [`decode_base64`] accepts.
pub fn encode_base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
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
    walk(bytes).map(|(kind, _)| kind)
}

/// One chunk, segment or block found by a walk: a key naming its type and
/// the range of the file it covers.
struct Part {
    /// A PNG or WebP chunk's tag; for a JPEG, 0xFF and the marker code; for a
    /// GIF, the block's introducer and an extension's label, or `head` for
    /// the header, screen descriptor and global colour table.
    key: [u8; 4],
    /// For a WebP chunk, its header and data without the padding byte; for a
    /// JPEG scan, the segment and its scan data; otherwise the whole part.
    range: std::ops::Range<usize>,
}

fn walk(bytes: &[u8]) -> Result<(ImageKind, Vec<Part>), String> {
    let kind = image_kind(bytes)?;
    let mut parts = Vec::new();
    match kind {
        ImageKind::Png => walk_png(bytes, &mut parts),
        ImageKind::Jpeg => walk_jpeg(bytes, &mut parts),
        ImageKind::Gif => walk_gif(bytes, &mut parts),
        ImageKind::Webp => walk_webp(bytes, &mut parts),
    }?;
    Ok((kind, parts))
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
fn walk_png(b: &[u8], out: &mut Vec<Part>) -> Result<(), String> {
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
        out.push(Part {
            key: [tag[0], tag[1], tag[2], tag[3]],
            range: at..at + 12 + len,
        });
        at += 12 + len;
        if tag == b"IEND" {
            return Ok(());
        }
    }
}

/// Walks a JPEG's segments to its end-of-image marker, stepping over the
/// entropy-coded data after each start-of-scan marker.
fn walk_jpeg(b: &[u8], out: &mut Vec<Part>) -> Result<(), String> {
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
        // The part begins at the last 0xFF, so fill bytes are dropped.
        let start = at - 1;
        at += 1;
        count_part(&mut parts, "JPEG")?;
        match code {
            0xd9 => {
                out.push(Part {
                    key: [0xff, 0xd9, 0, 0],
                    range: start..at,
                });
                return Ok(());
            }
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
        out.push(Part {
            key: [0xff, code, 0, 0],
            range: start..at,
        });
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
fn walk_gif(b: &[u8], out: &mut Vec<Part>) -> Result<(), String> {
    if b.len() < 13 {
        return Err("GIF ends inside its screen descriptor".to_string());
    }
    let (screen_w, screen_h) = (le16(b, 6), le16(b, 8));
    check_size("GIF screen", screen_w, screen_h)?;
    let mut at = 13;
    if b[10] & 0x80 != 0 {
        at += 3 << ((b[10] & 7) + 1);
    }
    if at > b.len() {
        return Err("GIF ends inside its global colour table".to_string());
    }
    out.push(Part {
        key: *b"head",
        range: 0..at,
    });
    let mut parts = 0;
    let mut images = 0;
    loop {
        let Some(&intro) = b.get(at) else {
            return Err("GIF ends before its trailer".to_string());
        };
        count_part(&mut parts, "GIF")?;
        let start = at;
        let mut label = 0;
        match intro {
            0x3b => {
                out.push(Part {
                    key: [0x3b, 0, 0, 0],
                    range: at..at + 1,
                });
                return Ok(());
            }
            0x21 => {
                if b.len() - at < 2 {
                    return Err("GIF ends inside an extension".to_string());
                }
                label = b[at + 1];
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
        out.push(Part {
            key: [intro, label, 0, 0],
            range: start..at,
        });
    }
}

/// Walks a WebP's chunks inside its RIFF size. A still WebP holds one `VP8 `
/// or `VP8L` bitstream, and when a `VP8X` chunk comes first the bitstream's
/// size equals its canvas.
fn walk_webp(b: &[u8], out: &mut Vec<Part>) -> Result<(), String> {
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
        out.push(Part {
            key: [tag[0], tag[1], tag[2], tag[3]],
            range: at..at + 8 + len,
        });
        // Each chunk's data is padded to an even length.
        at += 8 + len + (len & 1);
    }
    if !bitstream {
        return Err("WebP holds no VP8 or VP8L image bitstream".to_string());
    }
    Ok(())
}

/// Checks a file with [`check_image`] and rebuilds it from the display parts
/// of its type, dropping every other part and every byte after the end marker
/// or the WebP RIFF size. The file's name is the SHA-256 of the rebuilt
/// bytes, and rebuilding a rebuilt file returns the same bytes.
///
/// - PNG keeps `IHDR`, `PLTE`, `IDAT`, `tRNS`, `gAMA`, `cHRM`, `sRGB`,
///   `iCCP`, `sBIT`, `bKGD`, `pHYs` and an empty `IEND`.
/// - JPEG keeps its start and end markers, APP0, APP2 holding an ICC profile,
///   APP14, quantization and Huffman tables, restart interval, its start of
///   frame and its scans. An Exif orientation from 2 to 8 is kept in a new
///   APP1 that holds only it.
/// - GIF keeps its header, screen descriptor and colour tables, a graphic
///   control extension of the standard four bytes, its image descriptor and
///   image data, and the trailer.
/// - WebP keeps `VP8X` with only its ICC profile and alpha flags, `ICCP`,
///   `ALPH`, `VP8 ` and `VP8L`, and its RIFF size is rewritten.
pub fn rebuild_image(bytes: &[u8]) -> Result<(ImageKind, Vec<u8>), String> {
    let (kind, parts) = walk(bytes)?;
    let rebuilt = match kind {
        ImageKind::Png => rebuild_png(bytes, &parts),
        ImageKind::Jpeg => rebuild_jpeg(bytes, &parts),
        ImageKind::Gif => rebuild_gif(bytes, &parts),
        ImageKind::Webp => rebuild_webp(bytes, &parts),
    };
    Ok((kind, rebuilt))
}

const PNG_DISPLAY_CHUNKS: [&[u8; 4]; 11] = [
    b"IHDR", b"PLTE", b"IDAT", b"tRNS", b"gAMA", b"cHRM", b"sRGB", b"iCCP", b"sBIT", b"bKGD",
    b"pHYs",
];

fn rebuild_png(b: &[u8], parts: &[Part]) -> Vec<u8> {
    let mut out = b[..8].to_vec();
    for part in parts {
        if PNG_DISPLAY_CHUNKS.contains(&&part.key) {
            out.extend_from_slice(&b[part.range.clone()]);
        }
    }
    // An IEND chunk holds no data; its CRC is fixed.
    out.extend_from_slice(&[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82]);
    out
}

fn rebuild_jpeg(b: &[u8], parts: &[Part]) -> Vec<u8> {
    let mut out = vec![0xff, 0xd8];
    let mut orientation = None;
    for part in parts {
        let segment = &b[part.range.clone()];
        let keep = match part.key[1] {
            // APP0, APP14, quantization and Huffman tables, restart
            // interval, start of frame, start of scan, end of image.
            0xe0 | 0xee | 0xdb | 0xc4 | 0xdd | 0xc0..=0xc2 | 0xda | 0xd9 => true,
            0xe2 => segment.get(4..16) == Some(b"ICC_PROFILE\0"),
            0xe1 => {
                if orientation.is_none() {
                    orientation = exif_orientation(&segment[4..]);
                }
                false
            }
            _ => false,
        };
        if keep {
            out.extend_from_slice(segment);
        }
    }
    if let Some(value) = orientation {
        // After a leading APP0, since JFIF requires APP0 to come first.
        let at = if out.get(2..4) == Some(&[0xff, 0xe0]) {
            4 + be16(&out, 4) as usize
        } else {
            2
        };
        out.splice(at..at, orientation_app1(value));
    }
    out
}

/// Reads the orientation tag from an APP1 segment's data, when the data is
/// Exif and IFD0 holds an orientation from 2 to 8.
fn exif_orientation(data: &[u8]) -> Option<u16> {
    let tiff = data.strip_prefix(b"Exif\0\0")?;
    let big = match tiff.get(..4)? {
        b"MM\0*" => true,
        b"II*\0" => false,
        _ => return None,
    };
    let u16_at = |at: usize| -> Option<u16> {
        let v = [*tiff.get(at)?, *tiff.get(at + 1)?];
        Some(if big {
            u16::from_be_bytes(v)
        } else {
            u16::from_le_bytes(v)
        })
    };
    let u32_at = |at: usize| -> Option<u32> {
        let v: [u8; 4] = tiff.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if big {
            u32::from_be_bytes(v)
        } else {
            u32::from_le_bytes(v)
        })
    };
    let ifd = usize::try_from(u32_at(4)?).ok()?;
    let count = usize::from(u16_at(ifd)?);
    for i in 0..count {
        let entry = ifd.checked_add(2 + 12 * i)?;
        // Tag 0x0112, type SHORT, count 1.
        if u16_at(entry)? == 0x0112 {
            if u16_at(entry + 2)? != 3 || u32_at(entry + 4)? != 1 {
                return None;
            }
            let value = u16_at(entry + 8)?;
            return (2..=8).contains(&value).then_some(value);
        }
    }
    None
}

/// An APP1 segment whose Exif holds one IFD with one entry: the orientation.
fn orientation_app1(value: u16) -> Vec<u8> {
    let mut out = vec![0xff, 0xe1, 0, 34];
    out.extend_from_slice(b"Exif\0\0MM\0*\0\0\0\x08");
    out.extend_from_slice(&[0, 1, 0x01, 0x12, 0, 3, 0, 0, 0, 1]);
    out.extend_from_slice(&value.to_be_bytes());
    out.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
    out
}

fn rebuild_gif(b: &[u8], parts: &[Part]) -> Vec<u8> {
    let mut out = Vec::new();
    for part in parts {
        let block = &b[part.range.clone()];
        match part.key {
            [0x21, 0xf9, ..] => {
                // Only a graphic control extension's standard four bytes;
                // more sub-blocks could carry anything.
                if block.len() >= 7 && block[2] == 4 {
                    out.extend_from_slice(&block[..7]);
                    out.push(0);
                }
            }
            [0x21, ..] => {}
            _ => out.extend_from_slice(block),
        }
    }
    out
}

fn rebuild_webp(b: &[u8], parts: &[Part]) -> Vec<u8> {
    let mut body = Vec::new();
    for part in parts {
        let chunk = &b[part.range.clone()];
        match &part.key {
            b"VP8X" => {
                // Keep the ICC profile and alpha flags; clear the Exif, XMP
                // and reserved bits, and drop bytes past the ten defined.
                body.extend_from_slice(b"VP8X\x0a\0\0\0");
                body.extend_from_slice(&[chunk[8] & 0x30, 0, 0, 0]);
                body.extend_from_slice(&chunk[12..18]);
            }
            b"ICCP" | b"ALPH" | b"VP8 " | b"VP8L" => {
                body.extend_from_slice(chunk);
                if chunk.len() % 2 == 1 {
                    body.push(0);
                }
            }
            _ => {}
        }
    }
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&((body.len() + 4) as u32).to_le_bytes());
    out.extend_from_slice(b"WEBP");
    out.extend(body);
    out
}

/// Whether `name` has the form `<64 lowercase hex>.<png|jpg|gif|webp>`, the
/// only name an uploaded file is written under.
pub fn is_file_name(name: &str) -> bool {
    match name.split_once('.') {
        Some((hash, ext)) => is_sha256_hex(hash) && matches!(ext, "png" | "jpg" | "gif" | "webp"),
        None => false,
    }
}

/// Refuses a symbolic link or anything other than a folder at `path`, and
/// reports whether a folder is there.
fn folder_there(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() => {
            Err(format!("{}: is a symbolic link; refusing", path.display()))
        }
        Ok(m) if m.is_dir() => Ok(true),
        Ok(_) => Err(format!("{}: not a folder; refusing", path.display())),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Writes each `(name, bytes)` as `data/files/<name>` inside the site folder
/// `site_dir`, and returns how many files it wrote.
///
/// Every check runs before anything is written. A name must have the form
/// `<sha256>.<ext>`, the bytes must hash to it, and their first bytes must
/// name the same type as the extension. `data` and `data/files` must each be
/// a real folder or missing. An existing entry with the same name must be a
/// regular file holding the same bytes, and it is then left as it is. Any
/// other case refuses the whole set and writes nothing.
///
/// Each file is written to a new temporary file in `data/files/`, and the
/// renames into place run only after every temporary file is complete.
pub fn write_files(site_dir: &Path, files: &[(String, Vec<u8>)]) -> Result<usize, String> {
    let data = site_dir.join("data");
    let dir = data.join("files");
    let data_there = folder_there(&data)?;
    let dir_there = data_there && folder_there(&dir)?;
    let mut todo: Vec<(&str, &[u8])> = Vec::new();
    for (name, bytes) in files {
        if !is_file_name(name) {
            return Err(format!(
                "{}: not a file name of the form <sha256>.<ext>",
                quoted(name)
            ));
        }
        let (hash, ext) = name.split_once('.').unwrap_or_default();
        if sha256_hex(bytes) != hash {
            return Err(format!(
                "{}: the bytes do not hash to the name",
                quoted(name)
            ));
        }
        let kind = image_kind(bytes).map_err(|e| format!("{}: {e}", quoted(name)))?;
        if kind.extension() != ext {
            return Err(format!(
                "{}: the bytes are {}, not .{ext}",
                quoted(name),
                kind.extension()
            ));
        }
        if todo.iter().any(|(n, _)| n == name) {
            continue;
        }
        if dir_there {
            let path = dir.join(name);
            match fs::symlink_metadata(&path) {
                Ok(m) if m.file_type().is_file() => {
                    let held = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                    if held == *bytes {
                        continue;
                    }
                    return Err(format!(
                        "{}: exists with other bytes; refusing",
                        path.display()
                    ));
                }
                Ok(_) => {
                    return Err(format!(
                        "{}: exists and is not a regular file; refusing",
                        path.display()
                    ));
                }
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => return Err(format!("{}: {e}", path.display())),
            }
        }
        todo.push((name, bytes));
    }
    if todo.is_empty() {
        return Ok(0);
    }
    for (there, folder) in [(data_there, &data), (dir_there, &dir)] {
        if !there {
            fs::create_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        }
    }
    let mut staged: Vec<(PathBuf, PathBuf)> = Vec::new();
    let stage = |name: &str, bytes: &[u8], staged: &mut Vec<(PathBuf, PathBuf)>| {
        let tmp = dir.join(format!(".{name}.tmp"));
        if let Ok(m) = fs::symlink_metadata(&tmp)
            && m.file_type().is_file()
        {
            // Left by a run that stopped before its rename.
            let _ = fs::remove_file(&tmp);
        }
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(|e| format!("{}: {e}", tmp.display()))?;
        staged.push((tmp.clone(), dir.join(name)));
        f.write_all(bytes)
            .and_then(|_| f.sync_all())
            .map_err(|e| format!("{}: {e}", tmp.display()))
    };
    for (name, bytes) in &todo {
        if let Err(e) = stage(name, bytes, &mut staged) {
            for (tmp, _) in &staged {
                let _ = fs::remove_file(tmp);
            }
            return Err(e);
        }
    }
    for (tmp, path) in &staged {
        fs::rename(tmp, path).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(staged.len())
}

/// How many leading bytes [`file_kind`] needs to tell every kind apart.
pub const HEAD: usize = 16;

/// Recognizes a PDF, MP3, MP4 or WAV file from its first bytes alone:
/// `%PDF-`; an ID3 tag or an MPEG audio layer III frame header; an ISO base
/// media `ftyp` box; or a RIFF header whose form type is `WAVE`. A file with
/// the signature of PNG, JPEG, GIF or WebP is refused first, so an image
/// reaches a site only through an `image` field and its checks.
pub fn file_kind(head: &[u8]) -> Result<FileType, String> {
    if image_kind(head).is_ok() {
        return Err(
            "file begins with an image signature; an image arrives only through an image field"
                .to_string(),
        );
    }
    if head.starts_with(b"%PDF-") {
        Ok(FileType::Pdf)
    } else if head.starts_with(b"ID3")
        || (head.len() >= 2 && head[0] == 0xff && head[1] & 0xe0 == 0xe0 && (head[1] >> 1) & 3 == 1)
    {
        Ok(FileType::Mp3)
    } else if head.len() >= 8 && &head[4..8] == b"ftyp" {
        Ok(FileType::Mp4)
    } else if head.len() >= 12 && head.starts_with(b"RIFF") && &head[8..12] == b"WAVE" {
        Ok(FileType::Wav)
    } else {
        Err("file does not begin with the signature of PDF, MP3, MP4 or WAV".to_string())
    }
}

/// [`file_kind`], accepted only when the kind is one of `types`.
pub fn check_file_kind(head: &[u8], types: &[FileType]) -> Result<FileType, String> {
    let kind = file_kind(head)?;
    if types.contains(&kind) {
        Ok(kind)
    } else {
        let list: Vec<&str> = types.iter().map(|t| t.name()).collect();
        Err(format!(
            "file is {}, which the field does not take ({})",
            kind.name(),
            list.join(", ")
        ))
    }
}

/// What a streaming hash saw: the SHA-256 in hex, the length, and up to
/// [`HEAD`] leading bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hashed {
    pub sha256: String,
    pub len: u64,
    pub head: Vec<u8>,
}

/// Hashes everything `r` gives, 64 KiB at a time, copying each piece to
/// `out` when one is given, and stops with an error past `cap` bytes. It
/// never holds more than one piece of the input in memory.
pub fn hash_stream(
    mut r: impl Read,
    mut out: Option<&mut dyn Write>,
    cap: u64,
) -> Result<Hashed, String> {
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut len = 0u64;
    let mut head = Vec::with_capacity(HEAD);
    loop {
        let n = match r.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.to_string()),
        };
        len += n as u64;
        if len > cap {
            return Err(format!("larger than {cap} bytes"));
        }
        let take = (HEAD - head.len()).min(n);
        head.extend_from_slice(&buf[..take]);
        h.update(&buf[..n]);
        if let Some(w) = out.as_mut() {
            w.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        }
    }
    Ok(Hashed {
        sha256: hex(&h.finish()),
        len,
        head,
    })
}

/// The extensions an image is written with.
pub const IMAGE_EXTENSIONS: [&str; 4] = ["png", "jpg", "gif", "webp"];

/// Opens `path` for reading only when it is a regular file and not a
/// symbolic link, both before and after the open.
pub fn open_regular(path: &Path) -> Result<fs::File, String> {
    let shown = path.display();
    let md = fs::symlink_metadata(path).map_err(|e| format!("{shown}: {e}"))?;
    if md.file_type().is_symlink() {
        return Err(format!("{shown}: is a symbolic link"));
    }
    if !md.is_file() {
        return Err(format!("{shown}: not a regular file"));
    }
    let f = fs::File::open(path).map_err(|e| format!("{shown}: {e}"))?;
    let after = f.metadata().map_err(|e| format!("{shown}: {e}"))?;
    if !after.is_file() {
        return Err(format!("{shown}: not a regular file"));
    }
    Ok(f)
}

/// Checks the file at `path` against `name`, `<sha256>.<ext>`: the content
/// must hash to the name, as computed while reading it, and pass every rule
/// for an upload of its type. An image must be one the core would have
/// written: a PNG, JPEG, GIF or WebP that cleaning leaves unchanged, named by
/// the type its signature gives. Any other file must carry the signature of
/// the kind its extension names. Nothing a store said about the file, such
/// as a size or a checksum, takes part.
pub fn verify_named(path: &Path, name: &str) -> Result<(), String> {
    let Some((hash, ext)) = name.split_once('.') else {
        return Err(format!("{}: not a name <sha256>.<ext>", quoted(name)));
    };
    if !is_sha256_hex(hash) {
        return Err(format!("{}: not a name <sha256>.<ext>", quoted(name)));
    }
    let f = open_regular(path)?;
    if IMAGE_EXTENSIONS.contains(&ext) {
        let mut bytes = Vec::new();
        f.take(crate::manifest::IMAGE_MAX_BYTES_CAP as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        if bytes.len() > crate::manifest::IMAGE_MAX_BYTES_CAP {
            return Err(format!("{name}: larger than any image field allows"));
        }
        if sha256_hex(&bytes) != hash {
            return Err(format!("{name}: its content does not hash to its name"));
        }
        let (kind, rebuilt) = rebuild_image(&bytes).map_err(|e| format!("{name}: {e}"))?;
        if kind.extension() != ext {
            return Err(format!(
                "{name}: its content is {}, not .{ext}",
                kind.extension()
            ));
        }
        if rebuilt != bytes {
            return Err(format!(
                "{name}: cleaning would change it; it holds parts beyond what an image needs to display"
            ));
        }
        return Ok(());
    }
    let Some(want) = FileType::from_name(ext) else {
        return Err(format!("{}: not a name <sha256>.<ext>", quoted(name)));
    };
    let h = hash_stream(f, None, crate::manifest::FILE_MAX_BYTES_CAP as u64)
        .map_err(|e| format!("{name}: {e}"))?;
    if h.sha256 != hash {
        return Err(format!("{name}: its content does not hash to its name"));
    }
    let kind = file_kind(&h.head).map_err(|e| format!("{name}: {e}"))?;
    if kind != want {
        return Err(format!(
            "{name}: its content is {}, not .{ext}",
            kind.name()
        ));
    }
    Ok(())
}
