//! The data root's library parts that the command line does not reach on
//! its own: a record's `data_commit`, saving a program's text, and the
//! snapshot a work order keeps.

use sitesync_sdk::agent::save_program_text;
use sitesync_sdk::data_root::{Snapshot, marker_text, read_marker};
use sitesync_sdk::json;
use sitesync_sdk::record::{self, Record};
use sitesync_sdk::site::Site;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// A fresh folder for one test. The target folder may lie in a checkout,
/// as it does in CI, where it is inside the repository, and sitesync keeps
/// a state folder outside every repository; then use the system's
/// temporary folder.
fn tmp(name: &str) -> PathBuf {
    let in_a_checkout = |p: &Path| p.ancestors().any(|a| a.join(".git").exists());
    let target = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let base = if in_a_checkout(&target) {
        let t = fs::canonicalize(std::env::temp_dir()).unwrap();
        assert!(
            !in_a_checkout(&t),
            "no folder outside a checkout to test with"
        );
        t.join(format!("sitesync-sdk-data-root-{}", std::process::id()))
    } else {
        target.join("sdk-data-root")
    };
    let d = base.join(name);
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    fs::canonicalize(&d).unwrap()
}

fn record(data_commit: Option<&str>) -> Record {
    Record {
        site: "recipes".into(),
        copy: "claude".into(),
        address: "https://example.test/claude".into(),
        host_id: "claude-1".into(),
        digest: format!("sha256:{}", "1".repeat(64)),
        commit: "2".repeat(40),
        data_commit: data_commit.map(str::to_string),
    }
}

#[test]
fn record_of_a_site_with_data_holds_data_commit() {
    let r = record(Some(&"3".repeat(40)));
    let text = record::text(&r);
    assert!(
        text.contains(&format!("\"data_commit\":\"{}\"", "3".repeat(40))),
        "{text}"
    );
    assert!(
        text.contains(&format!("\"commit\":\"{}\"", "2".repeat(40))),
        "{text}"
    );
    let back = Record::from_value(&json::parse(text.trim(), json::LIMITS).unwrap()).unwrap();
    assert_eq!(back, r);
}

#[test]
fn record_without_data_commit_keeps_its_seven_keys() {
    let text = record::text(&record(None));
    assert!(!text.contains("data_commit"), "{text}");
}

#[test]
fn record_with_a_malformed_data_commit_is_refused() {
    let mut v = record(Some(&"3".repeat(40))).to_value();
    if let json::Value::Obj(o) = &mut v {
        o.insert("data_commit".into(), json::Value::Str("main".into()));
    }
    let e = Record::from_value(&v).unwrap_err();
    assert!(e.contains("data_commit"), "{e}");
}

#[test]
fn store_stderr_is_saved_not_printed() {
    let d = tmp("store-stderr");
    let site_dir = d.join("site");
    fs::create_dir_all(&site_dir).unwrap();
    fs::write(
        site_dir.join("sitesync.json"),
        r#"{"site":"recipes","copies":["claude"],"collections":{"notes":{"kind":"append","reach":"git","fields":{"n":{"type":"text"}},"on":{"claude":"write"}}}}"#,
    )
    .unwrap();
    let state = d.join("state");
    let site = Site::open(&site_dir)
        .unwrap()
        .with_state(Some(&state))
        .unwrap();
    let p = save_program_text(&site, "store-photos", "put", "row text: Dear diary").unwrap();
    assert!(p.starts_with(state.join("errors")), "{}", p.display());
    assert_eq!(fs::read_to_string(&p).unwrap(), "row text: Dear diary\n");
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
        fs::metadata(&p).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let e = save_program_text(&site, "../escape", "put", "x").unwrap_err();
    assert!(e.contains("not a name"), "{e}");
}

#[test]
fn data_marker_round_trips() {
    let d = tmp("marker");
    let p = d.join("sitesync-data.json");
    fs::write(&p, marker_text("k7q2m9x4c1v8b3n6", 3)).unwrap();
    assert_eq!(read_marker(&p).unwrap(), ("k7q2m9x4c1v8b3n6".into(), 3));
}

#[test]
fn data_marker_with_schema_zero_is_refused() {
    let d = tmp("marker-zero");
    let p = d.join("sitesync-data.json");
    fs::write(&p, r#"{"v":1,"id":"k7q2m9x4c1v8b3n6","schema":0}"#).unwrap();
    assert!(read_marker(&p).unwrap_err().contains("schema"));
}

fn snap() -> Snapshot {
    Snapshot {
        root: PathBuf::from("/fake/data-repo/recipes"),
        default_branch: None,
        branch: Some("pull-rows".into()),
        commit: Some("4".repeat(40)),
        app_commit: Some("5".repeat(40)),
        changes: Vec::new(),
        rows: BTreeMap::from([("notes".to_string(), "none".to_string())]),
        manifest: format!("sha256:{}", "6".repeat(64)),
        marker: format!("sha256:{}", "7".repeat(64)),
    }
}

#[test]
fn snapshot_round_trips_and_names_what_moved() {
    let s = snap();
    assert_eq!(Snapshot::from_value(&s.to_value()).unwrap(), s);
    assert_eq!(s.moved(&s), None);
    let mut other = s.clone();
    other
        .rows
        .insert("notes".into(), format!("sha256:{}", "8".repeat(64)));
    other.branch = Some("elsewhere".into());
    let what = s.moved(&other).unwrap();
    assert!(
        what.contains("branch") && what.contains("notes.jsonl"),
        "{what}"
    );
}

#[test]
fn snapshot_with_an_extra_key_is_refused() {
    let mut v = snap().to_value();
    if let json::Value::Obj(o) = &mut v {
        o.insert("token".into(), json::Value::Str("x".into()));
    }
    assert!(Snapshot::from_value(&v).is_err());
}
