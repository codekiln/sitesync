//! Finding an artifact, reading which build it holds, and publishing a build
//! to it, through either of Claude Code's tool sets.
//!
//! Every call names an operation and carries the arguments for each tool
//! set the adapter can address: `connector` for the claude-artifacts server,
//! `builtin` for the `Artifact` and `ArtifactData` tools. The first round's
//! results say which set the agent used, and every later round of the
//! request asks only in that set.

use crate::builtin;
use crate::config::{
    Config, valid_artifact_url, valid_cursor, valid_path, valid_slug, valid_title, valid_url,
    valid_version,
};
use crate::host::Build;
use crate::results::{connector_start, first_object};
use crate::session::{Flow, Session, cut};
use sitesync_sdk::digest::{Sha256, digest_folder, hex};
use sitesync_sdk::json::Value;
use sitesync_sdk::manifest::{Ability, Uses};
use sitesync_sdk::protocol::{Call, obj};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

// The artifact host's limits, from the description of Claude Code's
// built-in `Artifact` tool as read on 2026-12-17. They are lower than the
// connector's (256 files and 32 MiB a file in one `publish_files` call),
// so both ways of publishing keep them. The host changes them without
// notice: the per-file limit read 15 MB for binary and 16 MB for text
// files earlier that day.

/// The most files one artifact version holds.
pub const MAX_FILES: usize = 511;
/// The most bytes in one file.
pub const MAX_FILE_BYTES: u64 = 23_000_000;
/// The most bytes one artifact version holds.
pub const MAX_TOTAL_BYTES: u64 = 256_000_000;
/// The most files one publish call sends.
pub const MAX_PUBLISH_FILES: usize = 255;
/// The most bytes one publish call sends.
pub const MAX_PUBLISH_BYTES: u64 = 64_000_000;
/// The file types the artifact host serves. The tool's description says
/// only "standard web media types" and names none; this list holds the
/// common web types, and leaves out `vtt`, which the host refused on
/// 2026-12-17. Lowercase, without the dot, as `describe` reports them.
pub const SERVED_TYPES: [&str; 31] = [
    "avif", "bmp", "css", "csv", "gif", "htm", "html", "ico", "jpeg", "jpg", "js", "json", "m4a",
    "map", "mjs", "mp3", "mp4", "ogg", "otf", "pdf", "png", "svg", "ttf", "txt", "wasm", "wav",
    "webm", "webp", "woff", "woff2", "xml",
];
/// The most `find_artifact` pages a lookup reads.
pub const MAX_LOOKUP_PAGES: usize = 6;
/// The page size of a lookup: the connector filters by title, the built-in
/// list does not.
const LOOKUP_LIMIT: i64 = 50;
const BUILTIN_LOOKUP_LIMIT: i64 = 200;
/// The database collection that holds one document per reader.
pub const READERS: &str = "readers";

fn s(v: &str) -> Value {
    Value::Str(v.to_string())
}

fn text<'a>(o: &'a BTreeMap<String, Value>, k: &str, what: &str) -> Result<&'a str, String> {
    match o.get(k) {
        Some(Value::Str(t)) => Ok(t),
        _ => Err(format!("the {what} result has no {k}")),
    }
}

/// Which of Claude Code's tool sets answered a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Set {
    /// The claude-artifacts MCP server: JSON results.
    Connector,
    /// The built-in `Artifact` and `ArtifactData` tools: text results.
    Builtin,
}

/// The set a saved result comes from: a connector result starts with a JSON
/// object, after the connector's notice if any; anything else is read as a
/// built-in result.
pub fn set_of(out: &str) -> Set {
    if connector_start(out).is_some() {
        Set::Connector
    } else {
        Set::Builtin
    }
}

/// The one set every result of a round comes from, which must be `want`
/// when an earlier round fixed it.
pub fn one_set(outs: &[String], want: Option<Set>) -> Result<Set, Flow> {
    let first = set_of(&outs[0]);
    if outs.iter().any(|o| set_of(o) != first) || want.is_some_and(|w| w != first) {
        return Err(Flow::Fail(
            "the results of one request come from both the claude-artifacts connector and the built-in Artifact tools; carry out the whole order with one tool set and run the command again"
                .into(),
        ));
    }
    Ok(first)
}

/// A call to operation `name` with arguments for each set that has them.
pub fn op(name: &str, connector: Option<Value>, builtin: Option<Value>) -> Call {
    let mut args = BTreeMap::new();
    if let Some(c) = connector {
        args.insert("connector".to_string(), c);
    }
    if let Some(b) = builtin {
        args.insert("builtin".to_string(), b);
    }
    Call {
        tool: name.to_string(),
        args: Value::Obj(args),
    }
}

/// What names the artifact to each tool set: the slug for the connector,
/// the address for the built-in tools.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Target {
    pub slug: Option<String>,
    pub url: Option<String>,
}

impl Target {
    fn connector(&self, extra: Vec<(&str, Value)>) -> Option<Value> {
        let slug = self.slug.as_ref()?;
        let mut v = vec![("slug", s(slug))];
        v.extend(extra);
        Some(Value::Obj(
            v.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
        ))
    }

    fn builtin(&self, action: &str, extra: Vec<(&str, Value)>) -> Option<Value> {
        let url = self.url.as_ref()?;
        let mut v = vec![("action", s(action)), ("url", s(url))];
        v.extend(extra);
        Some(Value::Obj(
            v.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
        ))
    }

    /// The slug or else the address, to name the artifact in a message.
    pub fn name(&self) -> String {
        self.slug
            .clone()
            .or_else(|| self.url.clone())
            .unwrap_or_default()
    }
}

/// The artifact a request names, from its record (`host_id` and
/// `address`) or the configuration. A record's address names the artifact
/// to the built-in tools when it is an artifact address.
pub fn known(record: Option<(&str, &str)>, cfg: &Config) -> Result<Option<Target>, String> {
    match record {
        Some((slug, address)) => {
            if let Some(p) = &cfg.slug
                && p != slug
            {
                return Err(format!(
                    "the record names artifact {slug} and SITESYNC_CLAUDE_SLUG names {p}; remove one"
                ));
            }
            if let Some(u) = &cfg.url
                && u != address
            {
                return Err(format!(
                    "the record names artifact {address} and SITESYNC_CLAUDE_URL names {u}; remove one"
                ));
            }
            Ok(Some(Target {
                slug: Some(slug.to_string()),
                url: valid_artifact_url(address).then(|| address.to_string()),
            }))
        }
        None if cfg.slug.is_none() && cfg.url.is_none() => Ok(None),
        None => Ok(Some(Target {
            slug: cfg.slug.clone(),
            url: cfg.url.clone(),
        })),
    }
}

/// What a lookup found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub set: Set,
    /// The user's own artifacts titled as configured.
    pub matches: Vec<Target>,
    /// Every artifact address the built-in list showed, so a create can
    /// tell its new artifact from one that already existed.
    pub seen: BTreeSet<String>,
}

/// The user's own artifacts titled `title`, read over every page of
/// `find_artifact`.
pub fn lookup(sess: &mut Session, title: &str) -> Result<Found, Flow> {
    let mut set: Option<Set> = None;
    let mut found = Vec::new();
    let mut seen = BTreeSet::new();
    let mut cursor: Option<String> = None;
    for _ in 0..MAX_LOOKUP_PAGES {
        let connector = (set != Some(Set::Builtin)).then(|| {
            let mut a = vec![("query", s(title)), ("limit", Value::Int(LOOKUP_LIMIT))];
            if let Some(c) = &cursor {
                a.push(("cursor", s(c)));
            }
            Value::Obj(a.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
        });
        let builtin = (set != Some(Set::Connector)).then(|| {
            let mut a = vec![
                ("action", s("list")),
                ("limit", Value::Int(BUILTIN_LOOKUP_LIMIT)),
            ];
            if let Some(c) = &cursor {
                a.push(("page_token", s(c)));
            }
            Value::Obj(a.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
        });
        let out = sess.ask(vec![op("find_artifact", connector, builtin)])?;
        let now = one_set(&out, set)?;
        set = Some(now);
        cursor = match now {
            Set::Connector => connector_page(&out[0], title, &mut found)?,
            Set::Builtin => {
                let page = builtin::list_page(&out[0])
                    .map_err(|e| format!("the find_artifact result: {e}"))?;
                for a in page.artifacts {
                    seen.insert(a.url.clone());
                    if a.rel == "mine" && a.title == title {
                        let t = Target {
                            slug: None,
                            url: Some(a.url),
                        };
                        if !found.contains(&t) {
                            found.push(t);
                        }
                    }
                }
                page.next
            }
        };
        if cursor.is_none() {
            return Ok(Found {
                set: now,
                matches: found,
                seen,
            });
        }
    }
    Err(Flow::Fail(format!(
        "more than {MAX_LOOKUP_PAGES} pages of artifacts to look through for the title {title:?}; set SITESYNC_CLAUDE_SLUG or SITESYNC_CLAUDE_URL to the copy's artifact"
    )))
}

/// Read one connector `list_artifacts` page into `found`; the next cursor.
fn connector_page(out: &str, title: &str, found: &mut Vec<Target>) -> Result<Option<String>, Flow> {
    let (o, _) = first_object(out).map_err(|e| format!("the find_artifact result: {e}"))?;
    let Some(Value::Arr(list)) = o.get("artifacts") else {
        return Err(Flow::Fail(
            "the find_artifact result has no artifacts list".into(),
        ));
    };
    for a in list {
        let Value::Obj(a) = a else { continue };
        let mine = a.get("rel") == Some(&s("mine"));
        let deleted = a.get("soft_deleted") == Some(&Value::Bool(true));
        if !mine || deleted || a.get("title") != Some(&s(title)) {
            continue;
        }
        match a.get("slug") {
            Some(Value::Str(slug)) if valid_slug(slug) => {
                let t = Target {
                    slug: Some(slug.clone()),
                    url: None,
                };
                if !found.contains(&t) {
                    found.push(t);
                }
            }
            _ => {
                return Err(Flow::Fail(
                    "the find_artifact result names an artifact whose slug is not a slug".into(),
                ));
            }
        }
    }
    match o.get("next_cursor") {
        Some(Value::Str(c)) if c.is_empty() => Ok(None),
        Some(Value::Str(c)) if valid_cursor(c) => Ok(Some(c.clone())),
        None | Some(Value::Null) => Ok(None),
        _ => Err(Flow::Fail(
            "the find_artifact result's next_cursor is not a cursor".into(),
        )),
    }
}

/// What the artifact shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub set: Set,
    pub slug: String,
    /// The build digest of its files; empty when the read did not ask.
    pub digest: String,
    pub url: String,
    pub version: String,
    /// Who it is shared with: `owner`, `users`, `org` or `public`, as the
    /// connector says; empty with the built-in tools, whose publish never
    /// changes sharing.
    pub read: String,
    pub title: String,
    /// The capabilities the page declares.
    pub capabilities: BTreeMap<String, Value>,
    /// The paths of its files, as the built-in listing shows them.
    pub paths: Vec<String>,
    /// The full SHA-256 of its `index.html`, when the built-in read gave it.
    pub page_sha256: Option<String>,
}

/// The digest of `(path, hex sha256)` pairs, as the core computes a build's.
pub fn digest_of(mut items: Vec<(String, String)>) -> String {
    items.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let mut h = Sha256::new();
    for (p, d) in items {
        h.update(p.as_bytes());
        h.update(b"\0");
        h.update(d.as_bytes());
        h.update(b"\n");
    }
    format!("sha256:{}", hex(&h.finish()))
}

/// The hash a file listed without one counts with.
pub const NO_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

fn hex64(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Read `list_artifact_files`: the digest of its files and its version.
pub fn files_digest(out: &str, slug: &str) -> Result<(String, String), String> {
    let (o, _) = first_object(out).map_err(|e| format!("the list_artifact_files result: {e}"))?;
    if text(&o, "slug", "list_artifact_files")? != slug {
        return Err(format!(
            "the list_artifact_files result names another artifact than {slug}; refusing it"
        ));
    }
    let version = text(&o, "version", "list_artifact_files")?;
    if !valid_version(version) {
        return Err("the list_artifact_files result's version is not a version".into());
    }
    let Some(Value::Arr(files)) = o.get("files") else {
        return Err("the list_artifact_files result has no files list".into());
    };
    if files.len() > 10_000 {
        return Err("the list_artifact_files result lists more than 10,000 files".into());
    }
    let mut seen = BTreeSet::new();
    let mut items = Vec::new();
    for f in files {
        let Value::Obj(f) = f else {
            return Err("the list_artifact_files result holds a file that is not an object".into());
        };
        let path = text(f, "path", "list_artifact_files")?;
        if !valid_path(path) {
            return Err(format!(
                "the list_artifact_files result lists a path sitesync cannot publish: {}",
                sitesync_sdk::text::printable(&cut(path, 200))
            ));
        }
        if f.contains_key("ref") || f.contains_key("of_type") {
            return Err(format!(
                "{path} comes from another artifact or an artifact type; sitesync publishes only an artifact whose files are its own"
            ));
        }
        let hash = match f.get("sha256") {
            None | Some(Value::Null) => NO_HASH,
            Some(Value::Str(h)) if hex64(h) => h.as_str(),
            Some(_) => {
                return Err(format!(
                    "the list_artifact_files result's hash of {path} is malformed"
                ));
            }
        };
        if !seen.insert(path.to_string()) {
            return Err(format!("the list_artifact_files result lists {path} twice"));
        }
        items.push((path.to_string(), hash.to_string()));
    }
    Ok((digest_of(items), version.to_string()))
}

/// The first round of a read: the artifact and its files, which both sets
/// answer.
pub fn first_round(t: &Target) -> Vec<Call> {
    vec![
        op(
            "read_artifact",
            t.connector(vec![]),
            t.builtin("read", vec![]),
        ),
        op(
            "list_artifact_files",
            t.connector(vec![]),
            t.builtin("list", vec![("scope", s("files"))]),
        ),
    ]
}

/// Read what an artifact shows, and check that it is this copy: the user's
/// own and titled as configured. With `digest`, also the build digest of its
/// files.
pub fn inspect(sess: &mut Session, t: &Target, cfg: &Config, digest: bool) -> Result<Shown, Flow> {
    let out = sess.ask(first_round(t))?;
    match one_set(&out, None)? {
        Set::Connector => inspect_connector(sess, t, cfg, &out, None),
        Set::Builtin => inspect_builtin(sess, t, cfg, &out, digest, None),
    }
}

/// What the listing-only `status` read found.
pub enum Light {
    /// The built-in listing shows the build: the answer.
    Shown(Shown),
    /// The listing came back but does not show the build. The full read in
    /// [`inspect_after`] decides, reusing this raw listing from this set.
    Listed(Set, String),
    /// The request lacks what the listing-only read needs; [`inspect`]
    /// decides.
    Skipped,
}

/// A `status` read that leaves the page out of the agent's context: ask
/// only for the files listing, and answer from it when the built-in tool
/// lists exactly `build`'s host form. Needs the record's slug and address,
/// and a build whose page has the configured title.
///
/// Each listed file's 32-digit SHA-256 prefix and size must equal the host
/// form's. Making another file match 128 bits of a known SHA-256 takes
/// about 2^128 tries, so a writer of the artifact cannot make a page that
/// passes for the build.
pub fn listing_shows_build(
    sess: &mut Session,
    t: &Target,
    cfg: &Config,
    build: &Build,
) -> Result<Light, Flow> {
    let (Some(slug), Some(url)) = (t.slug.as_deref(), t.url.as_deref()) else {
        return Ok(Light::Skipped);
    };
    let Some(title) = build.title.as_deref() else {
        return Ok(Light::Skipped);
    };
    if build.hosts.is_empty() {
        return Ok(Light::Skipped);
    }
    if title != cfg.title {
        return Ok(Light::Skipped);
    }
    let out = sess.ask(vec![op(
        "list_artifact_files",
        t.connector(vec![]),
        t.builtin("list", vec![("scope", s("files"))]),
    )])?;
    let set = one_set(&out, None)?;
    if set != Set::Builtin {
        return Ok(Light::Listed(set, out[0].clone()));
    }
    let l = builtin::listing(&out[0], url)
        .map_err(|e| format!("the list_artifact_files result: {e}"))?;
    let same = build.hosts.iter().find(|form| {
        l.files.len() == form.files.len()
            && form.files.iter().all(|h| {
                l.files.iter().any(|f| {
                    f.path == h.path
                        && f.bytes == h.bytes
                        && f.prefix.as_deref().is_some_and(|p| h.sha256.starts_with(p))
                })
            })
    });
    let Some(form) = same else {
        return Ok(Light::Listed(set, out[0].clone()));
    };
    Ok(Light::Shown(Shown {
        set: Set::Builtin,
        slug: slug.to_string(),
        digest: form.digest.clone(),
        url: url.to_string(),
        version: l.version,
        read: String::new(),
        title: title.to_string(),
        capabilities: l.capabilities,
        paths: l.files.into_iter().map(|f| f.path).collect(),
        page_sha256: Some(form.wrapped_page.clone()),
    }))
}

/// The full read after [`listing_shows_build`] got `listing` from `set`:
/// the same checks as [`inspect`], without asking for the listing again.
/// The page and the rest come in one round; every version must equal the
/// listing's.
pub fn inspect_after(
    sess: &mut Session,
    t: &Target,
    cfg: &Config,
    digest: bool,
    set: Set,
    listing: String,
) -> Result<Shown, Flow> {
    match set {
        Set::Connector => {
            let out = sess.ask(vec![
                op("read_artifact", t.connector(vec![]), None),
                op("read_artifact_declaration", t.connector(vec![]), None),
            ])?;
            one_set(&out, Some(Set::Connector))?;
            let [read, decl]: [String; 2] = out.try_into().map_err(|_| {
                Flow::Fail("a round came back with the wrong number of results".into())
            })?;
            inspect_connector(sess, t, cfg, &[read, listing], Some(decl))
        }
        Set::Builtin => {
            let Some(url) = t.url.as_deref() else {
                return Err(Flow::Fail(
                    "the order asked the built-in Artifact tool for an artifact whose address sitesync does not know; set SITESYNC_CLAUDE_URL".into(),
                ));
            };
            let l = builtin::listing(&listing, url)
                .map_err(|e| format!("the list_artifact_files result: {e}"))?;
            let paths: Vec<String> = l.files.iter().map(|f| f.path.clone()).collect();
            let mut calls = vec![op("read_artifact", None, t.builtin("read", vec![]))];
            if digest {
                check_count(url, paths.len())?;
                calls.push(files_call(t, &paths));
            }
            let mut out = sess.ask(calls)?;
            one_set(&out, Some(Set::Builtin))?;
            let files = if digest { out.pop() } else { None };
            let read = out.pop().unwrap_or_default();
            inspect_builtin(sess, t, cfg, &[read, listing], digest, files)
        }
    }
}

fn check_count(url: &str, n: usize) -> Result<(), Flow> {
    if n == 0 || n > MAX_FILES {
        return Err(Flow::Fail(format!(
            "artifact {url} lists {n} files; sitesync reads 1 to {MAX_FILES}"
        )));
    }
    Ok(())
}

/// The built-in read that reports each of `paths`' full SHA-256.
fn files_call(t: &Target, paths: &[String]) -> Call {
    let list = Value::Arr(paths.iter().map(|p| s(p)).collect());
    op(
        "read_artifact_files",
        None,
        t.builtin("read", vec![("paths", list)]),
    )
}

fn inspect_connector(
    sess: &mut Session,
    t: &Target,
    cfg: &Config,
    out: &[String],
    decl: Option<String>,
) -> Result<Shown, Flow> {
    let Some(slug) = t.slug.as_deref() else {
        return Err(Flow::Fail(
            "the order asked the connector for an artifact whose slug sitesync does not know; set SITESYNC_CLAUDE_SLUG".into(),
        ));
    };
    let (a, _) = first_object(&out[0]).map_err(|e| format!("the read_artifact result: {e}"))?;
    if text(&a, "slug", "read_artifact")? != slug {
        return Err(Flow::Fail(format!(
            "the read_artifact result names another artifact than {slug}; refusing it"
        )));
    }
    let url = text(&a, "url", "read_artifact")?;
    if !valid_url(url) {
        return Err(Flow::Fail(
            "the read_artifact result's url is not a plain https://claude.ai/ address".into(),
        ));
    }
    if let Some(u) = &t.url
        && u != url
    {
        return Err(Flow::Fail(format!(
            "artifact {slug} is at {url}, but the record or SITESYNC_CLAUDE_URL names {u}; refusing it"
        )));
    }
    let version = text(&a, "version", "read_artifact")?;
    let read = text(&a, "read", "read_artifact")?;
    if !["owner", "users", "org", "public"].contains(&read) {
        return Err(Flow::Fail(
            "the read_artifact result's read is not owner, users, org or public".into(),
        ));
    }
    let title = text(&a, "title", "read_artifact")?;
    if !valid_title(title) {
        return Err(Flow::Fail(
            "the read_artifact result's title is malformed".into(),
        ));
    }
    check_title(slug, title, cfg)?;
    let (digest, files_version) = files_digest(&out[1], slug)?;
    let out2 = match decl {
        Some(d) => vec![d],
        None => {
            let calls = vec![op("read_artifact_declaration", t.connector(vec![]), None)];
            let o = sess.ask(calls)?;
            one_set(&o, Some(Set::Connector))?;
            o
        }
    };
    let (d, _) =
        first_object(&out2[0]).map_err(|e| format!("the read_artifact_declaration result: {e}"))?;
    if text(&d, "slug", "read_artifact_declaration")? != slug {
        return Err(Flow::Fail(format!(
            "the read_artifact_declaration result names another artifact than {slug}; refusing it"
        )));
    }
    let decl_version = text(&d, "version", "read_artifact_declaration")?;
    if version != files_version || version != decl_version {
        return Err(Flow::Fail(format!(
            "artifact {slug} changed while it was read (versions {version}, {files_version} and {decl_version}); run the command again"
        )));
    }
    let capabilities = match d.get("capabilities") {
        Some(Value::Obj(c)) => c.clone(),
        _ => {
            return Err(Flow::Fail(
                "the read_artifact_declaration result has no capabilities object".into(),
            ));
        }
    };
    Ok(Shown {
        set: Set::Connector,
        slug: slug.to_string(),
        digest,
        url: url.to_string(),
        version: version.to_string(),
        read: read.to_string(),
        title: title.to_string(),
        capabilities,
        paths: Vec::new(),
        page_sha256: None,
    })
}

fn check_title(name: &str, title: &str, cfg: &Config) -> Result<(), Flow> {
    if title != cfg.title {
        return Err(Flow::Fail(format!(
            "artifact {name} is titled {:?}, not {:?}; it may be another artifact. If it is this copy, set SITESYNC_CLAUDE_TITLE to its title",
            sitesync_sdk::text::printable(title),
            cfg.title
        )));
    }
    Ok(())
}

fn inspect_builtin(
    sess: &mut Session,
    t: &Target,
    cfg: &Config,
    out: &[String],
    digest: bool,
    files: Option<String>,
) -> Result<Shown, Flow> {
    let Some(url) = t.url.as_deref() else {
        return Err(Flow::Fail(
            "the order asked the built-in Artifact tool for an artifact whose address sitesync does not know; set SITESYNC_CLAUDE_URL".into(),
        ));
    };
    let p = builtin::page(&out[0]).map_err(|e| format!("the read_artifact result: {e}"))?;
    if let Some(slug) = &t.slug
        && &p.slug != slug
    {
        return Err(Flow::Fail(format!(
            "the artifact at {url} is {}, but the record or SITESYNC_CLAUDE_SLUG names {slug}; refusing it",
            p.slug
        )));
    }
    check_title(url, &p.title, cfg)?;
    let l = builtin::listing(&out[1], url)
        .map_err(|e| format!("the list_artifact_files result: {e}"))?;
    if l.version != p.version {
        return Err(Flow::Fail(format!(
            "artifact {url} changed while it was read (versions {} and {}); run the command again",
            p.version, l.version
        )));
    }
    let paths: Vec<String> = l.files.iter().map(|f| f.path.clone()).collect();
    let mut d = String::new();
    let mut page_sha256 = None;
    if digest {
        check_count(url, paths.len())?;
        let out2 = match files {
            Some(f) => vec![f],
            None => {
                let o = sess.ask(vec![files_call(t, &paths)])?;
                one_set(&o, Some(Set::Builtin))?;
                o
            }
        };
        let h = builtin::hashes(&out2[0], url, &paths)
            .map_err(|e| format!("the read_artifact_files result: {e}"))?;
        if h.version != l.version {
            return Err(Flow::Fail(format!(
                "artifact {url} changed while it was read (versions {} and {}); run the command again",
                l.version, h.version
            )));
        }
        let mut items = Vec::new();
        for f in &l.files {
            let Some((bytes, hash)) = h.files.get(&f.path) else {
                return Err(Flow::Fail(format!(
                    "the read_artifact_files result has no SHA-256 for {}",
                    f.path
                )));
            };
            let Some(prefix) = &f.prefix else {
                return Err(Flow::Fail(format!(
                    "the list_artifact_files result shows no SHA-256 for {}",
                    f.path
                )));
            };
            if !hash.starts_with(prefix.as_str()) || *bytes != f.bytes {
                return Err(Flow::Fail(format!(
                    "the SHA-256 or size that read_artifact_files reports for {} differs from the listing's; refusing both",
                    f.path
                )));
            }
            if f.path == "index.html" {
                page_sha256 = Some(hash.clone());
            }
            items.push((f.path.clone(), hash.clone()));
        }
        d = digest_of(items);
    }
    Ok(Shown {
        set: Set::Builtin,
        slug: p.slug,
        digest: d,
        url: url.to_string(),
        version: p.version,
        read: String::new(),
        title: p.title,
        capabilities: l.capabilities,
        paths,
        page_sha256,
    })
}

/// The database rules of the reader layout: everyone who can view reads,
/// only the owner and editors write the collection, and each reader writes
/// only the document named for them.
pub fn reader_rules() -> Value {
    Value::Arr(vec![
        obj([
            ("path", s(READERS)),
            ("read", s("view")),
            ("write", s("admin")),
        ]),
        obj([
            ("path", s(&format!("{READERS}/{{self}}"))),
            ("read", s("view")),
            ("write", s("interact")),
        ]),
    ])
}

/// Check that a declaration's database rules let each reader write only
/// their own document under `readers/`.
pub fn check_rules(caps: &BTreeMap<String, Value>) -> Result<(), String> {
    let fix = format!(
        "declare the database once, with the rules in docs/adapters.md: {}",
        sitesync_sdk::json::to_string(&reader_rules())
    );
    let Some(Value::Obj(db)) = caps.get("db") else {
        return Err(format!("the artifact declares no database; {fix}"));
    };
    let rules = match db.get("rules") {
        Some(Value::Arr(r)) => r,
        _ => return Err(format!("the artifact's database has no rules; {fix}")),
    };
    let (mut top, mut own) = (false, false);
    for r in rules {
        let Value::Obj(r) = r else {
            return Err("the artifact's database rules are malformed".into());
        };
        let path = match r.get("path") {
            Some(Value::Str(p)) => p.as_str(),
            _ => return Err("a database rule has no path".into()),
        };
        let write = r.get("write");
        let under = path == READERS || path.starts_with(&format!("{READERS}/"));
        if !under {
            continue;
        }
        if path == READERS && matches!(write, Some(Value::Str(w)) if w == "admin" || w == "owner") {
            top = true;
        } else if path == format!("{READERS}/{{self}}") && write == Some(&s("interact")) {
            own = true;
        } else {
            return Err(format!(
                "the database rule for {path:?} would let a reader write another reader's rows; {fix}"
            ));
        }
    }
    if top && own {
        Ok(())
    } else {
        Err(format!(
            "the artifact's database rules do not keep each reader to their own document; {fix}"
        ))
    }
}

/// A staged build, checked against the request's digest and the
/// connector's limits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Staged {
    /// Each file's served path and absolute path.
    pub files: Vec<(String, String)>,
    /// Each file's size, in the order of `files`.
    pub sizes: Vec<u64>,
    /// The `<title>` of the build's `index.html`.
    pub title: String,
}

fn plain_absolute(p: &Path) -> bool {
    p.is_absolute()
        && p.components().all(|c| {
            matches!(
                c,
                std::path::Component::RootDir | std::path::Component::Normal(_)
            )
        })
}

/// Check the staged folder: its digest, `index.html` and its title, and
/// the limits.
pub fn stage(dir: &str, digest: &str) -> Result<Staged, String> {
    let root = Path::new(dir);
    if !plain_absolute(root) {
        return Err("the request's dir is not a plain absolute path".into());
    }
    let build = digest_folder(root)?;
    if build.digest != digest {
        return Err(format!(
            "the staged folder has digest {}, not the request's {digest}; nothing was published",
            build.digest
        ));
    }
    if !build.files.iter().any(|f| f == "index.html") {
        return Err("the build has no index.html, which an artifact needs".into());
    }
    let title = crate::page::title_of_file(&root.join("index.html"))?;
    let n = build.files.len();
    if n > MAX_FILES {
        return Err(format!(
            "the build holds {n} files; an artifact holds at most {MAX_FILES}"
        ));
    }
    let mut total = 0u64;
    let mut files = Vec::new();
    let mut sizes = Vec::new();
    for f in &build.files {
        if !valid_path(f) {
            return Err(format!("the build's path {f:?} cannot be served"));
        }
        let ty = sitesync_sdk::fit::extension(f);
        if !SERVED_TYPES.contains(&ty) {
            return Err(format!("{f} is of a type the artifact host does not serve"));
        }
        let p = root.join(f);
        let len = fs::symlink_metadata(&p)
            .map_err(|e| format!("{f}: {e}"))?
            .len();
        if len > MAX_FILE_BYTES {
            return Err(format!(
                "{f} is over the artifact host's {MAX_FILE_BYTES} bytes a file"
            ));
        }
        total += len;
        files.push((f.clone(), p.display().to_string()));
        sizes.push(len);
    }
    if total > MAX_TOTAL_BYTES {
        return Err(format!(
            "the build is over the artifact host's {MAX_TOTAL_BYTES} bytes a version"
        ));
    }
    Ok(Staged {
        files,
        sizes,
        title,
    })
}

/// Check that the build goes up in one connector `publish_artifact` call,
/// which the connector's replace needs.
pub fn fits_one_call(st: &Staged) -> Result<(), String> {
    let n = st.files.len();
    if n > MAX_PUBLISH_FILES {
        return Err(format!(
            "the build holds {n} files; the connector publishes in one call, which takes at most {MAX_PUBLISH_FILES}"
        ));
    }
    if st.sizes.iter().sum::<u64>() > MAX_PUBLISH_BYTES {
        return Err(format!(
            "the build is over the {MAX_PUBLISH_BYTES} bytes one connector publish call takes"
        ));
    }
    Ok(())
}

fn files_value(st: &Staged) -> Value {
    Value::Arr(
        st.files
            .iter()
            .map(|(a, p)| obj([("as", s(a)), ("path", s(p))]))
            .collect(),
    )
}

/// The connector's `publish_artifact` call that replaces an artifact's
/// files with the build, conditional on the version that was read. It
/// passes the sharing it read as `shared_live`, which the connector
/// requires and which changes nothing.
pub fn republish_call(shown: &Shown, st: &Staged) -> Call {
    let mut args = BTreeMap::new();
    args.insert("slug".to_string(), s(&shown.slug));
    args.insert("base_version".to_string(), s(&shown.version));
    args.insert("mode".to_string(), s("replace"));
    args.insert("files".to_string(), files_value(st));
    if shown.read != "owner" {
        args.insert("shared_live".to_string(), s(&shown.read));
    }
    if shown.read == "public" {
        args.insert("artifact_title".to_string(), s(&shown.title));
    }
    op("publish_artifact", Some(Value::Obj(args)), None)
}

/// The connector's `publish_artifact` call that creates the artifact.
pub fn create_call(cfg: &Config, st: &Staged) -> Call {
    op(
        "publish_artifact",
        Some(obj([
            ("title", s(&cfg.title)),
            ("icon", s(&cfg.icon)),
            ("files", files_value(st)),
        ])),
        None,
    )
}

/// One built-in `publish_artifact` call's page and files.
#[derive(Debug, Clone, PartialEq)]
pub struct Batch {
    /// The absolute path of the build's `index.html`, sent as `file_path`.
    pub page: String,
    /// Served path to absolute path, or `null` to remove the path.
    pub files: Value,
}

/// Split a built-in publish into the calls that send it. Every call sends
/// `index.html` as `file_path`, and each call holds at most
/// `MAX_PUBLISH_FILES` entries, the page included, and `MAX_PUBLISH_BYTES`.
/// The first call sets each path the artifact holds that the build does not
/// to `null`, which removes it; later calls add the rest of the files in
/// order, filling each call before starting the next.
pub fn builtin_batches(st: &Staged, held: &[String]) -> Result<Vec<Batch>, String> {
    let Some(i) = st.files.iter().position(|(a, _)| a == "index.html") else {
        return Err("the build has no index.html, which an artifact needs".into());
    };
    let page = st.files[i].1.clone();
    let page_bytes = st.sizes[i];
    let mut entries: Vec<(String, Value, u64)> = held
        .iter()
        .filter(|p| *p != "index.html" && !st.files.iter().any(|(served, _)| served == *p))
        .map(|p| (p.clone(), Value::Null, 0))
        .collect();
    for (j, (served, path)) in st.files.iter().enumerate() {
        if j != i {
            entries.push((served.clone(), s(path), st.sizes[j]));
        }
    }
    let mut out: Vec<BTreeMap<String, Value>> = vec![BTreeMap::new()];
    let mut bytes = page_bytes;
    for (served, v, len) in entries {
        if page_bytes + len > MAX_PUBLISH_BYTES {
            return Err(format!(
                "{served} and index.html together are over the {MAX_PUBLISH_BYTES} bytes one publish call takes"
            ));
        }
        let cur = out.last().map_or(0, BTreeMap::len);
        if cur + 1 >= MAX_PUBLISH_FILES || bytes + len > MAX_PUBLISH_BYTES {
            out.push(BTreeMap::new());
            bytes = page_bytes;
        }
        bytes += len;
        if let Some(b) = out.last_mut() {
            b.insert(served, v);
        }
    }
    Ok(out
        .into_iter()
        .map(|files| Batch {
            page: page.clone(),
            files: Value::Obj(files),
        })
        .collect())
}

/// The built-in `Artifact` `publish` of one batch over the artifact at
/// `url`, declaring `caps` in the same call. It names no sharing, so
/// sharing stays as it is.
pub fn builtin_republish_call(url: &str, b: &Batch, caps: BTreeMap<String, Value>) -> Call {
    op(
        "publish_artifact",
        None,
        Some(obj([
            ("action", s("publish")),
            ("url", s(url)),
            ("file_path", s(&b.page)),
            ("files", b.files.clone()),
            ("capabilities", Value::Obj(caps)),
        ])),
    )
}

/// The built-in `Artifact` `publish` that creates the artifact with the
/// first batch.
pub fn builtin_create_call(cfg: &Config, b: &Batch, caps: BTreeMap<String, Value>) -> Call {
    op(
        "publish_artifact",
        None,
        Some(obj([
            ("action", s("publish")),
            ("title", s(&cfg.title)),
            ("icon", s(&cfg.icon)),
            ("file_path", s(&b.page)),
            ("files", b.files.clone()),
            ("capabilities", Value::Obj(caps)),
        ])),
    )
}

/// The address a built-in create made: the one artifact address its result
/// holds, which no earlier list showed.
pub fn created_address(out: &str, seen: &BTreeSet<String>) -> Result<String, String> {
    let all = builtin::addresses(out);
    let all: Vec<&String> = all.iter().collect();
    match all.as_slice() {
        [one] if valid_artifact_url(one) && !seen.contains(*one) => Ok((*one).clone()),
        [one] if seen.contains(*one) => Err(format!(
            "the publish result names {one}, an artifact that existed before the publish; refusing it"
        )),
        [] => Err("the publish result names no artifact address".into()),
        _ => Err(format!(
            "the publish result names {} artifact addresses, not one",
            all.len()
        )),
    }
}

/// Check a built-in republish's result: any artifact address it names must
/// be the one published to.
pub fn check_republished(out: &str, url: &str) -> Result<(), String> {
    match builtin::addresses(out).into_iter().find(|a| a != url) {
        Some(a) => Err(format!(
            "the publish result names {a}, not {url}; refusing it"
        )),
        None => Ok(()),
    }
}

/// Read the artifact again after a built-in publish, and check that it
/// shows the build: this copy, a version other than `before`'s, the
/// request's digest and the declaration the publish asked for.
pub fn confirm(
    sess: &mut Session,
    t: &Target,
    cfg: &Config,
    before: Option<&Shown>,
    build: &Build,
    caps: &BTreeMap<String, Value>,
) -> Result<Shown, Flow> {
    let c = inspect(sess, t, cfg, true)?;
    if c.set != Set::Builtin {
        return Err(Flow::Fail(
            "the read after a built-in publish came from the connector; carry out the whole order with one tool set"
                .into(),
        ));
    }
    if let Some(b) = before
        && c.version == b.version
    {
        return Err(Flow::Fail(format!(
            "after the publish, artifact {} still shows version {}, so the publish did not take effect. The built-in Artifact tool publishes only over a version the same agent session has read; run apply again and carry out its orders in one agent session",
            c.url, c.version
        )));
    }
    if files_digest_as_build(&c, Some(build)) != build.digest {
        return Err(Flow::Fail(format!(
            "after the publish, artifact {} shows digest {}, which is neither the build's {} nor its host form's {} (the build's index.html inside the newest skeleton the built-in Artifact tool is known to wrap pages in). Its index.html has SHA-256 {}; the build page in the newest skeleton has {}. If the tool now wraps pages differently, add its skeleton to WRAPPERS in crates/sitesync-claude/src/host.rs",
            c.url,
            c.digest,
            build.digest,
            build.newest().map_or("none", |h| h.digest.as_str()),
            c.page_sha256.as_deref().unwrap_or("unknown"),
            build.newest().map_or("none", |h| h.wrapped_page.as_str()),
        )));
    }
    if &c.capabilities != caps {
        return Err(Flow::Fail(format!(
            "after the publish, artifact {} declares other capabilities than the publish asked for",
            c.url
        )));
    }
    Ok(c)
}

/// What a connector publish returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Published {
    pub slug: String,
    pub url: String,
    pub version: String,
}

/// Read a connector `publish_files` result. A republish must name the slug
/// it was given.
pub fn published(out: &str, want: Option<&str>) -> Result<Published, String> {
    let (o, _) = first_object(out).map_err(|e| format!("the publish_artifact result: {e}"))?;
    let slug = text(&o, "slug", "publish_artifact")?;
    if !valid_slug(slug) {
        return Err("the publish_artifact result's slug is not a slug".into());
    }
    if let Some(w) = want
        && slug != w
    {
        return Err(format!(
            "the publish_artifact result names another artifact than {w}; refusing it"
        ));
    }
    let url = text(&o, "url", "publish_artifact")?;
    if !valid_url(url) {
        return Err(
            "the publish_artifact result's url is not a plain https://claude.ai/ address".into(),
        );
    }
    let version = text(&o, "version", "publish_artifact")?;
    if !valid_version(version) {
        return Err("the publish_artifact result's version is not a version".into());
    }
    Ok(Published {
        slug: slug.to_string(),
        url: url.to_string(),
        version: version.to_string(),
    })
}

/// The artifact capability each ability needs. The manifest owns these six:
/// a declaration holds exactly the ones the request's abilities map to.
pub const ABILITY_CAPS: [(Ability, &str); 6] = [
    (Ability::Ai, "sample"),
    (Ability::Presence, "room"),
    (Ability::Speech, "tts"),
    (Ability::Dictation, "dictation"),
    (Ability::Upload, "assets"),
    (Ability::Connectors, "mcp"),
];

/// The ability capabilities a request maps to. Each is declared with the
/// platform's defaults, so uploads stay with Editors and room topics stay
/// closed; `mcp` names exactly the servers and tools of the request.
pub fn ability_caps(uses: &Uses) -> BTreeMap<String, Value> {
    let mut caps = BTreeMap::new();
    for (a, cap) in ABILITY_CAPS {
        if !uses.abilities().contains(&a) {
            continue;
        }
        let v = if a == Ability::Connectors {
            let servers = uses
                .servers()
                .iter()
                .map(|(server, tools)| {
                    obj([
                        ("server", s(server)),
                        ("tools", Value::Arr(tools.iter().map(|t| s(t)).collect())),
                    ])
                })
                .collect();
            obj([("servers", Value::Arr(servers))])
        } else {
            Value::Obj(BTreeMap::new())
        };
        caps.insert(cap.to_string(), v);
    }
    caps
}

/// Whether a declaration's six ability capabilities are exactly the ones
/// the request maps to.
pub fn abilities_match(caps: &BTreeMap<String, Value>, uses: &Uses) -> bool {
    let want = ability_caps(uses);
    ABILITY_CAPS
        .iter()
        .all(|(_, cap)| caps.get(*cap) == want.get(*cap))
}

/// The declaration a publish asks for: every capability the page declares
/// that is not one of the six ability capabilities, unchanged; the six as
/// the request maps them; and the reader layout's database when the page
/// declares none.
pub fn wanted_caps(
    existing: Option<&BTreeMap<String, Value>>,
    uses: &Uses,
) -> BTreeMap<String, Value> {
    let mut caps: BTreeMap<String, Value> = existing
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|(k, _)| !ABILITY_CAPS.iter().any(|(_, c)| c == k))
        .collect();
    caps.extend(ability_caps(uses));
    if !caps.contains_key("db") {
        caps.insert("db".to_string(), obj([("rules", reader_rules())]));
        caps.entry("user".to_string())
            .or_insert_with(|| Value::Obj(BTreeMap::new()));
    }
    caps
}

/// Whether a publish must declare: the page declares no database, or its
/// ability capabilities differ from the request's.
pub fn needs_declare(existing: Option<&BTreeMap<String, Value>>, uses: &Uses) -> bool {
    match existing {
        None => true,
        Some(c) => !c.contains_key("db") || !abilities_match(c, uses),
    }
}

/// The build digest the artifact's files stand for: `build`'s digest when,
/// read with the built-in tools, they are exactly one of `build`'s host
/// forms, and
/// otherwise their own digest. The connector stores pages as sent, so its
/// files always count as their own.
pub fn files_digest_as_build(shown: &Shown, build: Option<&Build>) -> String {
    match build {
        Some(b) if shown.set == Set::Builtin && b.host_with(&shown.digest).is_some() => {
            b.digest.clone()
        }
        _ => shown.digest.clone(),
    }
}

/// The digest `status` answers, and a publish compares with `from` and its
/// `digest`: [`files_digest_as_build`] when the declaration's ability
/// capabilities match the request, and otherwise a digest that no build
/// has, so `plan` lists a publish that fixes the declaration.
pub fn shown_digest(shown: &Shown, uses: &Uses, build: Option<&Build>) -> String {
    let files = files_digest_as_build(shown, build);
    if abilities_match(&shown.capabilities, uses) {
        files
    } else {
        let mut h = Sha256::new();
        h.update(b"sitesync-claude: the declared capabilities differ from the manifest\n");
        h.update(files.as_bytes());
        format!("sha256:{}", hex(&h.finish()))
    }
}

/// The `declare_artifact_capabilities` call for an artifact at `version`,
/// which only the connector has.
pub fn declare_call(slug: &str, version: &str, caps: BTreeMap<String, Value>) -> Call {
    op(
        "declare_artifact_capabilities",
        Some(obj([
            ("slug", s(slug)),
            ("base_version", s(version)),
            ("capabilities", Value::Obj(caps)),
        ])),
        None,
    )
}

/// Read a `declare_artifact_capabilities` result: the artifact's new version.
pub fn declared_version(out: &str) -> Result<String, String> {
    let (o, _) =
        first_object(out).map_err(|e| format!("the declare_artifact_capabilities result: {e}"))?;
    let version = text(&o, "version", "declare_artifact_capabilities")?;
    if !valid_version(version) {
        return Err("the declare_artifact_capabilities result's version is not a version".into());
    }
    Ok(version.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::HostForm;

    const SLUG: &str = "7d3e9a10-5b2c-4f6e-8a1d-0c9b8e7f6a5c";

    #[test]
    fn the_digest_of_listed_files_is_the_build_digest() {
        let dir = std::env::temp_dir().join(format!("claude-digest-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("shared")).unwrap();
        fs::write(dir.join("index.html"), "<p>hi</p>").unwrap();
        fs::write(dir.join("shared/site.css"), "p{}").unwrap();
        let build = digest_folder(&dir).unwrap();
        let h = |b: &[u8]| hex(&sitesync_sdk::digest::sha256(b));
        let listed = format!(
            r#"{{"files":[{{"path":"shared/site.css","sha256":"{}"}},{{"path":"index.html","size":9,"sha256":"{}"}}],"slug":"{SLUG}","version":"1-a"}}"#,
            h(b"p{}"),
            h(b"<p>hi</p>")
        );
        let (d, v) = files_digest(&listed, SLUG).unwrap();
        assert_eq!(d, build.digest);
        assert_eq!(v, "1-a");
        let _ = fs::remove_dir_all(&dir);
    }

    /// A build folder holding `index.html` and `n - 1` other files named by
    /// `other`, and its digest.
    fn staged_build(
        name: &str,
        n: usize,
        other: impl Fn(usize) -> String,
    ) -> (std::path::PathBuf, String) {
        let dir = std::env::temp_dir().join(format!("claude-stage-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("index.html"), "<title>T</title><p>hi</p>").unwrap();
        for i in 1..n {
            fs::write(dir.join(other(i)), format!("{i}")).unwrap();
        }
        let d = digest_folder(&dir).unwrap().digest;
        (dir, d)
    }

    #[test]
    fn a_build_over_the_artifacts_511_files_is_refused() {
        let (dir, d) = staged_build("512", 512, |i| format!("f{i}.json"));
        let e = stage(dir.to_str().unwrap(), &d).unwrap_err();
        assert!(e.contains("512 files") && e.contains("511"), "{e}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_of_a_type_the_host_does_not_serve_is_refused() {
        let (dir, d) = staged_build("vtt", 2, |_| "captions.vtt".into());
        let e = stage(dir.to_str().unwrap(), &d).unwrap_err();
        assert!(
            e.contains("captions.vtt") && e.contains("does not serve"),
            "{e}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_build_within_the_limits_is_staged() {
        let (dir, d) = staged_build("ok", 3, |i| format!("f{i}.css"));
        let st = stage(dir.to_str().unwrap(), &d).unwrap();
        assert_eq!(st.files.len(), 3);
        let _ = fs::remove_dir_all(&dir);
    }

    fn staged(n: usize, size: u64) -> Staged {
        let mut files = vec![("index.html".to_string(), "/b/index.html".to_string())];
        for i in 1..n {
            files.push((format!("f{i:03}.json"), format!("/b/f{i:03}.json")));
        }
        Staged {
            sizes: vec![size; files.len()],
            files,
            title: "T".into(),
        }
    }

    fn lens(b: &[Batch]) -> Vec<usize> {
        b.iter()
            .map(|b| match &b.files {
                Value::Obj(m) => m.len(),
                _ => panic!("files is not an object"),
            })
            .collect()
    }

    #[test]
    fn a_build_of_255_files_is_one_call() {
        assert_eq!(
            lens(&builtin_batches(&staged(255, 10), &[]).unwrap()),
            [254]
        );
    }

    #[test]
    fn a_build_of_400_files_is_two_calls_each_with_the_page() {
        let b = builtin_batches(&staged(400, 10), &[]).unwrap();
        assert_eq!(lens(&b), [254, 145]);
        assert!(b.iter().all(|b| b.page == "/b/index.html"));
    }

    #[test]
    fn removed_paths_go_in_the_first_call_and_count_toward_its_files() {
        let held = vec![
            "index.html".to_string(),
            "old.js".to_string(),
            "f001.json".to_string(),
        ];
        let b = builtin_batches(&staged(255, 10), &held).unwrap();
        assert_eq!(lens(&b), [254, 1]);
        match &b[0].files {
            Value::Obj(m) => assert_eq!(m.get("old.js"), Some(&Value::Null)),
            _ => panic!("files is not an object"),
        }
    }

    #[test]
    fn a_build_over_the_bytes_of_one_call_is_split_by_size() {
        // Each file 20 MB: the page and two others fill 60 of the 64 MB.
        let b = builtin_batches(&staged(6, 20_000_000), &[]).unwrap();
        assert_eq!(lens(&b), [2, 2, 1]);
    }

    #[test]
    fn served_types_are_lowercase_unique_and_without_dots() {
        let mut seen = BTreeSet::new();
        for t in SERVED_TYPES {
            assert!(!t.contains('.') && t.to_lowercase() == t, "{t}");
            assert!(seen.insert(t), "{t} twice");
        }
    }

    #[test]
    fn a_list_claiming_another_slug_is_refused() {
        let other = r#"{"files":[],"slug":"11111111-2222-3333-4444-555555555555","version":"1"}"#;
        assert!(
            files_digest(other, SLUG)
                .unwrap_err()
                .contains("another artifact")
        );
    }

    #[test]
    fn a_file_from_another_artifact_is_refused() {
        let t =
            format!(r#"{{"files":[{{"path":"lib.js","ref":"x"}}],"slug":"{SLUG}","version":"1"}}"#);
        assert!(
            files_digest(&t, SLUG)
                .unwrap_err()
                .contains("another artifact")
        );
    }

    #[test]
    fn a_file_without_a_hash_counts_with_zeros() {
        let t = format!(r#"{{"files":[{{"path":"index.html"}}],"slug":"{SLUG}","version":"1"}}"#);
        let (d, _) = files_digest(&t, SLUG).unwrap();
        assert_eq!(d, digest_of(vec![("index.html".into(), NO_HASH.into())]));
    }

    #[test]
    fn a_path_listed_twice_or_escaping_is_refused() {
        let h = "a".repeat(64);
        let twice = format!(
            r#"{{"files":[{{"path":"a","sha256":"{h}"}},{{"path":"a","sha256":"{h}"}}],"slug":"{SLUG}","version":"1"}}"#
        );
        assert!(files_digest(&twice, SLUG).unwrap_err().contains("twice"));
        let up = format!(
            r#"{{"files":[{{"path":"../a","sha256":"{h}"}}],"slug":"{SLUG}","version":"1"}}"#
        );
        assert!(files_digest(&up, SLUG).is_err());
    }

    fn caps(rules: &str) -> BTreeMap<String, Value> {
        let v = sitesync_sdk::json::parse(
            &format!(r#"{{"db":{{"rules":{rules}}}}}"#),
            sitesync_sdk::json::LIMITS,
        )
        .unwrap();
        let Value::Obj(o) = v else { panic!() };
        o
    }

    #[test]
    fn the_reader_rules_pass_the_check() {
        let Value::Obj(c) = obj([("db", obj([("rules", reader_rules())]))]) else {
            panic!()
        };
        check_rules(&c).unwrap();
    }

    #[test]
    fn a_rule_that_lets_a_reader_write_another_readers_document_is_refused() {
        let r = r#"[{"path":"readers","read":"view","write":"admin"},{"path":"readers/{self}","write":"interact"},{"path":"readers/{id}","write":"interact"}]"#;
        assert!(
            check_rules(&caps(r))
                .unwrap_err()
                .contains("another reader")
        );
        let open = r#"[{"path":"readers","read":"view","write":"interact"},{"path":"readers/{self}","write":"interact"}]"#;
        assert!(check_rules(&caps(open)).is_err());
        assert!(
            check_rules(&BTreeMap::new())
                .unwrap_err()
                .contains("no database")
        );
    }

    fn uses(v: &str) -> Uses {
        Uses::from_value(&sitesync_sdk::json::parse(v, sitesync_sdk::json::LIMITS).unwrap())
            .unwrap()
    }

    fn parsed(v: &str) -> BTreeMap<String, Value> {
        let Value::Obj(o) = sitesync_sdk::json::parse(v, sitesync_sdk::json::LIMITS).unwrap()
        else {
            panic!()
        };
        o
    }

    #[test]
    fn a_removed_feature_revokes_its_capability_and_keeps_the_others() {
        let c = parsed(r#"{"db":{"rules":[]},"ui":{},"sample":{}}"#);
        let w = wanted_caps(Some(&c), &uses("{}"));
        assert_eq!(w.keys().collect::<Vec<_>>(), ["db", "ui"]);
        assert!(needs_declare(Some(&c), &uses("{}")));
    }

    #[test]
    fn connectors_are_declared_exactly() {
        let c = parsed(
            r#"{"db":{"rules":[]},"mcp":{"servers":[{"server":"Calendar","tools":["create_event","list_events"]}]}}"#,
        );
        let u =
            uses(r#"{"connectors":{"servers":[{"server":"Calendar","tools":["list_events"]}]}}"#);
        let w = wanted_caps(Some(&c), &u);
        assert_eq!(
            sitesync_sdk::json::to_string(&w["mcp"]),
            r#"{"servers":[{"server":"Calendar","tools":["list_events"]}]}"#
        );
    }

    #[test]
    fn uploads_and_presence_get_no_wider_grant_than_the_defaults() {
        let w = wanted_caps(None, &uses(r#"{"upload":{},"presence":{}}"#));
        assert_eq!(w["assets"], Value::Obj(BTreeMap::new()));
        assert_eq!(w["room"], Value::Obj(BTreeMap::new()));
    }

    #[test]
    fn a_request_with_only_ai_maps_to_sample() {
        let w = ability_caps(&uses(r#"{"ai":{}}"#));
        assert_eq!(w.keys().collect::<Vec<_>>(), ["sample"]);
    }

    #[test]
    fn a_declaration_that_differs_gives_a_digest_no_build_has() {
        let shown = Shown {
            set: Set::Connector,
            paths: Vec::new(),
            slug: SLUG.into(),
            digest: format!("sha256:{}", "a".repeat(64)),
            url: String::new(),
            version: "1".into(),
            read: "owner".into(),
            title: "t".into(),
            capabilities: parsed(r#"{"db":{}}"#),
            page_sha256: None,
        };
        assert_eq!(shown_digest(&shown, &uses("{}"), None), shown.digest);
        let d = shown_digest(&shown, &uses(r#"{"ai":{}}"#), None);
        assert_ne!(d, shown.digest);
        assert!(sitesync_sdk::protocol::valid_digest(&d));
    }

    fn wrapped(set: Set, files: &str) -> (Shown, Build) {
        let build = Build {
            digest: format!("sha256:{}", "b".repeat(64)),
            hosts: ['c', 'e']
                .iter()
                .map(|c| HostForm {
                    digest: format!("sha256:{}", c.to_string().repeat(64)),
                    wrapped_page: String::new(),
                    files: Vec::new(),
                })
                .collect(),
            title: None,
        };
        let shown = Shown {
            set,
            paths: Vec::new(),
            slug: SLUG.into(),
            digest: files.to_string(),
            url: String::new(),
            version: "1".into(),
            read: String::new(),
            title: "t".into(),
            capabilities: parsed(r#"{"db":{}}"#),
            page_sha256: None,
        };
        (shown, build)
    }

    #[test]
    fn built_in_files_in_the_builds_host_form_show_the_builds_digest() {
        let host = format!("sha256:{}", "c".repeat(64));
        let (shown, build) = wrapped(Set::Builtin, &host);
        assert_eq!(
            shown_digest(&shown, &uses("{}"), Some(&build)),
            build.digest
        );
        // No build in the request: the files count as their own.
        assert_eq!(shown_digest(&shown, &uses("{}"), None), host);
    }

    #[test]
    fn built_in_files_in_an_older_host_form_show_the_builds_digest() {
        let older = format!("sha256:{}", "e".repeat(64));
        let (shown, build) = wrapped(Set::Builtin, &older);
        assert_eq!(
            shown_digest(&shown, &uses("{}"), Some(&build)),
            build.digest
        );
    }

    #[test]
    fn a_wrapped_build_with_a_stale_declaration_maps_before_the_capability_check() {
        let host = format!("sha256:{}", "c".repeat(64));
        let (shown, build) = wrapped(Set::Builtin, &host);
        let mut b = shown.clone();
        b.digest = build.digest.clone();
        // The same answer as for the unwrapped build with the same
        // declaration, so plan's from and publish's check agree.
        assert_eq!(
            shown_digest(&shown, &uses(r#"{"ai":{}}"#), Some(&build)),
            shown_digest(&b, &uses(r#"{"ai":{}}"#), None)
        );
        assert_ne!(
            shown_digest(&shown, &uses(r#"{"ai":{}}"#), Some(&build)),
            build.digest
        );
    }

    #[test]
    fn connector_files_in_the_host_form_count_as_their_own() {
        let host = format!("sha256:{}", "c".repeat(64));
        let (shown, build) = wrapped(Set::Connector, &host);
        assert_eq!(shown_digest(&shown, &uses("{}"), Some(&build)), host);
    }

    #[test]
    fn files_that_are_neither_the_build_nor_its_host_form_count_as_their_own() {
        let other = format!("sha256:{}", "d".repeat(64));
        let (shown, build) = wrapped(Set::Builtin, &other);
        assert_eq!(shown_digest(&shown, &uses("{}"), Some(&build)), other);
        let none = Build {
            hosts: Vec::new(),
            ..build
        };
        assert_eq!(shown_digest(&shown, &uses("{}"), Some(&none)), other);
    }

    #[test]
    fn a_publish_result_naming_another_slug_is_refused() {
        let r = r#"{"slug":"11111111-2222-3333-4444-555555555555","url":"https://claude.ai/artifact/X","version":"2"}"#;
        assert!(
            published(r, Some(SLUG))
                .unwrap_err()
                .contains("another artifact")
        );
        assert!(published(r, None).is_ok());
    }

    #[test]
    fn a_publish_result_with_a_link_elsewhere_is_refused() {
        let r = format!(r#"{{"slug":"{SLUG}","url":"https://example.test/a","version":"2"}}"#);
        assert!(published(&r, Some(SLUG)).is_err());
    }
}
