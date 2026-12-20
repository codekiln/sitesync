//! Hostile-input tests, run against the built binary. Each test name says
//! what the input tries and what must happen.

use sitesync_sdk::json::{self, Value};
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

/// The order-hash folder's state home for this test program: under the
/// target's temp folder, at its real path, never the person's own.
fn state_home() -> PathBuf {
    let p = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("state-home-hostile");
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
  "site": "t",
  "copies": ["claude", "chatgpt", "pages"],
  "collections": {
    "comments": {
      "kind": "append", "reach": "git", "target": "book",
      "fields": {"book": {"type": "text", "required": true, "pattern": "[a-z0-9-]{1,40}"},
                 "text": {"type": "text", "required": true, "max": 200}},
      "on": {"claude": "write", "chatgpt": "write", "pages": {"form": "comment"}}
    },
    "ratings": {
      "kind": "state", "reach": "git", "target": "book",
      "fields": {"book": {"type": "text", "required": true}, "stars": {"type": "int", "min": 1, "max": 5}},
      "on": {"claude": "write", "chatgpt": "write", "pages": {"link": "chatgpt", "reason": "A form cannot change a row."}}
    },
    "secrets": {
      "kind": "append", "reach": "host",
      "fields": {"k": {"type": "text"}},
      "on": {"claude": "write", "chatgpt": {"link": "claude", "reason": "Kept on Claude."}, "pages": {"link": "claude", "reason": "Kept on Claude."}}
    }
  }
}"#;

struct Site {
    dir: PathBuf,
}

impl Site {
    fn new(name: &str) -> Site {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("data")).unwrap();
        fs::write(dir.join("sitesync.json"), MANIFEST).unwrap();
        // pull refuses the default branch, so each site is its own
        // repository on a branch "work" whose default branch is "main".
        for args in [
            &["init", "--quiet", "--initial-branch=work"][..],
            &[
                "symbolic-ref",
                "refs/remotes/origin/HEAD",
                "refs/remotes/origin/main",
            ],
        ] {
            assert!(
                Command::new("git")
                    .current_dir(&dir)
                    .args(args)
                    .status()
                    .unwrap()
                    .success()
            );
        }
        Site { dir }
    }
    fn input(&self, name: &str, body: &[u8]) -> PathBuf {
        let p = self.dir.join(name);
        fs::write(&p, body).unwrap();
        p
    }
    fn run(&self, args: &[&str]) -> Output {
        sitesync()
            .current_dir(&self.dir)
            .args(args)
            .output()
            .unwrap()
    }
    fn pull(&self, host: &str, collection: &str, body: &str, extra: &[&str]) -> Output {
        let f = self.input("in.json", body.as_bytes());
        let mut a = vec!["pull", "--from", host, "--collection", collection];
        a.extend_from_slice(extra);
        a.push(f.to_str().unwrap());
        self.run(&a)
    }
    fn rows(&self, c: &str) -> String {
        fs::read_to_string(self.dir.join("data").join(format!("{c}.jsonl"))).unwrap_or_default()
    }
    fn data_files(&self) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(self.dir.join("data"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        v.sort();
        v
    }
}

fn ok(o: &Output) -> bool {
    o.status.success()
}

fn out(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

#[test]
fn script_tag_in_a_row_stays_text_and_cannot_close_a_script_element() {
    let s = Site::new("script");
    let evil = "</script><script>alert(document.cookie)</script><img src=x onerror=alert(1)>";
    let body = format!(
        r#"[{{"id":"a1","book":"dune","text":{}}}]"#,
        json::to_string(&Value::Str(evil.into()))
    );
    let o = s.pull("claude", "comments", &body, &[]);
    assert!(ok(&o), "{}", out(&o));
    let file = s.rows("comments");
    assert!(
        !file.contains('<') && !file.contains('>'),
        "raw angle brackets reached the file: {file}"
    );
    let Value::Obj(row) = json::parse(file.trim_end(), json::LIMITS).unwrap() else {
        panic!()
    };
    assert_eq!(
        row["text"],
        Value::Str(evil.into()),
        "the text must come back letter for letter"
    );
    assert!(
        !out(&o).contains('<'),
        "terminal output must not carry raw markup either"
    );
    assert!(ok(&s.run(&["check"])));
}

#[test]
fn collection_name_shaped_like_a_path_is_refused_and_nothing_is_written() {
    let s = Site::new("traversal");
    for c in [
        "../../etc/passwd",
        "../comments",
        "/tmp/x",
        "comments/../../x",
        "Comments",
        "",
    ] {
        let o = s.pull("claude", c, r#"[{"id":"a","book":"b","text":"t"}]"#, &[]);
        assert!(!ok(&o), "{c} was accepted");
    }
    assert!(s.data_files().is_empty(), "{:?}", s.data_files());
}

#[test]
fn host_name_shaped_like_a_path_is_refused() {
    let s = Site::new("hostpath");
    for h in ["../claude", "claude/..", "git", "CLAUDE", "evil"] {
        let o = s.pull(h, "comments", r#"[{"id":"a","book":"b","text":"t"}]"#, &[]);
        assert!(!ok(&o), "{h} was accepted");
    }
    assert!(s.data_files().is_empty());
}

#[test]
fn row_id_shaped_like_a_path_stays_data_and_names_no_file() {
    let s = Site::new("idpath");
    let o = s.pull("claude", "comments", r#"[{"id":"../../../etc/passwd","book":"b","text":"t"},{"id":"/abs","book":"b","text":"t"}]"#, &[]);
    assert!(ok(&o), "{}", out(&o));
    assert_eq!(s.data_files(), vec!["comments.jsonl"]);
    assert!(
        s.rows("comments")
            .contains(r#""id":"claude:../../../etc/passwd""#)
    );
}

#[test]
fn symlinked_data_folder_or_row_file_is_refused() {
    let s = Site::new("symlink");
    let target = s.dir.join("elsewhere");
    fs::create_dir_all(&target).unwrap();
    std::os::unix::fs::symlink(
        target.join("comments.jsonl"),
        s.dir.join("data/comments.jsonl"),
    )
    .unwrap();
    let o = s.pull(
        "claude",
        "comments",
        r#"[{"id":"a","book":"b","text":"t"}]"#,
        &[],
    );
    assert!(!ok(&o) && out(&o).contains("symbolic link"), "{}", out(&o));
    assert!(!target.join("comments.jsonl").exists());
    let s2 = Site::new("symlink2");
    fs::remove_dir_all(s2.dir.join("data")).unwrap();
    std::os::unix::fs::symlink(&target, s2.dir.join("data")).unwrap();
    let o = s2.pull(
        "claude",
        "comments",
        r#"[{"id":"a","book":"b","text":"t"}]"#,
        &[],
    );
    assert!(!ok(&o) && out(&o).contains("symbolic link"), "{}", out(&o));
}

#[test]
fn malformed_json_is_refused_whole_and_nothing_is_written() {
    let s = Site::new("malformed");
    let deep = "[".repeat(100_000);
    let cases: Vec<(&str, Vec<u8>)> = vec![
        (
            "truncated",
            br#"[{"id":"a","book":"b","text":"t"}"#.to_vec(),
        ),
        (
            "trailing comma",
            br#"[{"id":"a","book":"b","text":"t"},]"#.to_vec(),
        ),
        (
            "duplicate key",
            br#"[{"id":"a","id":"b","book":"b","text":"t"}]"#.to_vec(),
        ),
        (
            "lone surrogate",
            br#"[{"id":"a","book":"b","text":"\ud800"}]"#.to_vec(),
        ),
        (
            "NaN",
            br#"[{"id":"a","book":"b","text":"t","n":NaN}]"#.to_vec(),
        ),
        (
            "float",
            br#"[{"id":"a","book":"b","text":"t","n":1.5}]"#.to_vec(),
        ),
        ("huge integer", br#"[{"id":99999999999999999999}]"#.to_vec()),
        (
            "raw control char in string",
            b"[{\"id\":\"a\",\"book\":\"b\",\"text\":\"t\x01\"}]".to_vec(),
        ),
        ("byte order mark", b"\xef\xbb\xbf[]".to_vec()),
        ("invalid UTF-8", b"[{\"id\":\"\xff\"}]".to_vec()),
        ("single quotes", b"[{'id':'a'}]".to_vec()),
        ("two values", b"[] []".to_vec()),
        ("deep nesting", deep.into_bytes()),
        ("comment", b"[/* x */]".to_vec()),
    ];
    for (name, body) in cases {
        let f = s.input("bad.json", &body);
        let o = s.run(&[
            "pull",
            "--from",
            "claude",
            "--collection",
            "comments",
            f.to_str().unwrap(),
        ]);
        assert!(!ok(&o), "{name} was accepted");
    }
    assert!(s.data_files().is_empty(), "{:?}", s.data_files());
}

#[test]
fn oversized_input_is_refused_before_it_is_read() {
    let s = Site::new("oversized");
    let big = vec![b' '; json::LIMITS.max_bytes + 1];
    let f = s.input("big.json", &big);
    let o = s.run(&[
        "pull",
        "--from",
        "claude",
        "--collection",
        "comments",
        f.to_str().unwrap(),
    ]);
    assert!(!ok(&o) && out(&o).contains("larger than"), "{}", out(&o));
}

#[test]
fn empty_read_of_a_state_collection_is_stopped_by_the_removal_guard() {
    let s = Site::new("guard");
    let four = r#"[{"id":"r1","book":"a","stars":5},{"id":"r2","book":"b","stars":4},{"id":"r3","book":"c","stars":3},{"id":"r4","book":"d","stars":2}]"#;
    assert!(ok(&s.pull("claude", "ratings", four, &["--complete"])));
    let before = s.rows("ratings");
    let o = s.pull("claude", "ratings", "[]", &["--complete"]);
    assert!(
        !ok(&o) && out(&o).contains("--allow-removal"),
        "{}",
        out(&o)
    );
    assert_eq!(
        s.rows("ratings"),
        before,
        "a refused pull must write nothing"
    );
    // Three of four gone is still more than half.
    let o = s.pull(
        "claude",
        "ratings",
        r#"[{"id":"r1","book":"a","stars":5}]"#,
        &["--complete"],
    );
    assert!(!ok(&o));
    // One of four gone is an ordinary change.
    let o = s.pull("claude", "ratings", r#"[{"id":"r1","book":"a","stars":5},{"id":"r2","book":"b","stars":4},{"id":"r3","book":"c","stars":1}]"#, &["--complete"]);
    assert!(ok(&o), "{}", out(&o));
    assert!(out(&o).contains("1 changed, 1 removed"), "{}", out(&o));
    // With the flag, the empty read is taken as the truth.
    let o = s.pull(
        "claude",
        "ratings",
        "[]",
        &["--complete", "--allow-removal"],
    );
    assert!(ok(&o), "{}", out(&o));
    assert_eq!(s.rows("ratings"), "");
}

#[test]
fn state_read_that_does_not_say_it_is_complete_changes_nothing() {
    let s = Site::new("incomplete");
    let o = s.pull(
        "claude",
        "ratings",
        r#"[{"id":"r1","book":"a","stars":5}]"#,
        &[],
    );
    assert!(!ok(&o) && out(&o).contains("complete"), "{}", out(&o));
    assert!(s.data_files().is_empty());
    let f = s.input(
        "claude-ratings.json",
        br#"{"rows":[{"id":"r1","book":"a","stars":5}],"complete":true}"#,
    );
    assert!(ok(&s.run(&[
        "pull",
        "--from",
        "claude",
        f.to_str().unwrap()
    ])));
}

#[test]
fn row_that_claims_another_host_is_stamped_with_the_host_it_came_from() {
    let s = Site::new("claim");
    let o = s.pull(
        "chatgpt",
        "comments",
        r#"[{"id":"x","host":"claude","host_id":"y","book":"b","text":"t"}]"#,
        &[],
    );
    assert!(ok(&o), "{}", out(&o));
    let file = s.rows("comments");
    assert!(
        file.contains(r#""host":"chatgpt""#)
            && file.contains(r#""id":"chatgpt:x""#)
            && !file.contains("claude"),
        "{file}"
    );
}

#[test]
fn a_pull_from_one_host_leaves_every_other_hosts_rows_untouched() {
    let s = Site::new("isolation");
    assert!(ok(&s.pull(
        "claude",
        "ratings",
        r#"[{"id":"c1","book":"a","stars":5}]"#,
        &["--complete"]
    )));
    assert!(ok(&s.pull(
        "chatgpt",
        "ratings",
        r#"[{"id":"g1","book":"a","stars":1}]"#,
        &["--complete"]
    )));
    let o = s.pull(
        "chatgpt",
        "ratings",
        "[]",
        &["--complete", "--allow-removal"],
    );
    assert!(ok(&o));
    assert!(s.rows("ratings").contains("claude:c1"));
}

#[test]
fn control_characters_and_escape_sequences_are_refused_and_never_printed_raw() {
    let s = Site::new("escapes");
    let body = "[{\"id\":\"a\",\"book\":\"b\",\"text\":\"\\u001b[2J\\u001b]0;pwned\\u0007 hi\"},{\"id\":\"\\u001b[31mred\",\"book\":\"b\",\"text\":\"t\"},{\"id\":\"c\",\"book\":\"b\",\"text\":\"\\u009b2J\"}]";
    let o = s.pull("claude", "comments", body, &[]);
    assert!(ok(&o), "{}", out(&o));
    assert!(
        !out(&o).contains('\u{1b}') && !out(&o).contains('\u{9b}'),
        "raw escape reached the terminal"
    );
    assert!(out(&o).contains("0 new"), "{}", out(&o));
}

#[test]
fn undeclared_fields_and_emails_never_reach_git() {
    let s = Site::new("pii");
    let o = s.pull(
        "claude",
        "comments",
        r#"[{"id":"a","book":"b","text":"write to jane.doe@example.org now","author_name":"jane.doe@example.org","email":"jane.doe@example.org","token":"ghp_abc"}]"#,
        &[],
    );
    assert!(ok(&o));
    let file = s.rows("comments");
    assert!(
        !file.contains('@') && !file.contains("ghp_") && file.contains("[email removed]"),
        "{file}"
    );
}

#[test]
fn text_at_its_maximum_that_the_email_mask_lengthens_is_refused_and_the_file_passes_check() {
    let s = Site::new("mask-then-max");
    // `text` has a maximum of 200. Masking `a@b.co` (6 characters) writes
    // `[email removed]` (15), so the first row would be stored at 209.
    let at_max = format!("{} a@b.co", "x".repeat(193));
    let fits = format!("{} a@b.co", "y".repeat(184));
    assert_eq!(at_max.chars().count(), 200);
    let body = format!(
        r#"[{{"id":"long","book":"b","text":"{at_max}"}},{{"id":"short","book":"b","text":"{fits}"}}]"#
    );
    let o = s.pull("claude", "comments", &body, &[]);
    assert!(ok(&o), "{}", out(&o));
    assert!(out(&o).contains("text is longer than 200"), "{}", out(&o));
    let file = s.rows("comments");
    assert!(!file.contains("claude:long"), "{file}");
    assert!(
        file.contains("claude:short") && file.contains("[email removed]"),
        "{file}"
    );
    let c = s.run(&["check"]);
    assert!(ok(&c), "{}", out(&c));
}

fn pull_names(s: &Site, names: &[&str]) -> String {
    let rows: Vec<String> = names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let mut n = String::new();
            json::write(&Value::Str((*name).to_string()), &mut n);
            format!(r#"{{"id":"r{i}","book":"b","text":"t","author_name":{n}}}"#)
        })
        .collect();
    let o = s.pull("claude", "comments", &format!("[{}]", rows.join(",")), &[]);
    assert!(ok(&o), "{}", out(&o));
    assert!(
        out(&o).contains(&format!("{} new", names.len())),
        "{}",
        out(&o)
    );
    let c = s.run(&["check"]);
    assert!(ok(&c), "{}", out(&c));
    s.rows("comments")
}

#[test]
fn an_oversized_author_name_is_dropped_and_its_row_kept() {
    let s = Site::new("name-long");
    let file = pull_names(&s, &[&"x".repeat(101), &"y".repeat(100)]);
    assert!(!file.contains(&"x".repeat(101)), "{file}");
    assert!(
        file.contains(&format!(r#""author_name":"{}""#, "y".repeat(100))),
        "{file}"
    );
}

#[test]
fn an_author_name_with_a_control_or_formatting_character_is_dropped_and_its_row_kept() {
    let s = Site::new("name-control");
    let file = pull_names(
        &s,
        &[
            "Im\tani",
            "\u{1b}[2JImani",
            "Imani\u{202e}nimda",
            "Im\u{2028}ani",
        ],
    );
    assert!(!file.contains("author_name"), "{file}");
    assert_eq!(file.lines().count(), 4, "{file}");
}

#[test]
fn an_author_name_with_markup_is_stored_as_escaped_text() {
    let s = Site::new("name-markup");
    let file = pull_names(&s, &["<img src=x onerror=alert(1)>"]);
    assert!(
        file.contains("author_name") && !file.contains('<') && !file.contains('>'),
        "{file}"
    );
}

#[test]
fn an_author_name_holding_an_email_is_dropped_and_its_row_kept() {
    let s = Site::new("name-email");
    let file = pull_names(&s, &["Sam <sam@example.org>"]);
    assert!(
        !file.contains("author_name") && !file.contains('@'),
        "{file}"
    );
}

#[test]
fn check_reports_a_hand_edited_author_name_that_breaks_the_rule() {
    for (dir, name) in [
        ("name-edit-long", "x".repeat(101)),
        ("name-edit-tab", "Im\\tani".into()),
    ] {
        let s = Site::new(dir);
        fs::write(
            s.dir.join("data/comments.jsonl"),
            format!(
                "{{\"author_name\":\"{name}\",\"book\":\"b\",\"host\":\"claude\",\"host_id\":\"a\",\"id\":\"claude:a\",\"text\":\"t\"}}\n"
            ),
        )
        .unwrap();
        let c = s.run(&["check"]);
        assert!(!ok(&c), "{dir}: {}", out(&c));
        assert!(out(&c).contains("claude:a"), "{}", out(&c));
    }
}

#[test]
fn collection_kept_on_its_host_is_never_read() {
    let s = Site::new("hostonly");
    let o = s.pull("claude", "secrets", r#"[{"id":"a","k":"v"}]"#, &[]);
    assert!(!ok(&o));
    assert!(s.data_files().is_empty());
}

#[test]
fn pulling_twice_adds_nothing_and_the_file_is_byte_identical() {
    let s = Site::new("idempotent");
    let body = r#"[{"id":"b","book":"x","text":"second","created_at":"2026-12-11T10:00:00Z"},{"id":"a","book":"x","text":"first","created_at":"2026-12-10T10:00:00.123Z"}]"#;
    assert!(ok(&s.pull("claude", "comments", body, &[])));
    let once = s.rows("comments");
    let o = s.pull("claude", "comments", body, &[]);
    assert!(out(&o).contains("unchanged"), "{}", out(&o));
    assert_eq!(s.rows("comments"), once);
    assert!(ok(&s.run(&["check"])));
}

#[test]
fn the_order_hosts_are_pulled_in_does_not_change_the_file() {
    let a = Site::new("order-a");
    let b = Site::new("order-b");
    let c1 = r#"[{"id":"1","book":"x","text":"from claude"}]"#;
    let g1 = r#"[{"id":"1","book":"x","text":"from chatgpt"}]"#;
    assert!(
        ok(&a.pull("claude", "comments", c1, &[])) && ok(&a.pull("chatgpt", "comments", g1, &[]))
    );
    assert!(
        ok(&b.pull("chatgpt", "comments", g1, &[])) && ok(&b.pull("claude", "comments", c1, &[]))
    );
    assert_eq!(a.rows("comments"), b.rows("comments"));
}

#[test]
fn check_refuses_a_manifest_that_breaks_the_model() {
    let cases = [
        ("link without a reason", r#""pages": {"link": "chatgpt"}"#),
        (
            "link to a copy that cannot write",
            r#""pages": {"link": "claude", "reason": "r"}"#,
        ),
        ("form on a state collection", r#""pages": {"form": "x"}"#),
        ("missing copy", r#""zzz": "write""#),
    ];
    for (name, pages) in cases {
        let s = Site::new(&format!("manifest-{}", name.replace(' ', "-")));
        let claude = if name == "link to a copy that cannot write" {
            r#"{"none": true, "reason": "r"}"#
        } else {
            r#""write""#
        };
        let m = format!(
            r#"{{"site":"t","copies":["claude","chatgpt","pages"],"collections":{{"r":{{"kind":"state","reach":"git","fields":{{"stars":{{"type":"int"}}}},"on":{{"claude":{claude},"chatgpt":"write",{pages}}}}}}}}}"#
        );
        fs::write(s.dir.join("sitesync.json"), m).unwrap();
        let o = s.run(&["check"]);
        assert!(!ok(&o), "{name} passed check: {}", out(&o));
    }
    let s = Site::new("manifest-reserved");
    fs::write(
        s.dir.join("sitesync.json"),
        MANIFEST.replace(r#""text": {"type": "text""#, r#""host": {"type": "text""#),
    )
    .unwrap();
    assert!(
        !ok(&s.run(&["check"])),
        "a field named host would let a row overwrite its origin"
    );
}

#[test]
fn check_finds_a_hand_edited_row_that_breaks_the_manifest() {
    let s = Site::new("check-rows");
    fs::write(s.dir.join("data/comments.jsonl"), "{\"book\":\"B A D\",\"host\":\"claude\",\"host_id\":\"a\",\"id\":\"claude:a\",\"text\":\"t\"}\n").unwrap();
    assert!(!ok(&s.run(&["check"])));
    fs::write(s.dir.join("data/comments.jsonl"), "{\"book\":\"x\",\"host\":\"git\",\"host_id\":\"a\",\"id\":\"git:a\",\"text\":\"written in git\"}\n").unwrap();
    assert!(
        ok(&s.run(&["check"])),
        "a row written by hand in git has origin git"
    );
    fs::write(s.dir.join("data/secrets.jsonl"), "").unwrap();
    assert!(
        !ok(&s.run(&["check"])),
        "a host-only collection has no file in git"
    );
}

#[test]
fn removing_a_hosts_only_row_through_a_read_that_returns_others_goes_through() {
    let s = Site::new("guard-one");
    let one = r#"{"rows":[{"id":"r1","book":"b1","stars":3}],"complete":true}"#;
    assert!(ok(&s.pull("claude", "ratings", one, &[])));
    let other = r#"{"rows":[{"id":"r2","book":"b2","stars":4}],"complete":true}"#;
    let o = s.pull("claude", "ratings", other, &[]);
    assert!(ok(&o), "{}", out(&o));
    let file = s.rows("ratings");
    assert!(
        file.contains("claude:r2") && !file.contains("claude:r1"),
        "{file}"
    );
}

#[test]
fn an_empty_read_of_a_host_with_one_row_is_stopped() {
    let s = Site::new("guard-empty-one");
    let one = r#"{"rows":[{"id":"r1","book":"b1","stars":3}],"complete":true}"#;
    assert!(ok(&s.pull("claude", "ratings", one, &[])));
    let before = s.rows("ratings");
    let o = s.pull("claude", "ratings", r#"{"rows":[],"complete":true}"#, &[]);
    assert!(!ok(&o), "{}", out(&o));
    assert_eq!(s.rows("ratings"), before);
}

#[test]
fn check_on_a_site_folder_given_as_an_argument_reads_that_folder() {
    let s = Site::new("check-arg");
    let o = sitesync()
        .args(["check", s.dir.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(ok(&o), "{}", out(&o));
    assert!(out(&o).contains("check t: ok"), "{}", out(&o));
}
