//! The Pages branch: what a site's folder holds, its digest, and a publish
//! that builds a commit with git's plumbing commands and pushes it without
//! force.
//!
//! Site `S` lives in folder `S/` with the marker `S/.sitesync-digest`. The
//! root site lives at the top level with the marker `.sitesync-digest` and
//! the list `.sitesync-root` of the top-level names it wrote. `.nojekyll`
//! and `CNAME` belong to no site.

use crate::config::Config;
use crate::git::Repo;
use sitesync_sdk::digest::{MAX_BYTES, MAX_FILES, Sha256, digest_folder, hex, sha256};
use sitesync_sdk::protocol::valid_digest;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// The most bytes [`digest_on_branch`] asks git for in one batch.
const BATCH_BYTES: u64 = 64 << 20;

pub const MARKER: &str = ".sitesync-digest";
pub const ROOT_LIST: &str = ".sitesync-root";
pub const NOJEKYLL: &str = ".nojekyll";
/// Top-level names that belong to no site.
const RESERVED_TOP: [&str; 4] = [MARKER, ROOT_LIST, NOJEKYLL, "CNAME"];

/// One file on the branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub mode: String,
    pub sha: String,
    pub size: u64,
    pub path: String,
}

/// The branch as one request saw it.
#[derive(Debug, Clone)]
pub struct Branch {
    /// The commit at the tip, or `None` when the branch does not exist.
    pub tip: Option<String>,
    pub entries: Vec<Entry>,
}

/// One site's part of a branch.
#[derive(Debug, Clone, Default)]
pub struct SiteState {
    /// The digest the marker holds, or `None` when there is no marker.
    pub marker: Option<String>,
    /// The site's files: the path within the site, and the entry.
    pub files: Vec<(String, Entry)>,
    /// For the root site, the top-level names its last publish wrote.
    pub root_names: BTreeSet<String>,
}

fn hex_id(s: &str) -> bool {
    (s.len() == 40 || s.len() == 64)
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// A path git may hold and a page may serve: parts that are not empty,
/// `.`, `..` or `.git`, and no control character.
pub fn safe_path(p: &str) -> bool {
    !p.is_empty()
        && !p.chars().any(char::is_control)
        && p.split('/').all(|part| {
            !part.is_empty() && part != "." && part != ".." && !part.eq_ignore_ascii_case(".git")
        })
}

/// The commit at the tip of `refs/heads/<branch>`, fetched into the work
/// repository, or `None` when the remote has no such branch.
pub fn fetch_tip(repo: &Repo, cfg: &Config) -> Result<Option<String>, String> {
    let want = format!("refs/heads/{}", cfg.branch);
    let out = repo.git(
        &[
            "ls-remote",
            "--exit-code",
            "--heads",
            "--",
            &cfg.remote,
            &want,
        ],
        None,
        &[],
    )?;
    if out.code == Some(2) {
        return Ok(None);
    }
    if !out.ok {
        return Err(format!(
            "cannot reach {}: {}",
            cfg.remote,
            out.stderr.trim()
        ));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let matching: Vec<&str> = text
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .filter(|(_, r)| *r == want)
        .map(|(id, _)| id)
        .collect();
    match matching.as_slice() {
        [] => return Ok(None),
        [id] if hex_id(id) => {}
        _ => {
            return Err(format!(
                "git ls-remote gave an unexpected answer for {want}"
            ));
        }
    }
    fetch_ref(repo, cfg, &want).map(Some)
}

/// Fetch one ref of the remote (shallow, no tags) and return its commit.
pub fn fetch_ref(repo: &Repo, cfg: &Config, src: &str) -> Result<String, String> {
    let tmp = format!("refs/sitesync/fetch-{}", crate::git::unique());
    let spec = format!("+{src}:{tmp}");
    repo.need(
        &[
            "fetch",
            "--quiet",
            "--no-tags",
            "--depth=1",
            "--no-write-fetch-head",
            "--",
            &cfg.remote,
            &spec,
        ],
        None,
        &[],
    )
    .map_err(|e| format!("cannot fetch {src} from {}: {e}", cfg.remote))?;
    let peel = format!("{tmp}^{{commit}}");
    let id = repo.need(&["rev-parse", "--verify", "--quiet", &peel], None, &[]);
    let _ = repo.git(&["update-ref", "-d", &tmp], None, &[]);
    let id = String::from_utf8_lossy(&id?).trim().to_string();
    if !hex_id(&id) {
        return Err(format!("git rev-parse gave an unexpected answer for {src}"));
    }
    Ok(id)
}

/// Every file in a commit's tree, with its mode, object, size and path.
pub fn list_tree(repo: &Repo, commit: &str) -> Result<Vec<Entry>, String> {
    let out = repo.need(
        &["ls-tree", "-r", "-l", "-z", "--full-tree", commit],
        None,
        &[],
    )?;
    let mut entries = Vec::new();
    for rec in out.split(|b| *b == 0).filter(|r| !r.is_empty()) {
        let rec = std::str::from_utf8(rec).map_err(|_| "a path on the branch is not UTF-8")?;
        let (meta, path) = rec
            .split_once('\t')
            .ok_or("git ls-tree gave an unexpected line")?;
        let mut parts = meta.split_whitespace();
        let (Some(mode), Some(_kind), Some(sha), Some(size)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err("git ls-tree gave an unexpected line".into());
        };
        if !safe_path(path) {
            return Err(format!(
                "the branch holds a path a site cannot serve: {}",
                path.escape_debug()
            ));
        }
        if !hex_id(sha) {
            return Err("git ls-tree gave an unexpected object id".into());
        }
        entries.push(Entry {
            mode: mode.to_string(),
            sha: sha.to_string(),
            size: size.parse().unwrap_or(0),
            path: path.to_string(),
        });
    }
    Ok(entries)
}

/// The branch's tip and files.
pub fn read(repo: &Repo, cfg: &Config) -> Result<Branch, String> {
    let tip = fetch_tip(repo, cfg)?;
    let entries = match &tip {
        Some(c) => list_tree(repo, c)?,
        None => Vec::new(),
    };
    Ok(Branch { tip, entries })
}

/// Read blobs with one `git cat-file --batch`.
pub fn read_blobs(repo: &Repo, shas: &[&str]) -> Result<Vec<Vec<u8>>, String> {
    if shas.is_empty() {
        return Ok(Vec::new());
    }
    let mut input = Vec::new();
    for s in shas {
        input.extend_from_slice(s.as_bytes());
        input.push(b'\n');
    }
    let out = repo.need(&["cat-file", "--batch"], Some(input), &[])?;
    let mut rest: &[u8] = &out;
    let mut blobs = Vec::with_capacity(shas.len());
    for s in shas {
        let nl = rest
            .iter()
            .position(|b| *b == b'\n')
            .ok_or("git cat-file gave a short answer")?;
        let head =
            std::str::from_utf8(&rest[..nl]).map_err(|_| "git cat-file gave a bad header")?;
        let mut parts = head.split(' ');
        let (Some(id), Some("blob"), Some(size)) = (parts.next(), parts.next(), parts.next())
        else {
            return Err(format!("{s}: not a file on the branch"));
        };
        if id != *s {
            return Err("git cat-file answered for another object".into());
        }
        let size: usize = size.parse().map_err(|_| "git cat-file gave a bad size")?;
        let start = nl + 1;
        if rest.len() < start + size + 1 {
            return Err("git cat-file gave a short answer".into());
        }
        blobs.push(rest[start..start + size].to_vec());
        rest = &rest[start + size + 1..];
    }
    Ok(blobs)
}

fn read_one(repo: &Repo, e: &Entry) -> Result<Vec<u8>, String> {
    if e.size > 4096 {
        return Err(format!("{}: larger than a marker can be", e.path));
    }
    Ok(read_blobs(repo, &[&e.sha])?.remove(0))
}

/// Check a marker's bytes: `sha256:`, 64 lowercase hex digits, a newline.
pub fn parse_marker(path: &str, bytes: &[u8]) -> Result<String, String> {
    let text = std::str::from_utf8(bytes).ok();
    match text.and_then(|t| t.strip_suffix('\n')) {
        Some(d) if valid_digest(d) => Ok(d.to_string()),
        _ => Err(format!(
            "{path} on the branch is not a build digest; sitesync-pages writes this file, so the branch was changed by hand. Remove the file or publish the site again from a plan"
        )),
    }
}

/// A top-level name the root may own.
fn root_name_ok(n: &str) -> bool {
    safe_path(n) && !n.contains('/') && !RESERVED_TOP.contains(&n)
}

/// Check the root's list: one name per line, sorted, no repeats.
pub fn parse_root_list(bytes: &[u8]) -> Result<BTreeSet<String>, String> {
    let bad = || {
        format!(
            "{ROOT_LIST} on the branch is not a list of top-level names; sitesync-pages writes this file, so the branch was changed by hand"
        )
    };
    let text = std::str::from_utf8(bytes).map_err(|_| bad())?;
    if text.is_empty() {
        return Ok(BTreeSet::new());
    }
    let body = text.strip_suffix('\n').ok_or_else(bad)?;
    let names: Vec<&str> = body.split('\n').collect();
    if names.iter().any(|n| !root_name_ok(n)) || names.windows(2).any(|w| w[0] >= w[1]) {
        return Err(bad());
    }
    Ok(names.into_iter().map(str::to_string).collect())
}

fn top(path: &str) -> &str {
    path.split('/').next().unwrap_or(path)
}

/// One site's part of the branch.
pub fn site_state(
    repo: &Repo,
    entries: &[Entry],
    site: &str,
    root: bool,
) -> Result<SiteState, String> {
    let mut st = SiteState::default();
    if root {
        let marker = entries.iter().find(|e| e.path == MARKER);
        let list = entries.iter().find(|e| e.path == ROOT_LIST);
        match (marker, list) {
            (None, None) => return Ok(st),
            (Some(m), Some(l)) => {
                st.marker = Some(parse_marker(MARKER, &read_one(repo, m)?)?);
                st.root_names = parse_root_list(&read_one(repo, l)?)?;
            }
            _ => {
                return Err(format!(
                    "the branch holds one of {MARKER} and {ROOT_LIST} without the other; sitesync-pages writes both, so the branch was changed by hand"
                ));
            }
        }
        for e in entries {
            if st.root_names.contains(top(&e.path)) {
                st.files.push((e.path.clone(), e.clone()));
            }
        }
    } else {
        let prefix = format!("{site}/");
        let marker_path = format!("{site}/{MARKER}");
        for e in entries {
            if e.path == marker_path {
                st.marker = Some(parse_marker(&marker_path, &read_one(repo, e)?)?);
            } else if let Some(rel) = e.path.strip_prefix(&prefix) {
                st.files.push((rel.to_string(), e.clone()));
            }
        }
    }
    Ok(st)
}

/// The digest of `(path, sha256)` pairs, as the core computes a build's.
pub fn digest_of_hashes(mut items: Vec<(String, [u8; 32])>) -> String {
    items.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let mut h = Sha256::new();
    for (p, d) in items {
        h.update(p.as_bytes());
        h.update(b"\0");
        h.update(hex(&d).as_bytes());
        h.update(b"\n");
    }
    format!("sha256:{}", hex(&h.finish()))
}

/// The digest of a site's files on the branch, read from git.
pub fn digest_on_branch(repo: &Repo, files: &[(String, Entry)]) -> Result<String, String> {
    if files.len() > MAX_FILES {
        return Err(format!(
            "the site holds more than {MAX_FILES} files on the branch"
        ));
    }
    let total: u64 = files.iter().map(|(_, e)| e.size).sum();
    if total > MAX_BYTES {
        return Err(format!(
            "the site holds more than {MAX_BYTES} bytes on the branch"
        ));
    }
    for (p, e) in files {
        if e.mode != "100644" && e.mode != "100755" {
            return Err(format!(
                "{}: the branch holds a link or a submodule here (mode {}); a site holds only files",
                p.escape_debug(),
                e.mode
            ));
        }
    }
    // Read the files in batches of at most BATCH_BYTES, so memory grows with
    // one batch, or one file larger than a batch, not with the whole site.
    let mut hashes = Vec::with_capacity(files.len());
    let mut start = 0;
    while start < files.len() {
        let mut end = start + 1;
        let mut size = files[start].1.size;
        while end < files.len() && size + files[end].1.size <= BATCH_BYTES {
            size += files[end].1.size;
            end += 1;
        }
        let batch = &files[start..end];
        let shas: Vec<&str> = batch.iter().map(|(_, e)| e.sha.as_str()).collect();
        for ((p, _), b) in batch.iter().zip(read_blobs(repo, &shas)?) {
            hashes.push((p.clone(), sha256(&b)));
        }
        start = end;
    }
    Ok(digest_of_hashes(hashes))
}

/// What `status` answers: the digest of the site's files, or `None` when
/// the branch or the site's marker is missing.
pub fn status(repo: &Repo, cfg: &Config, site: &str) -> Result<Option<String>, String> {
    let b = read(repo, cfg)?;
    if b.tip.is_none() {
        return Ok(None);
    }
    let st = site_state(repo, &b.entries, site, cfg.is_root(site))?;
    if st.marker.is_none() {
        return Ok(None);
    }
    digest_on_branch(repo, &st.files).map(Some)
}

/// The staged build: each file's path and bytes, read once.
fn read_stage(dir: &Path, digest: &str, root: bool) -> Result<Vec<(String, Vec<u8>)>, String> {
    let build = digest_folder(dir)?;
    let mut files = Vec::with_capacity(build.files.len());
    for rel in &build.files {
        let name = rel.rsplit('/').next().unwrap_or(rel);
        if name == MARKER {
            return Err(format!(
                "{rel}: the build may not hold a file named {MARKER}"
            ));
        }
        if root && RESERVED_TOP.contains(&rel.as_str()) {
            return Err(format!(
                "{rel}: the root site's build may not hold this file; sitesync-pages writes it"
            ));
        }
        if !safe_path(rel) {
            return Err(format!(
                "{}: a path a site cannot serve",
                rel.escape_debug()
            ));
        }
        let bytes = fs::read(dir.join(rel)).map_err(|e| format!("{rel}: {e}"))?;
        files.push((rel.clone(), bytes));
    }
    let got = digest_of_hashes(files.iter().map(|(p, b)| (p.clone(), sha256(b))).collect());
    if got != digest {
        return Err(format!(
            "the staged build is {got}, not the planned {digest}; nothing was published"
        ));
    }
    Ok(files)
}

fn hash_object(repo: &Repo, bytes: Vec<u8>) -> Result<String, String> {
    let out = repo.need(
        &["hash-object", "-w", "--no-filters", "--stdin"],
        Some(bytes),
        &[],
    )?;
    let id = String::from_utf8_lossy(&out).trim().to_string();
    if hex_id(&id) {
        Ok(id)
    } else {
        Err("git hash-object gave an unexpected answer".into())
    }
}

/// What a publish needs from the request.
pub struct Publish<'a> {
    pub site: &'a str,
    pub dir: &'a Path,
    pub digest: &'a str,
    pub from: Option<&'a str>,
}

fn rejected(stderr: &str) -> bool {
    [
        "[rejected]",
        "non-fast-forward",
        "fetch first",
        "stale info",
    ]
    .iter()
    .any(|s| stderr.contains(s))
}

/// Publish a staged build: check `from` against the branch, build the new
/// commit, check its digest, and push without force. A push rejected as
/// not a fast-forward is tried once more on the new tip.
pub fn publish(repo: &Repo, cfg: &Config, p: &Publish) -> Result<(), String> {
    if !valid_digest(p.digest) || p.from.is_some_and(|f| !valid_digest(f)) {
        return Err("the request's digest or from is not a build digest".into());
    }
    let root = cfg.is_root(p.site);
    let staged = read_stage(p.dir, p.digest, root)?;
    for attempt in 0..2 {
        let b = read(repo, cfg)?;
        let commit = build_commit(repo, cfg, p, root, &b, &staged)?;
        let dest = format!("{commit}:refs/heads/{}", cfg.branch);
        let out = repo.git(
            &["push", "--quiet", "--no-verify", "--", &cfg.remote, &dest],
            None,
            &[],
        )?;
        if out.ok {
            return Ok(());
        }
        if attempt == 0 && rejected(&out.stderr) {
            continue;
        }
        return Err(format!(
            "git push to {} failed: {}",
            cfg.remote,
            out.stderr.trim()
        ));
    }
    Err(format!(
        "the branch {} changed twice while publishing; run plan again",
        cfg.branch
    ))
}

fn build_commit(
    repo: &Repo,
    cfg: &Config,
    p: &Publish,
    root: bool,
    b: &Branch,
    staged: &[(String, Vec<u8>)],
) -> Result<String, String> {
    let site = p.site;
    let st = site_state(repo, &b.entries, site, root)?;
    let current = match &st.marker {
        Some(_) => Some(digest_on_branch(repo, &st.files)?),
        None => None,
    };
    if current.as_deref() != p.from {
        return Err(format!(
            "the branch shows {} for {site}, but the plan expected {}; run plan again",
            current.as_deref().unwrap_or("no copy"),
            p.from.unwrap_or("no copy")
        ));
    }
    // Clashes, both ways.
    let new_tops: BTreeSet<String> = staged.iter().map(|(r, _)| top(r).to_string()).collect();
    if root {
        for e in &b.entries {
            let t = top(&e.path);
            if new_tops.contains(t) && !st.root_names.contains(t) {
                return Err(format!(
                    "the root site's build holds {t}, which the branch already holds and the root site did not write"
                ));
            }
        }
    } else {
        if b.entries.iter().any(|e| e.path == site) {
            return Err(format!(
                "the branch holds a file named {site} at its top level, where the site's folder belongs"
            ));
        }
        if let Some(r) = &cfg.root_site {
            let rs = site_state(repo, &b.entries, r, true)?;
            if rs.root_names.contains(site) {
                return Err(format!(
                    "the root site {r} owns the top-level name {site}; rename one of them"
                ));
            }
        }
    }
    if st.marker.is_none() && !st.files.is_empty() {
        return Err(format!(
            "the branch already holds {site}/, and sitesync-pages did not make it; move it away or choose another site name"
        ));
    }
    // The new list of entries.
    let mut lines: Vec<(String, String, String)> = Vec::new();
    for e in &b.entries {
        let drop = if root {
            st.root_names.contains(top(&e.path)) || e.path == MARKER || e.path == ROOT_LIST
        } else {
            e.path.starts_with(&format!("{site}/"))
        };
        if !drop {
            lines.push((e.mode.clone(), e.sha.clone(), e.path.clone()));
        }
    }
    let at = |rel: &str| {
        if root {
            rel.to_string()
        } else {
            format!("{site}/{rel}")
        }
    };
    for (rel, bytes) in staged {
        let sha = hash_object(repo, bytes.clone())?;
        lines.push(("100644".into(), sha, at(rel)));
    }
    let marker = hash_object(repo, format!("{}\n", p.digest).into_bytes())?;
    lines.push(("100644".into(), marker, at(MARKER)));
    if root {
        let mut list = String::new();
        for n in &new_tops {
            list.push_str(n);
            list.push('\n');
        }
        let sha = hash_object(repo, list.into_bytes())?;
        lines.push(("100644".into(), sha, ROOT_LIST.into()));
    }
    if !b.entries.iter().any(|e| e.path == NOJEKYLL) {
        let sha = hash_object(repo, Vec::new())?;
        lines.push(("100644".into(), sha, NOJEKYLL.into()));
    }
    let mut info = Vec::new();
    for (mode, sha, path) in &lines {
        info.extend_from_slice(format!("{mode} {sha}\t{path}").as_bytes());
        info.push(0);
    }
    let index = repo.temp_path("index")?;
    let idx = index.to_string_lossy().into_owned();
    let env = [("GIT_INDEX_FILE", idx.as_str())];
    let tree = repo
        .need(&["update-index", "-z", "--index-info"], Some(info), &env)
        .and_then(|_| repo.need(&["write-tree"], None, &env));
    let _ = fs::remove_file(&index);
    let tree = String::from_utf8_lossy(&tree?).trim().to_string();
    if !hex_id(&tree) {
        return Err("git write-tree gave an unexpected answer".into());
    }
    // Check what will be pushed, read back from git.
    let entries = list_tree(repo, &tree)?;
    let check = site_state(repo, &entries, site, root)?;
    let got = digest_on_branch(repo, &check.files)?;
    if got != p.digest || check.marker.as_deref() != Some(p.digest) {
        return Err(format!(
            "the commit to push holds {got} for {site}, not the planned {}; nothing was published",
            p.digest
        ));
    }
    let msg = format!("Publish {site} {}", p.digest);
    let mut args = vec!["commit-tree", tree.as_str(), "-m", msg.as_str()];
    if let Some(t) = &b.tip {
        args.push("-p");
        args.push(t);
    }
    let who = [
        ("GIT_AUTHOR_NAME", "sitesync-pages"),
        (
            "GIT_AUTHOR_EMAIL",
            "sitesync-pages@users.noreply.github.com",
        ),
        ("GIT_COMMITTER_NAME", "sitesync-pages"),
        (
            "GIT_COMMITTER_EMAIL",
            "sitesync-pages@users.noreply.github.com",
        ),
    ];
    let commit = String::from_utf8_lossy(&repo.need(&args, None, &who)?)
        .trim()
        .to_string();
    if !hex_id(&commit) {
        return Err("git commit-tree gave an unexpected answer".into());
    }
    Ok(commit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_marker_with_a_bad_digest_is_refused() {
        assert!(parse_marker("chat/.sitesync-digest", b"sha256:zz\n").is_err());
        assert!(parse_marker("m", format!("sha256:{}", "a".repeat(64)).as_bytes()).is_err());
        assert!(parse_marker("m", format!("sha256:{}\n", "a".repeat(64)).as_bytes()).is_ok());
    }

    #[test]
    fn a_root_list_with_a_path_or_reserved_name_is_refused() {
        assert!(parse_root_list(b"index.html\nshared\n").is_ok());
        assert!(parse_root_list(b"a/b\n").is_err());
        assert!(parse_root_list(b"..\n").is_err());
        assert!(parse_root_list(b"CNAME\n").is_err());
        assert!(parse_root_list(b"b\na\n").is_err());
        assert!(parse_root_list(b"a").is_err());
    }

    #[test]
    fn only_a_rejected_push_is_tried_again() {
        assert!(rejected(" ! [rejected]        x -> gh-pages (fetch first)"));
        assert!(rejected(
            " ! [rejected]        x -> gh-pages (non-fast-forward)"
        ));
        assert!(!rejected("fatal: Authentication failed"));
        assert!(!rejected(
            " ! [remote rejected] x -> gh-pages (pre-receive hook declined)"
        ));
    }

    #[test]
    fn paths_that_escape_or_hide_are_refused() {
        for bad in [
            "",
            "a//b",
            "../x",
            "a/./b",
            ".git/config",
            "a/.GIT/x",
            "a\nb",
        ] {
            assert!(!safe_path(bad), "{bad:?}");
        }
        assert!(safe_path("chat/data/messages.jsonl"));
    }
}
