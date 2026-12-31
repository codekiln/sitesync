//! `sitesync stamp`: the files that say which commit, version and changes a
//! build holds, `sitesync-build.json` and `sitesync-changelog.json`, and
//! `sitesync-changelog.html`, the same changelog as a page a reader opens.
//!
//! Every value comes from local git history: the last commit that changed
//! the build's inputs, that commit's own time, `git describe` of it, and
//! the titles of the commits that changed the inputs. Nothing depends on
//! `HEAD` beyond finding that commit, so a merge that leaves the inputs
//! alone leaves the stamp, and the build's digest, alone. The stamp never
//! holds a digest of the build it sits in. No clock is read: a date comes
//! from a commit's time.
//!
//! History is input a contributor controls, so every value is checked
//! before it is written: a label or tag that could carry markup, an input
//! outside the checkout, a shallow clone, uncommitted inputs and a build
//! that already holds a stamp are refused.

use crate::git::Git;
use crate::json::{self, Value};
use crate::site::{Site, quoted};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

/// The stamp's file name in a build.
pub const BUILD_FILE: &str = "sitesync-build.json";
/// The changelog's file name in a build.
pub const CHANGELOG_FILE: &str = "sitesync-changelog.json";
/// The changelog page's file name in a build.
pub const CHANGELOG_PAGE: &str = "sitesync-changelog.html";
/// The most changelog entries a build carries.
pub const MAX_ENTRIES: usize = 100;
/// The longest label.
pub const MAX_LABEL: usize = 80;
/// The longest title a changelog entry keeps; a longer one is left out.
pub const MAX_TITLE: usize = 200;
/// The most bytes of the source commit's message read for its links.
const MAX_MESSAGE: usize = 64 << 10;
/// Folders of a site that never count as an input: a record commit must
/// not move the stamp.
const NEVER_INPUTS: [&str; 3] = ["records", "dist", ".sitesync"];

/// What the caller chose.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// The build's inputs, in place of the site folder. Relative paths are
    /// resolved against `cwd`.
    pub inputs: Vec<PathBuf>,
    /// `https://github.com/OWNER/REPO`, for the pull request and issue links.
    pub repository: Option<String>,
    /// A label in place of the default.
    pub label: Option<String>,
}

/// One changelog entry, from a Conventional Commit title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub commit: String,
    pub time: i64,
    /// The type, such as `fix`.
    pub kind: String,
    pub scope: Option<String>,
    pub breaking: bool,
    /// The description after the colon, without a trailing `(#N)`.
    pub title: String,
    pub pull_request: Option<u64>,
}

/// Everything the two files hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamp {
    pub site: String,
    pub source_commit: String,
    pub source_date_epoch: i64,
    pub version: String,
    pub label: String,
    /// The checked `--repository` address, for the changelog page's links.
    pub repository: Option<String>,
    pub pull_request: Option<String>,
    pub issue: Option<String>,
    pub changelog: Vec<Entry>,
}

/// Whether a label may be written into a page: 1 to 80 letters, digits,
/// spaces and `._:+()/-`.
pub fn valid_label(s: &str) -> bool {
    (1..=MAX_LABEL).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" ._:+()/-".contains(&b))
}

/// Whether `git describe` printed a version sitesync writes: 1 to 128
/// letters, digits and `._+-`.
pub fn valid_version(s: &str) -> bool {
    (1..=128).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b))
}

fn valid_commit(s: &str) -> bool {
    (s.len() == 40 || s.len() == 64) && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Check `https://github.com/OWNER/REPO` and return it.
pub fn check_repository(s: &str) -> Result<String, String> {
    let bad = || {
        format!(
            "--repository {}: give a GitHub repository address, https://github.com/OWNER/REPO",
            quoted(s)
        )
    };
    let rest = s.strip_prefix("https://github.com/").ok_or_else(bad)?;
    let (owner, repo) = rest.split_once('/').ok_or_else(bad)?;
    let owner_ok = (1..=39).contains(&owner.len())
        && owner
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let repo_ok = (1..=100).contains(&repo.len())
        && repo != "."
        && repo != ".."
        && repo
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b));
    if owner_ok && repo_ok {
        Ok(s.to_string())
    } else {
        Err(bad())
    }
}

/// The UTC date of `epoch` as `YYYY-MM-DD`, for years 1970 to 9999.
pub fn utc_date(epoch: i64) -> Option<String> {
    if !(0..=253_402_300_799).contains(&epoch) {
        return None;
    }
    // Howard Hinnant's civil_from_days.
    let z = epoch.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    Some(format!("{y:04}-{m:02}-{d:02}"))
}

/// A trailing ` (#N)` on a title: the title without it and N.
fn split_pr(s: &str) -> (&str, Option<u64>) {
    if let Some(open) = s.rfind(" (#")
        && let Some(num) = s[open + 3..].strip_suffix(')')
        && (1..=9).contains(&num.len())
        && num.bytes().all(|b| b.is_ascii_digit())
    {
        return (&s[..open], num.parse().ok());
    }
    (s, None)
}

/// A Conventional Commit title, taken apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Title {
    pub kind: String,
    pub scope: Option<String>,
    pub breaking: bool,
    pub title: String,
    pub pull_request: Option<u64>,
}

/// Parse a Conventional Commit title, `[emoji ]type(scope)!: description`,
/// or `None` for any other title.
pub fn parse_title(subject: &str) -> Option<Title> {
    if subject.len() > MAX_TITLE || subject.chars().any(char::is_control) {
        return None;
    }
    let mut s = subject;
    // A leading emoji, such as a gitmoji: characters outside ASCII up to
    // the first space.
    if s.chars().next().is_some_and(|c| !c.is_ascii()) {
        let (lead, rest) = s.split_once(' ')?;
        if lead.chars().any(|c| c.is_ascii()) {
            return None;
        }
        s = rest;
    }
    let kind_len = s.bytes().take_while(u8::is_ascii_lowercase).count();
    if kind_len == 0 || kind_len > 20 {
        return None;
    }
    let kind = &s[..kind_len];
    s = &s[kind_len..];
    let mut scope = None;
    if let Some(rest) = s.strip_prefix('(') {
        let close = rest.find(')')?;
        let sc = &rest[..close];
        if !(1..=40).contains(&sc.len())
            || !sc
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_./-".contains(&b))
        {
            return None;
        }
        scope = Some(sc.to_string());
        s = &rest[close + 1..];
    }
    let breaking = s.starts_with('!');
    if breaking {
        s = &s[1..];
    }
    let desc = s.strip_prefix(": ")?.trim();
    let (title, pr) = split_pr(desc);
    let title = title.trim_end();
    if title.is_empty() {
        return None;
    }
    Some(Title {
        kind: kind.to_string(),
        scope,
        breaking,
        title: title.to_string(),
        pull_request: pr,
    })
}

/// Whether a line is a Git trailer, `Token: value`, such as
/// `Co-Authored-By: A <a@example.invalid>`.
fn is_trailer(line: &str) -> bool {
    line.split_once(": ").is_some_and(|(token, _)| {
        (1..=64).contains(&token.len())
            && token.starts_with(|c: char| c.is_ascii_alphabetic())
            && token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    })
}

/// Whether a line is a rule of three or more `-`, as GitHub writes in a
/// squash merge's message.
fn is_rule(line: &str) -> bool {
    let t = line.trim();
    t.len() >= 3 && t.bytes().all(|b| b == b'-')
}

/// The pull request a squash-merged title names with ` (#N)`, and the
/// issue the message's last line names as `#N title`.
fn links(message: &str) -> (Option<u64>, Option<u64>) {
    let subject = message.lines().next().unwrap_or("").trim_end();
    let pr = split_pr(subject).1;
    // The issue line is the last line before any Git trailers, such as
    // `Co-authored-by:`, and the `---------` rule GitHub puts before the
    // trailers of a squash merge. The title itself never names the issue.
    let lines: Vec<&str> = message.lines().filter(|l| !l.trim().is_empty()).collect();
    let last = lines
        .iter()
        .enumerate()
        .rev()
        .find(|(_, l)| !is_trailer(l) && !is_rule(l))
        .filter(|(i, _)| *i > 0)
        .map(|(_, l)| *l);
    let issue = last
        .and_then(|l| l.strip_prefix('#'))
        .and_then(|l| l.split_once(' '))
        .and_then(|(n, _)| {
            ((1..=9).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()))
                .then(|| n.parse().ok())
                .flatten()
        });
    (pr, issue)
}

/// A path as it runs from the top of the checkout, refusing one with `..`
/// or one that resolves outside the checkout.
fn from_top(top: &Path, cwd: &Path, p: &Path) -> Result<String, String> {
    if p.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(format!(
            "{}: an input may not hold ..",
            quoted(&p.to_string_lossy())
        ));
    }
    let abs = if p.is_absolute() {
        p.to_path_buf()
    } else {
        cwd.join(p)
    };
    let real =
        fs::canonicalize(&abs).map_err(|e| format!("{}: {e}", quoted(&abs.to_string_lossy())))?;
    let rel = real.strip_prefix(top).map_err(|_| {
        format!(
            "{}: an input must lie inside the checkout {}",
            quoted(&p.to_string_lossy()),
            quoted(&top.to_string_lossy())
        )
    })?;
    rel.to_str().map(str::to_string).ok_or_else(|| {
        format!(
            "{}: an input path must be UTF-8",
            quoted(&p.to_string_lossy())
        )
    })
}

fn spec(magic: &str, rel: &str) -> String {
    if rel.is_empty() {
        format!(":({magic})")
    } else {
        format!(":({magic},literal){rel}")
    }
}

/// The pathspecs of a site's inputs: each input, less the site's
/// `records/`, `dist/` and `.sitesync/`.
fn pathspecs(
    site: &Site,
    git: &Git,
    cwd: &Path,
    inputs: &[PathBuf],
) -> Result<Vec<String>, String> {
    let top = fs::canonicalize(git.toplevel()?).map_err(|e| format!("the checkout: {e}"))?;
    let site_rel = from_top(&top, cwd, &site.dir)?;
    let mut specs = Vec::new();
    if inputs.is_empty() {
        specs.push(spec("top", &site_rel));
    } else {
        for p in inputs {
            specs.push(spec("top", &from_top(&top, cwd, p)?));
        }
    }
    for d in NEVER_INPUTS {
        let rel = if site_rel.is_empty() {
            d.to_string()
        } else {
            format!("{site_rel}/{d}")
        };
        specs.push(spec("top,exclude", &rel));
    }
    Ok(specs)
}

/// Work out the stamp of `site` from git, checking every value.
pub fn derive(site: &Site, git: &Git, cwd: &Path, opts: &Options) -> Result<Stamp, String> {
    let repository = opts
        .repository
        .as_deref()
        .map(check_repository)
        .transpose()?;
    if let Some(l) = &opts.label
        && !valid_label(l)
    {
        return Err(format!(
            "--label {}: a label is 1 to {MAX_LABEL} letters, digits, spaces and ._:+()/-",
            quoted(l)
        ));
    }
    if git.is_shallow()? {
        return Err(
            "the checkout is a shallow clone, so the last commit that changed the site may be missing; fetch full history (git fetch --unshallow, or fetch-depth: 0 in actions/checkout)"
                .into(),
        );
    }
    let specs = pathspecs(site, git, cwd, &opts.inputs)?;
    let changed = git.changes_in(&specs)?;
    if !changed.is_empty() {
        let shown: Vec<String> = changed.iter().take(5).map(|p| quoted(p)).collect();
        return Err(format!(
            "the build's inputs have uncommitted changes, so no commit matches the build: {}{}",
            shown.join(", "),
            if changed.len() > 5 { ", ..." } else { "" }
        ));
    }
    let (commit, time) = git
        .last_change(&specs)?
        .ok_or("no commit changed the build's inputs; commit the site first")?;
    if !valid_commit(&commit) {
        return Err(format!("git log printed {} as a commit", quoted(&commit)));
    }
    let date = utc_date(time).ok_or(format!(
        "commit {commit} has the time {time}, outside the years 1970 to 9999"
    ))?;
    let version = git.describe(&commit)?;
    if !valid_version(&version) {
        return Err(format!(
            "git describe printed {}; a tag sitesync writes holds only letters, digits and ._+-",
            quoted(&version)
        ));
    }
    let label = match &opts.label {
        Some(l) => l.clone(),
        None => format!("{version} ({date})"),
    };
    if !valid_label(&label) {
        return Err(format!(
            "the label {} is longer than {MAX_LABEL} characters; give --label",
            quoted(&label)
        ));
    }
    let (pr, issue) = links(&git.message(&commit, MAX_MESSAGE)?);
    let (pull_request, issue) = match &repository {
        Some(r) => (
            pr.map(|n| format!("{r}/pull/{n}")),
            issue.map(|n| format!("{r}/issues/{n}")),
        ),
        None => (None, None),
    };
    let mut changelog = Vec::new();
    for e in git.changes_log(&commit, &specs, MAX_ENTRIES)? {
        if !valid_commit(&e.commit) {
            continue;
        }
        if let Some(t) = parse_title(&e.subject) {
            changelog.push(Entry {
                commit: e.commit,
                time: e.time,
                kind: t.kind,
                scope: t.scope,
                breaking: t.breaking,
                title: t.title,
                pull_request: t.pull_request,
            });
        }
    }
    Ok(Stamp {
        site: site.manifest.site.clone(),
        source_commit: commit,
        source_date_epoch: time,
        version,
        label,
        repository,
        pull_request,
        issue,
        changelog,
    })
}

fn s(v: &str) -> Value {
    Value::Str(v.to_string())
}

/// The contents of `sitesync-build.json`.
pub fn build_json(st: &Stamp) -> Value {
    let mut o = BTreeMap::new();
    o.insert("v".into(), Value::Int(1));
    o.insert("site".into(), s(&st.site));
    o.insert("source_commit".into(), s(&st.source_commit));
    o.insert("source_date_epoch".into(), Value::Int(st.source_date_epoch));
    o.insert("version".into(), s(&st.version));
    o.insert("label".into(), s(&st.label));
    if let Some(p) = &st.pull_request {
        o.insert("pull_request".into(), s(p));
    }
    if let Some(i) = &st.issue {
        o.insert("issue".into(), s(i));
    }
    Value::Obj(o)
}

/// The contents of `sitesync-changelog.json`.
pub fn changelog_json(st: &Stamp) -> Value {
    let entries = st
        .changelog
        .iter()
        .map(|e| {
            let mut o = BTreeMap::new();
            o.insert("commit".into(), s(&e.commit));
            o.insert("time".into(), Value::Int(e.time));
            o.insert("type".into(), s(&e.kind));
            o.insert("scope".into(), e.scope.as_deref().map_or(Value::Null, s));
            o.insert("breaking".into(), Value::Bool(e.breaking));
            o.insert("title".into(), s(&e.title));
            o.insert(
                "pull_request".into(),
                e.pull_request
                    .map_or(Value::Null, |n| Value::Int(i64::try_from(n).unwrap_or(0))),
            );
            Value::Obj(o)
        })
        .collect();
    let mut o = BTreeMap::new();
    o.insert("v".into(), Value::Int(1));
    o.insert("site".into(), s(&st.site));
    o.insert("entries".into(), Value::Arr(entries));
    Value::Obj(o)
}

/// Escape text for an HTML element or a quoted attribute value.
fn escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            _ => o.push(c),
        }
    }
    o
}

/// The policy the changelog page carries: nothing loads, no script runs,
/// and only its own inline style applies.
const PAGE_POLICY: &str =
    "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'";

/// The contents of `sitesync-changelog.html`: the label, the source commit
/// and each changelog entry, every value escaped. It holds no script and
/// loads nothing. With a repository, each commit and pull request links to
/// it; otherwise the only link is `./`, back to the site. Every value comes
/// from the stamp, so the same history gives the same bytes.
pub fn changelog_html(st: &Stamp) -> String {
    let repo = st.repository.as_deref().map(escape);
    let site = escape(&st.site);
    let commit_ref = |c: &str| {
        let short = escape(&c[..12.min(c.len())]);
        match &repo {
            Some(r) => format!(
                "<a href=\"{r}/commit/{}\"><code>{short}</code></a>",
                escape(c)
            ),
            None => format!("<code>{short}</code>"),
        }
    };
    let mut h = String::new();
    h.push_str("<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n");
    h.push_str(&format!(
        "<meta http-equiv=\"Content-Security-Policy\" content=\"{PAGE_POLICY}\">\n"
    ));
    h.push_str("<meta name=\"referrer\" content=\"no-referrer\">\n");
    h.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    h.push_str(&format!("<title>Changes to {site}</title>\n"));
    h.push_str(concat!(
        "<style>\n",
        ":root { color-scheme: light dark; }\n",
        "body { font: 1rem/1.5 system-ui, sans-serif; max-width: 42rem; margin: 2rem auto; padding: 0 1rem; }\n",
        "li { margin: 0.4rem 0; }\n",
        ".kind { font-weight: 600; }\n",
        "</style>\n",
    ));
    h.push_str("</head>\n<body>\n<main>\n");
    h.push_str(&format!("<h1>Changes to {site}</h1>\n"));
    h.push_str(&format!(
        "<p>Version {} · commit {}</p>\n",
        escape(&st.label),
        commit_ref(&st.source_commit)
    ));
    if st.changelog.is_empty() {
        h.push_str("<p>No change with a Conventional Commit title.</p>\n");
    } else {
        h.push_str("<ul>\n");
        for e in &st.changelog {
            let date = utc_date(e.time).unwrap_or_default();
            let mut kind = escape(&e.kind);
            if let Some(sc) = &e.scope {
                kind.push_str(&format!("({})", escape(sc)));
            }
            if e.breaking {
                kind.push('!');
            }
            h.push_str(&format!(
                "<li><time datetime=\"{date}\">{date}</time> <span class=\"kind\">{kind}</span>: {}",
                escape(&e.title)
            ));
            if let Some(n) = e.pull_request {
                match &repo {
                    Some(r) => h.push_str(&format!(" (<a href=\"{r}/pull/{n}\">#{n}</a>)")),
                    None => h.push_str(&format!(" (#{n})")),
                }
            }
            h.push_str(&format!(" · {}</li>\n", commit_ref(&e.commit)));
        }
        h.push_str("</ul>\n");
    }
    h.push_str("<p><a href=\"./\">Back to the site</a></p>\n</main>\n</body>\n</html>\n");
    h
}

/// Write the three files into the build folder `out`. Refuses a folder
/// that is a symbolic link or already holds any of them, so a stamp the
/// site's own files carried is never taken as sitesync's.
pub fn write(st: &Stamp, out: &Path) -> Result<Vec<PathBuf>, String> {
    let meta = fs::symlink_metadata(out)
        .map_err(|e| format!("{}: {e}", quoted(&out.to_string_lossy())))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(format!(
            "{}: the build must be a folder, not a symbolic link",
            quoted(&out.to_string_lossy())
        ));
    }
    let text_of = |v: &Value| {
        let mut t = json::to_string(v);
        t.push('\n');
        t
    };
    let files = [
        (out.join(BUILD_FILE), text_of(&build_json(st))),
        (out.join(CHANGELOG_FILE), text_of(&changelog_json(st))),
        (out.join(CHANGELOG_PAGE), changelog_html(st)),
    ];
    for (p, _) in &files {
        if fs::symlink_metadata(p).is_ok() {
            return Err(format!(
                "{}: the build already holds a stamp; a site's own files may not carry one",
                quoted(&p.to_string_lossy())
            ));
        }
    }
    let mut written = Vec::new();
    for (p, text) in &files {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(p)
            .map_err(|e| format!("{}: {e}", quoted(&p.to_string_lossy())))?;
        f.write_all(text.as_bytes())
            .map_err(|e| format!("{}: {e}", quoted(&p.to_string_lossy())))?;
        written.push(p.clone());
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_come_from_the_commit_time() {
        assert_eq!(utc_date(0).unwrap(), "1970-01-01");
        assert_eq!(utc_date(951_782_400).unwrap(), "2000-02-29");
        assert_eq!(utc_date(1_772_582_400).unwrap(), "2026-03-04");
        assert_eq!(utc_date(253_402_300_799).unwrap(), "9999-12-31");
        assert!(utc_date(-1).is_none());
        assert!(utc_date(253_402_300_800).is_none());
    }

    #[test]
    fn titles_parse_as_conventional_commits() {
        assert_eq!(
            parse_title("🐛 fix(chat): keep drafts (#12)").unwrap(),
            Title {
                kind: "fix".into(),
                scope: Some("chat".into()),
                breaking: false,
                title: "keep drafts".into(),
                pull_request: Some(12),
            }
        );
        assert_eq!(
            parse_title("feat!: drop the old format").unwrap(),
            Title {
                kind: "feat".into(),
                scope: None,
                breaking: true,
                title: "drop the old format".into(),
                pull_request: None,
            }
        );
        assert_eq!(
            parse_title("♻️ refactor(site/shared): split")
                .unwrap()
                .scope,
            Some("site/shared".into())
        );
        for bad in [
            "update stuff",
            "Fix: capital type",
            "fix(): empty scope",
            "fix(a b): space in scope",
            "fix:no space",
            "fix: ",
            "fix: line\u{7}bell",
            "x fix: ascii before the type",
        ] {
            assert!(parse_title(bad).is_none(), "{bad}");
        }
        assert!(parse_title(&format!("fix: {}", "a".repeat(MAX_TITLE))).is_none());
    }

    #[test]
    fn links_come_from_the_title_and_the_last_line() {
        assert_eq!(
            links("✨ feat(chat): add replies (#12)\n\nbody\n\n#7 Let readers reply\n"),
            (Some(12), Some(7))
        );
        assert_eq!(links("fix: a thing\n"), (None, None));
        // Trailers after the issue line, as a commit with a co-author has.
        assert_eq!(
            links(
                "fix: a thing\n\n#7 Fix the thing\n\nCo-Authored-By: A <a@example.invalid>\nSigned-off-by: B <b@example.invalid>\n"
            ),
            (None, Some(7))
        );
        // A trailer alone after the title names no issue.
        assert_eq!(
            links("fix: a thing\n\nCo-Authored-By: A <a@example.invalid>\n"),
            (None, None)
        );
        assert_eq!(links("#5 a title that starts with a hash\n"), (None, None));
    }

    #[test]
    fn labels_and_versions_refuse_markup() {
        assert!(valid_label("v0.1.1-3-gabcdef012345 (2026-12-28)"));
        for bad in [
            "",
            "a\"b",
            "<b>",
            "a&b",
            "a#b",
            "tab\there",
            &"a".repeat(81),
        ] {
            assert!(!valid_label(bad), "{bad}");
        }
        assert!(valid_version("v0.1.1-3-gabcdef012345"));
        for bad in ["v1\"><script>", "v1 2", "v1/2", ""] {
            assert!(!valid_version(bad), "{bad}");
        }
    }

    fn sample(repository: Option<&str>, title: &str) -> Stamp {
        let c = "0123456789abcdef0123456789abcdef01234567".to_string();
        Stamp {
            site: "chat".into(),
            source_commit: c.clone(),
            source_date_epoch: 1_772_582_400,
            version: "v1.2.0".into(),
            label: "v1.2.0 (2026-03-04)".into(),
            repository: repository.map(str::to_string),
            pull_request: None,
            issue: None,
            changelog: vec![Entry {
                commit: c,
                time: 1_772_582_400,
                kind: "fix".into(),
                scope: Some("chat".into()),
                breaking: true,
                title: title.into(),
                pull_request: Some(12),
            }],
        }
    }

    /// Every `href="..."` value in a page.
    fn hrefs(h: &str) -> Vec<&str> {
        h.split("href=\"")
            .skip(1)
            .filter_map(|r| r.split('"').next())
            .collect()
    }

    #[test]
    fn the_changelog_page_escapes_a_title_that_carries_markup() {
        let h = changelog_html(&sample(
            None,
            "<script>alert(1)</script> & \"q\" 'a' <img onerror=x>",
        ));
        assert!(h.contains("&lt;script&gt;alert(1)&lt;/script&gt; &amp; &quot;q&quot; &#39;a&#39; &lt;img onerror=x&gt;"));
        let lower = h.to_ascii_lowercase();
        assert!(!lower.contains("<script"), "{h}");
        assert!(!lower.contains("<img"), "{h}");
        // No tag carries an event handler attribute: text between < and >.
        for tag in lower.split('<').skip(1).filter_map(|t| t.split('>').next()) {
            assert!(
                !tag.contains(" on"),
                "an event handler attribute in <{tag}>"
            );
        }
        assert!(h.contains("default-src 'none'"));
        assert!(h.contains("<span class=\"kind\">fix(chat)!</span>"));
        assert!(h.contains("<time datetime=\"2026-03-04\">2026-03-04</time>"));
    }

    #[test]
    fn the_changelog_page_links_only_the_repository() {
        let r = "https://github.com/example-person/sitesync";
        let h = changelog_html(&sample(Some(r), "keep drafts"));
        let c = "0123456789abcdef0123456789abcdef01234567";
        for href in hrefs(&h) {
            assert!(
                href == "./" || href == format!("{r}/commit/{c}") || href == format!("{r}/pull/12"),
                "{href}"
            );
        }
        assert!(hrefs(&h).contains(&"https://github.com/example-person/sitesync/pull/12"));
        let plain = changelog_html(&sample(None, "keep drafts"));
        assert_eq!(hrefs(&plain), vec!["./"]);
        assert!(plain.contains("keep drafts (#12)"));
    }

    #[test]
    fn the_changelog_page_is_the_same_for_the_same_stamp() {
        let st = sample(
            Some("https://github.com/example-person/sitesync"),
            "keep drafts",
        );
        assert_eq!(changelog_html(&st), changelog_html(&st.clone()));
    }

    #[test]
    fn repositories_are_github_addresses() {
        assert!(check_repository("https://github.com/example-owner/example-app").is_ok());
        for bad in [
            "http://github.com/a/b",
            "https://github.com/a/b/",
            "https://github.com/a",
            "https://example.com/a/b",
            "javascript:alert(1)",
            "https://github.com/a/..",
            "https://github.com/a/b\"c",
        ] {
            assert!(check_repository(bad).is_err(), "{bad}");
        }
    }
}
