//! `sitesync-live deploy` over a Pages copy, against a local bare
//! repository, and a Claude copy, with the test acting as the agent. A
//! stand-in `mise` writes each build and a stand-in `gh` keeps labels.

use sitesync_live::Env;
use sitesync_live::adapters::{File, PagesEntry, claude_entry, pages_entry};
use sitesync_live::deploy;
use sitesync_live::run::Exit;
use sitesync_sdk::agent;
use sitesync_sdk::json::Value;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const SLUG: &str = "00000000-0000-4000-8000-0000000000c1";

const MANIFEST: &str = r#"{
  "site": "live-test",
  "copies": ["pages", "claude", "chatgpt"],
  "collections": {
    "notes": {
      "kind": "append",
      "reach": "git",
      "fields": {"text": {"type": "text", "required": true}},
      "on": {"pages": {"form": "test-note"}, "claude": "write", "chatgpt": "write"}
    },
    "marks": {
      "kind": "append",
      "reach": "git",
      "fields": {"text": {"type": "text", "required": true}},
      "on": {"pages": {"form": "test-mark"}, "claude": "write", "chatgpt": "write"}
    }
  }
}"#;

const FAKE_GH: &str = r#"#!/bin/sh
case "$1 $2" in
"label list") cat "$HOME/labels" 2>/dev/null; true ;;
"label create")
  if [ -f "$HOME/labels" ] && grep -Fxq -- "$3" "$HOME/labels"; then
    echo "label already exists: $3" >&2
    exit 1
  fi
  printf '%s\n' "$3" >> "$HOME/labels" ;;
*) echo "unexpected gh $*" >&2; exit 1 ;;
esac
"#;

/// Writes `<out>/<copy>/index.html` as `mise run site:build` would, and
/// keeps each call's arguments, one per line, in `$HOME/mise-calls`.
const FAKE_MISE: &str = r#"#!/bin/sh
for a in "$@"; do printf '%s\n' "$a"; done >> "$HOME/mise-calls"
printf -- '--\n' >> "$HOME/mise-calls"
copy=""; out=""
while [ $# -gt 0 ]; do
  case "$1" in --copy) copy="$2"; shift ;; --out) out="$2"; shift ;; esac
  shift
done
mkdir -p "$out/$copy"
printf '<!doctype html><title>%s</title>\n' "$copy" > "$out/$copy/index.html"
"#;

fn git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git")
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.test",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

fn script(p: &Path, body: &str) {
    fs::write(p, body).unwrap();
    fs::set_permissions(p, fs::Permissions::from_mode(0o755)).unwrap();
}

fn files_under(d: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(d).unwrap().flatten() {
        if e.file_name() == ".git" {
            continue;
        }
        if e.file_type().unwrap().is_dir() {
            files_under(&e.path(), out);
        } else {
            out.push(e.path());
        }
    }
}

/// A checkout with one site, a local bare repository for its Pages copy,
/// and an adapters file with a Pages and a Claude entry.
struct World {
    home: PathBuf,
    remote: PathBuf,
    checkout: PathBuf,
    host: PathBuf,
    env: Env,
}

fn world(name: &str) -> World {
    let root = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("sitesync-live-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let home = root.join("home");
    let bin = home.join("bin");
    fs::create_dir_all(&bin).unwrap();
    script(&bin.join("gh"), FAKE_GH);
    script(&bin.join("mise"), FAKE_MISE);
    let remote = root.join("remote.git");
    git(&root, &["init", "--quiet", "--bare", "remote.git"]);
    let checkout = root.join("checkout");
    let site = checkout.join("site");
    fs::create_dir_all(site.join("data")).unwrap();
    fs::write(site.join("sitesync.json"), MANIFEST).unwrap();
    fs::write(site.join("data/notes.jsonl"), "").unwrap();
    fs::write(site.join("data/marks.jsonl"), "").unwrap();
    git(&checkout, &["init", "--quiet"]);
    git(&checkout, &["add", "-A"]);
    git(&checkout, &["commit", "--quiet", "-m", "main"]);
    git(
        &checkout,
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/sam/reading-list.git",
        ],
    );
    // As a clone of the fork has them.
    git(
        &checkout,
        &["update-ref", "refs/remotes/origin/main", "HEAD"],
    );
    git(
        &checkout,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    let env = Env {
        home: home.clone(),
        state_home: Some(root.join("state")),
        config_home: Some(root.join("config")),
        path: format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        ),
        tty: false,
    };
    fs::create_dir_all(env.config_dir()).unwrap();
    fs::set_permissions(env.config_dir(), fs::Permissions::from_mode(0o700)).unwrap();
    let host = root.join("host");
    fs::create_dir_all(&host).unwrap();
    let mut f = File::empty();
    let home_s = home.display().to_string();
    let work = root.join("pages-work").display().to_string();
    let mut p = pages_entry(&PagesEntry {
        program: &real(env!("CARGO_BIN_EXE_sitesync-live-test-pages")),
        path: &env.path,
        home: &home_s,
        repo: "sam/reading-list",
        work: &work,
        root_site: None,
        branch: None,
    });
    let mut c = claude_entry(
        &real(env!("CARGO_BIN_EXE_sitesync-live-test-adapter")),
        "sitesync demo: live-test",
    );
    for (e, k, v) in [
        (
            &mut p,
            "SITESYNC_PAGES_REMOTE",
            remote.display().to_string(),
        ),
        (&mut c, "SITESYNC_TEST_HOST", host.display().to_string()),
    ] {
        if let Value::Obj(o) = e
            && let Some(Value::Obj(env)) = o.get_mut("env")
        {
            env.insert(k.into(), Value::Str(v));
        }
    }
    f.add(&format!("{}#pages", site.display()), p);
    f.add(&format!("{}#claude", site.display()), c);
    f.write(&env.adapters_file()).unwrap();
    World {
        home,
        remote,
        checkout,
        host,
        env,
    }
}

/// Save an empty result for each call of the order.
fn answer_calls(orders: &Path, dir: &Path) {
    let l = agent::read_order(orders, dir).unwrap();
    let (site_dir, state) = agent::order_site(orders, dir).unwrap();
    let s = sitesync_sdk::site::Site::open(&site_dir)
        .unwrap()
        .with_state(state.as_deref())
        .unwrap();
    for n in 1..=l.order.calls.len() {
        let _ = agent::save_result(&s, orders, dir, n, b"{}", false);
    }
}

#[test]
fn deploy_publishes_each_copy_outside_the_checkout_and_lists_the_slug() {
    let World {
        home,
        remote,
        checkout,
        env,
        ..
    } = world("deploy");
    let mut input: &[u8] = b"";
    let (mut exit, mut out) = deploy::start(&env, &checkout, None, true, &mut input).unwrap();
    let mut stops = 0;
    while let Exit::Agent(dir) = &exit {
        let dir = dir.clone();
        stops += 1;
        assert!(stops < 10, "{out:?}");
        answer_calls(&env.orders_dir(), &dir);
        let id = agent::read_order(&env.orders_dir(), &dir)
            .unwrap()
            .order
            .by
            .run
            .clone()
            .unwrap();
        (exit, out) = deploy::resume(&env, &dir, &id).unwrap();
    }
    assert_eq!(exit, Exit::Pass, "{out:?}");
    assert!(stops >= 1, "the Claude copy needs the agent");
    let text = out.join("\n");
    assert!(
        text.contains("live-test pages: published") || text.contains("published"),
        "{text}"
    );
    // The branch reached the stand-in for GitHub, the labels exist, the
    // checkout is unchanged, and no file under it names the slug.
    assert!(!git(&remote, &["branch", "--list"]).is_empty());
    let labels = fs::read_to_string(home.join("labels")).unwrap();
    let mut labels: Vec<_> = labels.lines().collect();
    labels.sort_unstable();
    assert_eq!(
        labels,
        [
            "collection:marks",
            "collection:notes",
            "site:live-test",
            "sitesync row",
        ]
    );
    assert_eq!(git(&checkout, &["status", "--porcelain"]), "");
    let mut files = Vec::new();
    files_under(&checkout, &mut files);
    for f in files {
        assert!(
            !fs::read_to_string(&f).unwrap_or_default().contains(SLUG),
            "{}",
            f.display()
        );
    }
    let ids = fs::read_to_string(env.ids_file()).unwrap();
    assert!(ids.contains(SLUG), "{ids}");
    // Each build is stamped, so every copy shows its version and changes.
    let calls = fs::read_to_string(home.join("mise-calls")).unwrap();
    let builds: Vec<Vec<&str>> = calls
        .split("--\n")
        .map(|c| c.lines().collect::<Vec<_>>())
        .filter(|c| c.get(1) == Some(&"site:build"))
        .collect();
    assert!(builds.len() >= 2, "{calls}");
    for b in &builds {
        assert!(
            b.windows(2).any(|w| w == ["--stamp", "sitesync"]),
            "a build without --stamp sitesync: {b:?}"
        );
    }
}

#[test]
fn deploy_resume_refuses_an_order_naming_another_adapters_file() {
    let w = world("deploy-forged-adapters");
    let mut input: &[u8] = b"";
    let (exit, out) = deploy::start(&w.env, &w.checkout, None, true, &mut input).unwrap();
    let Exit::Agent(dir) = exit else {
        panic!("the Claude copy needs the agent: {out:?}")
    };
    answer_calls(&w.env.orders_dir(), &dir);
    let forged = w.host.parent().unwrap().join("elsewhere/adapters.json");
    let recorded = forge_adapters(&w.env.orders_dir(), &dir, &forged);
    let started = starts(&w.host);
    assert!(started > 0, "the plan started no adapter");
    let id = agent::read_order(&w.env.orders_dir(), &dir)
        .unwrap()
        .order
        .by
        .run
        .clone()
        .unwrap();
    let (exit, out) = deploy::resume(&w.env, &dir, &id).unwrap();
    assert_eq!(starts(&w.host), started, "an adapter started");
    assert_eq!(exit, Exit::Fail, "{out:?}");
    let text = out.join("\n");
    assert!(text.contains("claude: failed"), "{text}");
    assert!(text.contains(forged.to_str().unwrap()), "{text}");
    assert!(text.contains(&recorded), "{text}");
}

/// Point an order's `adapters` at `other` and write the matching hash, as
/// someone who can write the state folder could. Returns the path the
/// order named before.
fn forge_adapters(orders: &Path, dir: &Path, other: &Path) -> String {
    use sitesync_sdk::digest::{hex, sha256};
    use sitesync_sdk::json::{self, Value};
    let p = dir.join("order.json");
    let text = fs::read_to_string(&p).unwrap();
    let Value::Obj(o) = json::parse(&text, json::LIMITS).unwrap() else {
        panic!("{text}")
    };
    let Some(Value::Str(was)) = o.get("adapters").cloned() else {
        panic!("{text}")
    };
    let field = |s: &str| format!("\"adapters\":{}", json::to_string(&Value::Str(s.into())));
    assert!(text.contains(&field(&was)), "{text}");
    let text = text.replace(&field(&was), &field(other.to_str().unwrap()));
    fs::write(&p, &text).unwrap();
    let hash = orders.join(dir.file_name().unwrap());
    fs::write(hash, format!("sha256:{}\n", hex(&sha256(text.as_bytes())))).unwrap();
    was
}

/// How many times the stand-in agent adapter has started.
fn starts(host: &Path) -> usize {
    fs::read_to_string(host.join("starts"))
        .unwrap_or_default()
        .lines()
        .count()
}

/// A test program by its real path: the core refuses a program path that
/// passes through a symbolic link, and a build folder may be one.
fn real(p: &str) -> String {
    fs::canonicalize(p).unwrap().display().to_string()
}
