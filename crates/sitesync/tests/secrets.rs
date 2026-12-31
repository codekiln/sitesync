//! `check` on a manifest's `secrets`, run against the built binary. The
//! site is the example in docs/manifest.md, so the guide stays true. Every
//! value here is made up.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The order-hash folder's state home for this test program: under the
/// target's temp folder, at its real path, never the person's own.
fn state_home() -> PathBuf {
    let p = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("state-home-secrets");
    fs::create_dir_all(&p).unwrap();
    fs::canonicalize(&p).unwrap()
}

fn check(dir: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sitesync"))
        .env("XDG_STATE_HOME", state_home())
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

/// The JSON example under "## A secret" in docs/manifest.md.
fn guide_example() -> String {
    let guide =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/manifest.md"))
            .unwrap();
    let section = &guide[guide
        .find("\n## A secret\n")
        .expect("the guide has A secret")..];
    let start = section.find("```json\n").unwrap() + "```json\n".len();
    section[start..start + section[start..].find("```").unwrap()].to_string()
}

/// A site folder holding `manifest` and the coach's instructions.
fn site(name: &str, manifest: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("data")).unwrap();
    fs::create_dir_all(dir.join("ai")).unwrap();
    fs::write(dir.join("ai/coach.md"), "Play a made-up bike seller.\n").unwrap();
    fs::write(dir.join("sitesync.json"), manifest).unwrap();
    dir
}

#[test]
fn the_guide_example_passes_check_and_prints_each_answer_but_not_the_purpose() {
    let o = check(&site("secrets-guide", &guide_example()));
    let text = out(&o);
    assert_eq!(o.status.code(), Some(0), "{text}");
    assert!(
        text.contains(
            "\n  OPENAI_API_KEY (secret): chatgpt use; claude not-needed; pages unsupported\n"
        ),
        "{text}"
    );
    assert!(!text.contains("Lets the coach route"), "{text}");
    assert!(!text.contains("runs no server code"), "{text}");
    assert!(text.ends_with("check coach: ok\n"), "{text}");
}

#[test]
fn a_feature_used_where_its_secret_is_unsupported_fails_check() {
    let manifest = guide_example().replace(
        r#""pages": {"link": "claude", "reason": "A static page has no model to ask."}"#,
        r#""pages": "use""#,
    );
    assert!(manifest.contains(r#""pages": "use""#));
    let o = check(&site("secrets-unsupported", &manifest));
    let text = out(&o);
    assert_ne!(o.status.code(), Some(0), "{text}");
    assert!(text.contains("features.coach.on.pages"), "{text}");
    assert!(text.contains("OPENAI_API_KEY"), "{text}");
}

#[test]
fn a_value_in_the_manifest_fails_check_without_printing_it() {
    let value = "made-up-value-do-not-print";
    let manifest = guide_example().replace(
        r#""purpose": "#,
        &format!(r#""value": "{value}", "purpose": "#),
    );
    let o = check(&site("secrets-value", &manifest));
    let text = out(&o);
    assert_ne!(o.status.code(), Some(0), "{text}");
    assert!(text.contains("never holds a value"), "{text}");
    assert!(!text.contains(value), "{text}");
}
