//! Small hand-built images for the image tests. Each test file uses only some
//! of the builders.
#![allow(dead_code)]

pub fn png_chunk(tag: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = (data.len() as u32).to_be_bytes().to_vec();
    out.extend_from_slice(tag);
    out.extend_from_slice(data);
    out.extend_from_slice(&[0, 0, 0, 0]); // CRC, not checked by the walk
    out
}

pub fn ihdr(width: u32, height: u32) -> Vec<u8> {
    let mut data = width.to_be_bytes().to_vec();
    data.extend_from_slice(&height.to_be_bytes());
    data.extend_from_slice(&[8, 6, 0, 0, 0]);
    png_chunk(b"IHDR", &data)
}

pub fn png(width: u32, height: u32, middle: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    out.extend(ihdr(width, height));
    for chunk in middle {
        out.extend_from_slice(chunk);
    }
    out.extend(png_chunk(b"IDAT", &[0x78, 0x9c]));
    out.extend(png_chunk(b"IEND", &[]));
    out
}

pub fn segment(code: u8, data: &[u8]) -> Vec<u8> {
    let mut out = vec![0xff, code];
    out.extend_from_slice(&((data.len() + 2) as u16).to_be_bytes());
    out.extend_from_slice(data);
    out
}

pub fn sof(code: u8, width: u16, height: u16) -> Vec<u8> {
    let mut data = vec![8];
    data.extend_from_slice(&height.to_be_bytes());
    data.extend_from_slice(&width.to_be_bytes());
    data.extend_from_slice(&[1, 1, 0x11, 0]);
    segment(code, &data)
}

pub fn jpeg(segments: &[Vec<u8>]) -> Vec<u8> {
    let mut out = vec![0xff, 0xd8];
    out.extend(segment(0xe0, b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0"));
    for s in segments {
        out.extend_from_slice(s);
    }
    out
}

pub fn scan() -> Vec<u8> {
    let mut out = segment(0xda, &[1, 1, 0, 0, 0x3f, 0]);
    // Scan data with a stuffed 0xFF 0x00 and a restart marker inside it.
    out.extend_from_slice(&[0x12, 0xff, 0x00, 0x34, 0xff, 0xd0, 0x56]);
    out
}

pub fn gif_image(left: u16, top: u16, width: u16, height: u16) -> Vec<u8> {
    let mut out = vec![0x2c];
    for v in [left, top, width, height] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.push(0); // no local colour table
    out.extend_from_slice(&[2, 2, 0x4c, 0x01, 0]); // LZW size, one sub-block, end
    out
}

pub fn gif(width: u16, height: u16, blocks: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"GIF89a".to_vec();
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(&[0x80, 0, 0]); // a global colour table of 2 entries
    out.extend_from_slice(&[0, 0, 0, 255, 255, 255]);
    for b in blocks {
        out.extend_from_slice(b);
    }
    out.push(0x3b);
    out
}

pub fn graphic_control() -> Vec<u8> {
    vec![0x21, 0xf9, 4, 0, 0, 0, 0, 0]
}

pub fn riff_chunk(tag: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = tag.to_vec();
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
    if data.len() % 2 == 1 {
        out.push(0);
    }
    out
}

pub fn webp(chunks: &[Vec<u8>]) -> Vec<u8> {
    let body: Vec<u8> = chunks.concat();
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&((body.len() + 4) as u32).to_le_bytes());
    out.extend_from_slice(b"WEBP");
    out.extend(body);
    out
}

pub fn vp8(width: u16, height: u16) -> Vec<u8> {
    let mut data = vec![0x10, 0x02, 0x00, 0x9d, 0x01, 0x2a];
    data.extend_from_slice(&width.to_le_bytes());
    data.extend_from_slice(&height.to_le_bytes());
    data.extend_from_slice(&[0; 7]); // odd length, so the chunk is padded
    riff_chunk(b"VP8 ", &data)
}

pub fn vp8l(width: u32, height: u32) -> Vec<u8> {
    let bits = (width - 1) | (height - 1) << 14;
    let mut data = vec![0x2f];
    data.extend_from_slice(&bits.to_le_bytes());
    riff_chunk(b"VP8L", &data)
}

pub fn vp8x(flags: u8, width: u32, height: u32) -> Vec<u8> {
    let mut data = vec![flags, 0, 0, 0];
    data.extend_from_slice(&(width - 1).to_le_bytes()[..3]);
    data.extend_from_slice(&(height - 1).to_le_bytes()[..3]);
    riff_chunk(b"VP8X", &data)
}

pub const EOI: [u8; 2] = [0xff, 0xd9];
