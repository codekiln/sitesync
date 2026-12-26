//! A manifest's `media` key and `file` field, and the checks on a file's
//! leading signature and hash. Each test name says what a manifest or a
//! file tries and what must happen.

use sitesync_sdk::files::{self, check_file_kind, file_kind, hash_stream, verify_named};
use sitesync_sdk::json;
use sitesync_sdk::manifest::{
    self, FILE_MAX_BYTES_CAP, FILE_MAX_BYTES_DEFAULT, FileType, Manifest, Type,
};
use std::fs;
use std::path::PathBuf;

/// A manifest with a `sheets` collection holding `field`, `media` when
/// given, and `pages` as the access the `pages` copy gets.
fn sheets(media: &str, field: &str, pages: &str) -> String {
    format!(
        r#"{{
  "site": "recipes",
  "copies": ["claude", "pages"],
  {media}
  "collections": {{
    "sheets": {{"kind": "append", "reach": "git",
                "fields": {{"title": {{"type": "text"}}, "sheet": {field}}},
                "on": {{"claude": "write", "pages": {pages}}}}}
  }}
}}"#
    )
}

const MEDIA: &str = r#""media": {"store": "photos"},"#;
const PDF_FIELD: &str = r#"{"type": "file", "types": ["pdf"]}"#;
const NONE: &str = r#"{"none": true, "reason": "Pages has no store."}"#;

fn parse(text: &str) -> Result<Manifest, Vec<String>> {
    manifest::parse(&json::parse(text, json::LIMITS).unwrap())
}

fn refused(text: &str) -> String {
    match parse(text) {
        Ok(_) => panic!("accepted: {text}"),
        Err(e) => e.join("\n"),
    }
}

#[test]
fn declared_store_and_file_field_are_accepted() {
    let m = parse(&sheets(MEDIA, PDF_FIELD, NONE)).unwrap();
    assert_eq!(m.media.as_ref().unwrap().store, "photos");
    match &m.collections["sheets"].fields[0].1.ty {
        Type::File { types, max_bytes } => {
            assert_eq!(types, &[FileType::Pdf]);
            assert_eq!(*max_bytes, FILE_MAX_BYTES_DEFAULT);
        }
        t => panic!("{t:?}"),
    }
}

#[test]
fn manifest_without_media_reads_as_before() {
    let text = sheets("", r#"{"type": "image"}"#, NONE);
    assert!(parse(&text).unwrap().media.is_none());
}

#[test]
fn media_with_a_bucket_key_is_refused() {
    let e = refused(&sheets(
        r#""media": {"store": "photos", "bucket": "example-recipes-media"},"#,
        PDF_FIELD,
        NONE,
    ));
    assert!(e.contains("unknown key \"bucket\""), "{e}");
}

#[test]
fn media_store_that_breaks_the_name_rule_is_refused() {
    for store in ["../photos", "Photos", "", "a b"] {
        let e = refused(&sheets(
            &format!(r#""media": {{"store": "{store}"}},"#),
            PDF_FIELD,
            NONE,
        ));
        assert!(e.contains("media.store"), "{store}: {e}");
    }
}

#[test]
fn file_field_without_media_is_refused() {
    let e = refused(&sheets("", PDF_FIELD, NONE));
    assert!(e.contains("a file field needs media"), "{e}");
}

#[test]
fn file_type_outside_the_list_is_refused() {
    for t in ["svg", "png", "html", "PDF"] {
        let e = refused(&sheets(
            MEDIA,
            &format!(r#"{{"type": "file", "types": ["{t}"]}}"#),
            NONE,
        ));
        assert!(e.contains(&format!("{t:?}")), "{t}: {e}");
    }
    let e = refused(&sheets(MEDIA, r#"{"type": "file", "types": []}"#, NONE));
    assert!(e.contains("types"), "{e}");
    let e = refused(&sheets(MEDIA, r#"{"type": "file"}"#, NONE));
    assert!(e.contains("types"), "{e}");
}

#[test]
fn file_field_through_a_form_is_refused() {
    let e = refused(&sheets(MEDIA, PDF_FIELD, r#"{"form": "sheet"}"#));
    assert!(
        e.contains("a form cannot carry the file for file field"),
        "{e}"
    );
}

#[test]
fn file_field_in_a_host_collection_is_refused() {
    let text = sheets(MEDIA, PDF_FIELD, NONE).replace(r#""reach": "git""#, r#""reach": "host""#);
    let e = refused(&text);
    assert!(e.contains("reach \"host\""), "{e}");
}

#[test]
fn file_max_bytes_is_capped_at_1_gib() {
    let ok = sheets(
        MEDIA,
        &format!(r#"{{"type": "file", "types": ["mp4"], "max_bytes": {FILE_MAX_BYTES_CAP}}}"#),
        NONE,
    );
    assert!(parse(&ok).is_ok());
    for n in [0, FILE_MAX_BYTES_CAP + 1] {
        let e = refused(&sheets(
            MEDIA,
            &format!(r#"{{"type": "file", "types": ["mp4"], "max_bytes": {n}}}"#),
            NONE,
        ));
        assert!(e.contains("max_bytes"), "{n}: {e}");
    }
}

#[test]
fn types_on_an_image_field_is_refused() {
    let e = refused(&sheets(
        MEDIA,
        r#"{"type": "image", "types": ["pdf"]}"#,
        NONE,
    ));
    assert!(e.contains("types applies to file fields"), "{e}");
}

// ---------- signatures ----------

const PDF: &[u8] = b"%PDF-1.7\n% made-up sheet\n";
const WAV: &[u8] = b"RIFF\x24\0\0\0WAVEfmt \x10\0\0\0";
const MP4: &[u8] = b"\0\0\0\x18ftypisom\0\0\0\0";

#[test]
fn each_file_kind_is_recognized_by_its_signature() {
    assert_eq!(file_kind(PDF), Ok(FileType::Pdf));
    assert_eq!(file_kind(b"ID3\x04\0\0\0\0\0\0"), Ok(FileType::Mp3));
    assert_eq!(file_kind(&[0xff, 0xfb, 0x90, 0x00]), Ok(FileType::Mp3));
    assert_eq!(file_kind(MP4), Ok(FileType::Mp4));
    assert_eq!(file_kind(WAV), Ok(FileType::Wav));
}

#[test]
fn html_named_as_pdf_is_refused() {
    let e = check_file_kind(b"<html><script>alert(1)</script>", &[FileType::Pdf]).unwrap_err();
    assert!(e.contains("does not begin with the signature"), "{e}");
}

#[test]
fn photo_sent_to_a_file_field_is_refused() {
    for head in [
        &b"\xff\xd8\xff\xe0\0\x10JFIF"[..],
        b"\x89PNG\r\n\x1a\n\0\0\0\x0d",
        b"GIF89a\x01\0\x01\0",
        b"RIFF\x24\0\0\0WEBPVP8 ",
    ] {
        let e = file_kind(head).unwrap_err();
        assert!(e.contains("image field"), "{e}");
    }
}

#[test]
fn kind_outside_the_fields_types_is_refused() {
    let e = check_file_kind(WAV, &[FileType::Pdf, FileType::Mp3]).unwrap_err();
    assert!(e.contains("wav"), "{e}");
}

// ---------- streaming hash ----------

#[test]
fn streaming_hash_matches_known_answers() {
    // FIPS 180-2 test vectors.
    let abc = hash_stream(&b"abc"[..], None, 10).unwrap();
    assert_eq!(
        abc.sha256,
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(abc.len, 3);
    assert_eq!(abc.head, b"abc");
    let empty = hash_stream(&b""[..], None, 10).unwrap();
    assert_eq!(
        empty.sha256,
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    // One million `a`, read in pieces larger and smaller than the buffer.
    let million = vec![b'a'; 1_000_000];
    let mut copy = Vec::new();
    let h = hash_stream(&million[..], Some(&mut copy), 1_000_000).unwrap();
    assert_eq!(
        h.sha256,
        "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
    );
    assert_eq!(copy, million);
    assert_eq!(h.head.len(), files::HEAD);
}

#[test]
fn streaming_hash_stops_past_its_cap() {
    let e = hash_stream(&[0u8; 100][..], None, 99).unwrap_err();
    assert!(e.contains("larger than 99 bytes"), "{e}");
}

// ---------- a stored file checked against its name ----------

fn scratch(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("media-field")
        .join(name);
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn file_that_hashes_to_its_name_passes() {
    let d = scratch("good");
    let name = format!("{}.pdf", files::sha256_hex(PDF));
    fs::write(d.join(&name), PDF).unwrap();
    verify_named(&d.join(&name), &name).unwrap();
}

#[test]
fn same_size_other_content_fails_its_name() {
    let d = scratch("other");
    let name = format!("{}.pdf", files::sha256_hex(PDF));
    let mut other = PDF.to_vec();
    *other.last_mut().unwrap() ^= 0xff;
    fs::write(d.join(&name), &other).unwrap();
    let e = verify_named(&d.join(&name), &name).unwrap_err();
    assert!(e.contains("does not hash to its name"), "{e}");
}

#[test]
fn svg_named_as_png_fails_even_when_the_hash_matches() {
    let d = scratch("svg");
    let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>";
    let name = format!("{}.png", files::sha256_hex(svg));
    fs::write(d.join(&name), svg).unwrap();
    let e = verify_named(&d.join(&name), &name).unwrap_err();
    assert!(e.contains("PNG"), "{e}");
}

#[test]
fn pdf_named_as_wav_fails() {
    let d = scratch("pdf-as-wav");
    let name = format!("{}.wav", files::sha256_hex(PDF));
    fs::write(d.join(&name), PDF).unwrap();
    let e = verify_named(&d.join(&name), &name).unwrap_err();
    assert!(e.contains("not .wav"), "{e}");
}

#[test]
fn symlink_named_as_an_upload_fails() {
    let d = scratch("link");
    let name = format!("{}.pdf", files::sha256_hex(PDF));
    fs::write(d.join("real"), PDF).unwrap();
    std::os::unix::fs::symlink(d.join("real"), d.join(&name)).unwrap();
    let e = verify_named(&d.join(&name), &name).unwrap_err();
    assert!(e.contains("symbolic link"), "{e}");
}
