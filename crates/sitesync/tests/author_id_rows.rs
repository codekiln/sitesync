//! `check` on the `author_id` of rows in git, run against the built binary.
//! Each test name says what a row tries and what must happen.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

const MANIFEST: &str = r#"{
  "site": "notes",
  "copies": ["claude"],
  "collections": {
    "notes": {
      "kind": "append", "reach": "git",
      "fields": {"message": {"type": "text", "max": 200}},
      "on": {"claude": "write"}
    }
  }
}"#;

fn check(name: &str, author_id: &str) -> Output {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("data")).unwrap();
    fs::write(dir.join("sitesync.json"), MANIFEST).unwrap();
    fs::write(
        dir.join("data/notes.jsonl"),
        format!(
            "{{\"author_id\":{author_id},\"host\":\"claude\",\"host_id\":\"u_a-m1\",\"id\":\"claude:u_a-m1\",\"message\":\"hi\"}}\n"
        ),
    )
    .unwrap();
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

#[test]
fn hand_written_author_id_with_slash_is_reported() {
    for (n, author_id) in [r#""../admin""#, r#""u_a/u_b""#, r#""u a""#, "7", "null"]
        .into_iter()
        .enumerate()
    {
        let o = check(&format!("author-id-bad-{n}"), author_id);
        assert_eq!(o.status.code(), Some(1), "{author_id}: {}", out(&o));
        assert!(out(&o).contains("author_id"), "{author_id}: {}", out(&o));
    }
}

#[test]
fn author_id_that_follows_the_rule_passes_check() {
    let o = check("author-id-ok", r#""u_a""#);
    assert!(o.status.success(), "{}", out(&o));
    assert!(out(&o).contains("check notes: ok"), "{}", out(&o));
}
