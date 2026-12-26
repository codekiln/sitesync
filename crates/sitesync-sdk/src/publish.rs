//! `plan` and `apply`: which copies are out of date, and publishing them.
//!
//! `plan` asks each copy's adapter for `status`, compares the live digest
//! with the digest of the copy's build folder `<site>/dist/<copy>/` and with
//! the copy's record, and writes a plan file. `apply` carries a plan out: it
//! refuses a plan that no longer matches the checkout, publishes exactly the
//! bytes that were planned, and writes a copy's record only after the host
//! shows the planned digest.

use crate::agent::{Ctx, Loaded, Pending, Round, Stop, state_sub};
use crate::digest::{Build, digest_folder, hex, sha256};
use crate::git::Git;
use crate::json::{self, Value};
use crate::manifest::{Access, Entry, Reach};
use crate::merge::Row;
use crate::protocol::{Answer, Describe, Live, obj, valid_digest};
use crate::record::{self, Record, valid_commit};
use crate::site::{Site, quoted};
use std::fs;
use std::path::{Path, PathBuf};

/// A request with the keys every request but `describe` carries.
pub fn request(op: &str, site: &Site, copy: &str, record: Option<&Record>) -> Value {
    obj([
        ("v", Value::Int(1)),
        ("op", Value::Str(op.into())),
        ("site", Value::Str(site.manifest.site.clone())),
        ("copy", Value::Str(copy.into())),
        ("record", record.map_or(Value::Null, Record::to_value)),
    ])
}

/// A `status` or `publish` request for a copy. An adapter whose `describe`
/// lists `abilities` also gets the abilities the copy uses, `{}` when none;
/// an adapter that predates abilities gets the request without the key.
pub fn copy_request(
    ctx: &mut Ctx,
    op: &str,
    copy: &str,
    record: Option<&Record>,
) -> Result<Value, String> {
    let site = ctx.site;
    let d = ctx.describe(copy)?;
    let mut r = request(op, site, copy, record);
    if d.abilities.is_some()
        && let Value::Obj(o) = &mut r
    {
        o.insert("abilities".into(), site.manifest.uses(copy).to_value());
    }
    Ok(r)
}

/// A `status` request for `copy`. To an adapter whose `describe` says
/// `status_build`, it also carries the build the answer is compared with:
/// `dir`, an absolute path to the folder that holds it, and `digest`.
pub fn status_request(
    ctx: &mut Ctx,
    copy: &str,
    record: Option<&Record>,
    dir: &Path,
    digest: &str,
) -> Result<Value, String> {
    let mut r = copy_request(ctx, "status", copy, record)?;
    if ctx.describe(copy)?.status_build
        && let Value::Obj(o) = &mut r
    {
        o.insert("dir".into(), Value::Str(dir.display().to_string()));
        o.insert("digest".into(), Value::Str(digest.to_string()));
    }
    Ok(r)
}

/// The absolute path of a copy's build folder, sent in `status` to an
/// adapter that asks for the build.
fn build_dir(site: &Site, copy: &str) -> Result<PathBuf, String> {
    let dir = dist_dir(site).join(copy);
    fs::canonicalize(&dir).map_err(|e| format!("the build of {copy}: {}: {e}", dir.display()))
}

/// Every feature the manifest gives `copy` as `use` whose ability the
/// copy's adapter does not list.
pub fn feature_problems(site: &Site, copy: &str, d: &Describe) -> Vec<String> {
    let mut problems = Vec::new();
    for (name, f) in &site.manifest.features {
        if f.on().get(copy) != Some(&Entry::Use) || d.serves(f.ability()) {
            continue;
        }
        let served = match &d.abilities {
            Some(l) if !l.is_empty() => l.iter().map(|a| a.name()).collect::<Vec<_>>().join(", "),
            _ => "none".to_string(),
        };
        problems.push(format!(
            "{name}: the manifest gives {copy} use of {}, but its adapter serves {served}",
            f.ability().name()
        ));
    }
    problems
}

/// Every collection with an `image` field on which the manifest gives
/// `copy` write access, when the copy's adapter does not say `files`: a
/// pull through that adapter could bring rows naming files it cannot send.
pub fn image_problems(site: &Site, copy: &str, d: &Describe) -> Vec<String> {
    if d.files {
        return Vec::new();
    }
    let mut problems = Vec::new();
    for (name, col) in &site.manifest.collections {
        if col.on.get(copy) != Some(&Access::Write) {
            continue;
        }
        if let Some((field, _)) = col.fields.iter().find(|(_, f)| f.ty.is_upload()) {
            let what = if f_is_image(col, field) {
                "image"
            } else {
                "file"
            };
            problems.push(format!(
                "{name}: the manifest gives {copy} write access to {what} field {field}, but its adapter does not send files; give {copy} link or none for {name}"
            ));
        }
    }
    problems
}

fn f_is_image(col: &crate::manifest::Collection, field: &str) -> bool {
    col.fields
        .iter()
        .any(|(n, f)| n == field && matches!(f.ty, crate::manifest::Type::Image { .. }))
}

/// Once the manifest's `schema` is above 1, every collection kept in git
/// on which the manifest gives `copy` write or form access, when the copy's
/// adapter does not say `row_schema`: a pull could not tell a row an old
/// page wrote from one in the current shape. This is the requirement "A
/// site above schema 1 needs adapters that report a row's schema".
pub fn schema_problems(site: &Site, copy: &str, d: &Describe) -> Vec<String> {
    if site.manifest.schema <= 1 || d.row_schema {
        return Vec::new();
    }
    site.manifest
        .collections
        .iter()
        .filter(|(_, c)| {
            c.reach == Reach::Git
                && matches!(c.on.get(copy), Some(Access::Write | Access::Form { .. }))
        })
        .map(|(name, _)| {
            format!(
                "{name}: the manifest is at schema {} and gives {copy} write or form access, but {copy}'s adapter does not say row_schema, so a pull cannot tell which schema wrote a row",
                site.manifest.schema
            )
        })
        .collect()
}

/// Refuse a pull from `copy` when its adapter cannot send the files of an
/// image collection the copy writes, or cannot say which schema wrote a
/// row once the manifest is above schema 1.
pub fn refuse_without_files(ctx: &mut Ctx, copy: &str) -> Result<(), String> {
    let d = ctx.describe(copy)?;
    let mut problems = image_problems(ctx.site, copy, &d);
    problems.extend(schema_problems(ctx.site, copy, &d));
    if problems.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{copy}: nothing was pulled: {}",
            problems.join("; ")
        ))
    }
}

/// Refuse a copy whose adapter cannot serve every feature it uses, or
/// cannot send the files of an image collection it writes.
fn refuse_unserved(ctx: &mut Ctx, copy: &str) -> Result<(), String> {
    let d = ctx.describe(copy)?;
    let mut problems = feature_problems(ctx.site, copy, &d);
    problems.extend(image_problems(ctx.site, copy, &d));
    problems.extend(schema_problems(ctx.site, copy, &d));
    if problems.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{copy}: nothing was planned or published: {}",
            problems.join("; ")
        ))
    }
}

/// Every way the build of `copy` breaks what its adapter's `describe`
/// reports: file count, sizes, types, and on an exact-path host its links.
/// Reads no build when the adapter reports nothing to check.
pub fn fit_problems(site: &Site, copy: &str, d: &Describe) -> Result<Vec<String>, String> {
    if !crate::fit::checks_anything(d) {
        return Ok(Vec::new());
    }
    let dist = dist_dir(site);
    if fs::symlink_metadata(&dist).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(format!("{}: is a symbolic link; refusing", dist.display()));
    }
    crate::fit::problems(&dist.join(copy), d).map_err(|e| format!("the build of {copy}: {e}"))
}

fn refuse_unfit(ctx: &mut Ctx, copy: &str) -> Result<(), String> {
    let d = ctx.describe(copy)?;
    let problems = fit_problems(ctx.site, copy, &d)?;
    if problems.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{copy}: nothing was planned or published: {}",
            problems.join("; ")
        ))
    }
}

/// A copy that uses a feature ships the manifest, byte for byte, in its
/// build, so a change to `features` always changes the build's digest.
/// The build is the one `plan` digests: `<dist>/<copy>/` from [`dist_dir`],
/// under the state folder when the site has one.
fn refuse_build_without_manifest(site: &Site, copy: &str) -> Result<(), String> {
    if site.manifest.uses(copy).is_empty() {
        return Ok(());
    }
    let ours = site.dir.join(crate::site::MANIFEST);
    let theirs = dist_dir(site).join(copy).join(crate::site::MANIFEST);
    let same = match (fs::symlink_metadata(&theirs), fs::read(&ours)) {
        (Ok(m), Ok(want)) if m.is_file() => fs::read(&theirs).is_ok_and(|b| b == want),
        _ => false,
    };
    if same {
        Ok(())
    } else {
        Err(format!(
            "{copy} uses a feature, so its build must hold {} byte for byte equal to the site's manifest; {} is missing or differs",
            crate::site::MANIFEST,
            theirs.display()
        ))
    }
}

fn with(mut v: Value, pairs: Vec<(&str, Value)>) -> Value {
    if let Value::Obj(o) = &mut v {
        for (k, x) in pairs {
            o.insert(k.to_string(), x);
        }
    }
    v
}

fn opt(s: &Option<String>) -> Value {
    s.as_ref().map_or(Value::Null, |s| Value::Str(s.clone()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepOp {
    /// Publish the build.
    Publish,
    /// The copy already shows the build; write its missing or stale record.
    Record,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub copy: String,
    /// The adapter program's path, for the reader of the plan.
    pub adapter: String,
    pub op: StepOp,
    /// The live digest `plan` saw, or `None` when the host held no copy.
    pub from: Option<String>,
    /// The build's digest.
    pub to: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub site: String,
    pub commit: String,
    /// For a site with `data`, the data checkout's commit the plan was made
    /// from; `apply` refuses the plan at any other.
    pub data_commit: Option<String>,
    pub steps: Vec<Step>,
    /// For information: the collections a pull from each copy would read.
    pub pulls: Vec<(String, Vec<String>)>,
    /// The restore steps `plan --restore` planned; empty in a publish plan.
    pub restores: Vec<RestoreStep>,
    /// For information: what `plan --restore` left out, one line each.
    pub restore_notes: Vec<String>,
}

/// One collection to restore to a copy's host, as `plan --restore` planned
/// it from git's rows and one list read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreStep {
    pub copy: String,
    /// The adapter program's path, for the reader of the plan.
    pub adapter: String,
    pub collection: String,
    /// The copy record's address and host id when the plan was made.
    pub address: String,
    pub host_id: String,
    /// `sha256:` and the planner's digest of the rows the host held and the
    /// readers whose list existed.
    pub digest: String,
    /// The ids of the rows the host held, sorted.
    pub held: Vec<String>,
    /// The readers whose list of the collection existed on the host, sorted.
    pub lists: Vec<String>,
    /// The rows to write, exactly as git holds them, sorted by id.
    pub rows: Vec<Row>,
}

fn strs(v: &[String]) -> Value {
    Value::Arr(v.iter().map(|x| Value::Str(x.clone())).collect())
}

impl RestoreStep {
    /// The step's key: `sha256:` and the SHA-256 of the step as the plan
    /// file holds it. It covers the copy, the collection, the record's
    /// address and host id, the host digest and every row to write, so two
    /// steps of one plan never share a key, even when both hosts are empty.
    /// The adapter builds its idempotency keys from it.
    pub fn key(&self) -> String {
        format!(
            "sha256:{}",
            hex(&sha256(json::to_string(&self.to_value()).as_bytes()))
        )
    }

    /// The `restore` request for this step: the keys every request carries,
    /// then `collection`, `key` and the rows exactly as git holds them.
    /// Refuses a record of another site or copy.
    pub fn request(&self, site: &str, record: &Record) -> Result<Value, String> {
        self.request_rows(site, record, &self.rows, None)
    }

    /// The `restore` request for this step carrying only `rows`, the planned
    /// rows the host still lacks. The key stays the whole step's. `schema`,
    /// the manifest's schema number, goes only to an adapter whose
    /// `describe` says `row_schema`, so the host stores it with each
    /// restored row and a later pull reads the row as written in the
    /// current shape.
    pub fn request_rows(
        &self,
        site: &str,
        record: &Record,
        rows: &[Row],
        schema: Option<u64>,
    ) -> Result<Value, String> {
        if record.site != site || record.copy != self.copy {
            return Err(format!(
                "{}: the record is for {} {}, so sitesync sends this restore nowhere",
                self.copy,
                quoted(&record.site),
                quoted(&record.copy)
            ));
        }
        let mut req = obj([
            ("v", Value::Int(1)),
            ("op", Value::Str("restore".into())),
            ("site", Value::Str(site.into())),
            ("copy", Value::Str(self.copy.clone())),
            ("record", record.to_value()),
            ("collection", Value::Str(self.collection.clone())),
            ("key", Value::Str(self.key())),
            (
                "rows",
                Value::Arr(rows.iter().map(|r| Value::Obj(r.clone())).collect()),
            ),
        ]);
        if let (Some(n), Value::Obj(o)) = (schema, &mut req) {
            o.insert("schema".into(), Value::Int(n as i64));
        }
        Ok(req)
    }

    /// Check the adapter's answer to this step's `restore` request. Only
    /// `{"ok":true,"restored":N}` with N the number of rows sent passes; a
    /// `needs` answer is the caller's to carry out before it asks again.
    pub fn check_answer(&self, answer: &Answer) -> Result<(), String> {
        self.check_answer_for(answer, self.rows.len())
    }

    /// Check the answer to a `restore` request that carried `sent` rows.
    pub fn check_answer_for(&self, answer: &Answer, sent: usize) -> Result<(), String> {
        let what = format!("{} {}", self.copy, self.collection);
        match answer {
            Answer::Restored(n) if usize::try_from(*n).ok() == Some(sent) => Ok(()),
            Answer::Restored(n) => Err(format!(
                "{what}: the adapter says it restored {n} of the {sent} rows sent, so the restore is incomplete"
            )),
            Answer::Failed(e) => Err(format!("{what}: the adapter could not restore: {e}")),
            _ => Err(format!(
                "{what}: the adapter answered a restore with something other than a count"
            )),
        }
    }

    fn to_value(&self) -> Value {
        obj([
            ("copy", Value::Str(self.copy.clone())),
            ("adapter", Value::Str(self.adapter.clone())),
            ("collection", Value::Str(self.collection.clone())),
            ("address", Value::Str(self.address.clone())),
            ("host_id", Value::Str(self.host_id.clone())),
            ("digest", Value::Str(self.digest.clone())),
            ("held", strs(&self.held)),
            ("lists", strs(&self.lists)),
            (
                "rows",
                Value::Arr(self.rows.iter().map(|r| Value::Obj(r.clone())).collect()),
            ),
        ])
    }

    fn from_value(v: &Value) -> Result<RestoreStep, String> {
        let Value::Obj(o) = v else {
            return Err("a restore step is not an object".into());
        };
        let keys = [
            "copy",
            "adapter",
            "collection",
            "address",
            "host_id",
            "digest",
            "held",
            "lists",
            "rows",
        ];
        if o.len() != keys.len() || keys.iter().any(|k| !o.contains_key(*k)) {
            return Err(format!(
                "a restore step must hold exactly {}",
                keys.join(", ")
            ));
        }
        let s = |k: &str| match &o[k] {
            Value::Str(s) => Ok(s.clone()),
            _ => Err(format!("a restore step's {k} is not text")),
        };
        let list = |k: &str| match &o[k] {
            Value::Arr(a) => a
                .iter()
                .map(|x| match x {
                    Value::Str(s) => Ok(s.clone()),
                    _ => Err(format!(
                        "a restore step's {k} holds something other than text"
                    )),
                })
                .collect::<Result<Vec<_>, _>>(),
            _ => Err(format!("a restore step's {k} is not a list")),
        };
        let digest = s("digest")?;
        if !valid_digest(&digest) {
            return Err("a restore step's digest is not a digest".into());
        }
        let Value::Arr(rows) = &o["rows"] else {
            return Err("a restore step's rows is not a list".into());
        };
        let rows = rows
            .iter()
            .map(|r| match r {
                Value::Obj(r) => Ok(r.clone()),
                _ => Err("a restore step's row is not an object".to_string()),
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(RestoreStep {
            copy: s("copy")?,
            adapter: s("adapter")?,
            collection: s("collection")?,
            address: s("address")?,
            host_id: s("host_id")?,
            digest,
            held: list("held")?,
            lists: list("lists")?,
            rows,
        })
    }
}

impl Step {
    fn to_value(&self) -> Value {
        obj([
            ("copy", Value::Str(self.copy.clone())),
            ("adapter", Value::Str(self.adapter.clone())),
            (
                "op",
                Value::Str(
                    match self.op {
                        StepOp::Publish => "publish",
                        StepOp::Record => "record",
                    }
                    .into(),
                ),
            ),
            ("from", opt(&self.from)),
            ("to", Value::Str(self.to.clone())),
        ])
    }
    fn from_value(v: &Value) -> Result<Step, String> {
        let Value::Obj(o) = v else {
            return Err("a step is not an object".into());
        };
        let keys = ["copy", "adapter", "op", "from", "to"];
        if o.len() != keys.len() || keys.iter().any(|k| !o.contains_key(*k)) {
            return Err("a step must hold exactly copy, adapter, op, from and to".into());
        }
        let s = |k: &str| match &o[k] {
            Value::Str(s) => Ok(s.clone()),
            _ => Err(format!("a step's {k} is not text")),
        };
        let op = match s("op")?.as_str() {
            "publish" => StepOp::Publish,
            "record" => StepOp::Record,
            _ => return Err("a step's op is not publish or record".into()),
        };
        let from = match &o["from"] {
            Value::Null => None,
            Value::Str(d) if valid_digest(d) => Some(d.clone()),
            _ => return Err("a step's from is not a digest or null".into()),
        };
        let to = s("to")?;
        if !valid_digest(&to) {
            return Err("a step's to is not a digest".into());
        }
        Ok(Step {
            copy: s("copy")?,
            adapter: s("adapter")?,
            op,
            from,
            to,
        })
    }
}

impl Plan {
    pub fn to_value(&self) -> Value {
        let mut v = obj([
            ("v", Value::Int(1)),
            ("site", Value::Str(self.site.clone())),
            ("commit", Value::Str(self.commit.clone())),
            (
                "steps",
                Value::Arr(self.steps.iter().map(Step::to_value).collect()),
            ),
            (
                "pulls",
                Value::Arr(
                    self.pulls
                        .iter()
                        .map(|(c, cols)| {
                            obj([
                                ("copy", Value::Str(c.clone())),
                                (
                                    "collections",
                                    Value::Arr(
                                        cols.iter().map(|x| Value::Str(x.clone())).collect(),
                                    ),
                                ),
                            ])
                        })
                        .collect(),
                ),
            ),
        ]);
        // A publish plan keeps the keys it always had.
        if let Value::Obj(o) = &mut v {
            if let Some(d) = &self.data_commit {
                o.insert("data_commit".into(), Value::Str(d.clone()));
            }
            if !self.restores.is_empty() {
                o.insert(
                    "restores".into(),
                    Value::Arr(self.restores.iter().map(RestoreStep::to_value).collect()),
                );
            }
            if !self.restore_notes.is_empty() {
                o.insert("restore_notes".into(), strs(&self.restore_notes));
            }
        }
        v
    }

    pub fn from_value(v: &Value) -> Result<Plan, String> {
        let Value::Obj(o) = v else {
            return Err("the plan is not an object".into());
        };
        let keys = [
            "v",
            "site",
            "commit",
            "data_commit",
            "steps",
            "pulls",
            "restores",
            "restore_notes",
        ];
        if let Some(k) = o.keys().find(|k| !keys.contains(&k.as_str())) {
            return Err(format!("the plan has the unknown key {}", quoted(k)));
        }
        if o.get("v") != Some(&Value::Int(1)) {
            return Err("the plan's v is not 1".into());
        }
        let (Some(Value::Str(site)), Some(Value::Str(commit)), Some(Value::Arr(steps))) =
            (o.get("site"), o.get("commit"), o.get("steps"))
        else {
            return Err("the plan needs site, commit and steps".into());
        };
        if !valid_commit(commit) {
            return Err("the plan's commit is not 40 hexadecimal digits".into());
        }
        let data_commit = match o.get("data_commit") {
            None => None,
            Some(Value::Str(d)) if valid_commit(d) => Some(d.clone()),
            Some(_) => return Err("the plan's data_commit is not 40 hexadecimal digits".into()),
        };
        let steps = steps
            .iter()
            .map(Step::from_value)
            .collect::<Result<Vec<_>, _>>()?;
        let mut pulls = Vec::new();
        if let Some(Value::Arr(ps)) = o.get("pulls") {
            for p in ps {
                if let Value::Obj(p) = p
                    && let (Some(Value::Str(c)), Some(Value::Arr(cols))) =
                        (p.get("copy"), p.get("collections"))
                {
                    let cols = cols
                        .iter()
                        .filter_map(|x| match x {
                            Value::Str(s) => Some(s.clone()),
                            _ => None,
                        })
                        .collect();
                    pulls.push((c.clone(), cols));
                }
            }
        }
        let restores = match o.get("restores") {
            None => Vec::new(),
            Some(Value::Arr(r)) => r
                .iter()
                .map(RestoreStep::from_value)
                .collect::<Result<Vec<_>, _>>()?,
            Some(_) => return Err("the plan's restores is not a list".into()),
        };
        let restore_notes = match o.get("restore_notes") {
            None => Vec::new(),
            Some(Value::Arr(n)) => n
                .iter()
                .map(|x| match x {
                    Value::Str(s) => Ok(s.clone()),
                    _ => {
                        Err("the plan's restore_notes holds something other than text".to_string())
                    }
                })
                .collect::<Result<Vec<_>, _>>()?,
            Some(_) => return Err("the plan's restore_notes is not a list".into()),
        };
        Ok(Plan {
            site: site.clone(),
            commit: commit.clone(),
            data_commit,
            steps,
            pulls,
            restores,
            restore_notes,
        })
    }
}

/// The collections a pull from `copy` reads: those kept in git whose access
/// on that copy is `write` or `form`.
pub fn pull_collections(site: &Site, copy: &str) -> Vec<String> {
    site.manifest
        .collections
        .iter()
        .filter(|(_, c)| {
            c.reach == Reach::Git
                && matches!(c.on.get(copy), Some(Access::Write | Access::Form { .. }))
        })
        .map(|(n, _)| n.clone())
        .collect()
}

/// The folder that holds each copy's build: `<site>/dist/`, or `dist/` in
/// the state folder when the site has one, since a build for a private copy
/// can hold the copy's id.
pub fn dist_dir(site: &Site) -> PathBuf {
    match &site.state {
        Some(state) => state.join("dist"),
        None => site.dir.join("dist"),
    }
}

/// The digest of a copy's build folder, `<dist>/<copy>/`.
pub fn build_of(site: &Site, copy: &str) -> Result<Build, String> {
    let dist = dist_dir(site);
    if fs::symlink_metadata(&dist).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(format!("{}: is a symbolic link; refusing", dist.display()));
    }
    digest_folder(&dist.join(copy)).map_err(|e| format!("the build of {copy}: {e}"))
}

fn status_of(answer: Answer) -> Result<Option<Live>, String> {
    match answer {
        Answer::Status(s) => Ok(s),
        _ => unreachable!("a status request gets a status answer"),
    }
}

pub(crate) fn refuse_changes(git: &Git, allowed: &[String]) -> Result<(), String> {
    let changed: Vec<String> = git
        .changes()?
        .into_iter()
        .filter(|p| !allowed.contains(p))
        .collect();
    if changed.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "the checkout has uncommitted changes; commit or remove them first: {}",
            changed
                .iter()
                .map(|c| quoted(c))
                .collect::<Vec<_>>()
                .join(", ")
        ))
    }
}

pub(crate) fn head(git: &Git) -> Result<String, String> {
    git.head()?
        .ok_or_else(|| "the checkout has no commit yet".to_string())
}

/// Write `text` to `path` through a temporary file beside it.
pub(crate) fn write_file(path: &Path, text: &str) -> Result<(), String> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| format!("{}: not a file path", path.display()))?;
    let tmp = path.with_file_name(format!(".{name}.tmp"));
    crate::site::write_new_then_rename(&tmp, path, text)
}

/// For a site with `data`, the data checkout's HEAD, after refusing a data
/// checkout that is off its default branch or has uncommitted changes: a
/// plan and an apply use only rows that reached the default branch. `None`
/// for a site without `data`.
pub fn data_commit(site: &Site, git: &Git) -> Result<Option<String>, String> {
    let Some(d) = &site.data else {
        return Ok(None);
    };
    let dg = d.git(git);
    let default = dg.default_branch(d.default_branch.as_deref())?;
    if dg.branch()?.as_deref() != Some(default.name.as_str()) {
        return Err(format!(
            "the data checkout is not on its default branch {}; merge the pulled rows there and plan from it",
            quoted(&default.name)
        ));
    }
    let changed = dg.changes()?;
    if !changed.is_empty() {
        return Err(format!(
            "the data checkout has {} uncommitted changes; commit or remove them first",
            changed.len()
        ));
    }
    let commit = dg
        .head()?
        .ok_or_else(|| "the data checkout has no commit yet".to_string())?;
    Ok(Some(commit))
}

/// Refuse to publish a build of a site with `data`. Its build may read only
/// an export of the collections it publishes, and this sitesync has no
/// `export` yet, so nothing it could publish is known to hold no private
/// row. `plan --restore` and `apply` of a restore plan still run.
pub fn refuse_private_publish(site: &Site) -> Result<(), String> {
    if site.private() {
        return Err(format!(
            "site {} keeps its rows in a data repository, and this sitesync cannot yet export the collections it publishes, so it publishes no build of it; plan --restore still runs",
            quoted(&site.manifest.site)
        ));
    }
    Ok(())
}

/// The default plan file: `plan.json` in the state folder.
pub fn default_plan_path(site: &Site) -> Result<PathBuf, String> {
    Ok(crate::agent::state_dir(site)?.join("plan.json"))
}

/// Make a plan. Asks the adapter of every copy, or of each copy in `only`
/// when it is not empty, for `status`, writes nothing to any host, and
/// writes the plan file to `out`.
pub fn plan(
    ctx: &mut Ctx,
    git: &Git,
    out: &Path,
    only: &[String],
    pending: Option<Pending>,
) -> Result<(Plan, PathBuf), Stop> {
    let site = ctx.site;
    site.need_state("plan")?;
    refuse_changes(git, &[])?;
    crate::schema::refuse_mismatch(site, "plan")?;
    let commit = head(git)?;
    let data_commit = data_commit(site, git)?;
    refuse_private_publish(site)?;
    ctx.data = crate::data_root::snapshot(site, git)?;
    let (mut index, mut steps, mut out, mut pend) = (0usize, Vec::new(), out.to_path_buf(), None);
    let mut only = only.to_vec();
    if let Some(p) = pending {
        let Value::Obj(o) = &p.progress else {
            return Err(Stop::Failed("the order's progress is malformed".into()));
        };
        match (
            o.get("commit"),
            o.get("index"),
            o.get("steps"),
            o.get("out"),
        ) {
            (
                Some(Value::Str(c)),
                Some(Value::Int(i)),
                Some(Value::Arr(s)),
                Some(Value::Str(f)),
            ) => {
                if *c != commit {
                    return Err(Stop::Failed(
                        "a commit landed after the plan stopped for the agent; run plan again"
                            .into(),
                    ));
                }
                index = *i as usize;
                steps = s.iter().map(Step::from_value).collect::<Result<_, _>>()?;
                out = PathBuf::from(f);
                only = match o.get("only") {
                    None => Vec::new(),
                    Some(Value::Arr(a)) => a
                        .iter()
                        .map(|c| match c {
                            Value::Str(c) => Ok(c.clone()),
                            _ => Err("the order's progress is malformed".to_string()),
                        })
                        .collect::<Result<_, _>>()?,
                    Some(_) => {
                        return Err(Stop::Failed("the order's progress is malformed".into()));
                    }
                };
            }
            _ => return Err(Stop::Failed("the order's progress is malformed".into())),
        }
        pend = Some((p.request, p.rounds));
    }
    for c in &only {
        if !site.manifest.copies.contains(c) {
            return Err(Stop::Failed(format!(
                "--copy {}: not one of the site's copies",
                quoted(c)
            )));
        }
    }
    let copies: Vec<String> = site
        .manifest
        .copies
        .iter()
        .filter(|c| only.is_empty() || only.contains(c))
        .cloned()
        .collect();
    for copy in copies.iter().skip(index) {
        refuse_unserved(ctx, copy)?;
        refuse_build_without_manifest(site, copy)?;
        refuse_unfit(ctx, copy)?;
    }
    for (i, copy) in copies.iter().enumerate().skip(index) {
        let entry = ctx.entry(copy)?;
        let adapter = entry.program.display().to_string();
        let build = build_of(site, copy)?;
        let rec = record::read(site, copy)?;
        let (req, rounds) = match pend.take() {
            Some(p) => {
                // A request saved with a build is compared with that build;
                // one rebuilt while the order waited needs a new plan.
                if let Value::Obj(o) = &p.0
                    && let Some(d) = o.get("digest")
                    && d != &Value::Str(build.digest.clone())
                {
                    return Err(Stop::Failed(format!(
                        "the build of {copy} changed after plan stopped for the agent; run plan again"
                    )));
                }
                p
            }
            None => {
                let dir = if ctx.describe(copy)?.status_build {
                    build_dir(site, copy)?
                } else {
                    PathBuf::new()
                };
                (
                    status_request(ctx, copy, rec.as_ref(), &dir, &build.digest)?,
                    Vec::new(),
                )
            }
        };
        let progress = || {
            obj([
                ("commit", Value::Str(commit.clone())),
                ("index", Value::Int(i as i64)),
                (
                    "steps",
                    Value::Arr(steps.iter().map(Step::to_value).collect()),
                ),
                ("out", Value::Str(out.display().to_string())),
                (
                    "only",
                    Value::Arr(only.iter().map(|c| Value::Str(c.clone())).collect()),
                ),
            ])
        };
        let live =
            status_of(ctx.ask_or_stop("plan", copy, &req, &rounds, false, progress, &[])?)?;
        let to = build.digest.clone();
        let step = |op, from| Step {
            copy: copy.clone(),
            adapter: adapter.clone(),
            op,
            from,
            to: to.clone(),
        };
        match live {
            None => steps.push(step(StepOp::Publish, None)),
            Some(l) if l.digest != to => steps.push(step(StepOp::Publish, Some(l.digest))),
            Some(l) => {
                let fresh = rec.as_ref().is_some_and(|r| {
                    r.digest == to && r.address == l.address && r.host_id == l.host_id
                });
                if !fresh {
                    steps.push(step(StepOp::Record, Some(l.digest)));
                }
            }
        }
    }
    let pulls = copies
        .iter()
        .map(|c| (c.clone(), pull_collections(site, c)))
        .collect();
    let plan = Plan {
        site: site.manifest.site.clone(),
        commit,
        data_commit,
        steps,
        pulls,
        restores: Vec::new(),
        restore_notes: Vec::new(),
    };
    let mut text = json::to_string(&plan.to_value());
    text.push('\n');
    write_file(&out, &text)?;
    Ok((plan, out))
}

/// What `apply` did.
#[derive(Debug, Default)]
pub struct ApplyReport {
    /// One line per step.
    pub lines: Vec<String>,
    /// Records written, left as uncommitted changes for the caller to commit.
    pub records: Vec<PathBuf>,
}

/// The checks `apply` makes before it acts, and `resume` makes again.
pub struct Checked {
    pub plan: Plan,
    pub plan_path: PathBuf,
    pub plan_digest: String,
}

/// Read a plan and refuse it when HEAD is not its commit, the checkout has
/// changes other than the records the plan writes, or HEAD is not the tip of
/// the default branch.
pub fn check_apply(
    site: &Site,
    git: &Git,
    plan_path: &Path,
    default_branch: Option<&str>,
) -> Result<Checked, String> {
    let bytes = fs::read(plan_path).map_err(|e| format!("{}: {e}", plan_path.display()))?;
    let v = json::parse_bytes(&bytes, json::LIMITS)
        .map_err(|e| format!("{}: {e}", plan_path.display()))?;
    let plan = Plan::from_value(&v).map_err(|e| format!("{}: {e}", plan_path.display()))?;
    if plan.site != site.manifest.site {
        return Err(format!(
            "the plan is for site {}, not {}",
            quoted(&plan.site),
            quoted(&site.manifest.site)
        ));
    }
    for s in &plan.steps {
        if !site.manifest.copies.contains(&s.copy) {
            return Err(format!(
                "the plan names {}, which is not a copy",
                quoted(&s.copy)
            ));
        }
    }
    for r in &plan.restores {
        if !site.manifest.copies.contains(&r.copy) {
            return Err(format!(
                "the plan restores to {}, which is not a copy",
                quoted(&r.copy)
            ));
        }
    }
    let top = fs::canonicalize(git.toplevel()?).map_err(|e| e.to_string())?;
    let here = fs::canonicalize(&site.dir).map_err(|e| e.to_string())?;
    let rel = here
        .strip_prefix(&top)
        .map_err(|_| "the site is outside its checkout".to_string())?;
    // With a state folder, apply writes nothing inside the checkout.
    let allowed: Vec<String> = plan
        .steps
        .iter()
        .filter(|_| site.state.is_none())
        .map(|s| {
            rel.join("records")
                .join(format!("{}.json", s.copy))
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    let head = head(git)?;
    if head != plan.commit {
        return Err(format!(
            "HEAD is {head}, but the plan was made at {}; run plan again",
            plan.commit
        ));
    }
    refuse_changes(git, &allowed)?;
    let default = git.default_branch(default_branch)?;
    if default.tip.as_deref() != Some(head.as_str()) {
        return Err(format!(
            "HEAD is not the tip of the default branch {}; apply publishes only what the default branch holds",
            quoted(&default.name)
        ));
    }
    site.need_state("apply")?;
    let data = data_commit(site, git)?;
    match (&plan.data_commit, &data) {
        (None, None) => {}
        (Some(was), Some(now)) if was == now => {}
        (Some(was), Some(now)) => {
            return Err(format!(
                "the data checkout is at {now}, but the plan was made at {was}; run plan again"
            ));
        }
        (None, Some(_)) => {
            return Err("the plan has no data_commit, but the site keeps its rows in a data repository; run plan again".into());
        }
        (Some(_), None) => {
            return Err(
                "the plan has a data_commit, but the site keeps its rows in its own data/ folder"
                    .into(),
            );
        }
    }
    if !plan.steps.is_empty() {
        refuse_private_publish(site)?;
    }
    Ok(Checked {
        plan,
        plan_path: fs::canonicalize(plan_path).unwrap_or(plan_path.to_path_buf()),
        plan_digest: format!("sha256:{}", hex(&sha256(&bytes))),
    })
}

/// Copy the checked files of a build to `<state>/stage/<copy>/`
/// and check the copy's digest.
fn stage(site: &Site, copy: &str, build: &Build, to: &str) -> Result<PathBuf, String> {
    let stage = state_sub(site, "stage")?;
    let dir = stage.join(copy);
    if fs::symlink_metadata(&dir).is_ok() {
        fs::remove_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let src = dist_dir(site).join(copy);
    for f in &build.files {
        let to_path = dir.join(f);
        if let Some(parent) = to_path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        fs::copy(src.join(f), &to_path).map_err(|e| format!("{f}: {e}"))?;
    }
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let staged = digest_folder(&dir)?;
    if staged.digest != to {
        return Err(format!(
            "the staged build of {copy} has digest {}, not the planned {to}; nothing was published",
            staged.digest
        ));
    }
    Ok(fs::canonicalize(&dir).unwrap_or(dir))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Status,
    Publish,
    After,
}

impl Phase {
    fn name(self) -> &'static str {
        match self {
            Phase::Status => "status",
            Phase::Publish => "publish",
            Phase::After => "after",
        }
    }
    fn from_name(s: &str) -> Option<Phase> {
        match s {
            "status" => Some(Phase::Status),
            "publish" => Some(Phase::Publish),
            "after" => Some(Phase::After),
            _ => None,
        }
    }
}

/// Where a resumed `apply` goes on.
pub struct ApplyResume {
    pub step: usize,
    phase: Phase,
    pending: Option<(Value, Vec<Round>)>,
    /// The step starts again because a write call has no saved result, so
    /// it asks for `status` first whatever the adapter checks itself.
    restart: bool,
    /// `apply` skipped its `status` read for the step, leaving the check
    /// against the plan to an adapter that says `checks_from`.
    delegated: bool,
    /// The order stopped in a restore step, after every publish step.
    restore: Option<crate::restore_apply::RestoreResume>,
}

/// Read an apply order's progress. With no `pending` request, a write call
/// has no saved result, so the step starts again from its `status` request,
/// even through an adapter that checks `from` itself.
pub fn apply_resume(
    loaded: &Loaded,
    progress: &Value,
    pending: Option<Pending>,
) -> Result<(PathBuf, String, ApplyResume), String> {
    let bad = || "the order's progress is malformed".to_string();
    let Value::Obj(o) = progress else {
        return Err(bad());
    };
    if o.contains_key("restore") {
        let (Some(Value::Str(plan)), Some(Value::Str(digest))) =
            (o.get("plan"), o.get("plan_digest"))
        else {
            return Err(bad());
        };
        let r = crate::restore_apply::resume_of(o, loaded, pending.map(|p| (p.request, p.rounds)))?;
        return Ok((
            PathBuf::from(plan),
            digest.clone(),
            ApplyResume {
                step: usize::MAX,
                phase: Phase::Status,
                pending: None,
                restart: false,
                delegated: false,
                restore: Some(r),
            },
        ));
    }
    let (
        Some(Value::Str(plan)),
        Some(Value::Str(digest)),
        Some(Value::Int(step)),
        Some(Value::Str(phase)),
    ) = (
        o.get("plan"),
        o.get("plan_digest"),
        o.get("step"),
        o.get("phase"),
    )
    else {
        return Err(bad());
    };
    let phase = Phase::from_name(phase).ok_or_else(bad)?;
    // An order written before `delegated` existed always read status first.
    let delegated = match o.get("delegated") {
        None => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err(bad()),
    };
    let r = match pending {
        Some(p) => ApplyResume {
            step: *step as usize,
            phase,
            pending: Some((p.request, p.rounds)),
            restart: false,
            delegated,
            restore: None,
        },
        None => ApplyResume {
            step: *step as usize,
            phase: Phase::Status,
            pending: None,
            restart: true,
            delegated: false,
            restore: None,
        },
    };
    Ok((PathBuf::from(plan), digest.clone(), r))
}

/// The request a resumed step sends first, or else a fresh one. A resumed
/// step starts at the phase it stopped in, so its first request is the one
/// that stopped.
fn take(pend: &mut Option<(Value, Vec<Round>)>, fresh: Value) -> (Value, Vec<Round>) {
    pend.take().unwrap_or((fresh, Vec::new()))
}

/// Carry out a plan.
pub fn apply(
    ctx: &mut Ctx,
    git: &Git,
    plan_path: &Path,
    default_branch: Option<&str>,
    resume: Option<(String, ApplyResume)>,
) -> Result<ApplyReport, Stop> {
    let site = ctx.site;
    crate::schema::refuse_mismatch(site, "apply")?;
    let checked = check_apply(site, git, plan_path, default_branch)?;
    ctx.data = crate::data_root::snapshot(site, git)?;
    let (start, mut phase, mut pend, mut restart, mut delegated, restore) = match resume {
        Some((digest, r)) => {
            if digest != checked.plan_digest {
                return Err(Stop::Failed(format!(
                    "{}: the plan changed after apply stopped for the agent",
                    plan_path.display()
                )));
            }
            (
                r.step,
                r.phase,
                r.pending,
                r.restart,
                r.delegated,
                r.restore,
            )
        }
        None => (0, Phase::Status, None, false, false, None),
    };
    let plan = &checked.plan;
    let mut report = ApplyReport::default();
    for (i, step) in plan.steps.iter().enumerate().skip(start) {
        let copy = &step.copy;
        let build = build_of(site, copy)?;
        if build.digest != step.to {
            return Err(Stop::Failed(format!(
                "the build of {copy} changed after the plan: it is {}, the plan says {}; run plan again",
                build.digest, step.to
            )));
        }
        let dir = stage(site, copy, &build, &step.to)?;
        let rec = record::read(site, copy)?;
        let progress = |ph: Phase, delegated: bool| {
            let plan_path = checked.plan_path.display().to_string();
            let digest = checked.plan_digest.clone();
            move || {
                obj([
                    ("plan", Value::Str(plan_path)),
                    ("plan_digest", Value::Str(digest)),
                    ("step", Value::Int(i as i64)),
                    ("phase", Value::Str(ph.name().into())),
                    ("delegated", Value::Bool(delegated)),
                ])
            }
        };
        let finish = |live: &Live, report: &mut ApplyReport| -> Result<(), String> {
            if let Some(r) = &rec
                && r.digest == step.to
                && r.address == live.address
                && r.host_id == live.host_id
            {
                report
                    .lines
                    .push(format!("{copy}: shows {}; record unchanged", step.to));
                return Ok(());
            }
            let r = Record {
                site: site.manifest.site.clone(),
                copy: copy.clone(),
                address: live.address.clone(),
                host_id: live.host_id.clone(),
                digest: step.to.clone(),
                commit: plan.commit.clone(),
                data_commit: plan.data_commit.clone(),
            };
            record::write(site, &r)?;
            let p = record::record_path(site, copy)?;
            report
                .lines
                .push(format!("{copy}: shows {}; wrote {}", step.to, p.display()));
            report.records.push(p);
            Ok(())
        };
        if step.op == StepOp::Publish {
            refuse_unserved(ctx, copy)?;
        }
        // An adapter that checks `from` itself reads the copy at the start
        // of its publish, the read closest to the first write, so asking
        // for `status` here as well would only read the same copy twice.
        // Only a step that starts fresh skips it: a restarted step still
        // asks, because only `status` tells whether a write with no saved
        // result took place, and a step resumed with a pending `status`
        // request carries on with that request.
        if phase == Phase::Status
            && step.op == StepOp::Publish
            && pend.is_none()
            && !restart
            && ctx.describe(copy)?.checks_from
        {
            phase = Phase::Publish;
            delegated = true;
        }
        restart = false;
        // A step resumed after its status read was skipped goes on only
        // while the adapter still checks `from` itself; otherwise nothing
        // would check the copy against the plan before the write.
        if delegated && phase == Phase::Publish && !ctx.describe(copy)?.checks_from {
            return Err(Stop::Failed(format!(
                "{copy}: apply left the check against the plan to the adapter, which no longer says checks_from; run plan again"
            )));
        }
        if phase == Phase::Status {
            let fresh = status_request(ctx, copy, rec.as_ref(), &dir, &step.to)?;
            let (req, rounds) = take(&mut pend, fresh);
            let live = status_of(ctx.ask_or_stop(
                "apply",
                copy,
                &req,
                &rounds,
                false,
                progress(Phase::Status, false),
                &[],
            )?)?;
            match live {
                Some(l) if l.digest == step.to => {
                    finish(&l, &mut report)?;
                    phase = Phase::Status;
                    continue;
                }
                _ if step.op == StepOp::Record => {
                    return Err(Stop::Failed(format!(
                        "{copy}: the plan expected the copy to show {}, and it no longer does; run plan again",
                        step.to
                    )));
                }
                l => {
                    let now = l.map(|l| l.digest);
                    if now != step.from {
                        return Err(Stop::Failed(format!(
                            "{copy}: the copy changed after the plan (the plan saw {}, the host shows {}); run plan again",
                            step.from.as_deref().unwrap_or("no copy"),
                            now.as_deref().unwrap_or("no copy")
                        )));
                    }
                }
            }
            phase = Phase::Publish;
        }
        if phase == Phase::Publish {
            let fresh = with(
                copy_request(ctx, "publish", copy, rec.as_ref())?,
                vec![
                    ("dir", Value::Str(dir.display().to_string())),
                    ("digest", Value::Str(step.to.clone())),
                    ("from", opt(&step.from)),
                ],
            );
            let (req, rounds) = take(&mut pend, fresh);
            match ctx.ask_or_stop(
                "apply",
                copy,
                &req,
                &rounds,
                true,
                progress(Phase::Publish, delegated),
                &[],
            )? {
                Answer::Published { .. } => {}
                _ => unreachable!("a publish request gets a publish answer"),
            }
            report.lines.push(format!("{copy}: published {}", step.to));
        }
        delegated = false;
        let fresh = status_request(ctx, copy, rec.as_ref(), &dir, &step.to)?;
        let (req, rounds) = take(&mut pend, fresh);
        let live = status_of(ctx.ask_or_stop(
            "apply",
            copy,
            &req,
            &rounds,
            false,
            progress(Phase::After, false),
            &[],
        )?)?;
        match live {
            Some(l) if l.digest == step.to => finish(&l, &mut report)?,
            l => {
                return Err(Stop::Failed(format!(
                    "{copy}: after the publish the host shows {}, not {}; no record was written",
                    l.map_or("no copy".to_string(), |l| l.digest),
                    step.to
                )));
            }
        }
        phase = Phase::Status;
    }
    crate::restore_apply::run(ctx, &checked, &mut report, restore)?;
    Ok(report)
}
