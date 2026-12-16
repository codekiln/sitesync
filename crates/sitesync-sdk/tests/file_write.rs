//! Writing uploaded files to `data/files/<sha256>.<ext>`. Each test name says
//! what the site folder or the files hold and what must happen.

mod images;

use sitesync_sdk::files::{is_file_name, sha256_hex, write_files};
use std::fs;
use std::path::{Path, PathBuf};

/// A new, empty site folder for one test.
fn site(test: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sitesync-file-write-{}-{test}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn photo(width: u32) -> (String, Vec<u8>) {
    let bytes = images::png(width, 1, &[]);
    (format!("{}.png", sha256_hex(&bytes)), bytes)
}

/// Every entry under `dir`, as paths relative to it, sorted.
fn listing(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            out.push(p.strip_prefix(dir).unwrap().display().to_string());
            if fs::symlink_metadata(&p).unwrap().is_dir() {
                todo.push(p);
            }
        }
    }
    out.sort();
    out
}

#[test]
fn file_is_written_under_its_hash_name() {
    let d = site("written");
    let (name, bytes) = photo(1);
    assert_eq!(write_files(&d, &[(name.clone(), bytes.clone())]), Ok(1));
    assert_eq!(fs::read(d.join("data/files").join(&name)).unwrap(), bytes);
    assert_eq!(
        listing(&d),
        ["data", "data/files", &format!("data/files/{name}")]
    );
}

#[test]
fn file_already_there_with_same_bytes_is_left() {
    let d = site("same");
    let (name, bytes) = photo(1);
    write_files(&d, &[(name.clone(), bytes.clone())]).unwrap();
    assert_eq!(write_files(&d, &[(name.clone(), bytes.clone())]), Ok(0));
    assert_eq!(fs::read(d.join("data/files").join(&name)).unwrap(), bytes);
}

#[test]
fn same_file_twice_is_written_once() {
    let d = site("twice");
    let f = photo(1);
    assert_eq!(write_files(&d, &[f.clone(), f]), Ok(1));
}

#[test]
fn nothing_to_write_creates_no_folder() {
    let d = site("nothing");
    assert_eq!(write_files(&d, &[]), Ok(0));
    assert!(listing(&d).is_empty());
}

#[test]
fn stale_temporary_file_is_replaced() {
    let d = site("stale");
    let (name, bytes) = photo(1);
    fs::create_dir_all(d.join("data/files")).unwrap();
    fs::write(d.join("data/files").join(format!(".{name}.tmp")), b"half").unwrap();
    assert_eq!(write_files(&d, &[(name.clone(), bytes.clone())]), Ok(1));
    assert_eq!(
        listing(&d),
        ["data", "data/files", &format!("data/files/{name}")]
    );
}

#[cfg(unix)]
#[test]
fn data_folder_symlink_is_refused() {
    let d = site("data-link");
    let outside = site("data-link-outside");
    std::os::unix::fs::symlink(&outside, d.join("data")).unwrap();
    let e = write_files(&d, &[photo(1)]).unwrap_err();
    assert!(e.contains("symbolic link"), "{e}");
    assert!(listing(&outside).is_empty());
}

#[cfg(unix)]
#[test]
fn files_folder_symlink_is_refused() {
    let d = site("files-link");
    let outside = site("files-link-outside");
    fs::create_dir(d.join("data")).unwrap();
    std::os::unix::fs::symlink(&outside, d.join("data/files")).unwrap();
    let e = write_files(&d, &[photo(1)]).unwrap_err();
    assert!(e.contains("symbolic link"), "{e}");
    assert!(listing(&outside).is_empty());
}

#[cfg(unix)]
#[test]
fn file_path_symlink_is_refused() {
    let d = site("file-link");
    let outside = site("file-link-outside");
    let (name, bytes) = photo(1);
    fs::write(outside.join("target"), &bytes).unwrap();
    fs::create_dir_all(d.join("data/files")).unwrap();
    std::os::unix::fs::symlink(outside.join("target"), d.join("data/files").join(&name)).unwrap();
    let e = write_files(&d, &[(name, bytes)]).unwrap_err();
    assert!(e.contains("not a regular file"), "{e}");
}

#[cfg(unix)]
#[test]
fn fifo_at_file_path_is_refused() {
    let d = site("fifo");
    let (name, bytes) = photo(1);
    fs::create_dir_all(d.join("data/files")).unwrap();
    let fifo = d.join("data/files").join(&name);
    let made = std::process::Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .unwrap();
    assert!(made.success());
    // Reading a FIFO with no writer would wait forever; the refusal must
    // come from the entry's type alone.
    let e = write_files(&d, &[(name, bytes)]).unwrap_err();
    assert!(e.contains("not a regular file"), "{e}");
}

#[test]
fn folder_at_file_path_is_refused() {
    let d = site("folder");
    let (name, bytes) = photo(1);
    fs::create_dir_all(d.join("data/files").join(&name)).unwrap();
    let e = write_files(&d, &[(name, bytes)]).unwrap_err();
    assert!(e.contains("not a regular file"), "{e}");
}

#[test]
fn existing_file_with_other_bytes_is_refused() {
    let d = site("other-bytes");
    let (name, bytes) = photo(1);
    fs::create_dir_all(d.join("data/files")).unwrap();
    fs::write(d.join("data/files").join(&name), b"edited by hand").unwrap();
    let e = write_files(&d, &[(name.clone(), bytes)]).unwrap_err();
    assert!(e.contains("other bytes"), "{e}");
    assert_eq!(
        fs::read(d.join("data/files").join(&name)).unwrap(),
        b"edited by hand"
    );
}

#[test]
fn one_refused_file_writes_none_of_the_set() {
    let d = site("all-or-none");
    let good = photo(1);
    let (name, bytes) = photo(2);
    fs::create_dir_all(d.join("data/files")).unwrap();
    fs::write(d.join("data/files").join(&name), b"edited by hand").unwrap();
    assert!(write_files(&d, &[good.clone(), (name.clone(), bytes)]).is_err());
    assert_eq!(
        listing(&d),
        ["data", "data/files", &format!("data/files/{name}")]
    );
}

#[test]
fn file_named_as_a_path_is_refused() {
    let d = site("path-name");
    let (name, bytes) = photo(1);
    for bad in [
        format!("../{name}"),
        format!("x/{name}"),
        name.to_uppercase(),
        name.replace(".png", ""),
    ] {
        assert!(
            write_files(&d, &[(bad.clone(), bytes.clone())]).is_err(),
            "{bad}"
        );
    }
    assert!(listing(&d).is_empty());
}

#[test]
fn bytes_not_matching_the_name_are_refused() {
    let d = site("hash");
    let (name, _) = photo(1);
    let (_, other) = photo(2);
    let e = write_files(&d, &[(name, other)]).unwrap_err();
    assert!(e.contains("do not hash"), "{e}");
    assert!(listing(&d).is_empty());
}

#[test]
fn png_named_as_jpg_is_refused() {
    let d = site("ext");
    let (name, bytes) = photo(1);
    let e = write_files(&d, &[(name.replace(".png", ".jpg"), bytes)]).unwrap_err();
    assert!(e.contains("not .jpg"), "{e}");
    assert!(listing(&d).is_empty());
}

#[test]
fn file_names_have_one_form() {
    let hash = "a".repeat(64);
    for ok in ["png", "jpg", "gif", "webp"] {
        assert!(is_file_name(&format!("{hash}.{ok}")), "{ok}");
    }
    for bad in [
        format!("{hash}.jpeg"),
        format!("{hash}.PNG"),
        format!("{hash}.png.png"),
        format!("{}.png", "a".repeat(63)),
        format!("{}.png", "A".repeat(64)),
        hash.clone(),
        format!(".{hash}.png"),
    ] {
        assert!(!is_file_name(&bad), "{bad}");
    }
}
