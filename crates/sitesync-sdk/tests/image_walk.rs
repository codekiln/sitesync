//! Walking each image type to its end, with caps on every header and frame.

use sitesync_sdk::files::{ImageKind, MAX_PARTS, check_image};

// ---- PNG ----

fn png_chunk(tag: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = (data.len() as u32).to_be_bytes().to_vec();
    out.extend_from_slice(tag);
    out.extend_from_slice(data);
    out.extend_from_slice(&[0, 0, 0, 0]); // CRC, not checked by the walk
    out
}

fn ihdr(width: u32, height: u32) -> Vec<u8> {
    let mut data = width.to_be_bytes().to_vec();
    data.extend_from_slice(&height.to_be_bytes());
    data.extend_from_slice(&[8, 6, 0, 0, 0]);
    png_chunk(b"IHDR", &data)
}

fn png(width: u32, height: u32, middle: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    out.extend(ihdr(width, height));
    for chunk in middle {
        out.extend_from_slice(chunk);
    }
    out.extend(png_chunk(b"IDAT", &[0x78, 0x9c]));
    out.extend(png_chunk(b"IEND", &[]));
    out
}

#[test]
fn still_png_is_accepted() {
    assert_eq!(check_image(&png(640, 480, &[])), Ok(ImageKind::Png));
}

#[test]
fn png_with_bytes_after_iend_is_accepted_for_rebuilding() {
    let mut file = png(10, 10, &[]);
    file.extend_from_slice(b"trailing video");
    assert_eq!(check_image(&file), Ok(ImageKind::Png));
}

#[test]
fn png_declaring_huge_dimensions_is_refused() {
    let file = png(100_000, 100_000, &[]);
    assert!(file.len() < 2048);
    let err = check_image(&file).unwrap_err();
    assert!(err.contains("100000 by 100000"), "{err}");
}

#[test]
fn png_within_each_side_but_over_the_pixel_cap_is_refused() {
    let err = check_image(&png(8_192, 8_192, &[])).unwrap_err();
    assert!(err.contains("more than 25000000 pixels"), "{err}");
    assert!(check_image(&png(5_000, 5_000, &[])).is_ok());
}

#[test]
fn png_with_zero_width_is_refused() {
    assert!(check_image(&png(0, 10, &[])).is_err());
}

#[test]
fn animated_png_is_refused() {
    let actl = png_chunk(b"acTL", &[0, 0, 0, 2, 0, 0, 0, 0]);
    let err = check_image(&png(10, 10, &[actl])).unwrap_err();
    assert!(err.contains("animated"), "{err}");
}

#[test]
fn png_chunk_length_past_end_is_refused() {
    let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
    file.extend(ihdr(10, 10));
    file.extend_from_slice(&1_000u32.to_be_bytes());
    file.extend_from_slice(b"IDAT\x78\x9c");
    let err = check_image(&file).unwrap_err();
    assert!(err.contains("past the end"), "{err}");
}

#[test]
fn png_without_iend_is_refused() {
    let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
    file.extend(ihdr(10, 10));
    file.extend(png_chunk(b"IDAT", &[0x78, 0x9c]));
    assert!(check_image(&file).is_err());
}

#[test]
fn png_not_beginning_with_ihdr_is_refused() {
    let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
    file.extend(png_chunk(b"tEXt", b"a\0b"));
    file.extend(ihdr(10, 10));
    file.extend(png_chunk(b"IEND", &[]));
    assert!(check_image(&file).is_err());
}

#[test]
fn chunk_flood_is_refused() {
    let flood: Vec<Vec<u8>> = (0..MAX_PARTS).map(|_| png_chunk(b"tEXt", &[])).collect();
    let err = check_image(&png(10, 10, &flood)).unwrap_err();
    assert!(err.contains("more than 10000 parts"), "{err}");
    // Exactly the cap is allowed: IHDR, IDAT and IEND plus the filler.
    let filler: Vec<Vec<u8>> = (0..MAX_PARTS - 3)
        .map(|_| png_chunk(b"tEXt", &[]))
        .collect();
    assert!(check_image(&png(10, 10, &filler)).is_ok());
}

// ---- JPEG ----

fn segment(code: u8, data: &[u8]) -> Vec<u8> {
    let mut out = vec![0xff, code];
    out.extend_from_slice(&((data.len() + 2) as u16).to_be_bytes());
    out.extend_from_slice(data);
    out
}

fn sof(code: u8, width: u16, height: u16) -> Vec<u8> {
    let mut data = vec![8];
    data.extend_from_slice(&height.to_be_bytes());
    data.extend_from_slice(&width.to_be_bytes());
    data.extend_from_slice(&[1, 1, 0x11, 0]);
    segment(code, &data)
}

fn jpeg(segments: &[Vec<u8>]) -> Vec<u8> {
    let mut out = vec![0xff, 0xd8];
    out.extend(segment(0xe0, b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0"));
    for s in segments {
        out.extend_from_slice(s);
    }
    out
}

fn scan() -> Vec<u8> {
    let mut out = segment(0xda, &[1, 1, 0, 0, 0x3f, 0]);
    // Scan data with a stuffed 0xFF 0x00 and a restart marker inside it.
    out.extend_from_slice(&[0x12, 0xff, 0x00, 0x34, 0xff, 0xd0, 0x56]);
    out
}

const EOI: [u8; 2] = [0xff, 0xd9];

#[test]
fn still_jpeg_is_accepted() {
    let file = jpeg(&[sof(0xc0, 640, 480), scan(), EOI.to_vec()]);
    assert_eq!(check_image(&file), Ok(ImageKind::Jpeg));
}

#[test]
fn progressive_jpeg_with_two_scans_is_accepted() {
    let file = jpeg(&[sof(0xc2, 64, 64), scan(), scan(), EOI.to_vec()]);
    assert_eq!(check_image(&file), Ok(ImageKind::Jpeg));
}

#[test]
fn jpeg_with_zero_height_is_refused() {
    let file = jpeg(&[sof(0xc0, 640, 0), scan(), EOI.to_vec()]);
    let err = check_image(&file).unwrap_err();
    assert!(err.contains("height of 0"), "{err}");
}

#[test]
fn jpeg_with_two_start_of_frame_markers_is_refused() {
    let file = jpeg(&[
        sof(0xc0, 16, 16),
        sof(0xc2, 8_000, 8_000),
        scan(),
        EOI.to_vec(),
    ]);
    let err = check_image(&file).unwrap_err();
    assert!(err.contains("more than one start-of-frame"), "{err}");
}

#[test]
fn jpeg_declaring_huge_dimensions_is_refused() {
    let file = jpeg(&[sof(0xc0, 65_535, 65_535), scan(), EOI.to_vec()]);
    assert!(check_image(&file).is_err());
}

#[test]
fn jpeg_lossless_or_arithmetic_frame_is_refused() {
    for code in [0xc3, 0xc9] {
        let file = jpeg(&[sof(code, 16, 16), scan(), EOI.to_vec()]);
        assert!(check_image(&file).is_err(), "{code:#x}");
    }
}

#[test]
fn jpeg_with_dnl_marker_is_refused() {
    let file = jpeg(&[
        sof(0xc0, 16, 16),
        scan(),
        segment(0xdc, &[0, 16]),
        EOI.to_vec(),
    ]);
    assert!(check_image(&file).is_err());
}

#[test]
fn jpeg_without_end_marker_is_refused() {
    assert!(check_image(&jpeg(&[sof(0xc0, 16, 16), scan()])).is_err());
}

#[test]
fn jpeg_segment_length_past_end_is_refused() {
    let mut file = jpeg(&[]);
    file.extend_from_slice(&[0xff, 0xe1, 0x40, 0x00, b'E', b'x']);
    assert!(check_image(&file).is_err());
}

#[test]
fn jpeg_scan_before_frame_is_refused() {
    assert!(check_image(&jpeg(&[scan(), sof(0xc0, 16, 16), EOI.to_vec()])).is_err());
}

#[test]
fn jpeg_segment_flood_is_refused() {
    let mut segments: Vec<Vec<u8>> = (0..MAX_PARTS).map(|_| segment(0xfe, &[])).collect();
    segments.push(sof(0xc0, 16, 16));
    segments.push(scan());
    segments.push(EOI.to_vec());
    assert!(check_image(&jpeg(&segments)).is_err());
}

// ---- GIF ----

fn gif_image(left: u16, top: u16, width: u16, height: u16) -> Vec<u8> {
    let mut out = vec![0x2c];
    for v in [left, top, width, height] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.push(0); // no local colour table
    out.extend_from_slice(&[2, 2, 0x4c, 0x01, 0]); // LZW size, one sub-block, end
    out
}

fn gif(width: u16, height: u16, blocks: &[Vec<u8>]) -> Vec<u8> {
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

fn graphic_control() -> Vec<u8> {
    vec![0x21, 0xf9, 4, 0, 0, 0, 0, 0]
}

#[test]
fn still_gif_is_accepted() {
    let file = gif(4, 4, &[graphic_control(), gif_image(0, 0, 4, 4)]);
    assert_eq!(check_image(&file), Ok(ImageKind::Gif));
}

#[test]
fn gif_with_xmp_extension_is_accepted_for_rebuilding() {
    let xmp = [
        &[0x21, 0xff, 11][..],
        b"XMP DataXMP",
        &[3, b'a', b'b', b'c', 0],
    ]
    .concat();
    let file = gif(4, 4, &[xmp, gif_image(0, 0, 4, 4)]);
    assert_eq!(check_image(&file), Ok(ImageKind::Gif));
}

#[test]
fn gif_frame_larger_than_its_screen_is_refused() {
    let file = gif(1, 1, &[gif_image(0, 0, 65_535, 65_535)]);
    assert!(check_image(&file).is_err());
    let file = gif(4, 4, &[gif_image(2, 0, 4, 4)]);
    let err = check_image(&file).unwrap_err();
    assert!(err.contains("outside its 4 by 4 screen"), "{err}");
}

#[test]
fn gif_screen_declaring_huge_dimensions_is_refused() {
    assert!(check_image(&gif(65_535, 65_535, &[gif_image(0, 0, 4, 4)])).is_err());
}

#[test]
fn animated_gif_is_refused() {
    let file = gif(4, 4, &[gif_image(0, 0, 4, 4), gif_image(0, 0, 4, 4)]);
    let err = check_image(&file).unwrap_err();
    assert!(err.contains("animated"), "{err}");
}

#[test]
fn gif_without_trailer_is_refused() {
    let mut file = gif(4, 4, &[gif_image(0, 0, 4, 4)]);
    file.pop();
    assert!(check_image(&file).is_err());
}

#[test]
fn gif_with_unknown_block_is_refused() {
    assert!(check_image(&gif(4, 4, &[vec![0x99], gif_image(0, 0, 4, 4)])).is_err());
}

#[test]
fn gif_extension_flood_is_refused() {
    let mut blocks: Vec<Vec<u8>> = (0..MAX_PARTS).map(|_| vec![0x21, 0xfe, 0]).collect();
    blocks.push(gif_image(0, 0, 4, 4));
    assert!(check_image(&gif(4, 4, &blocks)).is_err());
}

// ---- WebP ----

fn riff_chunk(tag: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = tag.to_vec();
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
    if data.len() % 2 == 1 {
        out.push(0);
    }
    out
}

fn webp(chunks: &[Vec<u8>]) -> Vec<u8> {
    let body: Vec<u8> = chunks.concat();
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&((body.len() + 4) as u32).to_le_bytes());
    out.extend_from_slice(b"WEBP");
    out.extend(body);
    out
}

fn vp8(width: u16, height: u16) -> Vec<u8> {
    let mut data = vec![0x10, 0x02, 0x00, 0x9d, 0x01, 0x2a];
    data.extend_from_slice(&width.to_le_bytes());
    data.extend_from_slice(&height.to_le_bytes());
    data.extend_from_slice(&[0; 7]); // odd length, so the chunk is padded
    riff_chunk(b"VP8 ", &data)
}

fn vp8l(width: u32, height: u32) -> Vec<u8> {
    let bits = (width - 1) | (height - 1) << 14;
    let mut data = vec![0x2f];
    data.extend_from_slice(&bits.to_le_bytes());
    riff_chunk(b"VP8L", &data)
}

fn vp8x(flags: u8, width: u32, height: u32) -> Vec<u8> {
    let mut data = vec![flags, 0, 0, 0];
    data.extend_from_slice(&(width - 1).to_le_bytes()[..3]);
    data.extend_from_slice(&(height - 1).to_le_bytes()[..3]);
    riff_chunk(b"VP8X", &data)
}

#[test]
fn simple_webp_is_accepted() {
    assert_eq!(check_image(&webp(&[vp8(640, 480)])), Ok(ImageKind::Webp));
    assert_eq!(check_image(&webp(&[vp8l(640, 480)])), Ok(ImageKind::Webp));
}

#[test]
fn extended_webp_with_exif_is_accepted_for_rebuilding() {
    let file = webp(&[
        vp8x(0x08, 64, 32),
        vp8l(64, 32),
        riff_chunk(b"EXIF", b"Exif\0\0"),
    ]);
    assert_eq!(check_image(&file), Ok(ImageKind::Webp));
}

#[test]
fn webp_with_bytes_after_riff_size_is_accepted_for_rebuilding() {
    let mut file = webp(&[vp8(16, 16)]);
    file.extend_from_slice(b"trailing");
    assert_eq!(check_image(&file), Ok(ImageKind::Webp));
}

#[test]
fn webp_frame_larger_than_its_canvas_is_refused() {
    let file = webp(&[vp8x(0, 1, 1), vp8l(8_000, 3_000)]);
    let err = check_image(&file).unwrap_err();
    assert!(err.contains("does not match its 1 by 1 canvas"), "{err}");
}

#[test]
fn webp_canvas_declaring_huge_dimensions_is_refused() {
    assert!(check_image(&webp(&[vp8x(0, 16_000_000, 16_000_000), vp8l(16, 16)])).is_err());
}

#[test]
fn webp_bitstream_declaring_huge_dimensions_is_refused() {
    assert!(check_image(&webp(&[vp8(16_383, 16_383)])).is_err());
}

#[test]
fn animated_webp_is_refused() {
    let file = webp(&[vp8x(0x02, 16, 16), riff_chunk(b"ANIM", &[0; 6])]);
    assert!(check_image(&file).unwrap_err().contains("animated"));
    let file = webp(&[vp8x(0, 16, 16), riff_chunk(b"ANMF", &[0; 16]), vp8l(16, 16)]);
    assert!(check_image(&file).unwrap_err().contains("animated"));
}

#[test]
fn webp_with_riff_size_past_end_is_refused() {
    let mut file = webp(&[vp8(16, 16)]);
    file.truncate(file.len() - 4);
    assert!(check_image(&file).is_err());
}

#[test]
fn webp_chunk_length_past_riff_size_is_refused() {
    let mut file = webp(&[vp8l(16, 16)]);
    file[16] = 0xff; // the VP8L chunk's length
    assert!(check_image(&file).is_err());
}

#[test]
fn webp_with_two_bitstreams_is_refused() {
    assert!(check_image(&webp(&[vp8x(0, 16, 16), vp8l(16, 16), vp8l(16, 16)])).is_err());
}

#[test]
fn webp_without_bitstream_is_refused() {
    assert!(check_image(&webp(&[vp8x(0, 16, 16)])).is_err());
}

#[test]
fn webp_chunk_flood_is_refused() {
    let mut chunks = vec![vp8x(0, 16, 16), vp8l(16, 16)];
    chunks.extend((0..MAX_PARTS).map(|_| riff_chunk(b"XTRA", &[])));
    assert!(check_image(&webp(&chunks)).is_err());
}
