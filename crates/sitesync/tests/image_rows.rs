//! `check` on the `image` values of rows in git, run against the built
//! binary. Each test name says what a row tries and what must happen.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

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
    Command::new(env!("CARGO_BIN_EXE_sitesync"))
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
    let photo = format!("{HASH}.png");
    fs::write(dir.join("data/files").join(&photo), b"made-up bytes").unwrap();
    let o = check(&dir, &photo);
    assert!(o.status.success(), "{}", out(&o));
    assert!(out(&o).contains("check album: ok"), "{}", out(&o));
}
