//! Pull through an adapter, `check --adapters`, and `resume`.
//!
//! `pull --from COPY` without a rows file asks the copy's adapter for every
//! collection the manifest keeps in git and lets readers write on that copy.
//! It gathers every page of every collection, checks them all, and only then
//! writes the rows files, all together.

use crate::agent::{self, Ctx, Loaded, Pending, Resumed, Stop};
use crate::git::{Git, refuse_default_branch};
use crate::json::{self, Value};
use crate::manifest::{Access, Collection, Kind, Type};
use crate::protocol::{
    self, Answer, MAX_PAGES, MAX_PULL_BYTES, MAX_ROWS, kind_name, obj, row_to_input,
};
use crate::publish::{self, ApplyReport, Plan, pull_collections, request};
use crate::record;
use crate::site::{self, PullReport, Site, quoted};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// What to pull through an adapter.
pub struct AdapterPull<'a> {
    pub copy: &'a str,
    pub collection: Option<&'a str>,
    pub allow_removal: bool,
    pub default_branch: Option<&'a str>,
}

/// The result of a pull through an adapter.
#[derive(Default)]
pub struct AdapterPullReport {
    pub reports: Vec<PullReport>,
    /// Collections left unchanged, and why.
    pub notes: Vec<String>,
}

/// The rows of one collection gathered so far.
#[derive(Default, Clone)]
struct Gathered {
    rows: Vec<Value>,
    bytes: usize,
    complete: bool,
}

fn rows_file(name: &str) -> String {
    format!("rows-{name}.jsonl")
}

fn encode(rows: &[Value]) -> Vec<u8> {
    let mut s = String::new();
    for r in rows {
        json::write(r, &mut s);
        s.push('\n');
    }
    s.into_bytes()
}

fn decode(bytes: &[u8]) -> Result<Vec<Value>, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "a saved page is not UTF-8".to_string())?;
    text.split('\n')
        .filter(|l| !l.is_empty())
        .map(|l| {
            let v = json::parse(l, json::LIMITS)?;
            protocol::check_row(&v)?;
            Ok(v)
        })
        .collect()
}

struct PullState {
    names: Vec<String>,
    index: usize,
    cursor: Option<String>,
    seen: Vec<String>,
    pages: usize,
    gathered: BTreeMap<String, Gathered>,
}

impl PullState {
    fn progress(&self, p: &AdapterPull) -> Value {
        obj([
            (
                "collections",
                Value::Arr(self.names.iter().map(|n| Value::Str(n.clone())).collect()),
            ),
            ("index", Value::Int(self.index as i64)),
            (
                "cursor",
                self.cursor.clone().map_or(Value::Null, Value::Str),
            ),
            (
                "seen",
                Value::Arr(self.seen.iter().map(|c| Value::Str(c.clone())).collect()),
            ),
            ("pages", Value::Int(self.pages as i64)),
            (
                "complete",
                Value::Obj(
                    self.gathered
                        .iter()
                        .map(|(k, g)| (k.clone(), Value::Bool(g.complete)))
                        .collect(),
                ),
            ),
            ("allow_removal", Value::Bool(p.allow_removal)),
            (
                "default_branch",
                p.default_branch
                    .map_or(Value::Null, |b| Value::Str(b.to_string())),
            ),
        ])
    }

    fn files(&self) -> Vec<(String, Vec<u8>)> {
        self.gathered
            .iter()
            .map(|(k, g)| (rows_file(k), encode(&g.rows)))
            .collect()
    }

    fn from_order(l: &Loaded) -> Result<PullState, String> {
        let bad = || "the order's progress is malformed".to_string();
        let Value::Obj(o) = &l.order.progress else {
            return Err(bad());
        };
        let strs = |k: &str| match o.get(k) {
            Some(Value::Arr(a)) => a
                .iter()
                .map(|x| match x {
                    Value::Str(s) => Ok(s.clone()),
                    _ => Err(bad()),
                })
                .collect::<Result<Vec<_>, _>>(),
            _ => Err(bad()),
        };
        let int = |k: &str| match o.get(k) {
            Some(Value::Int(n)) if *n >= 0 => Ok(*n as usize),
            _ => Err(bad()),
        };
        let mut gathered = BTreeMap::new();
        if let Some(Value::Obj(c)) = o.get("complete") {
            for (k, v) in c {
                let bytes = l.file(&rows_file(k))?;
                gathered.insert(
                    k.clone(),
                    Gathered {
                        bytes: bytes.len(),
                        rows: decode(&bytes)?,
                        complete: *v == Value::Bool(true),
                    },
                );
            }
        }
        Ok(PullState {
            names: strs("collections")?,
            index: int("index")?,
            cursor: match o.get("cursor") {
                Some(Value::Str(c)) => Some(c.clone()),
                _ => None,
            },
            seen: strs("seen")?,
            pages: int("pages")?,
            gathered,
        })
    }
}

/// The options a pull order was started with.
pub fn pull_options(progress: &Value) -> (bool, Option<String>) {
    let Value::Obj(o) = progress else {
        return (false, None);
    };
    (
        o.get("allow_removal") == Some(&Value::Bool(true)),
        match o.get("default_branch") {
            Some(Value::Str(b)) => Some(b.clone()),
            _ => None,
        },
    )
}

/// The keys a pull request adds for a collection with `image` fields:
/// `images`, each field's name and `max_bytes`, and, for an `append`
/// collection, `have`, the host ids of this copy's rows git already holds,
/// sorted. A collection with no `image` field adds neither.
fn image_inputs(
    site: &Site,
    name: &str,
    col: &Collection,
    copy: &str,
) -> Result<Vec<(&'static str, Value)>, Stop> {
    let images: BTreeMap<String, Value> = col
        .fields
        .iter()
        .filter_map(|(f, field)| match field.ty {
            Type::Image { max_bytes } => {
                Some((f.clone(), Value::Int(i64::try_from(max_bytes).ok()?)))
            }
            _ => None,
        })
        .collect();
    if images.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = vec![("images", Value::Obj(images))];
    if col.kind == Kind::Append {
        let (rows, _) = site.load_rows(name)?;
        let have: BTreeSet<String> = rows
            .iter()
            .filter(|r| r.get("host") == Some(&Value::Str(copy.to_string())))
            .filter_map(|r| match r.get("host_id") {
                Some(Value::Str(h)) => Some(h.clone()),
                _ => None,
            })
            .collect();
        out.push((
            "have",
            Value::Arr(have.into_iter().map(Value::Str).collect()),
        ));
    }
    Ok(out)
}

/// Pull every eligible collection from one copy through its adapter.
pub fn pull(
    ctx: &mut Ctx,
    git: &Git,
    p: &AdapterPull,
    resumed: Option<(&Loaded, Pending)>,
) -> Result<AdapterPullReport, Stop> {
    let site = ctx.site;
    refuse_default_branch(git, p.default_branch, "pull")?;
    site::check_host(&site.manifest, p.copy)?;
    publish::refuse_without_files(ctx, p.copy)?;
    let (mut st, mut pend) = match resumed {
        Some((l, pending)) => (
            PullState::from_order(l)?,
            Some((pending.request, pending.rounds)),
        ),
        None => {
            let eligible = pull_collections(site, p.copy);
            let names = match p.collection {
                None => eligible,
                Some(c) => {
                    let col = site.manifest.collections.get(c).ok_or_else(|| {
                        format!("{}: not a collection in the manifest", quoted(c))
                    })?;
                    if !eligible.iter().any(|e| e == c) {
                        let why = match col.on.get(p.copy) {
                            Some(Access::Link { to, .. }) => format!("links to {to}"),
                            Some(Access::None { .. }) => "gives readers no access".into(),
                            _ => "stays on its host".into(),
                        };
                        return Err(Stop::Failed(format!(
                            "{c}: on {} it {why}, so that copy holds none of its rows",
                            p.copy
                        )));
                    }
                    vec![c.to_string()]
                }
            };
            (
                PullState {
                    names,
                    index: 0,
                    cursor: None,
                    seen: Vec::new(),
                    pages: 0,
                    gathered: BTreeMap::new(),
                },
                None,
            )
        }
    };
    let rec = record::read(site, p.copy)?;
    while st.index < st.names.len() {
        let name = st.names[st.index].clone();
        let col = site
            .manifest
            .collections
            .get(&name)
            .ok_or_else(|| format!("{}: not a collection in the manifest", quoted(&name)))?;
        st.gathered.entry(name.clone()).or_default();
        let images = image_inputs(site, &name, col, p.copy)?;
        loop {
            let (req, rounds) = pend.take().unwrap_or_else(|| {
                let mut r = request("pull", site, p.copy, rec.as_ref());
                if let Value::Obj(o) = &mut r {
                    o.insert("collection".into(), Value::Str(name.clone()));
                    o.insert("kind".into(), Value::Str(kind_name(col.kind).into()));
                    o.insert(
                        "cursor".into(),
                        st.cursor.clone().map_or(Value::Null, Value::Str),
                    );
                    for (k, v) in &images {
                        o.insert(k.to_string(), v.clone());
                    }
                }
                (r, Vec::new())
            });
            let progress = st.progress(p);
            let files = st.files();
            let answer =
                ctx.ask_or_stop("pull", p.copy, &req, &rounds, false, || progress, &files)?;
            let Answer::Page(page) = answer else {
                unreachable!("a pull request gets a page")
            };
            st.pages += 1;
            if st.pages > MAX_PAGES {
                return Err(Stop::Failed(format!("{name}: more than {MAX_PAGES} pages")));
            }
            let g = st.gathered.get_mut(&name).expect("inserted above");
            g.bytes += page.bytes;
            g.rows.extend(page.rows);
            if g.rows.len() > MAX_ROWS || g.bytes > MAX_PULL_BYTES {
                return Err(Stop::Failed(format!(
                    "{name}: the host returned more than {MAX_ROWS} rows or {MAX_PULL_BYTES} bytes; nothing was written"
                )));
            }
            match page.cursor {
                Some(c) => {
                    if st.seen.contains(&c) {
                        return Err(Stop::Failed(format!(
                            "{name}: the adapter returned the same cursor twice; nothing was written"
                        )));
                    }
                    st.seen.push(c.clone());
                    st.cursor = Some(c);
                }
                None => {
                    g.complete = page.complete;
                    break;
                }
            }
        }
        st.index += 1;
        st.cursor = None;
        st.seen.clear();
        st.pages = 0;
    }
    let mut prepared = Vec::new();
    let mut report = AdapterPullReport::default();
    for name in &st.names {
        let col = &site.manifest.collections[name];
        let g = &st.gathered[name];
        if col.kind == Kind::State && !g.complete {
            report.notes.push(format!(
                "{name}: unchanged; the adapter did not say its read of this state collection was complete"
            ));
            continue;
        }
        let input: Vec<Value> = g.rows.iter().map(|r| row_to_input(r, col)).collect();
        prepared.push(site::prepare(
            site,
            name,
            p.copy,
            &input,
            g.complete,
            p.allow_removal,
        )?);
    }
    report.reports = site::write_prepared(site, prepared)?;
    Ok(report)
}

/// `check --adapters`: ask each copy's adapter to describe itself and
/// compare what it supports with the access the manifest declares, and the
/// abilities it serves with every feature the manifest gives it as `use`,
/// and whether it sends files for every image collection the copy writes.
pub fn check_adapters(ctx: &mut Ctx) -> Vec<String> {
    let m = &ctx.site.manifest;
    let mut problems = Vec::new();
    for copy in &m.copies {
        let d = match ctx.describe(copy) {
            Ok(d) => d,
            Err(e) => {
                problems.push(e);
                continue;
            }
        };
        for (name, col) in &m.collections {
            let need = match col.on.get(copy) {
                Some(Access::Write) => "write",
                Some(Access::Form { .. }) => "form",
                _ => continue,
            };
            if !d.access.iter().any(|a| a == need) {
                problems.push(format!(
                    "{name}: the manifest gives {copy} {need} access, but its adapter supports {}",
                    if d.access.is_empty() {
                        "none".to_string()
                    } else {
                        d.access.join(", ")
                    }
                ));
            }
        }
    }
    for copy in &m.copies {
        if let Ok(d) = ctx.describe(copy) {
            problems.extend(publish::feature_problems(ctx.site, copy, &d));
            problems.extend(publish::image_problems(ctx.site, copy, &d));
        }
    }
    problems
}

/// What a resumed command finished with.
pub enum ResumeDone {
    /// The plan, and the file it was written to.
    Plan(Plan, PathBuf),
    Apply(ApplyReport),
    Pull(AdapterPullReport),
}

/// Continue the command a work order stopped, when `ctx.by` is the program
/// the order names. A resumed apply uses the default branch the order
/// recorded, or else `default_branch`; a resumed pull keeps the options it
/// started with.
pub fn resume(
    ctx: &mut Ctx,
    git: &Git,
    dir: &Path,
    default_branch: Option<&str>,
) -> Result<ResumeDone, Stop> {
    let site: &Site = ctx.site;
    let (loaded, state) = agent::resume(site, ctx.adapters, dir, &ctx.by)?;
    if ctx.by.run.is_some() && loaded.order.by.run != ctx.by.run {
        return Err(Stop::Failed(format!(
            "{}: the order belongs to another run",
            loaded.dir.display()
        )));
    }
    let branch = match (&loaded.order.default_branch, default_branch) {
        (Some(a), Some(b)) if a != b => {
            return Err(Stop::Failed(format!(
                "the order was written with --default-branch {}, not {}",
                quoted(a),
                quoted(b)
            )));
        }
        (Some(a), _) => Some(a.clone()),
        (None, b) => b.map(str::to_string),
    };
    ctx.default_branch = branch.clone();
    let default_branch = branch.as_deref();
    let command = loaded.order.command.clone();
    let out = match (command.as_str(), state) {
        ("plan", Resumed::Ready(p)) => publish::plan(ctx, git, Path::new(""), &[], Some(p))
            .map(|(p, out)| ResumeDone::Plan(p, out)),
        ("apply", state) => {
            let (progress, pending) = match state {
                Resumed::Ready(p) => (p.progress.clone(), Some(p)),
                Resumed::WriteMissing { progress, .. } => (progress, None),
            };
            let (plan, digest, r) = publish::apply_resume(&progress, pending)?;
            publish::apply(ctx, git, &plan, default_branch, Some((digest, r)))
                .map(ResumeDone::Apply)
        }
        ("pull", Resumed::Ready(p)) => {
            let (allow_removal, branch) = pull_options(&p.progress);
            let copy = p.copy.clone();
            pull(
                ctx,
                git,
                &AdapterPull {
                    copy: &copy,
                    collection: None,
                    allow_removal,
                    default_branch: branch.as_deref(),
                },
                Some((&loaded, p)),
            )
            .map(ResumeDone::Pull)
        }
        (c, _) => Err(Stop::Failed(format!(
            "{}: a {} order cannot continue",
            loaded.dir.display(),
            quoted(c)
        ))),
    };
    match out {
        Ok(_) | Err(Stop::Agent { .. }) => {
            loaded.finish(site)?;
            out
        }
        // The order stays, and the error names its folder, so a person can
        // find it again, or delete it when an adapter says it holds a secret.
        Err(Stop::Failed(e)) => Err(Stop::Failed(format!(
            "{e}\nthe work order stays in {}",
            loaded.dir.display()
        ))),
    }
}

/// The site a work order belongs to, opened with the state folder the
/// order recorded, which is checked again.
pub fn order_site(dir: &Path) -> Result<Site, String> {
    let (site_dir, state) = agent::order_site(dir)?;
    Site::open(&site_dir)?.with_state(state.as_deref())
}
