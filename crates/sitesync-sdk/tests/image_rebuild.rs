//! Rebuilding each image type from its display parts.

mod images;

use images::*;
use sitesync_sdk::files::{ImageKind, check_image, rebuild_image};

/// Rebuilds a file, checks the result walks, and checks that rebuilding the
/// result changes nothing.
fn rebuilt(file: &[u8]) -> Vec<u8> {
    let (kind, out) = rebuild_image(file).unwrap();
    assert_eq!(check_image(&out), Ok(kind));
    assert_eq!(
        rebuild_image(&out).unwrap().1,
        out,
        "rebuilding twice changed the file"
    );
    out
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

// ---- JPEG ----

/// An Exif APP1 whose IFD0 holds the orientation and a GPS pointer, followed
/// by a GPS IFD with a latitude reference.
fn exif_app1(little_endian: bool, orientation: u16) -> Vec<u8> {
    let u16b = |v: u16| {
        if little_endian {
            v.to_le_bytes()
        } else {
            v.to_be_bytes()
        }
    };
    let u32b = |v: u32| {
        if little_endian {
            v.to_le_bytes()
        } else {
            v.to_be_bytes()
        }
    };
    let mut tiff = if little_endian {
        b"II*\0".to_vec()
    } else {
        b"MM\0*".to_vec()
    };
    tiff.extend_from_slice(&u32b(8));
    tiff.extend_from_slice(&u16b(2));
    // Orientation, SHORT, count 1.
    tiff.extend_from_slice(&u16b(0x0112));
    tiff.extend_from_slice(&u16b(3));
    tiff.extend_from_slice(&u32b(1));
    tiff.extend_from_slice(&u16b(orientation));
    tiff.extend_from_slice(&[0, 0]);
    // GPS IFD pointer, LONG, count 1, offset 38.
    tiff.extend_from_slice(&u16b(0x8825));
    tiff.extend_from_slice(&u16b(4));
    tiff.extend_from_slice(&u32b(1));
    tiff.extend_from_slice(&u32b(38));
    tiff.extend_from_slice(&u32b(0));
    // GPS IFD: GPSLatitudeRef "N".
    tiff.extend_from_slice(&u16b(1));
    tiff.extend_from_slice(&u16b(1));
    tiff.extend_from_slice(&u16b(2));
    tiff.extend_from_slice(&u32b(2));
    tiff.extend_from_slice(b"N\0\0\0");
    tiff.extend_from_slice(&u32b(0));
    let mut data = b"Exif\0\0".to_vec();
    data.extend(tiff);
    segment(0xe1, &data)
}

fn dqt() -> Vec<u8> {
    segment(0xdb, &[0; 65])
}

fn dht() -> Vec<u8> {
    segment(0xc4, &[0; 17])
}

fn jpeg_body() -> Vec<Vec<u8>> {
    vec![dqt(), sof(0xc0, 64, 48), dht(), scan(), EOI.to_vec()]
}

fn jpeg_with(before: Vec<Vec<u8>>) -> Vec<u8> {
    let mut segments = before;
    segments.extend(jpeg_body());
    jpeg(&segments)
}

#[test]
fn jpeg_gps_exif_is_removed_orientation_kept() {
    for little_endian in [true, false] {
        let out = rebuilt(&jpeg_with(vec![exif_app1(little_endian, 6)]));
        assert!(!contains(&out, &[0x88, 0x25]) && !contains(&out, &[0x25, 0x88]));
        assert!(!contains(&out, b"N\0\0\0"));
        // JFIF APP0 first, then an APP1 holding only orientation 6.
        let app0_end = 4 + 16;
        assert_eq!(&out[2..4], &[0xff, 0xe0]);
        let app1 = &out[app0_end..app0_end + 36];
        assert_eq!(
            app1,
            &[
                &[0xff, 0xe1, 0, 34][..],
                b"Exif\0\0MM\0*\0\0\0\x08",
                &[0, 1, 0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0, 0, 0, 0, 0],
            ]
            .concat()[..]
        );
        assert_eq!(out.iter().filter(|&&b| b == 0xe1).count(), 1);
    }
}

#[test]
fn jpeg_orientation_1_or_out_of_range_writes_no_app1() {
    for value in [1, 0, 9, 0xffff] {
        let out = rebuilt(&jpeg_with(vec![exif_app1(false, value)]));
        assert!(!contains(&out, b"Exif"), "orientation {value}");
    }
}

#[test]
fn jpeg_without_app0_gets_orientation_after_start_marker() {
    let mut file = vec![0xff, 0xd8];
    file.extend(exif_app1(true, 8));
    file.extend(jpeg_body().concat());
    let out = rebuilt(&file);
    assert_eq!(&out[2..4], &[0xff, 0xe1]);
}

#[test]
fn jpeg_exif_with_offsets_past_its_end_is_dropped_safely() {
    let mut data = b"Exif\0\0MM\0*".to_vec();
    data.extend_from_slice(&u32::MAX.to_be_bytes());
    let out = rebuilt(&jpeg_with(vec![segment(0xe1, &data)]));
    assert!(!contains(&out, b"Exif"));
    let mut data = b"Exif\0\0II*\0\x08\0\0\0".to_vec();
    data.extend_from_slice(&0xffffu16.to_le_bytes()); // entries past the end
    let out = rebuilt(&jpeg_with(vec![segment(0xe1, &data)]));
    assert!(!contains(&out, b"Exif"));
}

#[test]
fn jpeg_iptc_is_removed() {
    let iptc = segment(
        0xed,
        b"Photoshop 3.0\08BIM\x04\x04\0\0\0\0\0\x0c\x1c\x02\x5a\0\x06Boston",
    );
    let out = rebuilt(&jpeg_with(vec![iptc]));
    assert!(!contains(&out, &[0xff, 0xed]));
    assert!(!contains(&out, b"Boston"));
}

#[test]
fn jpeg_second_picture_in_app2_is_removed() {
    let mpf = segment(0xe2, b"MPF\0MM\0*\0\0\0\x08second picture");
    let mut icc = b"ICC_PROFILE\0\x01\x01".to_vec();
    icc.extend_from_slice(&[7; 20]);
    let icc = segment(0xe2, &icc);
    let out = rebuilt(&jpeg_with(vec![mpf, icc.clone()]));
    assert!(!contains(&out, b"MPF\0"));
    assert!(contains(&out, &icc));
}

#[test]
fn jpeg_comment_xmp_and_other_app_segments_are_removed() {
    let comment = segment(0xfe, b"taken at home");
    let xmp = segment(0xe1, b"http://ns.adobe.com/xap/1.0/\0<x:xmpmeta/>");
    let app15 = segment(0xef, b"private");
    let out = rebuilt(&jpeg_with(vec![comment, xmp, app15]));
    assert!(!contains(&out, b"taken at home"));
    assert!(!contains(&out, b"xmpmeta"));
    assert!(!contains(&out, b"private"));
}

#[test]
fn jpeg_display_parts_are_kept_in_order() {
    let app14 = segment(0xee, b"Adobe\0\x64\0\0\0\0\x01");
    let dri = segment(0xdd, &[0, 4]);
    let file = jpeg(&[
        app14.clone(),
        dqt(),
        sof(0xc2, 64, 48),
        dht(),
        dri.clone(),
        scan(),
        dht(),
        scan(),
        EOI.to_vec(),
    ]);
    assert_eq!(rebuilt(&file), file);
}

#[test]
fn bytes_after_jpeg_end_are_cut() {
    let file = jpeg_with(vec![]);
    let mut with_video = file.clone();
    with_video.extend_from_slice(b"\0\0\0\x18ftypmp42 a video");
    let out = rebuilt(&with_video);
    assert_eq!(out, file);
    assert!(out.ends_with(&EOI));
}

#[test]
fn jpeg_fill_bytes_before_a_marker_are_dropped() {
    let file = jpeg_with(vec![]);
    let mut filled = file.clone();
    // Fill bytes before the quantization table's marker, after APP0.
    filled.splice(20..20, [0xff, 0xff, 0xff]);
    assert_eq!(rebuilt(&filled), file);
}

// ---- PNG ----

#[test]
fn png_text_and_private_chunks_are_removed() {
    let middle = vec![
        png_chunk(b"tEXt", b"Comment\0taken at home"),
        png_chunk(b"tIME", &[7, 234, 12, 16, 9, 0, 0]),
        png_chunk(b"eXIf", b"MM\0*"),
        png_chunk(b"prVt", b"private"),
        png_chunk(b"iTXt", b"XML:com.adobe.xmp\0\0\0\0\0<x/>"),
        png_chunk(b"zTXt", b"k\0\0x"),
    ];
    let out = rebuilt(&png(10, 10, &middle));
    for tag in [b"tEXt", b"tIME", b"eXIf", b"prVt", b"iTXt", b"zTXt"] {
        assert!(!contains(&out, tag), "{}", String::from_utf8_lossy(tag));
    }
    assert!(!contains(&out, b"taken at home"));
}

#[test]
fn png_display_chunks_are_kept_and_iend_is_standard() {
    let middle = vec![
        png_chunk(b"gAMA", &[0, 0, 0xb1, 0x8f]),
        png_chunk(b"sRGB", &[0]),
        png_chunk(b"PLTE", &[0, 0, 0]),
        png_chunk(b"tRNS", &[0]),
        png_chunk(b"pHYs", &[0, 0, 0x0b, 0x13, 0, 0, 0x0b, 0x13, 1]),
    ];
    let file = png(10, 10, &middle);
    let out = rebuilt(&file);
    let mut expected = file[..file.len() - 12].to_vec();
    expected.extend_from_slice(&[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82]);
    assert_eq!(out, expected);
}

#[test]
fn png_bytes_after_iend_and_data_in_iend_are_cut() {
    let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
    file.extend(ihdr(10, 10));
    file.extend(png_chunk(b"IDAT", &[0x78, 0x9c]));
    file.extend(png_chunk(b"IEND", b"hidden"));
    file.extend_from_slice(b"<script>");
    let out = rebuilt(&file);
    assert!(!contains(&out, b"hidden") && !contains(&out, b"<script>"));
    assert!(out.ends_with(&[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82]));
}

#[test]
fn png_animation_chunks_without_actl_are_removed() {
    let fctl = png_chunk(b"fcTL", &[0; 26]);
    let fdat = png_chunk(b"fdAT", &[0, 0, 0, 1, 0x78, 0x9c]);
    let out = rebuilt(&png(10, 10, &[fctl, fdat]));
    assert!(!contains(&out, b"fcTL") && !contains(&out, b"fdAT"));
}

// ---- GIF ----

#[test]
fn gif_xmp_application_extension_is_removed() {
    let xmp = [
        &[0x21, 0xff, 11][..],
        b"XMP DataXMP",
        &[3, b'a', b'b', b'c', 0],
    ]
    .concat();
    let netscape = [&[0x21, 0xff, 11][..], b"NETSCAPE2.0", &[3, 1, 0, 0, 0]].concat();
    let file = gif(
        4,
        4,
        &[xmp, netscape, graphic_control(), gif_image(0, 0, 4, 4)],
    );
    let out = rebuilt(&file);
    assert!(!contains(&out, b"XMP") && !contains(&out, b"NETSCAPE"));
    assert_eq!(out, gif(4, 4, &[graphic_control(), gif_image(0, 0, 4, 4)]));
}

#[test]
fn gif_comment_and_plain_text_extensions_are_removed() {
    let comment = [&[0x21, 0xfe, 13][..], b"taken at home", &[0]].concat();
    let text = [&[0x21, 0x01, 12][..], &[0; 12], &[5], b"hello", &[0]].concat();
    let out = rebuilt(&gif(4, 4, &[comment, text, gif_image(0, 0, 4, 4)]));
    assert_eq!(out, gif(4, 4, &[gif_image(0, 0, 4, 4)]));
}

#[test]
fn gif_graphic_control_with_extra_sub_blocks_is_cut_to_four_bytes() {
    let padded = [&[0x21, 0xf9, 4, 0, 0, 0, 0][..], &[6], b"hidden", &[0]].concat();
    let out = rebuilt(&gif(4, 4, &[padded, gif_image(0, 0, 4, 4)]));
    assert_eq!(out, gif(4, 4, &[graphic_control(), gif_image(0, 0, 4, 4)]));
    // A graphic control extension of another size is dropped.
    let odd = vec![0x21, 0xf9, 2, 0, 0, 0];
    let out = rebuilt(&gif(4, 4, &[odd, gif_image(0, 0, 4, 4)]));
    assert_eq!(out, gif(4, 4, &[gif_image(0, 0, 4, 4)]));
}

#[test]
fn bytes_after_gif_trailer_are_cut() {
    let file = gif(4, 4, &[gif_image(0, 0, 4, 4)]);
    let mut longer = file.clone();
    longer.extend_from_slice(b"<html>");
    assert_eq!(rebuilt(&longer), file);
}

// ---- WebP ----

#[test]
fn webp_exif_chunk_is_removed_and_size_rewritten() {
    // VP8X with the ICC, alpha, Exif and XMP flags set.
    let file = webp(&[
        vp8x(0x20 | 0x10 | 0x08 | 0x04, 640, 480),
        riff_chunk(b"ICCP", &[1, 2, 3]),
        riff_chunk(b"ALPH", &[0, 9]),
        vp8(640, 480),
        riff_chunk(b"EXIF", b"MM\0*GPS"),
        riff_chunk(b"XMP ", b"<x:xmpmeta/>"),
    ]);
    let out = rebuilt(&file);
    assert!(!contains(&out, b"EXIF") && !contains(&out, b"XMP "));
    assert_eq!(
        u32::from_le_bytes(out[4..8].try_into().unwrap()) as usize,
        out.len() - 8
    );
    assert_eq!(out[20], 0x30, "VP8X keeps only the ICC and alpha flags");
    let expected = webp(&[
        vp8x(0x30, 640, 480),
        riff_chunk(b"ICCP", &[1, 2, 3]),
        riff_chunk(b"ALPH", &[0, 9]),
        vp8(640, 480),
    ]);
    assert_eq!(out, expected);
}

#[test]
fn webp_unknown_chunks_and_bytes_after_riff_size_are_cut() {
    let file = webp(&[vp8l(16, 16), riff_chunk(b"prVt", b"private")]);
    let mut longer = file.clone();
    longer.extend_from_slice(b"<script>");
    assert_eq!(rebuilt(&longer), webp(&[vp8l(16, 16)]));
}

#[test]
fn webp_vp8x_longer_than_ten_bytes_is_cut_to_ten() {
    let mut data = vec![0x08, 0xaa, 0xbb, 0xcc];
    data.extend_from_slice(&15u32.to_le_bytes()[..3]);
    data.extend_from_slice(&15u32.to_le_bytes()[..3]);
    data.extend_from_slice(b"hidden");
    let file = webp(&[riff_chunk(b"VP8X", &data), vp8l(16, 16)]);
    assert_eq!(rebuilt(&file), webp(&[vp8x(0, 16, 16), vp8l(16, 16)]));
}

#[test]
fn rebuilt_files_keep_their_type() {
    assert_eq!(rebuild_image(&png(1, 1, &[])).unwrap().0, ImageKind::Png);
    assert_eq!(
        rebuild_image(&jpeg_with(vec![])).unwrap().0,
        ImageKind::Jpeg
    );
    assert_eq!(
        rebuild_image(&gif(1, 1, &[gif_image(0, 0, 1, 1)]))
            .unwrap()
            .0,
        ImageKind::Gif
    );
    assert_eq!(
        rebuild_image(&webp(&[vp8l(1, 1)])).unwrap().0,
        ImageKind::Webp
    );
}

#[test]
fn rebuilding_refuses_what_the_walk_refuses() {
    assert!(rebuild_image(b"<svg/>").is_err());
    let mut cut = png(10, 10, &[]);
    cut.truncate(cut.len() - 12);
    assert!(rebuild_image(&cut).is_err());
}
