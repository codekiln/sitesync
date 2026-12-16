//! Base64 decoding and SHA-256 checks for uploaded files.

use sitesync_sdk::files::{decode_base64, decode_checked, is_sha256_hex, sha256_hex};

#[test]
fn base64_matches_the_rfc_4648_vectors() {
    for (text, bytes) in [
        ("", ""),
        ("Zg==", "f"),
        ("Zm8=", "fo"),
        ("Zm9v", "foo"),
        ("Zm9vYg==", "foob"),
        ("Zm9vYmE=", "fooba"),
        ("Zm9vYmFy", "foobar"),
    ] {
        assert_eq!(decode_base64(text).unwrap(), bytes.as_bytes(), "{text}");
    }
}

#[test]
fn base64_decodes_every_byte_value() {
    // All 256 byte values, encoded with a reference encoder.
    let text = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8gISIjJCUmJygpKissLS4vMDEyMzQ1Njc4OTo7PD0+P0BBQkNERUZHSElKS0xNTk9QUVJTVFVWV1hZWltcXV5fYGFiY2RlZmdoaWprbG1ub3BxcnN0dXZ3eHl6e3x9fn+AgYKDhIWGh4iJiouMjY6PkJGSk5SVlpeYmZqbnJ2en6ChoqOkpaanqKmqq6ytrq+wsbKztLW2t7i5uru8vb6/wMHCw8TFxsfIycrLzM3Oz9DR0tPU1dbX2Nna29zd3t/g4eLj5OXm5+jp6uvs7e7v8PHy8/T19vf4+fr7/P3+/w==";
    let want: Vec<u8> = (0..=255).collect();
    assert_eq!(decode_base64(text).unwrap(), want);
}

#[test]
fn base64_with_bad_padding_is_refused() {
    for text in [
        "Zg",       // no padding
        "Zg=",      // short padding
        "Zm9vYg=",  // short padding after a full group
        "Zg===",    // too much padding
        "====",     // padding alone
        "Z===",     // three padding characters
        "Zg==Zm9v", // padding before the end
        "Zm=v",     // padding inside a group
        "Zh==",     // unused bits set before two padding characters
        "Zm9=",     // unused bits set before one padding character
    ] {
        assert!(decode_base64(text).is_err(), "{text} was accepted");
    }
}

#[test]
fn base64_with_foreign_characters_is_refused() {
    for text in [
        "Zm9v\nYmFy", // a line break
        "Zm9v YmFy",  // a space
        "Zm9-YmFy",   // the URL-safe alphabet
        "Zm9_YmFy",
        "Zm9vYmF\0", // a NUL byte
        "Zm9vYmé=",  // a non-ASCII letter
        "Zm9v.mFy",
    ] {
        assert!(decode_base64(text).is_err(), "{text:?} was accepted");
    }
}

#[test]
fn sha256_hex_matches_the_published_vectors() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn file_bytes_matching_their_sha256_are_returned() {
    let bytes = decode_checked(
        "YWJj",
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
    )
    .unwrap();
    assert_eq!(bytes, b"abc");
}

#[test]
fn file_bytes_not_matching_sha256_are_refused() {
    // The hash of "abd", sent with the bytes of "abc".
    let wrong = sha256_hex(b"abd");
    assert!(decode_checked("YWJj", &wrong).is_err());
}

#[test]
fn sha256_in_upper_case_or_wrong_length_is_refused() {
    let upper = "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD";
    assert!(!is_sha256_hex(upper));
    assert!(decode_checked("YWJj", upper).is_err());
    assert!(!is_sha256_hex("ba7816bf"));
    assert!(!is_sha256_hex(
        "../7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    ));
}
