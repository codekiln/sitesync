//! `check` on the `image` values of rows in git, run against the built
//! binary. Each test name says what a row tries and what must happen.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

#[path = "../../sitesync-sdk/tests/images/mod.rs"]
mod images;

use sitesync_sdk::files::{image_kind, rebuild_image, sha256_hex};

/// The order-hash folder's state home for this test program: under the
/// target's temp folder, at its real path, never the person's own.
fn state_home() -> PathBuf {
    let p = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("state-home-image_rows");
    fs::create_dir_all(&p).unwrap();
    fs::canonicalize(&p).unwrap()
}

/// The folder where sitesync keeps work order hashes in these tests.
#[allow(dead_code)]
fn orders_dir() -> PathBuf {
    state_home().join("sitesync").join("orders")
}

/// `sitesync`, run with this test program's `XDG_STATE_HOME`.
fn sitesync() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_sitesync"));
    c.env("XDG_STATE_HOME", state_home());
    c
}

const MANIFEST: &str = r#"{
  "site": "album",
  "copies": ["claude", "pages"],
  "collections": {
    "photos": {
      "kind": "append", "reach": "git",
      "fields": {"caption": {"type": "text"}, "photo": {"type": "image", "required": true}},
      "on": {"claude": "write", "pages": {"none": true, "reason": "Pages has no store."}}
    }
  }
}"#;

/// A made-up SHA-256: 64 lowercase hexadecimal digits.
const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn site(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("data/files")).unwrap();
    fs::write(dir.join("sitesync.json"), MANIFEST).unwrap();
    dir
}

fn row(photo: &str) -> String {
    format!(
        "{{\"caption\":\"a bike\",\"host\":\"git\",\"host_id\":\"a\",\"id\":\"git:a\",\"photo\":\"{photo}\"}}\n"
    )
}

fn check(dir: &Path, photo: &str) -> Output {
    fs::write(dir.join("data/photos.jsonl"), row(photo)).unwrap();
    sitesync()
        .args(["check", dir.to_str().unwrap()])
        .output()
        .unwrap()
}

fn out(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

fn assert_reported(o: &Output, photo: &str) {
    assert_eq!(o.status.code(), Some(1), "{photo:?}: {}", out(o));
    assert!(out(o).contains("photo"), "{photo:?}: {}", out(o));
}

#[test]
fn image_value_shaped_like_a_path_is_reported() {
    let dir = site("image-path");
    for photo in [
        format!("../../{HASH}.png"),
        format!("files/{HASH}.png"),
        format!("/{HASH}.png"),
        format!("{HASH}.png/x"),
        "../sitesync.json".to_string(),
    ] {
        assert_reported(&check(&dir, &photo), &photo);
    }
}

#[test]
fn image_value_holding_an_address_is_reported() {
    let dir = site("image-address");
    for photo in [
        format!("https://example.com/{HASH}.png"),
        format!("data:image/png;base64,{HASH}"),
        "javascript:alert(1)".to_string(),
    ] {
        assert_reported(&check(&dir, &photo), &photo);
    }
}

#[test]
fn image_value_with_uppercase_hash_or_other_extension_is_reported() {
    let dir = site("image-form");
    for photo in [
        format!("{}.png", HASH.to_uppercase()),
        format!("{HASH}.svg"),
        format!("{HASH}.PNG"),
        format!("{}.png", &HASH[..63]),
    ] {
        fs::write(dir.join("data/files").join(&photo), b"x").unwrap();
        assert_reported(&check(&dir, &photo), &photo);
    }
}

#[test]
fn image_value_naming_a_missing_file_is_reported() {
    let dir = site("image-missing");
    let photo = format!("{HASH}.png");
    let o = check(&dir, &photo);
    assert_reported(&o, &photo);
    assert!(out(&o).contains("missing"), "{}", out(&o));
}

#[test]
fn image_value_naming_a_folder_is_reported() {
    let dir = site("image-folder");
    let photo = format!("{HASH}.png");
    fs::create_dir_all(dir.join("data/files").join(&photo)).unwrap();
    assert_reported(&check(&dir, &photo), &photo);
}

#[cfg(unix)]
#[test]
fn image_value_naming_a_symlink_is_reported() {
    let dir = site("image-symlink");
    let photo = format!("{HASH}.png");
    std::os::unix::fs::symlink(
        dir.join("sitesync.json"),
        dir.join("data/files").join(&photo),
    )
    .unwrap();
    assert_reported(&check(&dir, &photo), &photo);
}

#[test]
fn image_value_naming_a_file_in_git_passes() {
    let dir = site("image-ok");
    let photo = put(&dir, &clean_png());
    let o = check(&dir, &photo);
    assert!(o.status.success(), "{}", out(&o));
    assert!(out(&o).contains("check album: ok"), "{}", out(&o));
}

// ---- The files in data/files ----

/// A small PNG as the core writes it: rebuilt from its display parts.
fn clean_png() -> Vec<u8> {
    rebuild_image(&images::png(4, 3, &[])).unwrap().1
}

/// A JPEG whose Exif holds a GPS latitude reference, as a phone writes it.
fn jpeg_with_gps() -> Vec<u8> {
    let mut tiff = b"MM\0*".to_vec();
    tiff.extend_from_slice(&8u32.to_be_bytes());
    tiff.extend_from_slice(&1u16.to_be_bytes());
    // GPS IFD pointer, LONG, count 1, offset 26.
    tiff.extend_from_slice(&0x8825u16.to_be_bytes());
    tiff.extend_from_slice(&4u16.to_be_bytes());
    tiff.extend_from_slice(&1u32.to_be_bytes());
    tiff.extend_from_slice(&26u32.to_be_bytes());
    tiff.extend_from_slice(&0u32.to_be_bytes());
    // GPS IFD: GPSLatitudeRef "N".
    tiff.extend_from_slice(&1u16.to_be_bytes());
    tiff.extend_from_slice(&1u16.to_be_bytes());
    tiff.extend_from_slice(&2u16.to_be_bytes());
    tiff.extend_from_slice(&2u32.to_be_bytes());
    tiff.extend_from_slice(b"N\0\0\0");
    tiff.extend_from_slice(&0u32.to_be_bytes());
    let mut exif = b"Exif\0\0".to_vec();
    exif.extend(tiff);
    images::jpeg(&[
        images::segment(0xe1, &exif),
        images::segment(0xdb, &[0; 65]),
        images::sof(0xc0, 64, 48),
        images::segment(0xc4, &[0; 17]),
        images::scan(),
        images::EOI.to_vec(),
    ])
}

/// Writes `bytes` into `data/files/` under the name of their hash and type,
/// and returns that name.
fn put(dir: &Path, bytes: &[u8]) -> String {
    let ext = image_kind(bytes).unwrap().extension();
    let name = format!("{}.{ext}", sha256_hex(bytes));
    fs::write(dir.join("data/files").join(&name), bytes).unwrap();
    name
}

fn assert_file_reported(o: &Output, file: &str, what: &str) {
    assert_eq!(o.status.code(), Some(1), "{}", out(o));
    let line = out(o)
        .lines()
        .find(|l| l.contains(file) && l.contains(what))
        .map(str::to_string);
    assert!(
        line.is_some(),
        "no line naming {file} with {what:?}: {}",
        out(o)
    );
}

#[test]
fn hand_committed_photo_with_gps_is_reported() {
    let dir = site("file-gps");
    let photo = put(&dir, &jpeg_with_gps());
    assert_file_reported(&check(&dir, &photo), &photo, "cleaning would change it");
}

#[test]
fn hand_edited_file_is_reported() {
    let dir = site("file-edited");
    let photo = put(&dir, &clean_png());
    let path = dir.join("data/files").join(&photo);
    let mut bytes = fs::read(&path).unwrap();
    let last = bytes.len() - 13;
    bytes[last] ^= 1;
    fs::write(&path, bytes).unwrap();
    assert_file_reported(&check(&dir, &photo), &photo, "do not hash to its name");
}

#[test]
fn file_over_the_smallest_field_cap_is_reported() {
    let dir = site("file-cap");
    // `photos.photo` allows 2 MiB and `thumbs.thumb` 100 bytes; both name
    // the same file, so the file may hold at most 100 bytes.
    let manifest = MANIFEST.replace(
        r#""photos": {"#,
        r#""thumbs": {
      "kind": "append", "reach": "git",
      "fields": {"thumb": {"type": "image", "max_bytes": 100}},
      "on": {"claude": "write", "pages": {"none": true, "reason": "Pages has no store."}}
    },
    "photos": {"#,
    );
    fs::write(dir.join("sitesync.json"), manifest).unwrap();
    let big = images::png(4, 3, &[images::png_chunk(b"IDAT", &[0; 200])]);
    let png = rebuild_image(&big).unwrap().1;
    assert!(png.len() > 100);
    let photo = put(&dir, &png);
    fs::write(
        dir.join("data/thumbs.jsonl"),
        format!("{{\"host\":\"git\",\"host_id\":\"t\",\"id\":\"git:t\",\"thumb\":\"{photo}\"}}\n"),
    )
    .unwrap();
    assert_file_reported(&check(&dir, &photo), &photo, "larger than 100 bytes");
}

#[test]
fn unused_file_is_reported() {
    let dir = site("file-unused");
    let photo = put(&dir, &clean_png());
    let unused = put(&dir, &rebuild_image(&images::png(5, 5, &[])).unwrap().1);
    let o = check(&dir, &photo);
    assert_file_reported(&o, &unused, "no row names this file");
    assert!(
        !out(&o).contains(&format!("{photo}: no row")),
        "{}",
        out(&o)
    );
}

#[test]
fn stray_entry_in_files_is_reported() {
    let dir = site("file-stray");
    let photo = put(&dir, &clean_png());
    let files = dir.join("data/files");
    fs::write(files.join("notes.txt"), b"hello").unwrap();
    fs::write(files.join(format!(".{photo}.tmp")), b"left over").unwrap();
    fs::create_dir(files.join("nested")).unwrap();
    let o = check(&dir, &photo);
    assert_file_reported(&o, "notes.txt", "not a file named <sha256>.<ext>");
    assert_file_reported(&o, ".tmp", "not a file named <sha256>.<ext>");
    assert_file_reported(&o, "nested", "not a regular file");
}

#[test]
fn file_name_with_terminal_escape_is_quoted() {
    let dir = site("file-escape");
    let photo = put(&dir, &clean_png());
    fs::write(dir.join("data/files/\u{1b}]0;owned\u{7}.png"), b"x").unwrap();
    let o = check(&dir, &photo);
    assert_eq!(o.status.code(), Some(1), "{}", out(&o));
    assert!(!out(&o).contains('\u{1b}'), "{}", out(&o));
    assert!(out(&o).contains("\\u001b]0;owned"), "{}", out(&o));
}

#[test]
fn file_whose_bytes_are_another_type_is_reported() {
    let dir = site("file-type");
    let png = clean_png();
    let name = format!("{}.gif", sha256_hex(&png));
    fs::write(dir.join("data/files").join(&name), &png).unwrap();
    assert_file_reported(&check(&dir, &name), &name, "its bytes are png, not .gif");
}

#[test]
fn file_that_is_not_an_image_is_reported() {
    let dir = site("file-svg");
    let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>";
    let name = format!("{}.png", sha256_hex(svg));
    fs::write(dir.join("data/files").join(&name), svg).unwrap();
    assert_file_reported(&check(&dir, &name), &name, "signature");
}

#[cfg(unix)]
#[test]
fn files_folder_symlink_is_reported() {
    let dir = site("file-folder-link");
    let elsewhere = dir.join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    fs::remove_dir(dir.join("data/files")).unwrap();
    std::os::unix::fs::symlink(&elsewhere, dir.join("data/files")).unwrap();
    let o = check(&dir, &format!("{HASH}.png"));
    assert_eq!(o.status.code(), Some(1), "{}", out(&o));
    assert!(out(&o).contains("is a symbolic link"), "{}", out(&o));
}

/// The `photos` collection that `docs/manifest.md` gives under "An image
/// field", as the page prints it.
fn manifest_doc_image_example() -> String {
    let doc =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/manifest.md"))
            .unwrap();
    let section = doc
        .split_once("### An image field")
        .expect("docs/manifest.md has no section \"An image field\"")
        .1;
    let block = section.split_once("```json\n").unwrap().1;
    block.split_once("```").unwrap().0.trim().to_string()
}

#[test]
fn manifest_doc_image_example_passes_check() {
    let dir = site("doc-image-example");
    let collection = manifest_doc_image_example();
    assert!(collection.starts_with("\"photos\":"), "{collection}");
    fs::write(
        dir.join("sitesync.json"),
        format!(
            "{{\"site\": \"doc-example\", \"copies\": [\"claude\", \"chatgpt\", \"pages\"], \"collections\": {{{collection}}}}}"
        ),
    )
    .unwrap();
    let photo = put(&dir, &clean_png());
    let o = check(&dir, &photo);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
}
