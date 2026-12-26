//! A site that keeps its uploads in a media store, run against the built
//! binary with the fake adapter and the fake store. Each test name says what
//! a store, a host, a row or the owner tries and what must happen. Every
//! name, row and file is made up.

use sitesync_sdk::files::{rebuild_image, sha256_hex};
use sitesync_sdk::json::{self, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn state_home() -> PathBuf {
    let p = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("state-home-media");
    fs::create_dir_all(&p).unwrap();
    fs::canonicalize(&p).unwrap()
}

fn sitesync() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_sitesync"));
    c.env("XDG_STATE_HOME", state_home());
    c
}

fn real(p: &str) -> String {
    fs::canonicalize(p).unwrap().display().to_string()
}

const MANIFEST: &str = r#"{
  "site": "recipes",
  "copies": ["claude", "pages"],
  "media": {"store": "photos"},
  "collections": {
    "photos": {
      "kind": "append", "reach": "git",
      "fields": {"photo": {"type": "image", "required": true}, "caption": {"type": "text"}},
      "on": {"claude": "write", "pages": {"none": true, "reason": "Pages has no store."}}
    },
    "sheets": {
      "kind": "append", "reach": "git",
      "fields": {"sheet": {"type": "file", "types": ["pdf", "mp4", "wav"], "max_bytes": 536870912}},
      "on": {"claude": "write", "pages": {"none": true, "reason": "Pages has no store."}}
    }
  }
}"#;

const DESCRIBE: &str = r#"{"ok":true,"versions":[1],"publish":"files","access":["write","form"],"agent":true,"files":true,"limits":{"bytes":20971520}}"#;
const LAST: &str = r#"{"ok":true,"cursor":null,"complete":true}"#;

fn parse(s: &str) -> Value {
    json::parse(s, json::LIMITS).unwrap()
}

fn get(v: &Value, k: &str) -> Value {
    match v {
        Value::Obj(o) => o.get(k).cloned().unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

fn private(p: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(p, fs::Permissions::from_mode(mode)).unwrap();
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

/// A made-up PDF that differs by `n`, and its name.
fn pdf(n: u32) -> (String, Vec<u8>) {
    let bytes = format!("%PDF-1.7\n% made-up recipe sheet {n}\n%%EOF\n").into_bytes();
    (format!("{}.pdf", sha256_hex(&bytes)), bytes)
}

fn file_line(reference: &str, bytes: &[u8]) -> String {
    format!(
        r#"{{"file":{{"ref":"{reference}","sha256":"{}","base64":"{}"}}}}"#,
        sha256_hex(bytes),
        base64(bytes)
    )
}

fn photo_row(id: &str, value: &str) -> String {
    format!(r#"{{"row":{{"id":"{id}","fields":{{"photo":"{value}","caption":"a pie"}}}}}}"#)
}

fn sheet_row(id: &str, value: &str) -> String {
    format!(r#"{{"row":{{"id":"{id}","fields":{{"sheet":"{value}"}}}}}}"#)
}

struct T {
    repo: PathBuf,
    site: PathBuf,
    cfg: PathBuf,
    /// The fake store's objects.
    store: PathBuf,
    state: PathBuf,
}

impl T {
    /// A repository with the site in `site/` on branch `pull-rows`, a folder
    /// outside it for the adapters file, the fake programs' scripts and
    /// logs, the fake store's objects, and a state folder.
    fn new(name: &str) -> T {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("media")
            .join(name);
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let root = fs::canonicalize(&root).unwrap();
        let t = T {
            repo: root.join("repo"),
            site: root.join("repo").join("site"),
            cfg: root.join("cfg"),
            store: root.join("objects"),
            state: root.join("state"),
        };
        fs::create_dir_all(t.site.join("data")).unwrap();
        for d in [&t.cfg, &t.store] {
            fs::create_dir_all(d).unwrap();
            private(d, 0o755);
        }
        fs::create_dir_all(&t.state).unwrap();
        private(&t.state, 0o700);
        fs::write(t.site.join("sitesync.json"), MANIFEST).unwrap();
        fs::write(t.repo.join(".gitignore"), "dist/\n").unwrap();
        t.git(&["init", "--quiet", "--initial-branch=main"]);
        t.commit("start");
        t.git(&["switch", "--quiet", "-c", "pull-rows"]);
        t.adapters(None);
        t.adapter_script(&[]);
        t
    }

    fn git(&self, args: &[&str]) -> String {
        let o = Command::new("git")
            .current_dir(&self.repo)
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

    fn commit(&self, msg: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "--quiet", "--allow-empty", "-m", msg]);
    }

    fn adapters_path(&self) -> PathBuf {
        self.cfg.join("adapters.json")
    }

    fn store_entry(&self) -> String {
        let fake = real(env!("CARGO_BIN_EXE_sitesync-fake-store"));
        format!(
            r#"{{"program": "{fake}", "env": {{"PATH": "/usr/bin:/bin", "SITESYNC_FAKE_STORE_DIR": "{0}", "SITESYNC_FAKE_STORE_SCRIPT": "{1}/store-script.json", "SITESYNC_FAKE_STORE_LOG": "{1}/store-log.jsonl"}}}}"#,
            self.store.display(),
            self.cfg.display()
        )
    }

    /// Write the adapters file: both copies run the fake adapter, and the
    /// store `photos` runs the fake store, unless `stores` gives the whole
    /// `stores` object.
    fn adapters(&self, stores: Option<&str>) {
        let fake = real(env!("CARGO_BIN_EXE_sitesync-fake-adapter"));
        let entry = format!(
            r#"{{"program": "{fake}", "env": {{"PATH": "/usr/bin:/bin", "SITESYNC_FAKE_SCRIPT": "{0}/script.json", "SITESYNC_FAKE_LOG": "{0}/log.jsonl"}}}}"#,
            self.cfg.display()
        );
        let stores = stores
            .map(str::to_string)
            .unwrap_or_else(|| format!(r#"{{"photos": {}}}"#, self.store_entry()));
        let body = format!(
            r#"{{"v": 1, "adapters": {{"claude": {entry}, "pages": {entry}}}, "stores": {stores}}}"#
        );
        let p = self.adapters_path();
        fs::write(&p, body).unwrap();
        private(&p, 0o644);
    }

    /// The fake adapter answers `pull` of `collection` with `lines` and a
    /// last page line.
    fn adapter_script(&self, pulls: &[(&str, Vec<String>)]) {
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

    fn store_script(&self, body: &str) {
        fs::write(self.cfg.join("store-script.json"), body).unwrap();
    }

    /// The requests the fake store received, describe left out.
    fn store_requests(&self) -> Vec<Value> {
        self.store_log()
            .into_iter()
            .map(|l| get(&l, "request"))
            .filter(|r| get(r, "op") != Value::Str("describe".into()))
            .collect()
    }

    fn store_log(&self) -> Vec<Value> {
        fs::read_to_string(self.cfg.join("store-log.jsonl"))
            .unwrap_or_default()
            .lines()
            .map(parse)
            .collect()
    }

    fn ops(&self) -> Vec<String> {
        self.store_requests()
            .iter()
            .map(|r| match get(r, "op") {
                Value::Str(s) => s,
                _ => String::new(),
            })
            .collect()
    }

    fn clear_store_log(&self) {
        let _ = fs::remove_file(self.cfg.join("store-log.jsonl"));
    }

    fn adapter_ran(&self) -> bool {
        self.cfg.join("log.jsonl").exists()
    }

    fn run(&self, args: &[&str]) -> Output {
        let a = self.adapters_path();
        let mut v: Vec<&str> = args.to_vec();
        v.extend([
            "--adapters",
            a.to_str().unwrap(),
            "--state",
            self.state.to_str().unwrap(),
        ]);
        sitesync()
            .current_dir(&self.site)
            .args(&v)
            .output()
            .unwrap()
    }

    fn pull(&self, collection: &str) -> Output {
        self.run(&[
            "pull",
            "--from",
            "claude",
            "--collection",
            collection,
            "--default-branch",
            "main",
        ])
    }

    fn rows(&self, c: &str) -> String {
        fs::read_to_string(self.site.join("data").join(format!("{c}.jsonl"))).unwrap_or_default()
    }

    fn media(&self) -> PathBuf {
        self.state.join("media")
    }

    fn stored(&self, name: &str) -> Option<Vec<u8>> {
        fs::read(self.store.join(name)).ok()
    }

    /// Put an object in the fake store directly, as another program might.
    fn hold(&self, name: &str, bytes: &[u8]) {
        fs::write(self.store.join(name), bytes).unwrap();
    }

    /// Write git rows of `photos` naming each file, sorted, and commit.
    fn git_photos(&self, names: &[&str]) {
        let mut lines: Vec<String> = names
            .iter()
            .enumerate()
            .map(|(i, n)| {
                format!(
                    r#"{{"caption":"a pie","host":"git","host_id":"g{i}","id":"git:g{i}","photo":"{n}"}}"#
                )
            })
            .collect();
        lines.sort();
        fs::write(self.site.join("data/photos.jsonl"), lines.join("\n") + "\n").unwrap();
        self.commit("rows");
    }

    fn git_sheets(&self, names: &[&str]) {
        let mut lines: Vec<String> = names
            .iter()
            .enumerate()
            .map(|(i, n)| {
                format!(r#"{{"host":"git","host_id":"g{i}","id":"git:g{i}","sheet":"{n}"}}"#)
            })
            .collect();
        lines.sort();
        fs::write(self.site.join("data/sheets.jsonl"), lines.join("\n") + "\n").unwrap();
        self.commit("sheets");
    }

    fn data_unchanged(&self) {
        assert_eq!(self.git(&["status", "--porcelain", "--", "site/data"]), "");
    }
}

// ---------- 7.3 no upload in git ----------

#[test]
fn store_site_writes_no_file_to_git() {
    let t = T::new("store-site-no-file");
    let (name, bytes) = stored_png(3);
    t.adapter_script(&[(
        "photos",
        vec![
            photo_row("r1", "asset-1"),
            file_line("asset-1", &tiny_png(3)),
        ],
    )]);
    let o = t.pull("photos");
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(t.rows("photos").contains(&name), "{}", t.rows("photos"));
    assert!(!t.site.join("data/files").exists());
    assert_eq!(t.stored(&name).unwrap(), bytes);
    assert_eq!(
        t.git(&["status", "--porcelain", "-uall", "--", "."]),
        "?? site/data/photos.jsonl"
    );
    assert_eq!(fs::read(t.media().join(&name)).unwrap(), bytes);
    assert!(out(&o).contains("read back 1"), "{}", out(&o));
}

#[test]
fn photo_committed_by_hand_in_a_store_site_is_reported() {
    let t = T::new("store-site-photo-by-hand");
    let (name, bytes) = stored_png(4);
    t.git_photos(&[&name]);
    fs::create_dir_all(t.site.join("data/files")).unwrap();
    fs::write(t.site.join("data/files").join(&name), &bytes).unwrap();
    let o = sitesync()
        .args(["check", t.site.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains(&name), "{}", out(&o));
    assert!(
        out(&o).contains("keeps its uploads in its media store"),
        "{}",
        out(&o)
    );
    fs::remove_dir_all(t.site.join("data/files")).unwrap();
    let o = sitesync()
        .args(["check", t.site.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(code(&o), 0, "{}", out(&o));
}

// ---------- 7.4 the stores entry ----------

#[test]
fn store_program_in_the_repository_is_refused() {
    let t = T::new("store-program-in-repo");
    let inside = t.repo.join("store.sh");
    fs::copy(env!("CARGO_BIN_EXE_sitesync-fake-store"), &inside).unwrap();
    private(&inside, 0o755);
    t.adapters(Some(&format!(
        r#"{{"photos": {{"program": "{}", "env": {{}}}}}}"#,
        inside.display()
    )));
    let o = t.run(&["media", "check"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("inside the working tree"), "{}", out(&o));
    assert!(t.store_log().is_empty());
}

#[test]
fn store_env_holding_a_key_is_refused() {
    let t = T::new("store-env-key");
    for name in [
        "SITESYNC_S3_SECRET_ACCESS_KEY",
        "SITESYNC_S3_ACCESS_KEY_ID",
        "api_token",
        "Db_Password",
    ] {
        let fake = real(env!("CARGO_BIN_EXE_sitesync-fake-store"));
        t.adapters(Some(&format!(
            r#"{{"photos": {{"program": "{fake}", "env": {{"{name}": "made-up-value-123"}}}}}}"#
        )));
        let o = t.run(&["media", "check"]);
        assert_eq!(code(&o), 2, "{name}: {}", out(&o));
        assert!(out(&o).contains(name), "{}", out(&o));
        assert!(out(&o).contains("stores.\"photos\""), "{}", out(&o));
        assert!(!out(&o).contains("made-up-value-123"), "{}", out(&o));
    }
    assert!(t.store_log().is_empty());
}

#[test]
fn missing_store_starts_no_program() {
    let t = T::new("missing-store");
    t.adapters(Some("{}"));
    t.adapter_script(&[(
        "photos",
        vec![
            photo_row("r1", "asset-1"),
            file_line("asset-1", &tiny_png(5)),
        ],
    )]);
    let o = t.pull("photos");
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("no entry for store \"photos\""),
        "{}",
        out(&o)
    );
    assert!(!t.adapter_ran(), "an adapter started");
    assert!(t.store_log().is_empty());
    t.data_unchanged();
    let o = sitesync()
        .args(["check", t.site.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(code(&o), 0, "{}", out(&o));
    let o = t.run(&["check"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(
        out(&o).contains("no entry for store \"photos\""),
        "{}",
        out(&o)
    );
}

#[test]
fn store_environment_is_cleared() {
    let t = T::new("store-env-cleared");
    let (name, bytes) = stored_png(6);
    t.git_photos(&[&name]);
    t.hold(&name, &bytes);
    let o = sitesync()
        .current_dir(&t.site)
        .env("AWS_SECRET_ACCESS_KEY", "made-up-secret")
        .args([
            "media",
            "check",
            "--adapters",
            t.adapters_path().to_str().unwrap(),
            "--state",
            t.state.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(code(&o), 0, "{}", out(&o));
    let log = t.store_log();
    assert!(!log.is_empty());
    for l in log {
        let Value::Obj(env) = get(&l, "env") else {
            panic!("no env")
        };
        assert!(!env.contains_key("AWS_SECRET_ACCESS_KEY"), "{env:?}");
        assert!(env.contains_key("SITESYNC_FAKE_STORE_DIR"));
    }
}

#[test]
fn site_entry_overrides_the_store_entry() {
    let t = T::new("store-site-override");
    let other = t.cfg.join("other-objects");
    fs::create_dir_all(&other).unwrap();
    let (name, bytes) = stored_png(7);
    t.git_photos(&[&name]);
    fs::write(other.join(&name), &bytes).unwrap();
    let entry = t
        .store_entry()
        .replace(&t.store.display().to_string(), &other.display().to_string());
    t.adapters(Some(&format!(
        r#"{{"photos": {}, "{}#photos": {entry}}}"#,
        t.store_entry(),
        t.site.display()
    )));
    let o = t.run(&["media", "check"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
}

// ---------- 7.5 strict answers ----------

/// A git row naming a stored photo, and the store answering `op` with
/// `lines`; returns the output of `media check`.
fn check_with_answer(name: &str, op: &str, lines: &[&str]) -> (T, Output) {
    let t = T::new(name);
    let (photo, bytes) = stored_png(8);
    t.git_photos(&[&photo]);
    t.hold(&photo, &bytes);
    let lines: Vec<Value> = lines
        .iter()
        .map(|l| Value::Str(l.replace("NAME", &photo)))
        .collect();
    t.store_script(&format!(
        r#"{{"answer": {{"{op}": {}}}}}"#,
        json::to_string(&Value::Arr(lines))
    ));
    let o = t.run(&["media", "check"]);
    (t, o)
}

#[test]
fn store_answer_with_a_signed_link_is_refused() {
    let (_t, o) = check_with_answer(
        "answer-signed-link",
        "stat",
        &[
            r#"{"object":{"name":"NAME","url":"https://example.test/x?sig=1"}}"#,
            r#"{"ok":true}"#,
        ],
    );
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("unknown key \"url\""), "{}", out(&o));
    assert!(!out(&o).contains("sig=1"), "{}", out(&o));
}

#[test]
fn store_asking_for_an_agent_is_refused() {
    let t = T::new("answer-needs-agent");
    t.store_script(r#"{"answer": {"put": ["{\"ok\":true,\"stored\":1,\"needs\":{\"agent\":\"claude-code\"}}"]}}"#);
    t.adapter_script(&[(
        "photos",
        vec![
            photo_row("r1", "asset-1"),
            file_line("asset-1", &tiny_png(9)),
        ],
    )]);
    let o = t.pull("photos");
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("asks for an agent step"), "{}", out(&o));
    t.data_unchanged();
    assert!(!t.site.join("data/photos.jsonl").exists());
}

#[test]
fn store_object_named_like_a_path_is_refused() {
    let (_t, o) = check_with_answer(
        "answer-path-name",
        "list",
        &[
            r#"{"object":{"name":"../../.git/config"}}"#,
            r#"{"ok":true}"#,
        ],
    );
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("not an object name this site allows"),
        "{}",
        out(&o)
    );
}

#[test]
fn stat_name_not_asked_for_is_refused() {
    let other = stored_png(99).0;
    let line = format!(r#"{{"object":{{"name":"{other}"}}}}"#);
    let (_t, o) = check_with_answer("answer-stat-other", "stat", &[&line, r#"{"ok":true}"#]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("did not ask for"), "{}", out(&o));
}

#[test]
fn store_list_cursor_loop_is_refused() {
    let (_t, o) = check_with_answer(
        "answer-cursor-loop",
        "list",
        &[r#"{"ok":true,"cursor":"same"}"#],
    );
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("same cursor twice"), "{}", out(&o));
}

#[test]
fn store_for_another_version_is_refused() {
    let (t, o) = check_with_answer(
        "answer-version-2",
        "describe",
        &[r#"{"ok":true,"versions":[2]}"#],
    );
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("no store protocol version"), "{}", out(&o));
    assert_eq!(t.ops(), Vec::<String>::new(), "a request followed describe");
}

#[test]
fn put_count_that_does_not_match_writes_no_row() {
    let t = T::new("answer-put-count");
    t.store_script(r#"{"answer": {"put": ["{\"ok\":true,\"stored\":0}"]}}"#);
    t.adapter_script(&[(
        "photos",
        vec![
            photo_row("r1", "asset-1"),
            file_line("asset-1", &tiny_png(10)),
        ],
    )]);
    let o = t.pull("photos");
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("stored 0 of 1"), "{}", out(&o));
    assert!(!t.site.join("data/photos.jsonl").exists());
}

#[test]
fn store_request_carries_site_store_and_names_and_never_a_delete() {
    let t = T::new("request-shape");
    let (a, _) = stored_png(11);
    t.adapter_script(&[(
        "photos",
        vec![
            photo_row("r1", "asset-1"),
            file_line("asset-1", &tiny_png(11)),
        ],
    )]);
    let o = t.pull("photos");
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(t.ops(), ["stat", "put", "get"]);
    for r in t.store_requests() {
        assert_eq!(get(&r, "site"), Value::Str("recipes".into()));
        assert_eq!(get(&r, "store"), Value::Str("photos".into()));
        assert_eq!(get(&r, "names"), Value::Arr(vec![Value::Str(a.clone())]));
        assert_eq!(get(&r, "v"), Value::Int(1));
    }
    let put = &t.store_requests()[1];
    let Value::Str(dir) = get(put, "dir") else {
        panic!()
    };
    assert!(dir.starts_with(&t.state.display().to_string()), "{dir}");
    // The core removes the folders it made for the put and the get.
    assert!(!Path::new(&dir).exists());
}

// ---------- 7.6 the get folder ----------

fn fetch_with_plant(name: &str, plant: &str) -> (T, Output) {
    let t = T::new(name);
    let (photo, bytes) = stored_png(12);
    t.git_photos(&[&photo]);
    t.hold(&photo, &bytes);
    t.store_script(&format!(
        r#"{{"plant": [{}]}}"#,
        plant.replace("NAME", &photo)
    ));
    let o = t.run(&["media", "fetch"]);
    (t, o)
}

#[test]
fn symlink_in_the_get_folder_is_refused() {
    let (t, o) = fetch_with_plant("get-symlink", r#"{"name": "NAME", "link": "/etc/hosts"}"#);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("a symbolic link"), "{}", out(&o));
    assert!(fs::read_dir(t.media()).unwrap().next().is_none());
}

#[test]
fn unrequested_file_in_the_get_folder_is_refused() {
    let (t, o) = fetch_with_plant("get-extra", r#"{"name": "extra.png", "text": "x"}"#);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("a file that was not asked for, \"extra.png\""),
        "{}",
        out(&o)
    );
    assert!(fs::read_dir(t.media()).unwrap().next().is_none());
}

#[test]
fn same_size_other_content_is_refused() {
    let t = T::new("get-other-content");
    let (photo, bytes) = stored_png(13);
    t.git_photos(&[&photo]);
    t.hold(&photo, &bytes);
    t.store_script(&format!(r#"{{"other_content": ["{photo}"]}}"#));
    let o = t.run(&["media", "fetch"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains(&format!("failed {photo}")), "{}", out(&o));
    assert!(out(&o).contains("does not hash to its name"), "{}", out(&o));
    assert!(!t.media().join(&photo).exists());
}

#[test]
fn svg_stored_as_png_is_refused() {
    let t = T::new("get-svg-as-png");
    let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>";
    let name = format!("{}.png", sha256_hex(svg));
    t.git_photos(&[&name]);
    t.hold(&name, svg);
    let o = t.run(&["media", "fetch"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains(&format!("failed {name}")), "{}", out(&o));
    assert!(!t.media().join(&name).exists());
}

// ---------- 8.1 a row is written only after its file is read back ----------

#[test]
fn unreachable_store_writes_no_row() {
    let t = T::new("pull-store-unreachable");
    t.store_script(r#"{"fail": {"put": "the store is unreachable"}}"#);
    t.adapter_script(&[(
        "photos",
        vec![
            photo_row("r1", "asset-1"),
            file_line("asset-1", &tiny_png(14)),
        ],
    )]);
    let o = t.pull("photos");
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("the store is unreachable"), "{}", out(&o));
    assert!(out(&o).contains("no rows file was written"), "{}", out(&o));
    assert!(!t.site.join("data/photos.jsonl").exists());
    // A store program that cannot start fails the same way.
    t.store_script(r#"{"exit": 3}"#);
    let o = t.pull("photos");
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(!t.site.join("data/photos.jsonl").exists());
}

#[test]
fn put_reported_but_not_stored_writes_no_row() {
    let t = T::new("pull-put-lost");
    let (name, _) = stored_png(15);
    t.store_script(r#"{"lose_all": true}"#);
    t.adapter_script(&[(
        "photos",
        vec![
            photo_row("r1", "asset-1"),
            file_line("asset-1", &tiny_png(15)),
        ],
    )]);
    let o = t.pull("photos");
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains(&format!("{name}: the store returned no file")),
        "{}",
        out(&o)
    );
    assert!(!t.site.join("data/photos.jsonl").exists());
}

#[test]
fn existing_object_with_same_size_other_content_writes_no_row() {
    let t = T::new("pull-existing-other");
    let (name, bytes) = stored_png(16);
    let mut other = bytes.clone();
    *other.last_mut().unwrap() ^= 0xff;
    t.hold(&name, &other);
    t.adapter_script(&[(
        "photos",
        vec![
            photo_row("r1", "asset-1"),
            file_line("asset-1", &tiny_png(16)),
        ],
    )]);
    let o = t.pull("photos");
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert_eq!(t.ops(), ["stat", "get"], "a put was sent for a held name");
    assert!(
        out(&o).contains(&format!("{name}: its content does not hash")),
        "{}",
        out(&o)
    );
    assert!(!t.site.join("data/photos.jsonl").exists());
    // The owner repairs the object; the same pull then goes through.
    let o = t.run(&["media", "push", "--repair"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
}

#[test]
fn two_rows_share_one_stored_upload() {
    let t = T::new("pull-two-rows-one-file");
    let (name, _) = stored_png(17);
    t.adapter_script(&[(
        "photos",
        vec![
            photo_row("r1", "asset-1"),
            photo_row("r2", "asset-2"),
            file_line("asset-1", &tiny_png(17)),
            file_line("asset-2", &tiny_png(17)),
        ],
    )]);
    let o = t.pull("photos");
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(
        t.rows("photos").matches(&name).count(),
        2,
        "{}",
        t.rows("photos")
    );
    let reqs = t.store_requests();
    assert_eq!(t.ops(), ["stat", "put", "get"]);
    for r in reqs {
        assert_eq!(get(&r, "names"), Value::Arr(vec![Value::Str(name.clone())]));
    }
    assert_eq!(fs::read_dir(&t.store).unwrap().count(), 1);
}

#[test]
fn removed_photo_row_leaves_its_object() {
    let t = T::new("pull-removed-row");
    let m = MANIFEST.replacen(r#""kind": "append""#, r#""kind": "state""#, 1);
    fs::write(t.site.join("sitesync.json"), m).unwrap();
    let (a, abytes) = stored_png(18);
    let (b, bbytes) = stored_png(19);
    fs::write(
        t.site.join("data/photos.jsonl"),
        format!(
            "{{\"caption\":\"a pie\",\"host\":\"claude\",\"host_id\":\"r1\",\"id\":\"claude:r1\",\"photo\":\"{a}\"}}\n{{\"caption\":\"a pie\",\"host\":\"claude\",\"host_id\":\"r2\",\"id\":\"claude:r2\",\"photo\":\"{b}\"}}\n"
        ),
    )
    .unwrap();
    t.commit("rows");
    t.hold(&a, &abytes);
    t.hold(&b, &bbytes);
    t.adapter_script(&[("photos", vec![photo_row("r1", &a)])]);
    let o = t.pull("photos");
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains(r#"- "claude:r2""#), "{}", out(&o));
    assert!(!t.rows("photos").contains(&b));
    assert!(t.store_requests().is_empty(), "{:?}", t.store_requests());
    assert_eq!(t.stored(&b).unwrap(), bbytes);
    t.commit("pulled");
    let o = t.run(&["media", "check"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains(&format!("unnamed {b}")), "{}", out(&o));
}

#[test]
fn transfer_cut_off_halfway_writes_no_row_and_a_retry_completes() {
    let t = T::new("pull-interrupted");
    let (name, bytes) = stored_png(20);
    t.adapter_script(&[(
        "photos",
        vec![
            photo_row("r1", "asset-1"),
            file_line("asset-1", &tiny_png(20)),
        ],
    )]);
    // The upload stops after 10 bytes.
    t.store_script(r#"{"stop_after": {"put": 10}}"#);
    let o = t.pull("photos");
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(!t.site.join("data/photos.jsonl").exists());
    assert!(t.stored(&name).is_none());
    // The same pull again stores the file, reads it back and writes the row.
    t.store_script("{}");
    let o = t.pull("photos");
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(t.rows("photos").contains(&name));
    assert_eq!(t.stored(&name).unwrap(), bytes);
    t.commit("pulled");
    // A download cut off halfway leaves a partial file the core never uses.
    t.store_script(r#"{"stop_after": {"get": 5}}"#);
    let o = t.run(&["media", "fetch", "--fresh"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert_eq!(fs::read(t.media().join(&name)).unwrap(), bytes);
    // A third pull of the same rows writes nothing and asks the store for
    // nothing.
    t.store_script("{}");
    t.clear_store_log();
    let o = t.pull("photos");
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(t.store_requests().is_empty(), "{:?}", t.ops());
    t.data_unchanged();
}

// ---------- 8.2 a value that already names a file ----------

#[test]
fn restored_row_naming_a_stored_file_is_kept() {
    let t = T::new("pull-restored-row");
    let (name, _) = stored_png(21);
    t.git_photos(&[&name]);
    t.adapter_script(&[("photos", vec![photo_row("r1", &name)])]);
    let o = t.pull("photos");
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(
        t.rows("photos").matches(&name).count(),
        2,
        "{}",
        t.rows("photos")
    );
    assert!(
        t.store_log().is_empty(),
        "the store was asked: {:?}",
        t.store_log()
    );
}

#[test]
fn well_formed_name_the_store_lacks_is_skipped() {
    let t = T::new("pull-name-store-lacks");
    let (lacks, _) = stored_png(22);
    let (held, hbytes) = stored_png(23);
    t.hold(&held, &hbytes);
    t.adapter_script(&[(
        "photos",
        vec![photo_row("r1", &lacks), photo_row("r2", &held)],
    )]);
    let o = t.pull("photos");
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("skipped \"claude:r1\""), "{}", out(&o));
    assert!(
        out(&o).contains("the store did not return it"),
        "{}",
        out(&o)
    );
    assert!(!t.rows("photos").contains(&lacks));
    // A name the store returns with the right content is kept.
    assert!(t.rows("photos").contains(&held), "{}", t.rows("photos"));
    assert_eq!(fs::read(t.media().join(&held)).unwrap(), hbytes);
}

// ---------- 8.3 the verified media folder ----------

#[test]
fn file_edited_in_the_media_folder_is_refused() {
    let t = T::new("media-folder-edited");
    let (name, bytes) = stored_png(24);
    t.git_photos(&[&name]);
    fs::create_dir_all(t.media()).unwrap();
    let mut edited = bytes.clone();
    *edited.last_mut().unwrap() ^= 0xff;
    fs::write(t.media().join(&name), &edited).unwrap();
    let o = t.run(&["media", "push"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(
        out(&o).contains(&format!("no good source for {name}")),
        "{}",
        out(&o)
    );
    assert!(!t.store.join(&name).exists());
    assert!(!t.ops().contains(&"put".to_string()));
}

// ---------- 8.4 media check ----------

#[test]
fn missing_object_is_reported() {
    let t = T::new("check-missing");
    let (a, abytes) = stored_png(25);
    let (b, _) = stored_png(26);
    t.git_photos(&[&a, &b]);
    t.hold(&a, &abytes);
    let o = t.run(&["media", "check"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains(&format!("missing {b}")), "{}", out(&o));
    assert!(!out(&o).contains(&format!("missing {a}")), "{}", out(&o));
}

#[test]
fn unnamed_objects_are_listed_without_failing() {
    let t = T::new("check-unnamed");
    let (a, abytes) = stored_png(27);
    t.git_photos(&[&a]);
    t.hold(&a, &abytes);
    let extra: Vec<String> = (0..3).map(|n| pdf(n).0).collect();
    for (n, e) in extra.iter().enumerate() {
        t.hold(e, &pdf(n as u32).1);
    }
    let o = t.run(&["media", "check"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    for e in &extra {
        assert!(out(&o).contains(&format!("unnamed {e}")), "{}", out(&o));
    }
    // Four objects at two a page take two list requests.
    assert_eq!(t.ops().iter().filter(|o| *o == "list").count(), 2);
}

// ---------- 8.5 media fetch ----------

#[test]
fn second_fetch_sends_no_get() {
    let t = T::new("fetch-twice");
    let (a, abytes) = stored_png(28);
    let (s, sbytes) = pdf(1);
    t.git_photos(&[&a]);
    t.git_sheets(&[&s]);
    t.hold(&a, &abytes);
    t.hold(&s, &sbytes);
    let o = t.run(&["media", "fetch"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(fs::read(t.media().join(&a)).unwrap(), abytes);
    assert_eq!(fs::read(t.media().join(&s)).unwrap(), sbytes);
    t.clear_store_log();
    let o = t.run(&["media", "fetch"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(!t.ops().contains(&"get".to_string()), "{:?}", t.ops());
}

#[test]
fn damaged_object_is_reported_by_a_fresh_fetch() {
    let t = T::new("fetch-fresh-damaged");
    let (s, sbytes) = pdf(2);
    t.git_sheets(&[&s]);
    t.hold(&s, &sbytes);
    let o = t.run(&["media", "fetch"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let mut damaged = sbytes.clone();
    damaged[3] ^= 0x20;
    t.hold(&s, &damaged);
    let o = t.run(&["media", "fetch"]);
    assert_eq!(code(&o), 0, "a plain fetch reads nothing: {}", out(&o));
    let o = t.run(&["media", "fetch", "--fresh"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains(&format!("failed {s}")), "{}", out(&o));
    // The good copy is kept; the damaged one is not.
    assert_eq!(fs::read(t.media().join(&s)).unwrap(), sbytes);
}

// ---------- 8.6 media push ----------

#[test]
fn images_moved_out_of_git_reach_the_store() {
    let t = T::new("push-from-git");
    let (a, abytes) = stored_png(29);
    let (b, bbytes) = stored_png(30);
    t.git_photos(&[&a, &b]);
    let files = t.cfg.join("old-files");
    fs::create_dir_all(&files).unwrap();
    fs::write(files.join(&a), &abytes).unwrap();
    fs::write(files.join(&b), &bbytes).unwrap();
    let o = t.run(&["media", "push", "--from", files.to_str().unwrap()]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(t.stored(&a).unwrap(), abytes);
    assert_eq!(t.stored(&b).unwrap(), bbytes);
    let o = t.run(&["media", "check"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
}

#[test]
fn empty_bucket_is_refilled() {
    let t = T::new("push-empty-bucket");
    let (a, abytes) = stored_png(31);
    let (s, sbytes) = pdf(3);
    t.git_photos(&[&a]);
    t.git_sheets(&[&s]);
    t.hold(&a, &abytes);
    t.hold(&s, &sbytes);
    assert_eq!(code(&t.run(&["media", "fetch"])), 0);
    for e in fs::read_dir(&t.store).unwrap() {
        fs::remove_file(e.unwrap().path()).unwrap();
    }
    let o = t.run(&["media", "push"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(t.stored(&a).unwrap(), abytes);
    assert_eq!(t.stored(&s).unwrap(), sbytes);
    assert_eq!(code(&t.run(&["media", "check"])), 0);
}

#[test]
fn source_file_not_matching_its_name_is_not_sent() {
    let t = T::new("push-bad-source");
    let (a, abytes) = stored_png(32);
    t.git_photos(&[&a]);
    let from = t.cfg.join("from");
    fs::create_dir_all(&from).unwrap();
    let mut other = abytes.clone();
    *other.last_mut().unwrap() ^= 0xff;
    fs::write(from.join(&a), &other).unwrap();
    let o = t.run(&["media", "push", "--from", from.to_str().unwrap()]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(
        out(&o).contains(&format!("no good source for {a}")),
        "{}",
        out(&o)
    );
    assert!(t.stored(&a).is_none());
    assert!(!t.ops().contains(&"put".to_string()));
}

#[test]
fn same_size_corruption_is_repaired() {
    let t = T::new("push-repair");
    let (s, sbytes) = pdf(4);
    t.git_sheets(&[&s]);
    t.hold(&s, &sbytes);
    assert_eq!(code(&t.run(&["media", "fetch"])), 0);
    let mut damaged = sbytes.clone();
    damaged[10] ^= 0x01;
    t.hold(&s, &damaged);
    let o = t.run(&["media", "push", "--repair"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains(&format!("repaired {s}")), "{}", out(&o));
    assert_eq!(t.stored(&s).unwrap(), sbytes);
}

#[test]
fn push_without_repair_sends_no_put_for_a_stored_name() {
    let t = T::new("push-no-repair");
    let (s, sbytes) = pdf(5);
    t.git_sheets(&[&s]);
    t.hold(&s, &sbytes);
    assert_eq!(code(&t.run(&["media", "fetch"])), 0);
    let mut damaged = sbytes.clone();
    damaged[10] ^= 0x01;
    t.hold(&s, &damaged);
    t.clear_store_log();
    let o = t.run(&["media", "push"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(t.ops(), ["stat"]);
    assert_eq!(t.stored(&s).unwrap(), damaged);
}

// ---------- 8.7 media import and large files ----------

#[test]
fn large_video_is_imported_and_read_back() {
    let t = T::new("import-large-video");
    // 40 MiB: more than a pull can carry (8 MiB) and than one answer line
    // can hold (16 MiB), written and hashed here a piece at a time.
    let video = t.cfg.join("intro.mp4");
    let mut h = sitesync_sdk::digest::Sha256::new();
    {
        use std::io::Write;
        let mut f = fs::File::create(&video).unwrap();
        let head = b"\0\0\0\x18ftypisom\0\0\x02\0isomiso2";
        f.write_all(head).unwrap();
        h.update(head);
        let piece: Vec<u8> = (0..1 << 20).map(|i| (i * 7 % 251) as u8).collect();
        for _ in 0..40 {
            f.write_all(&piece).unwrap();
            h.update(&piece);
        }
    }
    let name = format!("{}.mp4", sitesync_sdk::digest::hex(&h.finish()));
    let o = t.run(&["media", "import", video.to_str().unwrap()]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), name);
    assert_eq!(t.ops(), ["stat", "put", "get"]);
    let stored = fs::metadata(t.store.join(&name)).unwrap();
    assert_eq!(stored.len(), fs::metadata(&video).unwrap().len());
    assert!(t.media().join(&name).is_file());
    // Importing it again sends nothing and reads it back.
    t.clear_store_log();
    let o = t.run(&["media", "import", video.to_str().unwrap()]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(t.ops(), ["stat", "get"]);
}

#[test]
fn photo_given_to_import_is_refused() {
    let t = T::new("import-photo");
    let photo = t.cfg.join("photo.jpg");
    fs::write(&photo, b"\xff\xd8\xff\xe0\0\x10JFIF\0made-up").unwrap();
    let o = t.run(&["media", "import", photo.to_str().unwrap()]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("an image arrives only through an image field"),
        "{}",
        out(&o)
    );
    assert!(t.store_requests().is_empty());
    assert_eq!(fs::read_dir(&t.store).unwrap().count(), 0);
}

#[test]
fn symlink_given_to_import_is_refused() {
    let t = T::new("import-symlink");
    let (_, bytes) = pdf(6);
    let real_file = t.cfg.join("sheet.pdf");
    fs::write(&real_file, &bytes).unwrap();
    let link = t.cfg.join("link.pdf");
    std::os::unix::fs::symlink(&real_file, &link).unwrap();
    let o = t.run(&["media", "import", link.to_str().unwrap()]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("symbolic link"), "{}", out(&o));
    let o = t.run(&["media", "import", t.cfg.to_str().unwrap()]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(t.store_requests().is_empty());
}

#[test]
fn file_kind_no_field_takes_is_refused_by_import() {
    let t = T::new("import-mp3");
    let song = t.cfg.join("song.mp3");
    fs::write(&song, b"ID3\x04\0\0\0\0\0\0made-up").unwrap();
    let o = t.run(&["media", "import", song.to_str().unwrap()]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("mp3, which no file field takes"),
        "{}",
        out(&o)
    );
}

#[test]
fn file_line_over_8_mib_is_skipped() {
    let t = T::new("pull-file-over-8-mib");
    let mut big = b"%PDF-1.7\n".to_vec();
    big.resize(8 * 1024 * 1024 + 1, b' ');
    let (small_name, small) = pdf(7);
    t.adapter_script(&[(
        "sheets",
        vec![
            sheet_row("r1", "asset-1"),
            file_line("asset-1", &big),
            sheet_row("r2", "asset-2"),
            file_line("asset-2", &small),
        ],
    )]);
    let o = t.pull("sheets");
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("skipped \"claude:r1\""), "{}", out(&o));
    assert!(out(&o).contains("media import"), "{}", out(&o));
    assert!(!t.rows("sheets").contains("r1"));
    assert!(t.rows("sheets").contains(&small_name));
    assert_eq!(fs::read_dir(&t.store).unwrap().count(), 1);
}

// ---------- 7.2 file uploads through a pull ----------

#[test]
fn pdf_reported_as_png_gets_pdf() {
    let t = T::new("pull-pdf-as-png");
    let (name, bytes) = pdf(8);
    t.adapter_script(&[(
        "sheets",
        vec![sheet_row("r1", "scan.png"), file_line("scan.png", &bytes)],
    )]);
    let o = t.pull("sheets");
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(
        t.rows("sheets").contains(&format!("\"sheet\":\"{name}\"")),
        "{}",
        t.rows("sheets")
    );
    assert_eq!(t.stored(&name).unwrap(), bytes);
}

#[test]
fn html_sent_as_a_pdf_is_skipped_and_stores_nothing() {
    let t = T::new("pull-html-as-pdf");
    t.adapter_script(&[(
        "sheets",
        vec![
            sheet_row("r1", "sheet.pdf"),
            file_line("sheet.pdf", b"<html><script>alert(1)</script></html>"),
        ],
    )]);
    let o = t.pull("sheets");
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("skipped \"claude:r1\""), "{}", out(&o));
    assert!(t.store_log().is_empty());
    assert_eq!(fs::read_dir(&t.store).unwrap().count(), 0);
}

#[test]
fn photo_sent_to_a_file_field_is_skipped() {
    let t = T::new("pull-photo-to-file");
    t.adapter_script(&[(
        "sheets",
        vec![sheet_row("r1", "a.pdf"), file_line("a.pdf", &tiny_png(33))],
    )]);
    let o = t.pull("sheets");
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("image field"), "{}", out(&o));
    assert!(!t.site.join("data/sheets.jsonl").exists() || !t.rows("sheets").contains("r1"));
    assert_eq!(fs::read_dir(&t.store).unwrap().count(), 0);
}

#[test]
fn site_without_media_keeps_images_in_git() {
    let t = T::new("no-media-site");
    let m = MANIFEST
        .replacen(r#""media": {"store": "photos"},"#, "", 1)
        .replacen(
            r#""sheets": {
      "kind": "append", "reach": "git",
      "fields": {"sheet": {"type": "file", "types": ["pdf", "mp4", "wav"], "max_bytes": 536870912}},
      "on": {"claude": "write", "pages": {"none": true, "reason": "Pages has no store."}}
    }"#,
            r#""notes": {"kind": "append", "reach": "git", "fields": {"text": {"type": "text"}}, "on": {"claude": "write", "pages": {"none": true, "reason": "Pages has no store."}}}"#,
            1,
        );
    fs::write(t.site.join("sitesync.json"), m).unwrap();
    t.commit("no media");
    let (name, bytes) = stored_png(34);
    t.adapter_script(&[(
        "photos",
        vec![
            photo_row("r1", "asset-1"),
            file_line("asset-1", &tiny_png(34)),
        ],
    )]);
    let o = t.pull("photos");
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(
        fs::read(t.site.join("data/files").join(&name)).unwrap(),
        bytes
    );
    assert!(t.store_log().is_empty());
}
