//! Published collections and the export of a site whose rows live in a data
//! repository: `publish`, `sitesync export`, and the export checks `plan`
//! and `apply` make. Every test runs `sitesync` against made-up
//! repositories, made-up rows and the scripted fake adapter. Each test name
//! says what a person, a row or a file tries and what must happen.

use sitesync_sdk::files::{rebuild_image, sha256_hex};
use sitesync_sdk::json::{self, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const ID: &str = "k7q2m9x4c1v8b3n6";

/// A manifest with a published `recipes` and a private `notes`, both with a
/// photo. `extra` goes at the top level, such as a `data` or `media` key.
fn manifest(extra: &str, recipes_publish: bool) -> String {
    let publish = if recipes_publish {
        r#""publish": true,"#
    } else {
        ""
    };
    format!(
        r#"{{
  "site": "recipes",
  {extra}
  "copies": ["claude"],
  "collections": {{
    "recipes": {{
      "kind": "append", "reach": "git", {publish}
      "fields": {{"title": {{"type": "text"}}, "photo": {{"type": "image"}}}},
      "on": {{"claude": "write"}}
    }},
    "notes": {{
      "kind": "append", "reach": "git",
      "fields": {{"text": {{"type": "text"}}, "photo": {{"type": "image"}}}},
      "on": {{"claude": "write"}}
    }}
  }}
}}"#
    )
}

fn data_key() -> String {
    format!(r#""data": {{"id": "{ID}"}},"#)
}

const DESCRIBE: &str = r#"{"ok":true,"versions":[1],"publish":"files","access":["write","form"],"agent":true,"restore":true,"files":true,"limits":{"bytes":20971520}}"#;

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

fn state_home() -> PathBuf {
    let p = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("state-home-export");
    fs::create_dir_all(&p).unwrap();
    fs::canonicalize(&p).unwrap()
}

fn fake() -> String {
    fs::canonicalize(env!("CARGO_BIN_EXE_sitesync-fake-adapter"))
        .unwrap()
        .display()
        .to_string()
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

/// A repository with one commit on `main`, whose `origin/HEAD` names `main`.
fn init_repo(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    git_in(dir, &["init", "--quiet", "--initial-branch=main"]);
    commit(dir, "start");
    git_in(
        dir,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
}

/// Commit everything and move `origin/main` to it, as merging does.
fn commit(dir: &Path, m: &str) {
    git_in(dir, &["add", "-A"]);
    git_in(dir, &["commit", "--quiet", "--allow-empty", "-m", m]);
    git_in(dir, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
}

/// A small PNG as the core keeps it, different for each `width`, and its
/// name.
fn photo(width: u32) -> (String, Vec<u8>) {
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
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend(chunk(b"IHDR", &ihdr));
    png.extend(chunk(b"IDAT", &[0x78, 0x9c]));
    png.extend(chunk(b"IEND", &[]));
    let (_, kept) = rebuild_image(&png).unwrap();
    (format!("{}.png", sha256_hex(&kept)), kept)
}

fn recipe(hid: &str, title: &str, photo: &str) -> String {
    format!(
        r#"{{"host":"claude","host_id":"{hid}","id":"claude:{hid}","photo":"{photo}","title":"{title}"}}"#
    )
}

fn note(hid: &str, text: &str, photo: &str) -> String {
    format!(
        r#"{{"host":"claude","host_id":"{hid}","id":"claude:{hid}","photo":"{photo}","text":"{text}"}}"#
    )
}

fn tombstone(hid: &str) -> String {
    format!(r#"{{"host":"claude","host_id":"{hid}","id":"claude:{hid}","removed":true}}"#)
}

/// The id of the tombstone `T::new` and the privacy fixture both write.
const TOMBSTONED: &str = "claude:r2";

/// The tombstones in a tree's published data: each line of every `.jsonl`
/// rows file under `dir` that parses to a row saying `"removed": true` or
/// carrying the tombstoned row's id. Other files, such as the site's shared
/// scripts, may use the word "removed" freely.
fn tombstones_in(dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(".jsonl") || n.ends_with(".jsonl.txt"))
            {
                let text = fs::read_to_string(&p).unwrap();
                found.extend(tombstone_lines(&text).map(|l| format!("{}: {l}", p.display())));
            }
        }
    }
    found
}

/// The lines of a rows file that are a tombstone or the tombstoned row.
fn tombstone_lines(rows: &str) -> impl Iterator<Item = &str> {
    rows.lines().filter(|l| match json::parse(l, json::LIMITS) {
        Ok(Value::Obj(row)) => {
            row.get("removed") == Some(&Value::Bool(true))
                || row.get("id") == Some(&Value::Str(TOMBSTONED.into()))
        }
        _ => false,
    })
}

/// Whether text that is not a rows file, such as the plan or the command
/// output, holds a tombstone's marker or names the tombstoned row.
fn names_a_tombstone(text: &str) -> bool {
    text.contains(r#""removed":true"#) || text.contains(TOMBSTONED)
}

struct T {
    app: PathBuf,
    site: PathBuf,
    repo: PathBuf,
    data: PathBuf,
    state: PathBuf,
    cfg: PathBuf,
    /// The photo a published recipe names.
    shared: (String, Vec<u8>),
    /// The photo only a private note names.
    secret: (String, Vec<u8>),
}

impl T {
    /// An app checkout and a data checkout, both clean on `main`. The data
    /// root holds one recipe and one note, each with a photo in
    /// `data/files/`, and a tombstone for a second recipe.
    fn new(name: &str) -> T {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("export")
            .join(name);
        // A build test makes the data checkout unreadable while it runs.
        if root.join("data-repo").exists() {
            mode(&root.join("data-repo"), 0o755);
        }
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let root = fs::canonicalize(&root).unwrap();
        let (app, repo, cfg) = (root.join("app"), root.join("data-repo"), root.join("cfg"));
        let site = app.join("site");
        let data = repo.join("recipes");
        fs::create_dir_all(&site).unwrap();
        fs::write(site.join("sitesync.json"), manifest(&data_key(), true)).unwrap();
        init_repo(&app);
        fs::create_dir_all(data.join("data/files")).unwrap();
        fs::write(
            data.join("sitesync-data.json"),
            format!(r#"{{"v":1,"id":"{ID}","schema":1}}"#),
        )
        .unwrap();
        let t = T {
            app,
            site,
            repo,
            data,
            state: root.join("state"),
            cfg,
            shared: photo(3),
            secret: photo(5),
        };
        t.put_file(&t.shared);
        t.put_file(&t.secret);
        t.write(
            "recipes",
            &[recipe("r1", "Bread", &t.shared.0), tombstone("r2")],
        );
        t.write("notes", &[note("n1", "Dear diary", &t.secret.0)]);
        init_repo(&t.repo);
        fs::create_dir_all(&t.cfg).unwrap();
        mode(&t.cfg, 0o755);
        t.adapters();
        t.script(&[]);
        t
    }

    fn put_file(&self, f: &(String, Vec<u8>)) {
        fs::write(self.data.join("data/files").join(&f.0), &f.1).unwrap();
    }

    fn write(&self, collection: &str, rows: &[String]) {
        let mut body = rows.join("\n");
        body.push('\n');
        fs::write(self.data.join(format!("data/{collection}.jsonl")), body).unwrap();
    }

    fn adapters(&self) {
        let env = format!(
            r#"{{"PATH": "/usr/bin:/bin", "SITESYNC_FAKE_SCRIPT": "{0}/script.json", "SITESYNC_FAKE_LOG": "{0}/log.jsonl", "SITESYNC_FAKE_STATE": "{0}/state"}}"#,
            self.cfg.display()
        );
        let body = format!(
            r#"{{"v": 1, "adapters": {{"claude": {{"program": "{}", "env": {env}, "tools": {{"read": ["get_artifact", "db_list"], "write": ["publish_files"], "restore": ["db_write"]}}}}}}}}"#,
            fake()
        );
        let p = self.cfg.join("adapters.json");
        fs::write(&p, body).unwrap();
        mode(&p, 0o644);
    }

    /// The fake adapter's script: `rules` as (when, answer lines), then
    /// `describe`.
    fn script(&self, rules: &[(&str, &[&str])]) {
        let mut all: Vec<String> = rules
            .iter()
            .map(|(when, lines)| {
                let lines: Vec<String> = lines
                    .iter()
                    .map(|l| json::to_string(&Value::Str(l.to_string())))
                    .collect();
                format!(r#"{{"when":{when},"lines":[{}]}}"#, lines.join(","))
            })
            .collect();
        all.push(format!(
            r#"{{"when":{{"op":"describe"}},"lines":[{}]}}"#,
            json::to_string(&Value::Str(DESCRIBE.into()))
        ));
        fs::write(
            self.cfg.join("script.json"),
            format!(r#"{{"rules":[{}]}}"#, all.join(",")),
        )
        .unwrap();
    }

    /// Run `sitesync` in the site folder, exactly as given.
    fn bare(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_sitesync"))
            .env("XDG_STATE_HOME", state_home())
            .current_dir(&self.site)
            .args(args)
            .output()
            .unwrap()
    }

    /// Run `sitesync` with `--data` and `--state`, and the adapters file
    /// for every command but `export`.
    fn run(&self, args: &[&str]) -> Output {
        let mut v: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        if args.first() != Some(&"export") {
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

    fn export(&self) -> PathBuf {
        self.state.join("export")
    }

    fn exported(&self, rel: &str) -> Option<String> {
        fs::read(self.export().join(rel))
            .ok()
            .map(|b| String::from_utf8_lossy(&b).into_owned())
    }

    /// A build of `claude` in the state folder's `dist/`.
    fn build(&self) {
        let d = self.state.join("dist/claude");
        fs::create_dir_all(&d).unwrap();
        fs::write(
            d.join("index.html"),
            "<!doctype html><title>Recipes</title>\n",
        )
        .unwrap();
    }

    /// Every file under `dir`, as text, for searching.
    fn all_text(dir: &Path) -> String {
        let mut text = String::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(d) = stack.pop() {
            for e in fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else {
                    text.push_str(&p.display().to_string());
                    text.push('\n');
                    text.push_str(&String::from_utf8_lossy(&fs::read(&p).unwrap()));
                }
            }
        }
        text
    }
}

// ---------- 3.1 publish ----------

#[test]
fn publish_without_data_is_refused() {
    let t = T::new("publish-no-data");
    fs::write(t.site.join("sitesync.json"), manifest("", true)).unwrap();
    let o = t.bare(&["check"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("collections.recipes.publish"),
        "{}",
        out(&o)
    );
}

#[test]
fn publish_that_is_not_a_boolean_is_refused() {
    let t = T::new("publish-text");
    let m = manifest(&data_key(), true).replace(r#""publish": true"#, r#""publish": "yes""#);
    fs::write(t.site.join("sitesync.json"), m).unwrap();
    let o = t.run(&["check"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("recipes.publish: expected true or false"),
        "{}",
        out(&o)
    );
}

#[test]
fn collection_with_no_publish_key_is_private() {
    let t = T::new("publish-absent");
    let o = t.run(&["export"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("private notes: left out"), "{}", out(&o));
    assert!(t.exported("data/notes.jsonl").is_none());
}

// ---------- 3.2 export ----------

#[test]
fn export_holds_no_private_collection() {
    let t = T::new("export-private");
    let o = t.run(&["export"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("published recipes: 1 rows"), "{}", out(&o));
    let rows = t.exported("data/recipes.jsonl").unwrap();
    assert!(rows.contains("Bread"), "{rows}");
    assert!(t.exported(&format!("files/{}", t.shared.0)).is_some());
    let all = T::all_text(&t.export());
    assert!(!all.contains("Dear diary"), "{all}");
    assert!(!all.contains("notes"), "{all}");
    // What export prints names no private row.
    assert!(!out(&o).contains("Dear diary"), "{}", out(&o));
}

#[test]
fn export_leaves_out_a_photo_only_private_rows_name() {
    let t = T::new("export-private-photo");
    let o = t.run(&["export"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(!t.export().join("files").join(&t.secret.0).exists());
    let names: Vec<String> = fs::read_dir(t.export().join("files"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec![t.shared.0.clone()]);
}

#[test]
fn export_takes_a_photo_a_private_and_a_published_row_share() {
    let t = T::new("export-shared-photo");
    t.write("notes", &[note("n1", "Dear diary", &t.shared.0)]);
    commit(&t.repo, "a note names the recipe's photo");
    let o = t.run(&["export"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(t.export().join("files").join(&t.shared.0).exists());
}

#[test]
fn export_leaves_out_tombstones() {
    let t = T::new("export-tombstones");
    let o = t.run(&["export"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let rows = t.exported("data/recipes.jsonl").unwrap();
    assert_eq!(tombstone_lines(&rows).count(), 0, "{rows}");
    assert_eq!(rows.lines().count(), 1, "{rows}");
}

#[test]
fn collection_made_private_leaves_the_export() {
    let t = T::new("export-made-private");
    assert_eq!(code(&t.run(&["export"])), 0);
    assert!(t.exported("data/recipes.jsonl").is_some());
    fs::write(t.site.join("sitesync.json"), manifest(&data_key(), false)).unwrap();
    commit(&t.app, "recipes are private again");
    let o = t.run(&["export"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(t.exported("data/recipes.jsonl").is_none());
    assert!(!t.export().join("files").join(&t.shared.0).exists());
}

#[test]
fn export_replaces_what_an_earlier_export_left() {
    let t = T::new("export-replaces");
    assert_eq!(code(&t.run(&["export"])), 0);
    fs::write(t.export().join("data/stray.jsonl"), "{}\n").unwrap();
    fs::write(t.export().join("leftover.txt"), "old").unwrap();
    assert_eq!(code(&t.run(&["export"])), 0);
    assert!(!t.export().join("data/stray.jsonl").exists());
    assert!(!t.export().join("leftover.txt").exists());
}

#[test]
fn export_names_a_missing_upload() {
    let t = T::new("export-missing");
    assert_eq!(code(&t.run(&["export"])), 0);
    fs::remove_file(t.data.join("data/files").join(&t.shared.0)).unwrap();
    commit(&t.repo, "lose the photo");
    let o = t.run(&["export"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains(&t.shared.0), "{}", out(&o));
    // No export is left for a build to read, not even the earlier one.
    assert!(!t.export().exists());
}

#[test]
fn export_refuses_a_photo_that_does_not_match_its_name() {
    let t = T::new("export-damaged");
    let other = photo(7);
    fs::write(t.data.join("data/files").join(&t.shared.0), &other.1).unwrap();
    commit(&t.repo, "damage the photo");
    let o = t.run(&["export"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains(&t.shared.0), "{}", out(&o));
    assert!(!t.export().exists());
}

#[test]
fn export_refuses_a_photo_that_is_a_symbolic_link() {
    let t = T::new("export-link");
    let p = t.data.join("data/files").join(&t.shared.0);
    let elsewhere = t.cfg.join("photo.png");
    fs::write(&elsewhere, &t.shared.1).unwrap();
    fs::remove_file(&p).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &p).unwrap();
    let o = t.run(&["export"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(!t.export().exists());
}

#[test]
fn export_takes_uploads_from_the_verified_media_folder() {
    let t = T::new("export-media");
    let m = manifest(
        &format!(r#"{} "media": {{"store": "photos"}},"#, data_key()),
        true,
    );
    fs::write(t.site.join("sitesync.json"), m).unwrap();
    commit(&t.app, "keep photos in a store");
    fs::remove_dir_all(t.data.join("data/files")).unwrap();
    commit(&t.repo, "photos moved to the store");
    let media = t.state.join("media");
    fs::create_dir_all(&media).unwrap();
    mode(&t.state, 0o700);
    mode(&media, 0o700);
    // Without the file in the verified media folder, export names it.
    let o = t.run(&["export"]);
    assert_eq!(code(&o), 1, "{}", out(&o));
    assert!(out(&o).contains(&t.shared.0), "{}", out(&o));
    fs::write(media.join(&t.shared.0), &t.shared.1).unwrap();
    fs::write(media.join(&t.secret.0), &t.secret.1).unwrap();
    let o = t.run(&["export"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert_eq!(
        fs::read(t.export().join("files").join(&t.shared.0)).unwrap(),
        t.shared.1
    );
    assert!(!t.export().join("files").join(&t.secret.0).exists());
}

#[test]
fn export_of_a_site_without_data_is_refused() {
    let t = T::new("export-no-data");
    fs::write(t.site.join("sitesync.json"), manifest("", false)).unwrap();
    commit(&t.app, "rows beside the code");
    let o = t.bare(&["export", "--state", t.state.to_str().unwrap()]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("export is for a site with data"),
        "{}",
        out(&o)
    );
}

#[test]
fn export_without_a_state_folder_is_refused() {
    let t = T::new("export-no-state");
    let o = t.bare(&["export", "--data", t.data.to_str().unwrap()]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("--state"), "{}", out(&o));
}

// ---------- 3.3 plan and apply check the export ----------

const LIVE_NONE: &str = r#"{"ok":true,"live":null}"#;

#[test]
fn plan_refuses_a_missing_export() {
    let t = T::new("plan-no-export");
    t.build();
    t.script(&[(r#"{"op":"status"}"#, &[LIVE_NONE])]);
    let o = t.run(&["plan"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("holds no export"), "{}", out(&o));
    assert!(out(&o).contains("run sitesync export"), "{}", out(&o));
    assert!(!t.state.join("plan.json").exists());
}

#[test]
fn plan_with_a_fresh_export_runs() {
    let t = T::new("plan-fresh");
    assert_eq!(code(&t.run(&["export"])), 0);
    t.build();
    t.script(&[(r#"{"op":"status"}"#, &[LIVE_NONE])]);
    let o = t.run(&["plan"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let plan = fs::read_to_string(t.state.join("plan.json")).unwrap();
    assert!(plan.contains(r#""op":"publish""#), "{plan}");
    assert!(
        plan.contains(&git_in(&t.repo, &["rev-parse", "HEAD"])),
        "{plan}"
    );
}

#[test]
fn plan_refuses_a_stale_export() {
    let t = T::new("plan-stale");
    assert_eq!(code(&t.run(&["export"])), 0);
    t.build();
    t.script(&[(r#"{"op":"status"}"#, &[LIVE_NONE])]);
    t.write(
        "recipes",
        &[
            recipe("r1", "Bread", &t.shared.0),
            tombstone("r2"),
            recipe("r3", "Soup", &t.shared.0),
        ],
    );
    commit(&t.repo, "merge a pulled recipe");
    let o = t.run(&["plan"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("data/recipes.jsonl"), "{}", out(&o));
    assert!(
        out(&o).contains("run sitesync export and build again"),
        "{}",
        out(&o)
    );
    assert!(!t.state.join("plan.json").exists());
}

#[test]
fn plan_refuses_an_export_holding_a_private_collection() {
    let t = T::new("plan-private-in-export");
    assert_eq!(code(&t.run(&["export"])), 0);
    fs::copy(
        t.data.join("data/notes.jsonl"),
        t.export().join("data/notes.jsonl"),
    )
    .unwrap();
    t.build();
    let o = t.run(&["plan"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("data/notes.jsonl"), "{}", out(&o));
}

#[test]
fn plan_refuses_an_export_holding_a_link() {
    let t = T::new("plan-link-in-export");
    assert_eq!(code(&t.run(&["export"])), 0);
    std::os::unix::fs::symlink(
        t.data.join("data/notes.jsonl"),
        t.export().join("data/notes.jsonl"),
    )
    .unwrap();
    t.build();
    let o = t.run(&["plan"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("symbolic link"), "{}", out(&o));
}

#[test]
fn apply_refuses_an_export_changed_after_the_plan() {
    let t = T::new("apply-changed-export");
    assert_eq!(code(&t.run(&["export"])), 0);
    t.build();
    t.script(&[(r#"{"op":"status"}"#, &[LIVE_NONE])]);
    let o = t.run(&["plan"]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    fs::write(t.export().join("files").join(&t.shared.0), photo(9).1).unwrap();
    let _ = fs::remove_file(t.cfg.join("log.jsonl"));
    let plan = t.state.join("plan.json");
    let o = t.run(&["apply", plan.to_str().unwrap()]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(
        out(&o).contains("run sitesync export and build again"),
        "{}",
        out(&o)
    );
    let log = fs::read_to_string(t.cfg.join("log.jsonl")).unwrap_or_default();
    assert!(!log.contains(r#""op":"publish""#), "{log}");
    assert!(!t.state.join("records/claude.json").exists());
}

// ---------- 3.4 the reference build reads only the export ----------

/// The repository's top folder, where `site:build` runs.
fn repo_top() -> PathBuf {
    fs::canonicalize(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap()
}

/// Run the reference build, `.mise/tasks/site/build`, from the top of the
/// repository with `args`.
fn site_build(args: &[&str]) -> Output {
    let top = repo_top();
    Command::new("bash")
        .arg(top.join(".mise/tasks/site/build"))
        .args(args)
        .current_dir(&top)
        .output()
        .unwrap()
}

impl T {
    /// A page for the site, so the build has something to copy.
    fn page(&self) {
        fs::write(
            self.site.join("index.html"),
            "<!doctype html>\n<html><head><meta charset=\"utf-8\"><title>Recipes</title></head><body></body></html>\n",
        )
        .unwrap();
        commit(&self.app, "a page");
    }
}

#[test]
fn build_with_data_root_present_holds_no_private_row() {
    let t = T::new("build-export");
    t.page();
    assert_eq!(code(&t.run(&["export"])), 0);
    let dist = t.state.join("dist");
    // The data checkout stays on disk, holding the private notes and their
    // photo, but the build cannot even read it.
    mode(&t.repo, 0o000);
    let o = site_build(&[
        "--site",
        t.site.to_str().unwrap(),
        "--copy",
        "claude",
        "--out",
        dist.to_str().unwrap(),
        "--export",
        t.export().to_str().unwrap(),
    ]);
    mode(&t.repo, 0o755);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let built = dist.join("claude");
    assert!(built.join("index.html").exists());
    // A Claude build keeps each rows file under its name plus .txt, a type
    // the artifact host serves.
    assert!(!built.join("data/recipes.jsonl").exists());
    let rows = fs::read_to_string(built.join("data/recipes.jsonl.txt")).unwrap();
    assert!(rows.contains("Bread"), "{rows}");
    assert_eq!(
        fs::read(built.join("files").join(&t.shared.0)).unwrap(),
        t.shared.1
    );
    assert!(!built.join("data/notes.jsonl").exists());
    assert!(!built.join("data/notes.jsonl.txt").exists());
    assert!(!built.join("files").join(&t.secret.0).exists());
    let all = T::all_text(&built);
    assert!(!all.contains("Dear diary"), "the build holds a private row");
    assert!(
        !all.contains(&t.secret.0),
        "the build names a private photo"
    );
    let found = tombstones_in(&built);
    assert!(found.is_empty(), "the build holds a tombstone: {found:?}");
    let secret = String::from_utf8_lossy(&t.secret.1).into_owned();
    assert!(!all.contains(&secret), "the build holds a private photo");
}

#[test]
fn tombstone_checks_catch_a_tombstone_and_ignore_the_word_removed() {
    let t = T::new("tombstone-checks");
    t.page();
    assert_eq!(code(&t.run(&["export"])), 0);
    let dist = t.state.join("dist");
    let o = site_build(&[
        "--site",
        t.site.to_str().unwrap(),
        "--copy",
        "claude",
        "--out",
        dist.to_str().unwrap(),
        "--export",
        t.export().to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    let built = dist.join("claude");
    // A shared script whose comment says "removed" is not a tombstone.
    fs::write(
        built.join("app.js"),
        "// The old cache is removed when a new build starts.\n",
    )
    .unwrap();
    assert_eq!(tombstones_in(&built), Vec::<String>::new());
    assert!(!names_a_tombstone("a removed file is set to null"));
    // Each check catches a tombstone, and the row it removed, once present.
    for (row, why) in [
        (tombstone("r2"), "a tombstone"),
        (recipe("r2", "Soup", &t.shared.0), "the tombstoned row"),
    ] {
        for file in [
            t.export().join("data/recipes.jsonl"),
            built.join("data/recipes.jsonl.txt"),
        ] {
            let dir = file.parent().unwrap().parent().unwrap().to_path_buf();
            let rows = fs::read_to_string(&file).unwrap();
            fs::write(&file, format!("{rows}{row}\n")).unwrap();
            assert_eq!(tombstones_in(&dir).len(), 1, "{why} in {}", dir.display());
            let held = fs::read_to_string(&file).unwrap();
            assert_eq!(tombstone_lines(&held).count(), 1, "{why}");
            fs::write(&file, rows).unwrap();
        }
        assert!(names_a_tombstone(&row), "{why}");
    }
}

#[test]
fn build_of_a_site_with_data_fails_without_an_export() {
    let t = T::new("build-no-export");
    t.page();
    let dist = t.state.join("dist");
    let o = site_build(&[
        "--site",
        t.site.to_str().unwrap(),
        "--out",
        dist.to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("give --export"), "{}", out(&o));
    assert!(!dist.join("pages").exists());
}

#[test]
fn build_ignores_rows_left_beside_the_code() {
    let t = T::new("build-rows-beside-code");
    t.page();
    fs::create_dir_all(t.site.join("data")).unwrap();
    fs::copy(
        t.data.join("data/notes.jsonl"),
        t.site.join("data/notes.jsonl"),
    )
    .unwrap();
    assert_eq!(code(&t.run(&["export"])), 0);
    let dist = t.state.join("dist");
    let o = site_build(&[
        "--site",
        t.site.to_str().unwrap(),
        "--out",
        dist.to_str().unwrap(),
        "--export",
        t.export().to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(!T::all_text(&dist.join("pages")).contains("Dear diary"));
}

#[test]
fn build_refuses_a_link_in_the_export() {
    let t = T::new("build-export-link");
    t.page();
    assert_eq!(code(&t.run(&["export"])), 0);
    std::os::unix::fs::symlink(
        t.data.join("data/notes.jsonl"),
        t.export().join("data/notes.jsonl"),
    )
    .unwrap();
    let dist = t.state.join("dist");
    let o = site_build(&[
        "--site",
        t.site.to_str().unwrap(),
        "--out",
        dist.to_str().unwrap(),
        "--export",
        t.export().to_str().unwrap(),
    ]);
    assert_ne!(code(&o), 0, "{}", out(&o));
    assert!(!dist.join("pages/data/notes.jsonl").exists());
}

#[test]
fn build_refuses_an_export_for_a_site_without_data() {
    let t = T::new("build-export-no-data");
    t.page();
    assert_eq!(code(&t.run(&["export"])), 0);
    fs::write(t.site.join("sitesync.json"), manifest("", false)).unwrap();
    let dist = t.state.join("dist");
    let o = site_build(&[
        "--site",
        t.site.to_str().unwrap(),
        "--out",
        dist.to_str().unwrap(),
        "--export",
        t.export().to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("applies only to a site"), "{}", out(&o));
}

// ---------- review: fail closed, and the privacy fixture ----------

#[test]
fn export_refuses_a_published_row_with_a_key_the_manifest_lacks() {
    let t = T::new("export-undeclared-key");
    assert_eq!(code(&t.run(&["export"])), 0);
    let mut leaked = recipe("r1", "Bread", &t.shared.0);
    leaked.insert_str(1, r#""email_of_reader":"PRIVATE-SENTINEL","#);
    t.write("recipes", &[leaked, tombstone("r2")]);
    commit(&t.repo, "a row with an undeclared key");
    let o = t.run(&["export"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("1 rows break the manifest"), "{}", out(&o));
    assert!(!out(&o).contains("PRIVATE-SENTINEL"), "{}", out(&o));
    // The earlier export is gone, so no build can read stale rows.
    assert!(!t.export().exists());
}

#[test]
fn export_refuses_a_published_row_with_an_invalid_field() {
    let t = T::new("export-invalid-field");
    let long = "x".repeat(10);
    let m = manifest(&data_key(), true).replace(
        r#""title": {"type": "text"}"#,
        r#""title": {"type": "text", "max": 5}"#,
    );
    fs::write(t.site.join("sitesync.json"), m).unwrap();
    commit(&t.app, "titles are short");
    t.write("recipes", &[recipe("r1", &long, &t.shared.0)]);
    commit(&t.repo, "a long title");
    let o = t.run(&["export"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(!out(&o).contains(&long), "{}", out(&o));
    assert!(!t.export().exists());
}

#[test]
fn export_refuses_a_malformed_published_rows_file() {
    let t = T::new("export-malformed");
    assert_eq!(code(&t.run(&["export"])), 0);
    fs::write(
        t.data.join("data/recipes.jsonl"),
        "{\"title\": \"PRIVATE-SENTINEL\"\n",
    )
    .unwrap();
    commit(&t.repo, "a broken rows file");
    let o = t.run(&["export"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("cannot be read as rows"), "{}", out(&o));
    assert!(!out(&o).contains("PRIVATE-SENTINEL"), "{}", out(&o));
    assert!(!t.export().exists());
}

#[test]
fn plan_after_a_failed_export_is_refused() {
    let t = T::new("plan-after-failed-export");
    assert_eq!(code(&t.run(&["export"])), 0);
    t.build();
    t.script(&[(r#"{"op":"status"}"#, &[LIVE_NONE])]);
    fs::remove_file(t.data.join("data/files").join(&t.shared.0)).unwrap();
    commit(&t.repo, "lose the photo");
    assert_eq!(code(&t.run(&["export"])), 1);
    let o = t.run(&["plan"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("holds no export"), "{}", out(&o));
}

/// Copy `from` into `to`, file by file, replacing the photo placeholders.
fn copy_fixture(from: &Path, to: &Path, shared: &str, secret: &str) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap().flatten() {
        let (p, q) = (e.path(), to.join(e.file_name()));
        if p.is_dir() {
            copy_fixture(&p, &q, shared, secret);
        } else {
            let text = fs::read_to_string(&p)
                .unwrap()
                .replace("{SHARED_PHOTO}", shared)
                .replace("{PRIVATE_PHOTO}", secret);
            fs::write(q, text).unwrap();
        }
    }
}

#[test]
fn privacy_fixture_reaches_no_export_build_or_output() {
    let t = T::new("privacy-fixture");
    let fixture = repo_top().join("crates/sitesync/tests/fixtures/private-export");
    fs::remove_dir_all(&t.site).unwrap();
    fs::remove_dir_all(t.data.join("data")).unwrap();
    copy_fixture(&fixture.join("site"), &t.site, &t.shared.0, &t.secret.0);
    copy_fixture(
        &fixture.join("data-root"),
        &t.data,
        &t.shared.0,
        &t.secret.0,
    );
    fs::create_dir_all(t.data.join("data/files")).unwrap();
    t.put_file(&t.shared);
    t.put_file(&t.secret);
    commit(&t.app, "the fixture site");
    commit(&t.repo, "the fixture rows");
    let mut said = String::new();
    let o = t.run(&["export"]);
    said.push_str(&out(&o));
    assert_eq!(code(&o), 0, "{said}");
    let dist = t.state.join("dist");
    let o = site_build(&[
        "--site",
        t.site.to_str().unwrap(),
        "--copy",
        "claude",
        "--out",
        dist.to_str().unwrap(),
        "--export",
        t.export().to_str().unwrap(),
    ]);
    said.push_str(&out(&o));
    assert_eq!(code(&o), 0, "{said}");
    t.script(&[(r#"{"op":"status"}"#, &[LIVE_NONE])]);
    let o = t.run(&["plan"]);
    said.push_str(&out(&o));
    assert_eq!(code(&o), 0, "{said}");
    let exported = T::all_text(&t.export());
    let built = T::all_text(&dist.join("claude"));
    let planned = fs::read_to_string(t.state.join("plan.json")).unwrap();
    for (what, dir) in [("export", t.export()), ("build", dist.join("claude"))] {
        let found = tombstones_in(&dir);
        assert!(found.is_empty(), "the {what} holds a tombstone: {found:?}");
    }
    for (what, text) in [("plan", &planned), ("output", &said)] {
        assert!(!names_a_tombstone(text), "the {what} holds a tombstone");
    }
    for (what, text) in [
        ("export", &exported),
        ("build", &built),
        ("plan", &planned),
        ("output", &said),
    ] {
        assert!(
            !text.contains("PRIVATE-SENTINEL"),
            "the {what} holds a private value"
        );
        assert!(
            !text.contains(&t.secret.0),
            "the {what} names a private photo"
        );
    }
    // A published row keeps its author metadata, which the build shows.
    for text in [&exported, &built] {
        assert!(text.contains("\"author_name\":\"Sample Cook\""));
        assert!(text.contains("\"author_id\":\"reader-1\""));
        assert!(text.contains("\"created_at\":\"2026-01-02T03:04:05Z\""));
    }
}

#[test]
fn export_refuses_a_published_row_a_tombstone_removed() {
    let t = T::new("export-tombstoned-row");
    t.write(
        "recipes",
        &[
            recipe("r1", "Bread", &t.shared.0),
            recipe("r2", "Removed soup", &t.shared.0),
            tombstone("r2"),
        ],
    );
    commit(&t.repo, "a removed row came back");
    let o = t.run(&["export"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("1 rows break the manifest"), "{}", out(&o));
    assert!(!out(&o).contains("Removed soup"), "{}", out(&o));
    assert!(!t.export().exists());
}

#[test]
fn export_refuses_rows_of_another_schema() {
    let t = T::new("export-schema");
    assert_eq!(code(&t.run(&["export"])), 0);
    fs::write(
        t.data.join("sitesync-data.json"),
        format!(r#"{{"v":1,"id":"{ID}","schema":2}}"#),
    )
    .unwrap();
    commit(&t.repo, "rows migrated ahead of the manifest");
    let o = t.run(&["export"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(out(&o).contains("export refused"), "{}", out(&o));
    assert!(!t.export().exists());
}
