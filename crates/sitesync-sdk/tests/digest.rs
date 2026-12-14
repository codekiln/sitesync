//! SHA-256 against the FIPS 180-4 example vectors, and the build-folder digest.

use sitesync_sdk::digest::{Sha256, digest_folder, hex, sha256};
use std::fs;
use std::path::PathBuf;

fn folder(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("digest")
        .join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn sha256_matches_the_published_vectors() {
    assert_eq!(
        hex(&sha256(b"")),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        hex(&sha256(b"abc")),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        hex(&sha256(
            b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
        )),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
    assert_eq!(
        hex(&sha256(b"abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu")),
        "cf5b16a778af8380036ce59e7b0492370b249b11e8f07a51afac45037afee9d1"
    );
}

#[test]
fn sha256_of_a_million_letters_fed_in_uneven_pieces() {
    let mut h = Sha256::new();
    let piece = [b'a'; 997];
    let mut left = 1_000_000usize;
    while left > 0 {
        let n = left.min(piece.len());
        h.update(&piece[..n]);
        left -= n;
    }
    assert_eq!(
        hex(&h.finish()),
        "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
    );
}

#[test]
fn sha256_at_every_padding_boundary_matches_one_piece() {
    let data: Vec<u8> = (0..200u8).collect();
    for n in 0..data.len() {
        let mut h = Sha256::new();
        h.update(&data[..n / 2]);
        h.update(&data[n / 2..n]);
        assert_eq!(h.finish(), sha256(&data[..n]), "length {n}");
    }
}

#[test]
fn same_files_give_the_same_digest_in_another_folder() {
    let a = folder("same-a");
    let b = folder("same-b");
    for dir in [&a, &b] {
        fs::create_dir_all(dir.join("css")).unwrap();
        fs::write(dir.join("index.html"), "<p>hello</p>").unwrap();
        fs::write(dir.join("css/site.css"), "p{}").unwrap();
    }
    let da = digest_folder(&a).unwrap();
    let db = digest_folder(&b).unwrap();
    assert_eq!(da, db);
    assert_eq!(da.files, vec!["css/site.css", "index.html"]);
    assert!(da.digest.starts_with("sha256:") && da.digest.len() == 7 + 64);
}

#[test]
fn a_changed_byte_or_a_renamed_file_changes_the_digest() {
    let dir = folder("changes");
    fs::write(dir.join("a.txt"), "one").unwrap();
    let first = digest_folder(&dir).unwrap().digest;
    fs::write(dir.join("a.txt"), "two").unwrap();
    let second = digest_folder(&dir).unwrap().digest;
    fs::rename(dir.join("a.txt"), dir.join("b.txt")).unwrap();
    let third = digest_folder(&dir).unwrap().digest;
    assert_ne!(first, second);
    assert_ne!(second, third);
}

#[cfg(unix)]
#[test]
fn a_symbolic_link_in_the_build_is_refused() {
    let dir = folder("link");
    fs::write(dir.join("index.html"), "x").unwrap();
    std::os::unix::fs::symlink("/etc/hosts", dir.join("notes.txt")).unwrap();
    let err = digest_folder(&dir).unwrap_err();
    assert!(
        err.contains("notes.txt") && err.contains("symbolic link"),
        "{err}"
    );
}

#[cfg(unix)]
#[test]
fn a_build_folder_that_is_a_symbolic_link_is_refused() {
    let real = folder("real");
    let link = folder("link-root").join("dist");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    assert!(digest_folder(&link).unwrap_err().contains("symbolic link"));
}

#[test]
fn a_file_name_with_a_control_character_is_refused() {
    let dir = folder("control");
    fs::write(dir.join("bad\u{1b}[2Jname"), "x").unwrap();
    assert!(
        digest_folder(&dir)
            .unwrap_err()
            .contains("control character")
    );
}
