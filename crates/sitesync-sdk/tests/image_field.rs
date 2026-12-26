//! A manifest's `image` field: a file a reader uploads, kept in git under
//! `data/files/`. Each test name says what a manifest tries and what must
//! happen.

use sitesync_sdk::json;
use sitesync_sdk::manifest::{self, IMAGE_MAX_BYTES_CAP, IMAGE_MAX_BYTES_DEFAULT, Manifest, Type};

/// A manifest with one `photos` collection.
fn photos(reach: &str, field: &str, pages: &str) -> String {
    format!(
        r#"{{
  "site": "album",
  "copies": ["claude", "pages"],
  "collections": {{
    "photos": {{"kind": "append", "reach": "{reach}",
                "fields": {{"caption": {{"type": "text"}}, "photo": {field}}},
                "on": {{"claude": "write", "pages": {pages}}}}}
  }}
}}"#
    )
}

const NONE: &str = r#"{"none": true, "reason": "Pages has no store."}"#;

fn parse(text: &str) -> Result<Manifest, Vec<String>> {
    manifest::parse(&json::parse(text, json::LIMITS).unwrap())
}

fn refused(text: &str) -> String {
    match parse(text) {
        Ok(_) => panic!("the manifest should be refused: {text}"),
        Err(e) => e.join("\n"),
    }
}

fn photo_max_bytes(m: &Manifest) -> usize {
    let col = &m.collections["photos"];
    match col
        .fields
        .iter()
        .find(|(n, _)| n == "photo")
        .map(|(_, f)| &f.ty)
    {
        Some(Type::Image { max_bytes }) => *max_bytes,
        other => panic!("photo should be an image field, got {other:?}"),
    }
}

#[test]
fn image_field_without_max_bytes_gets_the_default() {
    let m = parse(&photos("git", r#"{"type": "image"}"#, NONE)).unwrap();
    assert_eq!(photo_max_bytes(&m), IMAGE_MAX_BYTES_DEFAULT);
    assert_eq!(IMAGE_MAX_BYTES_DEFAULT, 2_097_152);
}

#[test]
fn image_field_with_max_bytes_keeps_it() {
    let m = parse(&photos(
        "git",
        r#"{"type": "image", "max_bytes": 1048576}"#,
        NONE,
    ))
    .unwrap();
    assert_eq!(photo_max_bytes(&m), 1_048_576);
}

#[test]
fn image_max_bytes_at_the_cap_is_read() {
    let field = format!(r#"{{"type": "image", "max_bytes": {IMAGE_MAX_BYTES_CAP}}}"#);
    let m = parse(&photos("git", &field, NONE)).unwrap();
    assert_eq!(photo_max_bytes(&m), 4_194_304);
}

#[test]
fn image_max_bytes_above_cap_is_refused() {
    let e = refused(&photos(
        "git",
        r#"{"type": "image", "max_bytes": 8388608}"#,
        NONE,
    ));
    assert!(e.contains("photos.fields.photo.max_bytes"), "{e}");
    assert!(e.contains("4194304"), "{e}");
}

#[test]
fn image_max_bytes_of_zero_or_less_is_refused() {
    for n in ["0", "-1"] {
        let field = format!(r#"{{"type": "image", "max_bytes": {n}}}"#);
        let e = refused(&photos("git", &field, NONE));
        assert!(e.contains("max_bytes"), "{e}");
    }
}

#[test]
fn image_max_bytes_that_is_not_an_integer_is_refused() {
    let e = refused(&photos(
        "git",
        r#"{"type": "image", "max_bytes": "lots"}"#,
        NONE,
    ));
    assert!(e.contains("max_bytes: expected an integer"), "{e}");
}

#[test]
fn image_field_with_text_options_is_refused() {
    for opt in [r#""max": 5"#, r#""min": 1"#, r#""pattern": "a""#] {
        let field = format!(r#"{{"type": "image", {opt}}}"#);
        let e = refused(&photos("git", &field, NONE));
        assert!(e.contains("an image field takes only"), "{e}");
    }
}

#[test]
fn max_bytes_on_a_text_field_is_refused() {
    let e = refused(&photos("git", r#"{"type": "text", "max_bytes": 10}"#, NONE));
    assert!(
        e.contains("max_bytes applies to image and file fields"),
        "{e}"
    );
}

#[test]
fn image_field_through_a_form_is_refused() {
    let e = refused(&photos(
        "git",
        r#"{"type": "image"}"#,
        r#"{"form": "photo"}"#,
    ));
    assert!(e.contains("photos.on.pages"), "{e}");
    assert!(e.contains("\"photo\""), "{e}");
}

#[test]
fn image_field_kept_on_host_is_refused() {
    let e = refused(&photos("host", r#"{"type": "image"}"#, NONE));
    assert!(e.contains("photos.fields.photo"), "{e}");
    assert!(e.contains("reach \"host\""), "{e}");
}

#[test]
fn a_form_without_an_image_field_is_still_read() {
    let text = photos("git", r#"{"type": "text"}"#, r#"{"form": "photo"}"#);
    parse(&text).unwrap();
}

#[test]
fn image_value_that_is_not_a_hash_file_name_is_not_a_file_name() {
    use sitesync_sdk::merge::image_name;
    let hash = "a".repeat(64);
    assert!(image_name(&format!("{hash}.png")));
    assert!(image_name(&format!("{hash}.webp")));
    for bad in [
        format!("{}.png", "A".repeat(64)),
        format!("{}.png", "a".repeat(63)),
        format!("{hash}.svg"),
        format!("{hash}.png.html"),
        format!("../{hash}.png"),
        "https://example.test/x.png".to_string(),
        hash.clone(),
    ] {
        assert!(!image_name(&bad), "{bad}");
    }
}
