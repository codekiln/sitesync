//! `sitesync backup` and the restore drill: a site whose rows live in a
//! data repository and whose uploads live in a media store is backed up to
//! one plain folder, the folder is checked, and the site is put back from
//! that folder alone into an empty data checkout, an empty fake store and an
//! empty fake host. Every repository, row, file, store and host is made up.
//!
//! The tests run the `sitesync` built by cargo. To run them against an
//! installed copy instead, set `SITESYNC_DRILL_BIN_DIR` to the folder that
//! holds `sitesync`, `sitesync-fake-adapter` and `sitesync-fake-store`;
//! `mise run drill:backup` installs them into a new folder and does
//! that.

use sitesync_sdk::files::{rebuild_image, sha256_hex};
use sitesync_sdk::json::{self, Value};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const ID: &str = "k7q2m9x4c1v8b3n6";

const MANIFEST: &str = r#"{
  "site": "recipes",
  "data": {"id": "k7q2m9x4c1v8b3n6"},
  "media": {"store": "photos"},
  "copies": ["claude"],
  "collections": {
    "messages": {
      "kind": "append", "reach": "git", "publish": true,
      "fields": {"text": {"type": "text", "required": true, "max": 40}},
      "on": {"claude": "write"}
    },
    "photos": {
      "kind": "append", "reach": "git",
      "fields": {"photo": {"type": "image", "required": true}, "caption": {"type": "text"}},
      "on": {"claude": "write"}
    }
  }
}"#;

const DESCRIBE: &str = r#"{"ok":true,"versions":[1],"publish":"files","access":["write","form"],"agent":false,"restore":true,"files":true,"limits":{"bytes":20971520}}"#;
const LAST: &str = r#"{"ok":true,"cursor":null,"complete":true}"#;

/// The program `name`: from `SITESYNC_DRILL_BIN_DIR` when set, so the tests
/// can run an installed copy, else the one cargo built.
fn bin(name: &str) -> PathBuf {
    if let Some(d) = std::env::var_os("SITESYNC_DRILL_BIN_DIR") {
        let p = Path::new(&d).join(name);
        assert!(p.is_file(), "SITESYNC_DRILL_BIN_DIR has no {name}");
        return fs::canonicalize(p).unwrap();
    }
    let built = match name {
        "sitesync" => env!("CARGO_BIN_EXE_sitesync"),
        "sitesync-fake-adapter" => env!("CARGO_BIN_EXE_sitesync-fake-adapter"),
        "sitesync-fake-store" => env!("CARGO_BIN_EXE_sitesync-fake-store"),
        _ => panic!("no program {name}"),
    };
    fs::canonicalize(built).unwrap()
}

fn root_of(group: &str, name: &str) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("backup")
        .join(group)
        .join(name);
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    fs::canonicalize(&root).unwrap()
}

fn parse(s: &str) -> Value {
    json::parse(s, json::LIMITS).unwrap()
}

fn get(v: &Value, k: &str) -> String {
    match v {
        Value::Obj(o) => match o.get(k) {
            Some(Value::Str(s)) => s.clone(),
            Some(x) => json::to_string(x),
            None => String::new(),
        },
        _ => String::new(),
    }
}

fn mode(p: &Path, m: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(p, fs::Permissions::from_mode(m)).unwrap();
}

fn code(o: &Output) -> i32 {
    o.status.code().unwrap_or(-1)
}

fn out(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

fn git_in(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git")
        .current_dir(dir)
        .args([
            "-c",
            "user.name=sitesync-test",
            "-c",
            "user.email=test@example.invalid",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

/// A repository with one commit on `main`, whose `origin/HEAD` names
/// `main`.
fn init_repo(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    git_in(dir, &["init", "--quiet", "--initial-branch=main"]);
    commit_all(dir, "start");
    land(dir);
    git_in(
        dir,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
}

fn commit_all(dir: &Path, m: &str) {
    git_in(dir, &["add", "-A"]);
    git_in(dir, &["commit", "--quiet", "--allow-empty", "-m", m]);
}

/// Move `origin/main` to HEAD, as merging a pull request does.
fn land(dir: &Path) {
    git_in(dir, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
}

/// Merge `branch` into `main` with a fast-forward and land it.
fn merge_to_main(dir: &Path, branch: &str) {
    git_in(dir, &["switch", "--quiet", "main"]);
    git_in(dir, &["merge", "--quiet", "--ff-only", branch]);
    land(dir);
}

/// Standard base64 with padding, for building file lines.
fn base64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len() / 3 * 4 + 4);
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                out.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// A small PNG whose width makes it different from every other.
fn tiny_png(width: u32) -> Vec<u8> {
    let chunk = |tag: &[u8; 4], data: &[u8]| {
        let mut out = (data.len() as u32).to_be_bytes().to_vec();
        out.extend_from_slice(tag);
        out.extend_from_slice(data);
        out.extend_from_slice(&[0, 0, 0, 0]);
        out
    };
    let mut ihdr = width.to_be_bytes().to_vec();
    ihdr.extend_from_slice(&1u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    out.extend(chunk(b"IHDR", &ihdr));
    out.extend(chunk(b"IDAT", &[0x78, 0x9c]));
    out.extend(chunk(b"IEND", &[]));
    out
}

/// The file the core keeps for `tiny_png(width)`, and its name.
fn stored_png(width: u32) -> (String, Vec<u8>) {
    let (_, rebuilt) = rebuild_image(&tiny_png(width)).unwrap();
    (format!("{}.png", sha256_hex(&rebuilt)), rebuilt)
}

fn file_line(reference: &str, bytes: &[u8]) -> String {
    format!(
        r#"{{"file":{{"ref":"{reference}","sha256":"{}","base64":"{}"}}}}"#,
        sha256_hex(bytes),
        base64(bytes)
    )
}

fn message(hid: &str, author: &str, text: &str) -> String {
    format!(
        r#"{{"row":{{"id":"{hid}","author":{{"id":"{author}"}},"fields":{{"text":"{text}"}}}}}}"#
    )
}

fn photo(hid: &str, author: &str, reference: &str, caption: &str) -> String {
    format!(
        r#"{{"row":{{"id":"{hid}","author":{{"id":"{author}"}},"fields":{{"photo":"{reference}","caption":"{caption}"}}}}}}"#
    )
}

/// Every regular file under `dir`, by path relative to it, with its bytes.
fn tree(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut all = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            let md = fs::symlink_metadata(&p).unwrap();
            if md.is_dir() {
                stack.push(p);
            } else {
                let rel = p.strip_prefix(dir).unwrap().display().to_string();
                all.push((rel, fs::read(&p).unwrap_or_default()));
            }
        }
    }
    all.sort();
    all
}

/// Copy a folder, as copying a backup to other storage and back does.
fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for (rel, bytes) in tree(from) {
        let p = to.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    }
}

/// The ids of the rows in a rows file.
fn ids(text: &str) -> BTreeSet<String> {
    text.lines().map(|l| get(&parse(l), "id")).collect()
}

/// One place a site can live: an app checkout, a data checkout, a state
/// folder, a fake store and a fake host, each under its own folder.
struct Place {
    root: PathBuf,
    app: PathBuf,
    site: PathBuf,
    repo: PathBuf,
    data: PathBuf,
    state: PathBuf,
    cfg: PathBuf,
    store: PathBuf,
    host: PathBuf,
    state_home: PathBuf,
}

impl Place {
    /// An app checkout holding the site on `main`, a data checkout on
    /// `main`, holding a data root with no rows when `data_root` is true and
    /// nothing otherwise, and empty folders for the state, the fake store
    /// and the fake host.
    fn new(root: &Path, data_root: bool) -> Place {
        let p = Place {
            root: root.to_path_buf(),
            app: root.join("app"),
            site: root.join("app/site"),
            repo: root.join("data-repo"),
            data: root.join("data-repo/recipes"),
            state: root.join("state"),
            cfg: root.join("cfg"),
            store: root.join("objects"),
            host: root.join("host"),
            state_home: root.join("state-home"),
        };
        fs::create_dir_all(&p.site).unwrap();
        fs::write(p.site.join("sitesync.json"), MANIFEST).unwrap();
        init_repo(&p.app);
        fs::create_dir_all(&p.repo).unwrap();
        if data_root {
            fs::create_dir_all(p.data.join("data")).unwrap();
            fs::write(
                p.data.join("sitesync-data.json"),
                format!(r#"{{"v":1,"id":"{ID}","schema":1}}"#),
            )
            .unwrap();
        }
        init_repo(&p.repo);
        for d in [&p.cfg, &p.store, &p.host, &p.state_home] {
            fs::create_dir_all(d).unwrap();
            mode(d, 0o755);
        }
        fs::create_dir_all(&p.state).unwrap();
        mode(&p.state, 0o700);
        p.adapters();
        p.script(&[]);
        p
    }

    /// The adapters file: `claude` runs the fake adapter, keeping rows in
    /// the fake host when no script rule answers, and the store `photos`
    /// runs the fake store.
    fn adapters(&self) {
        let fake = bin("sitesync-fake-adapter");
        let store = bin("sitesync-fake-store");
        let body = format!(
            r#"{{"v": 1,
  "adapters": {{"claude": {{"program": "{fake}", "env": {{"PATH": "/usr/bin:/bin", "SITESYNC_FAKE_SCRIPT": "{c}/script.json", "SITESYNC_FAKE_LOG": "{c}/log.jsonl", "SITESYNC_FAKE_HOST": "{h}"}}}}}},
  "stores": {{"photos": {{"program": "{store}", "env": {{"PATH": "/usr/bin:/bin", "SITESYNC_FAKE_STORE_DIR": "{s}", "SITESYNC_FAKE_STORE_LOG": "{c}/store-log.jsonl"}}}}}}}}"#,
            fake = fake.display(),
            store = store.display(),
            c = self.cfg.display(),
            h = self.host.display(),
            s = self.store.display(),
        );
        let f = self.cfg.join("adapters.json");
        fs::write(&f, body).unwrap();
        mode(&f, 0o644);
    }

    /// Script the fake adapter: `describe`, then a pull of each collection
    /// answering its lines and a last page. With no pulls, the fake host
    /// answers every pull and restore.
    fn script(&self, pulls: &[(&str, Vec<String>)]) {
        let mut rules = vec![format!(
            r#"{{"when":{{"op":"describe"}},"lines":[{}]}}"#,
            json::to_string(&Value::Str(DESCRIBE.into()))
        )];
        for (collection, lines) in pulls {
            let mut all: Vec<Value> = lines.iter().map(|l| Value::Str(l.clone())).collect();
            all.push(Value::Str(LAST.into()));
            rules.push(format!(
                r#"{{"when":{{"op":"pull","collection":"{collection}"}},"lines":{}}}"#,
                json::to_string(&Value::Arr(all))
            ));
        }
        fs::write(
            self.cfg.join("script.json"),
            format!(r#"{{"rules":[{}]}}"#, rules.join(",")),
        )
        .unwrap();
    }

    /// Run `sitesync` in the site folder, exactly as given.
    fn bare(&self, args: &[&str]) -> Output {
        Command::new(bin("sitesync"))
            .env("XDG_STATE_HOME", &self.state_home)
            .current_dir(&self.site)
            .args(args)
            .output()
            .unwrap()
    }

    /// Run `sitesync` with the adapters file, `--data` and `--state`.
    fn run(&self, args: &[&str]) -> Output {
        let mut v: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        if !matches!(args.first(), Some(&"backup" | &"export")) {
            v.extend([
                "--adapters".into(),
                self.cfg.join("adapters.json").display().to_string(),
            ]);
        }
        v.extend([
            "--data".into(),
            self.data.display().to_string(),
            "--state".into(),
            self.state.display().to_string(),
        ]);
        let refs: Vec<&str> = v.iter().map(String::as_str).collect();
        self.bare(&refs)
    }

    fn backup(&self, to: &Path) -> Output {
        self.run(&["backup", "--out", to.to_str().unwrap()])
    }

    fn verify(&self, folder: &Path) -> Output {
        self.bare(&["backup", "--verify", folder.to_str().unwrap()])
    }

    fn rows(&self, c: &str) -> String {
        fs::read_to_string(self.data.join(format!("data/{c}.jsonl"))).unwrap_or_default()
    }

    /// A copy's record, as publishing the copy writes it.
    fn record(&self, host_id: &str) {
        let d = self.state.join("records");
        fs::create_dir_all(&d).unwrap();
        fs::write(
            d.join("claude.json"),
            format!(
                r#"{{"address":"https://example.test/claude","commit":"{}","copy":"claude","digest":"sha256:{}","host_id":"{host_id}","site":"recipes","v":1}}"#,
                "0".repeat(40),
                "1".repeat(64)
            ),
        )
        .unwrap();
    }

    /// The requests the fake adapter received, `describe` left out.
    fn requests(&self) -> Vec<Value> {
        fs::read_to_string(self.cfg.join("log.jsonl"))
            .unwrap_or_default()
            .lines()
            .map(|l| match parse(l) {
                Value::Obj(mut o) => o.remove("request").unwrap(),
                _ => panic!(),
            })
            .filter(|r| get(r, "op") != "describe")
            .collect()
    }
}

/// The photos the seeded site's rows name.
fn seeded_photos() -> Vec<(String, Vec<u8>)> {
    vec![stored_png(3), stored_png(5)]
}

/// A site whose data checkout holds, on `main`, messages from two readers
/// and two photos, pulled from the copy `claude` through the scripted
/// adapter: the uploads are in the fake store and the verified media folder.
fn seeded(group: &str, name: &str) -> Place {
    let p = Place::new(&root_of(group, name), true);
    p.script(&[
        (
            "messages",
            vec![
                message("u1-m1", "u1", "First of reader one."),
                message("u1-m2", "u1", "Second of reader one."),
                message("u2-m1", "u2", "Only one of reader two."),
            ],
        ),
        (
            "photos",
            vec![
                photo("u1-p1", "u1", "asset-1", "a pie"),
                file_line("asset-1", &tiny_png(3)),
                photo("u2-p1", "u2", "asset-2", "a loaf"),
                file_line("asset-2", &tiny_png(5)),
            ],
        ),
    ]);
    git_in(&p.repo, &["switch", "--quiet", "-c", "pull-rows"]);
    let o = p.run(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 0, "seed pull: {}", out(&o));
    commit_all(&p.repo, "pull rows from claude");
    // The owner removes one message for good: a tombstone takes its line.
    let rows: Vec<String> = p
        .rows("messages")
        .lines()
        .map(|l| {
            if get(&parse(l), "id") == REMOVED {
                TOMBSTONE.to_string()
            } else {
                l.to_string()
            }
        })
        .collect();
    fs::write(p.data.join("data/messages.jsonl"), rows.join("\n") + "\n").unwrap();
    commit_all(&p.repo, "remove one message");
    merge_to_main(&p.repo, "pull-rows");
    p
}

/// The message the owner removed, and the tombstone in its place.
const REMOVED: &str = "claude:u1-m2";
const TOMBSTONE: &str = r#"{"host":"claude","host_id":"u1-m2","id":"claude:u1-m2","removed":true}"#;

// ---------- 9.1 backup --out ----------

#[test]
fn help_names_the_backup_command() {
    let o = Command::new(bin("sitesync"))
        .args(["help", "backup"])
        .output()
        .unwrap();
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("--verify <OUT>"), "{}", out(&o));
    let o = Command::new(bin("sitesync"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(out(&o).contains("backup  Write or verify"), "{}", out(&o));
}

#[test]
fn backup_holds_private_rows_and_their_files() {
    let p = seeded("write", "private-rows");
    let to = p.root.join("backup-1");
    let o = p.backup(&to);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let text = out(&o);
    assert!(!text.contains("reader one"), "{text}");
    assert_eq!(
        fs::read(to.join("sitesync-data.json")).unwrap(),
        fs::read(p.data.join("sitesync-data.json")).unwrap()
    );
    // Both the published messages and the private photos, as stored.
    for c in ["messages", "photos"] {
        assert_eq!(
            fs::read_to_string(to.join(format!("data/{c}.jsonl"))).unwrap(),
            p.rows(c)
        );
    }
    for (name, bytes) in seeded_photos() {
        assert_eq!(fs::read(to.join("media").join(&name)).unwrap(), bytes);
    }
    let names: Vec<String> = tree(&to).into_iter().map(|(n, _)| n).collect();
    assert_eq!(names.len(), 5, "{names:?}");
    use std::os::unix::fs::PermissionsExt;
    let m = fs::metadata(&to).unwrap().permissions().mode();
    assert_eq!(m & 0o077, 0, "a backup holds private rows: mode {m:o}");
}

#[test]
fn same_backup_twice_is_identical() {
    let p = seeded("write", "twice");
    let (a, b) = (p.root.join("backup-a"), p.root.join("backup-b"));
    assert_eq!(code(&p.backup(&a)), 0);
    assert_eq!(code(&p.backup(&b)), 0);
    assert_eq!(tree(&a), tree(&b));
}

#[test]
fn backup_into_an_existing_folder_is_refused() {
    let p = seeded("write", "existing");
    let to = p.root.join("backup-here");
    fs::create_dir_all(&to).unwrap();
    fs::write(to.join("keep.txt"), "mine").unwrap();
    let o = p.backup(&to);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("already exists"), "{}", out(&o));
    assert_eq!(tree(&to).len(), 1);
}

#[test]
fn backup_into_the_app_checkout_is_refused() {
    let p = seeded("write", "into-app");
    let to = p.app.join("backup");
    let o = p.backup(&to);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("site's working tree"), "{}", out(&o));
    assert!(!to.exists());
}

#[test]
fn backup_into_the_data_checkout_is_refused() {
    let p = seeded("write", "into-data");
    let to = p.repo.join("backup");
    let o = p.backup(&to);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("data checkout"), "{}", out(&o));
    assert!(!to.exists());
}

#[test]
fn backup_names_a_missing_upload() {
    let p = seeded("write", "missing-upload");
    let (gone, _) = &seeded_photos()[1];
    fs::remove_file(p.state.join("media").join(gone)).unwrap();
    let to = p.root.join("backup");
    let o = p.backup(&to);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains(gone.as_str()), "{}", out(&o));
    assert!(out(&o).contains("media fetch"), "{}", out(&o));
    assert!(!to.exists());
    assert!(!p.root.join(".backup.partial").exists());
}

#[test]
fn backup_of_a_damaged_upload_is_refused() {
    let p = seeded("write", "damaged-upload");
    let (name, bytes) = &seeded_photos()[0];
    let mut other = bytes.clone();
    let last = other.len() - 1;
    other[last] ^= 1;
    fs::write(p.state.join("media").join(name), other).unwrap();
    let to = p.root.join("backup");
    let o = p.backup(&to);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains(name.as_str()), "{}", out(&o));
    assert!(!to.exists());
}

#[test]
fn backup_with_uncommitted_rows_is_refused() {
    let p = seeded("write", "uncommitted");
    let mut rows = p.rows("messages");
    rows = rows.replace("First of reader one.", "Edited by hand.");
    fs::write(p.data.join("data/messages.jsonl"), rows).unwrap();
    let to = p.root.join("backup");
    let o = p.backup(&to);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("uncommitted"), "{}", out(&o));
    assert!(!to.exists());
}

#[test]
fn backup_of_rows_that_fail_check_is_refused() {
    let p = seeded("write", "fails-check");
    let rows = p
        .rows("messages")
        .replace("\"text\":", "\"note\":\"x\",\"text\":");
    fs::write(p.data.join("data/messages.jsonl"), rows).unwrap();
    commit_all(&p.repo, "a row with an undeclared field");
    let to = p.root.join("backup");
    let o = p.backup(&to);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(!out(&o).contains("reader one"), "{}", out(&o));
    assert!(!to.exists());
}

#[test]
fn backup_without_state_is_refused() {
    let p = seeded("write", "no-state");
    let to = p.root.join("backup");
    let o = p.bare(&[
        "backup",
        "--out",
        to.to_str().unwrap(),
        "--data",
        p.data.to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("--state"), "{}", out(&o));
    assert!(!to.exists());
}

#[test]
fn backup_while_another_sitesync_writes_is_refused() {
    let p = seeded("write", "locked");
    let lock = p.repo.join(".git/sitesync-write.lock");
    fs::write(&lock, "").unwrap();
    let to = p.root.join("backup");
    let o = p.backup(&to);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("another sitesync is writing"),
        "{}",
        out(&o)
    );
    assert!(!to.exists());
    assert!(lock.exists(), "backup removed a lock it did not take");
}

/// A `git` that changes a rows file of the data checkout on its `n`th
/// start, then runs the real `git`, so a test can change the rows at each
/// point of a backup in turn.
fn git_changing_rows_at(p: &Place, n: u32) -> PathBuf {
    let real = String::from_utf8(
        Command::new("sh")
            .args(["-c", "command -v git"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap()
    .trim()
    .to_string();
    let dir = p.root.join(format!("git-at-{n}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let count = dir.join("starts");
    let rows = p.data.join("data/messages.jsonl");
    let script = dir.join("git");
    fs::write(
        &script,
        format!(
            "#!/bin/sh\nn=$(cat '{c}' 2>/dev/null || echo 0)\nn=$((n+1))\necho $n > '{c}'\nif [ \"$n\" = {n} ]; then\n  sed -e 's/First of reader one./Changed meanwhile./' '{r}' > '{r}.new' && mv '{r}.new' '{r}'\nfi\nexec '{real}' \"$@\"\n",
            c = count.display(),
            r = rows.display(),
        ),
    )
    .unwrap();
    mode(&script, 0o755);
    dir
}

#[test]
fn rows_changed_while_backup_runs_never_reach_it() {
    let p = seeded("write", "changed-meanwhile");
    let committed = p.rows("messages");
    let mut refused = 0;
    for n in 1..=16 {
        git_in(&p.repo, &["checkout", "--quiet", "--", "."]);
        let dir = git_changing_rows_at(&p, n);
        let to = p.root.join(format!("backup-{n}"));
        let path = format!("{}:/usr/bin:/bin", dir.display());
        let o = Command::new(bin("sitesync"))
            .env("XDG_STATE_HOME", &p.state_home)
            .env("PATH", &path)
            .current_dir(&p.site)
            .args([
                "backup",
                "--out",
                to.to_str().unwrap(),
                "--data",
                p.data.to_str().unwrap(),
                "--state",
                p.state.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        match code(&o) {
            0 => assert_eq!(
                fs::read_to_string(to.join("data/messages.jsonl")).unwrap(),
                committed,
                "start {n}: the backup holds rows of no commit"
            ),
            2 => {
                assert!(!to.exists(), "start {n}: {}", out(&o));
                refused += 1;
            }
            c => panic!("start {n}: exit {c}: {}", out(&o)),
        }
        assert!(
            !p.root.join(format!(".backup-{n}.partial")).exists(),
            "start {n}"
        );
    }
    assert!(
        refused > 1,
        "no start was refused, so the test changed nothing"
    );
    git_in(&p.repo, &["checkout", "--quiet", "--", "."]);
}

// ---------- 9.2 backup --verify ----------

/// A seeded site and a backup of it, copied to other storage and back.
fn copied_backup(name: &str) -> (Place, PathBuf) {
    let p = seeded("verify", name);
    let first = p.root.join("backup");
    assert_eq!(code(&p.backup(&first)), 0);
    let copy = p.root.join("copied-back");
    copy_tree(&first, &copy);
    (p, copy)
}

#[test]
fn copied_backup_verifies() {
    let (p, copy) = copied_backup("copied");
    let o = p.verify(&copy);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(
        out(&o).contains("ok, 2 rows files and 2 uploads"),
        "{}",
        out(&o)
    );
}

#[test]
fn same_size_corruption_in_a_backup_is_reported() {
    let (p, copy) = copied_backup("same-size");
    let (name, bytes) = &seeded_photos()[0];
    let mut other = bytes.clone();
    let last = other.len() - 1;
    other[last] ^= 1;
    fs::write(copy.join("media").join(name), &other).unwrap();
    let o = p.verify(&copy);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains(name.as_str()), "{}", out(&o));
    assert!(out(&o).contains("does not hash to its name"), "{}", out(&o));
}

#[test]
fn row_edited_in_a_backup_is_reported() {
    let (p, copy) = copied_backup("row-edited");
    let f = copy.join("data/messages.jsonl");
    let mut lines: Vec<String> = fs::read_to_string(&f)
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect();
    lines[0] = lines[0].replace("\"text\":", "\"note\":\"x\",\"text\":");
    fs::write(&f, lines.join("\n") + "\n").unwrap();
    let o = p.verify(&copy);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(
        out(&o).contains("messages: a row holds a key or value the manifest does not allow"),
        "{}",
        out(&o)
    );
    assert!(out(&o).contains("1 problems"), "{}", out(&o));
    assert!(!out(&o).contains("reader one"), "{}", out(&o));
}

#[test]
fn stray_file_in_a_backup_is_reported() {
    let (p, copy) = copied_backup("stray");
    let (extra, bytes) = stored_png(7);
    fs::write(copy.join("media").join(&extra), bytes).unwrap();
    fs::write(copy.join("notes.txt"), "made up").unwrap();
    let o = p.verify(&copy);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains("no row names this file"), "{}", out(&o));
    assert!(out(&o).contains("notes.txt"), "{}", out(&o));
}

#[test]
fn link_in_a_backup_is_reported() {
    let (p, copy) = copied_backup("link");
    let (name, _) = &seeded_photos()[0];
    let f = copy.join("media").join(name);
    fs::remove_file(&f).unwrap();
    std::os::unix::fs::symlink(p.state.join("media").join(name), &f).unwrap();
    let o = p.verify(&copy);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains("symbolic link"), "{}", out(&o));
}

#[test]
fn backup_of_another_site_is_reported() {
    let (p, copy) = copied_backup("other-id");
    fs::write(
        copy.join("sitesync-data.json"),
        r#"{"v":1,"id":"p4w8z1r6t3y9u2e5","schema":1}"#,
    )
    .unwrap();
    let o = p.verify(&copy);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains("data id"), "{}", out(&o));
}

#[test]
fn backup_at_another_schema_is_reported() {
    let (p, copy) = copied_backup("other-schema");
    fs::write(
        copy.join("sitesync-data.json"),
        format!(r#"{{"v":1,"id":"{ID}","schema":2}}"#),
    )
    .unwrap();
    let o = p.verify(&copy);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains("schema 2"), "{}", out(&o));
}

#[test]
fn backup_missing_an_upload_is_reported() {
    let (p, copy) = copied_backup("missing-in-backup");
    let (name, _) = &seeded_photos()[1];
    fs::remove_file(copy.join("media").join(name)).unwrap();
    let o = p.verify(&copy);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains(name.as_str()), "{}", out(&o));
}

/// The checksum program: `sha256sum` where it exists, else `shasum -a 256`.
fn sha256_tool() -> &'static str {
    let has = Command::new("sh")
        .args(["-c", "command -v sha256sum"])
        .output()
        .unwrap()
        .status
        .success();
    if has { "sha256sum" } else { "shasum -a 256" }
}

/// Run the commands docs/data-repository.md gives to write, or check, a
/// SHA256SUMS file kept outside a backup folder.
fn sums(folder: &Path, file: &Path, check: bool) -> Output {
    let tool = sha256_tool();
    let cmd = if check {
        format!(
            "cd '{}' && {tool} -c '{}'",
            folder.display(),
            file.display()
        )
    } else {
        format!(
            "cd '{}' && find . -type f | LC_ALL=C sort | xargs {tool} > '{}'",
            folder.display(),
            file.display()
        )
    };
    Command::new("sh").args(["-c", &cmd]).output().unwrap()
}

#[test]
fn removed_valid_row_is_caught_by_the_checksums_kept_beside_the_backup() {
    let (p, copy) = copied_backup("sums");
    let file = p.root.join("copied-back.SHA256SUMS");
    let o = sums(&copy, &file, false);
    assert!(o.status.success(), "{}", out(&o));
    assert_eq!(fs::read_to_string(&file).unwrap().lines().count(), 5);
    assert!(sums(&copy, &file, true).status.success());
    // One valid row removed: every remaining row and file still keeps the
    // manifest's rules, so --verify cannot see it. The checksums can.
    let f = copy.join("data/messages.jsonl");
    let lines: Vec<String> = fs::read_to_string(&f)
        .unwrap()
        .lines()
        .skip(1)
        .map(str::to_string)
        .collect();
    fs::write(&f, lines.join("\n") + "\n").unwrap();
    assert_eq!(code(&p.verify(&copy)), 0);
    let o = sums(&copy, &file, true);
    assert!(!o.status.success(), "{}", out(&o));
    assert!(out(&o).contains("messages.jsonl"), "{}", out(&o));
}

#[test]
fn backup_verify_changes_nothing() {
    let (p, copy) = copied_backup("unchanged");
    let (name, bytes) = &seeded_photos()[0];
    let mut other = bytes.clone();
    other[20] ^= 1;
    fs::write(copy.join("media").join(name), &other).unwrap();
    let before = (tree(&copy), tree(&p.state), tree(&p.data));
    assert_eq!(code(&p.verify(&copy)), 1);
    assert_eq!(before, (tree(&copy), tree(&p.state), tree(&p.data)));
}

// ---------- 9.3 the restore drill ----------

/// From a verified backup alone, fill an empty data checkout, an empty fake
/// store and an empty fake host, then show that every check reports nothing
/// to do and that every row id, row and file is the backup's.
#[test]
fn site_is_restored_from_a_backup_into_empty_targets() {
    // The originals: a site, its data checkout, store, state and host.
    let old = seeded("drill", "originals");
    let first = old.root.join("backup");
    let o = old.backup(&first);
    assert_eq!(code(&o), 0, "backup: {}", out(&o));
    let backup_ids: Vec<BTreeSet<String>> = ["messages", "photos"]
        .iter()
        .map(|c| ids(&old.rows(c)))
        .collect();

    // The backup goes to other storage; everything else is lost. The
    // site's code comes back from its own repository: here, a new app
    // checkout beside new, empty targets, a data checkout with no data
    // root, a state folder, a store and a host.
    let drill = root_of("drill", "restored");
    let kept = drill.join("kept-backup");
    copy_tree(&first, &kept);
    fs::remove_dir_all(&old.root).unwrap();
    assert!(!old.store.exists() && !old.data.exists() && !old.state.exists());
    let new = Place::new(&drill.join("site"), false);
    assert!(tree(&new.store).is_empty() && tree(&new.host).is_empty());
    assert!(!new.data.exists());
    let o = new.verify(&kept);
    assert_eq!(code(&o), 0, "verify the kept copy: {}", out(&o));

    // A damaged copy of the backup is refused before anyone relies on it.
    let damaged = drill.join("damaged-backup");
    copy_tree(&kept, &damaged);
    let (name, bytes) = &seeded_photos()[1];
    let mut other = bytes.clone();
    other[20] ^= 1;
    fs::write(damaged.join("media").join(name), &other).unwrap();
    assert_eq!(code(&new.verify(&damaged)), 1);

    // The rows go into the new data checkout, on a branch.
    git_in(&new.repo, &["switch", "--quiet", "-c", "restore"]);
    fs::create_dir_all(new.data.join("data")).unwrap();
    fs::copy(
        kept.join("sitesync-data.json"),
        new.data.join("sitesync-data.json"),
    )
    .unwrap();
    for c in ["messages", "photos"] {
        let f = format!("data/{c}.jsonl");
        fs::copy(kept.join(&f), new.data.join(&f)).unwrap();
    }
    commit_all(&new.repo, "restore rows from a backup");
    let o = new.run(&["check"]);
    assert_eq!(code(&o), 0, "check: {}", out(&o));

    // The store is refilled from the backup's media/.
    let media_from = kept.join("media");
    let o = new.run(&["media", "push", "--from", media_from.to_str().unwrap()]);
    assert_eq!(code(&o), 0, "media push: {}", out(&o));
    assert!(out(&o).contains("2 sent"), "{}", out(&o));
    for (name, bytes) in seeded_photos() {
        assert_eq!(fs::read(new.store.join(&name)).unwrap(), bytes);
    }

    // The copy, published again to a new host, gets its readers' rows back.
    merge_to_main(&new.repo, "restore");
    // The copy's record was in the lost state folder: without one there is
    // no host to restore to. Publishing the copy again writes a new record;
    // here it is written directly, in place of that publish.
    let o = new.run(&["plan", "--restore", "claude"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("has no record"), "{}", out(&o));
    new.record("claude-2");
    let plan = new.state.join("plan.json");
    let o = new.run(&[
        "plan",
        "--restore",
        "claude",
        "--out",
        plan.to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 0, "plan --restore: {}", out(&o));
    assert!(!out(&o).contains("reader one"), "{}", out(&o));
    let o = new.run(&["apply", plan.to_str().unwrap()]);
    assert_eq!(code(&o), 0, "apply: {}", out(&o));
    let restored: Vec<String> = new
        .requests()
        .iter()
        .filter(|r| get(r, "op") == "restore")
        .map(|r| get(r, "collection"))
        .collect();
    assert_eq!(restored, ["messages", "photos"], "{:?}", new.requests());

    // Every check reports nothing to do.
    let o = new.run(&["media", "check"]);
    assert_eq!(code(&o), 0, "media check: {}", out(&o));
    assert!(
        out(&o).contains("2 named, 0 missing, 0 unnamed"),
        "{}",
        out(&o)
    );
    let o = new.run(&["media", "fetch", "--fresh"]);
    assert_eq!(code(&o), 0, "media fetch --fresh: {}", out(&o));
    assert!(out(&o).contains("0 failed"), "{}", out(&o));
    let again = new.state.join("plan-again.json");
    let o = new.run(&[
        "plan",
        "--restore",
        "claude",
        "--out",
        again.to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 0, "second plan --restore: {}", out(&o));
    let second = parse(&fs::read_to_string(&again).unwrap());
    assert_eq!(get(&second, "steps"), "[]", "{}", out(&o));
    git_in(&new.repo, &["switch", "--quiet", "-c", "pull-rows"]);
    let before: Vec<String> = ["messages", "photos"].iter().map(|c| new.rows(c)).collect();
    let o = new.run(&["pull", "--from", "claude"]);
    assert_eq!(code(&o), 0, "pull: {}", out(&o));
    let after: Vec<String> = ["messages", "photos"].iter().map(|c| new.rows(c)).collect();
    assert_eq!(before, after, "the pull changed a rows file");
    assert_eq!(git_in(&new.repo, &["status", "--porcelain"]), "");

    // The removed message stays removed: the backup and the restored rows
    // hold its tombstone and no row, and no restore request carried it.
    assert!(
        fs::read_to_string(kept.join("data/messages.jsonl"))
            .unwrap()
            .contains(TOMBSTONE)
    );
    assert!(new.rows("messages").contains(TOMBSTONE));
    assert!(!new.rows("messages").contains("Second of reader one."));
    for r in new.requests().iter().filter(|r| get(r, "op") == "restore") {
        assert!(!get(r, "rows").contains("u1-m2"), "{r:?}");
    }
    assert!(
        !fs::read_to_string(new.host.join("messages.jsonl"))
            .unwrap()
            .contains("u1-m2"),
        "the host was given the removed message"
    );

    // The export, the build's only data input, holds the published
    // messages without the removed one and without its tombstone, and no
    // row of the private photos.
    let o = new.run(&["export"]);
    assert_eq!(code(&o), 0, "export: {}", out(&o));
    let exported = fs::read_to_string(new.state.join("export/data/messages.jsonl")).unwrap();
    assert_eq!(exported.lines().count(), 2, "{exported}");
    assert!(!exported.contains("u1-m2"), "{exported}");
    assert!(!new.state.join("export/data/photos.jsonl").exists());

    // Every row id, row and file is the backup's.
    for (i, c) in ["messages", "photos"].iter().enumerate() {
        assert_eq!(
            new.rows(c),
            fs::read_to_string(kept.join(format!("data/{c}.jsonl"))).unwrap()
        );
        assert_eq!(ids(&new.rows(c)), backup_ids[i]);
        let host_ids: BTreeSet<String> = fs::read_to_string(new.host.join(format!("{c}.jsonl")))
            .unwrap()
            .lines()
            .map(|l| format!("claude:{}", get(&parse(l), "id")))
            .collect();
        let live: BTreeSet<String> = backup_ids[i]
            .iter()
            .filter(|id| id.as_str() != REMOVED)
            .cloned()
            .collect();
        assert_eq!(host_ids, live, "the host's rows of {c}");
    }

    // Done again, the restore changes nothing, and a backup of the restored
    // site is the backup it came from, byte for byte.
    git_in(&new.repo, &["switch", "--quiet", "main"]);
    let o = new.run(&["media", "push", "--from", media_from.to_str().unwrap()]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("0 sent"), "{}", out(&o));
    let roundtrip = drill.join("backup-of-restored");
    let o = new.backup(&roundtrip);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(tree(&roundtrip), tree(&kept));
    let o = new.verify(&roundtrip);
    assert_eq!(code(&o), 0, "{}", out(&o));
}
