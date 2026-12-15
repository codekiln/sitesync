//! The small test site a live run publishes: one `append` collection,
//! `notes`, and one `state` collection, `marks`, each with a `run` field.
//! Its files ship in `crates/sitesync-live/testsite/`, and its build for
//! each copy is written here, so a run needs nothing but this program.

use crate::fsx;
use sitesync_sdk::json::{self, Value};
use sitesync_sdk::protocol::obj;
use std::fs;
use std::path::Path;

pub const SITE: &str = "live-test";
pub const MANIFEST: &str = include_str!("../testsite/sitesync.json");
const PAGE: &str = include_str!("../testsite/index.html");
const WORKER: &str = include_str!("../testsite/worker/index.js");
const ROWS_SQL: &str = include_str!("../testsite/drizzle/0000_rows.sql");

/// The `member_id` of the rows a run seeds on its ChatGPT copy.
pub const SEED_MEMBER: &str = "live-test";

/// A run id: 8 lowercase hexadecimal digits.
pub fn valid_run(r: &str) -> bool {
    r.len() == 8
        && r.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The row each collection gets in a run, as its fields.
pub fn row_fields(collection: &str, run: &str) -> Vec<(&'static str, String)> {
    match collection {
        "notes" => vec![
            ("run", run.to_string()),
            ("text", "A made-up note from the live test.".to_string()),
        ],
        _ => vec![("run", run.to_string()), ("mark", "checked".to_string())],
    }
}

/// The id a run's row has on a host where the harness chooses it.
pub fn row_id(collection: &str, run: &str) -> String {
    format!("{}-{run}", &collection[..1])
}

/// The collections the test site writes on a copy, from its manifest.
pub fn writable(copy: &str) -> Vec<&'static str> {
    match copy {
        "pages" => vec!["notes"],
        _ => vec!["notes", "marks"],
    }
}

/// Write the test site into `<repo>/live-test/` and commit it on `main`.
pub fn make_repo(
    repo: &Path,
    env: &std::collections::BTreeMap<String, String>,
) -> Result<(), String> {
    let site = repo.join(SITE);
    fs::create_dir_all(site.join("data")).map_err(|e| format!("{}: {e}", site.display()))?;
    let w = |p: &Path, t: &str| fs::write(p, t).map_err(|e| format!("{}: {e}", p.display()));
    w(&site.join("sitesync.json"), MANIFEST)?;
    w(&site.join("index.html"), PAGE)?;
    w(&site.join("data/notes.jsonl"), "")?;
    w(&site.join("data/marks.jsonl"), "")?;
    let git = |args: &[&str]| {
        crate::cmd::need(
            "git",
            &[
                &[
                    "-c",
                    "user.name=sitesync-live",
                    "-c",
                    "user.email=sitesync-live@example.invalid",
                ],
                args,
            ]
            .concat(),
            repo,
            env,
        )
    };
    git(&["init", "--quiet", "--initial-branch=main"])?;
    git(&["add", "-A"])?;
    git(&["commit", "--quiet", "-m", "live test site"])?;
    Ok(())
}

fn page(copy: &str, run: &str, forms: Option<&str>) -> String {
    let mut p = PAGE
        .replace(
            r#"<meta name="sitesync-copy" content="pages">"#,
            &format!(r#"<meta name="sitesync-copy" content="{copy}">"#),
        )
        .replace("RUN", run)
        // Claude keeps a page's <title> equal to the artifact's title, so
        // the build carries the run's title, or the published digest would
        // never match the build's.
        .replace(
            "<title>sitesync live test</title>",
            &format!("<title>{}</title>", crate::harness::claude_title(run)),
        );
    if let Some(f) = forms {
        p = p.replace("https://github.com/codekiln/sitesync/issues/new", f);
    }
    p
}

/// The SQL of a run's seed migration: it removes the rows earlier runs
/// seeded and inserts one made-up row per collection with the run id.
pub fn seed_sql(run: &str, at: &str) -> String {
    let mut s = format!("DELETE FROM `rows` WHERE `member_id` = '{SEED_MEMBER}';\n");
    for c in writable("chatgpt") {
        let fields: Vec<(String, Value)> = row_fields(c, run)
            .into_iter()
            .map(|(k, v)| (k.to_string(), Value::Str(v)))
            .collect();
        let data = json::to_string(&Value::Obj(fields.into_iter().collect()));
        s.push_str(&format!(
            "--> statement-breakpoint\nINSERT INTO `rows` (`collection`, `id`, `member_id`, `member_name`, `data`, `created_at`, `updated_at`) VALUES ('{c}', '{}', '{SEED_MEMBER}', 'sitesync live test', '{}', '{at}', '{at}');\n",
            row_id(c, run),
            data.replace('\'', "''")
        ));
    }
    s
}

/// Build the test site for `copy` into `<out>/<copy>/`. `now_ms` orders the
/// seed migration after every earlier run's.
pub fn build(
    out: &Path,
    copy: &str,
    run: &str,
    forms: Option<&str>,
    project: Option<&str>,
    now_ms: u64,
    at: &str,
) -> Result<(), String> {
    if !valid_run(run) {
        return Err(format!("{run:?} is not a run id"));
    }
    let dir = out.join(copy);
    if fs::symlink_metadata(&dir).is_ok() {
        fs::remove_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    fsx::secure_dir(&dir)?;
    let w = |rel: &str, t: &str| {
        let p = dir.join(rel);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        fs::write(&p, t).map_err(|e| format!("{}: {e}", p.display()))
    };
    if copy != "chatgpt" {
        return w("index.html", &page(copy, run, forms));
    }
    let project = project.ok_or("the chatgpt build needs the test Site's project id")?;
    let hosting = obj([
        ("project_id", Value::Str(project.into())),
        ("d1", Value::Str("DB".into())),
        ("r2", Value::Null),
    ]);
    w(".openai/hosting.json", &(json::to_string(&hosting) + "\n"))?;
    let html = page(copy, run, forms);
    w(
        "dist/server/index.js",
        &WORKER.replace("\"__PAGE__\"", &json::to_string(&Value::Str(html))),
    )?;
    w("drizzle/0000_rows.sql", ROWS_SQL)?;
    let seed = format!("0001_live_{run}");
    w(&format!("drizzle/{seed}.sql"), &seed_sql(run, at))?;
    let entry = |idx: i64, tag: &str, when: u64| {
        obj([
            ("idx", Value::Int(idx)),
            ("version", Value::Str("6".into())),
            ("when", Value::Int(when as i64)),
            ("tag", Value::Str(tag.into())),
            ("breakpoints", Value::Bool(true)),
        ])
    };
    let journal = obj([
        ("version", Value::Str("7".into())),
        ("dialect", Value::Str("sqlite".into())),
        (
            "entries",
            Value::Arr(vec![
                entry(0, "0000_rows", 1_765_000_000_000),
                entry(1, &seed, now_ms),
            ]),
        ),
    ]);
    w(
        "drizzle/meta/_journal.json",
        &(json::to_string(&journal) + "\n"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_title_is_the_artifact_title_claude_keeps() {
        let p = page("claude", "0a1b2c3d", None);
        assert!(
            p.contains("<title>sitesync live test 0a1b2c3d</title>"),
            "{p}"
        );
    }

    #[test]
    fn the_seed_migration_replaces_earlier_seeded_rows_and_names_the_run() {
        let s = seed_sql("0a1b2c3d", "2026-12-14T00:00:00Z");
        assert!(s.starts_with("DELETE FROM `rows` WHERE `member_id` = 'live-test';"));
        assert_eq!(s.matches("INSERT INTO").count(), 2);
        assert!(
            s.contains(r#"'{"run":"0a1b2c3d","text":"A made-up note from the live test."}'"#),
            "{s}"
        );
        assert!(s.contains("'m-0a1b2c3d'"));
    }

    #[test]
    fn a_build_names_its_copy_and_run() {
        let out = std::env::temp_dir().join("sitesync-live-testsite-build");
        let _ = fs::remove_dir_all(&out);
        fs::create_dir_all(&out).unwrap();
        let out = fs::canonicalize(&out).unwrap();
        build(&out, "claude", "0a1b2c3d", None, None, 1, "x").unwrap();
        let p = fs::read_to_string(out.join("claude/index.html")).unwrap();
        assert!(p.contains(r#"content="claude""#) && p.contains("0a1b2c3d"));
        build(
            &out,
            "chatgpt",
            "0a1b2c3d",
            None,
            Some("appgprj_fake0000000001"),
            2,
            "x",
        )
        .unwrap();
        let h = fs::read_to_string(out.join("chatgpt/.openai/hosting.json")).unwrap();
        assert_eq!(
            h,
            "{\"d1\":\"DB\",\"project_id\":\"appgprj_fake0000000001\",\"r2\":null}\n"
        );
        assert!(out.join("chatgpt/drizzle/0001_live_0a1b2c3d.sql").is_file());
        let w = fs::read_to_string(out.join("chatgpt/dist/server/index.js")).unwrap();
        assert!(!w.contains("__PAGE__") && w.contains("0a1b2c3d"));
        assert!(build(&out, "claude", "../x", None, None, 1, "x").is_err());
    }
}
