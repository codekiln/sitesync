//! Finding an artifact, reading which build it holds, and publishing a build
//! to it.

use crate::config::{
    Config, valid_cursor, valid_path, valid_slug, valid_title, valid_url, valid_version,
};
use crate::results::first_object;
use crate::session::{Flow, Session, call, cut};
use sitesync_sdk::digest::{Sha256, digest_folder, hex};
use sitesync_sdk::json::Value;
use sitesync_sdk::manifest::{Ability, Uses};
use sitesync_sdk::protocol::{Call, obj};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

/// The connector's limits for one `publish_files` call.
pub const MAX_FILES: usize = 256;
pub const MAX_FILE_BYTES: u64 = 32 << 20;
pub const MAX_TOTAL_BYTES: u64 = 64 << 20;
/// The most `list_artifacts` pages a lookup reads.
pub const MAX_LOOKUP_PAGES: usize = 6;
/// The page size of a lookup.
const LOOKUP_LIMIT: i64 = 50;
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

/// Where the slug a request uses came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The copy's record, written by an earlier apply.
    Record,
    /// `SITESYNC_CLAUDE_SLUG`.
    Pinned,
}

/// The slug a request names, from its record or the configuration.
pub fn known_slug(record: Option<&str>, cfg: &Config) -> Result<Option<(String, Source)>, String> {
    match (record, &cfg.slug) {
        (Some(r), Some(p)) if r != p => Err(format!(
            "the record names artifact {r} and SITESYNC_CLAUDE_SLUG names {p}; remove one"
        )),
        (Some(r), _) => Ok(Some((r.to_string(), Source::Record))),
        (None, Some(p)) => Ok(Some((p.clone(), Source::Pinned))),
        (None, None) => Ok(None),
    }
}

/// The slugs of the user's own artifacts titled `title`, read over every
/// page of `list_artifacts`.
pub fn lookup(sess: &mut Session, title: &str) -> Result<Vec<String>, Flow> {
    let mut found = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..MAX_LOOKUP_PAGES {
        let mut args = vec![("query", s(title)), ("limit", Value::Int(LOOKUP_LIMIT))];
        if let Some(c) = &cursor {
            args.push(("cursor", s(c)));
        }
        let c = Call {
            tool: "list_artifacts".into(),
            args: Value::Obj(args.into_iter().map(|(k, v)| (k.to_string(), v)).collect()),
        };
        let out = sess.ask(vec![c])?;
        let (o, _) =
            first_object(&out[0]).map_err(|e| format!("the list_artifacts result: {e}"))?;
        let Some(Value::Arr(list)) = o.get("artifacts") else {
            return Err(Flow::Fail(
                "the list_artifacts result has no artifacts list".into(),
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
                    if !found.contains(slug) {
                        found.push(slug.clone());
                    }
                }
                _ => {
                    return Err(Flow::Fail(
                        "the list_artifacts result names an artifact whose slug is not a slug"
                            .into(),
                    ));
                }
            }
        }
        cursor = match o.get("next_cursor") {
            Some(Value::Str(c)) if c.is_empty() => None,
            Some(Value::Str(c)) if valid_cursor(c) => Some(c.clone()),
            None | Some(Value::Null) => None,
            _ => {
                return Err(Flow::Fail(
                    "the list_artifacts result's next_cursor is not a cursor".into(),
                ));
            }
        };
        if cursor.is_none() {
            return Ok(found);
        }
    }
    Err(Flow::Fail(format!(
        "more than {MAX_LOOKUP_PAGES} pages of artifacts match the title {title:?}; set SITESYNC_CLAUDE_SLUG to the copy's slug"
    )))
}

/// What the artifact shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub slug: String,
    pub digest: String,
    pub url: String,
    pub version: String,
    /// Who it is shared with: `owner`, `users`, `org` or `public`.
    pub read: String,
    pub title: String,
    /// The capabilities the page declares.
    pub capabilities: BTreeMap<String, Value>,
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

/// Read `list_files`: the digest of its files and its version.
pub fn files_digest(out: &str, slug: &str) -> Result<(String, String), String> {
    let (o, _) = first_object(out).map_err(|e| format!("the list_files result: {e}"))?;
    if text(&o, "slug", "list_files")? != slug {
        return Err(format!(
            "the list_files result names another artifact than {slug}; refusing it"
        ));
    }
    let version = text(&o, "version", "list_files")?;
    if !valid_version(version) {
        return Err("the list_files result's version is not a version".into());
    }
    let Some(Value::Arr(files)) = o.get("files") else {
        return Err("the list_files result has no files list".into());
    };
    if files.len() > 10_000 {
        return Err("the list_files result lists more than 10,000 files".into());
    }
    let mut seen = BTreeSet::new();
    let mut items = Vec::new();
    for f in files {
        let Value::Obj(f) = f else {
            return Err("the list_files result holds a file that is not an object".into());
        };
        let path = text(f, "path", "list_files")?;
        if !valid_path(path) {
            return Err(format!(
                "the list_files result lists a path sitesync cannot publish: {}",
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
                    "the list_files result's hash of {path} is malformed"
                ));
            }
        };
        if !seen.insert(path.to_string()) {
            return Err(format!("the list_files result lists {path} twice"));
        }
        items.push((path.to_string(), hash.to_string()));
    }
    Ok((digest_of(items), version.to_string()))
}

/// The calls that read what an artifact shows.
/// With `files`, also `list_files`, for the build digest; a pull needs
/// only the title, the owner and the declaration.
pub fn inspect_calls(slug: &str, files: bool) -> Vec<Call> {
    let mut v = vec![call("get_artifact", [("slug", s(slug))])];
    if files {
        v.push(call("list_files", [("slug", s(slug))]));
    }
    v.push(call("read_declaration", [("slug", s(slug))]));
    v
}

/// Read what an artifact shows, and check that it is this copy: the user's
/// own (`read_declaration` serves only the owner) and titled as configured.
pub fn inspect(sess: &mut Session, slug: &str, cfg: &Config) -> Result<Shown, Flow> {
    inspect_with(sess, slug, cfg, true)
}

/// [`inspect`] without `list_files`: the digest is left empty.
pub fn inspect_owner(sess: &mut Session, slug: &str, cfg: &Config) -> Result<Shown, Flow> {
    inspect_with(sess, slug, cfg, false)
}

fn inspect_with(sess: &mut Session, slug: &str, cfg: &Config, files: bool) -> Result<Shown, Flow> {
    let mut out = sess.ask(inspect_calls(slug, files))?;
    if !files {
        out.insert(1, String::new());
    }
    let (a, _) = first_object(&out[0]).map_err(|e| format!("the get_artifact result: {e}"))?;
    if text(&a, "slug", "get_artifact")? != slug {
        return Err(Flow::Fail(format!(
            "the get_artifact result names another artifact than {slug}; refusing it"
        )));
    }
    let url = text(&a, "url", "get_artifact")?;
    if !valid_url(url) {
        return Err(Flow::Fail(
            "the get_artifact result's url is not a plain https://claude.ai/ address".into(),
        ));
    }
    let version = text(&a, "version", "get_artifact")?;
    let read = text(&a, "read", "get_artifact")?;
    if !["owner", "users", "org", "public"].contains(&read) {
        return Err(Flow::Fail(
            "the get_artifact result's read is not owner, users, org or public".into(),
        ));
    }
    let title = text(&a, "title", "get_artifact")?;
    if !valid_title(title) {
        return Err(Flow::Fail(
            "the get_artifact result's title is malformed".into(),
        ));
    }
    if title != cfg.title {
        return Err(Flow::Fail(format!(
            "artifact {slug} is titled {:?}, not {:?}; it may be another artifact. If it is this copy, set SITESYNC_CLAUDE_TITLE to its title",
            sitesync_sdk::text::printable(title),
            cfg.title
        )));
    }
    let (digest, files_version) = if files {
        files_digest(&out[1], slug)?
    } else {
        (String::new(), version.to_string())
    };
    let (d, _) = first_object(&out[2]).map_err(|e| format!("the read_declaration result: {e}"))?;
    if text(&d, "slug", "read_declaration")? != slug {
        return Err(Flow::Fail(format!(
            "the read_declaration result names another artifact than {slug}; refusing it"
        )));
    }
    let decl_version = text(&d, "version", "read_declaration")?;
    if version != files_version || version != decl_version {
        return Err(Flow::Fail(format!(
            "artifact {slug} changed while it was read (versions {version}, {files_version} and {decl_version}); run the command again"
        )));
    }
    let capabilities = match d.get("capabilities") {
        Some(Value::Obj(c)) => c.clone(),
        _ => {
            return Err(Flow::Fail(
                "the read_declaration result has no capabilities object".into(),
            ));
        }
    };
    Ok(Shown {
        slug: slug.to_string(),
        digest,
        url: url.to_string(),
        version: version.to_string(),
        read: read.to_string(),
        title: title.to_string(),
        capabilities,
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
        "declare the database once with declare_capabilities and the rules in docs/adapters.md: {}",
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
    if build.files.len() > MAX_FILES {
        return Err(format!(
            "the build holds {} files; one publish_files call takes at most {MAX_FILES}",
            build.files.len()
        ));
    }
    let mut total = 0u64;
    let mut files = Vec::new();
    for f in &build.files {
        if !valid_path(f) {
            return Err(format!("the build's path {f:?} cannot be served"));
        }
        let p = root.join(f);
        let len = fs::symlink_metadata(&p)
            .map_err(|e| format!("{f}: {e}"))?
            .len();
        if len > MAX_FILE_BYTES {
            return Err(format!(
                "{f} is over the connector's {MAX_FILE_BYTES} bytes a file"
            ));
        }
        total += len;
        files.push((f.clone(), p.display().to_string()));
    }
    if total > MAX_TOTAL_BYTES {
        return Err(format!(
            "the build is over the connector's {MAX_TOTAL_BYTES} bytes a publish"
        ));
    }
    Ok(Staged { files, title })
}

fn files_value(st: &Staged) -> Value {
    Value::Arr(
        st.files
            .iter()
            .map(|(a, p)| obj([("as", s(a)), ("path", s(p))]))
            .collect(),
    )
}

/// The `publish_files` call that replaces an artifact's files with the
/// build, conditional on the version that was read. It passes the sharing
/// it read as `shared_live`, which the connector requires and which changes
/// nothing.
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
    Call {
        tool: "publish_files".into(),
        args: Value::Obj(args),
    }
}

/// The `publish_files` call that creates the artifact.
pub fn create_call(cfg: &Config, st: &Staged) -> Call {
    call(
        "publish_files",
        [
            ("title", s(&cfg.title)),
            ("icon", s(&cfg.icon)),
            ("files", files_value(st)),
        ],
    )
}

/// What a publish returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Published {
    pub slug: String,
    pub url: String,
    pub version: String,
}

/// Read a `publish_files` result. A republish must name the slug it was
/// given.
pub fn published(out: &str, want: Option<&str>) -> Result<Published, String> {
    let (o, _) = first_object(out).map_err(|e| format!("the publish_files result: {e}"))?;
    let slug = text(&o, "slug", "publish_files")?;
    if !valid_slug(slug) {
        return Err("the publish_files result's slug is not a slug".into());
    }
    if let Some(w) = want
        && slug != w
    {
        return Err(format!(
            "the publish_files result names another artifact than {w}; refusing it"
        ));
    }
    let url = text(&o, "url", "publish_files")?;
    if !valid_url(url) {
        return Err(
            "the publish_files result's url is not a plain https://claude.ai/ address".into(),
        );
    }
    let version = text(&o, "version", "publish_files")?;
    if !valid_version(version) {
        return Err("the publish_files result's version is not a version".into());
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

/// The digest `status` answers: the files' digest when the declaration's
/// ability capabilities match the request, and otherwise a digest that no
/// build has, so `plan` lists a publish that fixes the declaration.
pub fn shown_digest(shown: &Shown, uses: &Uses) -> String {
    if abilities_match(&shown.capabilities, uses) {
        shown.digest.clone()
    } else {
        let mut h = Sha256::new();
        h.update(b"sitesync-claude: the declared capabilities differ from the manifest\n");
        h.update(shown.digest.as_bytes());
        format!("sha256:{}", hex(&h.finish()))
    }
}

/// The `declare_capabilities` call for an artifact at `version`.
pub fn declare_call(slug: &str, version: &str, caps: BTreeMap<String, Value>) -> Call {
    call(
        "declare_capabilities",
        [
            ("slug", s(slug)),
            ("base_version", s(version)),
            ("capabilities", Value::Obj(caps)),
        ],
    )
}

/// Read a `declare_capabilities` result: the artifact's new version.
pub fn declared_version(out: &str) -> Result<String, String> {
    let (o, _) = first_object(out).map_err(|e| format!("the declare_capabilities result: {e}"))?;
    let version = text(&o, "version", "declare_capabilities")?;
    if !valid_version(version) {
        return Err("the declare_capabilities result's version is not a version".into());
    }
    Ok(version.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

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
            slug: SLUG.into(),
            digest: format!("sha256:{}", "a".repeat(64)),
            url: String::new(),
            version: "1".into(),
            read: "owner".into(),
            title: "t".into(),
            capabilities: parsed(r#"{"db":{}}"#),
        };
        assert_eq!(shown_digest(&shown, &uses("{}")), shown.digest);
        let d = shown_digest(&shown, &uses(r#"{"ai":{}}"#));
        assert_ne!(d, shown.digest);
        assert!(sitesync_sdk::protocol::valid_digest(&d));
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
