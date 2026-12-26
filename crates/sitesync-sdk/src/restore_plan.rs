//! `plan --restore COPY`: read each collection the copy writes with a list
//! read, ask the restore planner which rows git holds that the copy's host
//! lost, and write a plan with one restore step per collection it plans.
//!
//! The command writes to no host. `apply` carries the steps out.

use crate::agent::{Ctx, Loaded, Pending, Stop};
use crate::git::Git;
use crate::json::{self, Value};
use crate::manifest::{Access, Reach};
use crate::protocol::{Answer, MAX_PAGES, MAX_PULL_BYTES, MAX_ROWS, kind_name, obj, row_to_input};
use crate::publish::{Plan, RestoreStep, head, refuse_changes, request, write_file};
use crate::record;
use crate::restore::{self, Decision, ListRead};
use crate::site::{self, Site, quoted};
use crate::sync::{decode, encode, rows_file};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The command name a work order of `plan --restore` carries.
pub const COMMAND: &str = "plan-restore";

/// The collections a restore to `copy` reads: those kept in git that
/// readers write on that copy.
pub fn restore_collections(site: &Site, copy: &str) -> Vec<String> {
    site.manifest
        .collections
        .iter()
        .filter(|(_, c)| c.reach == Reach::Git && matches!(c.on.get(copy), Some(Access::Write)))
        .map(|(n, _)| n.clone())
        .collect()
}

/// One collection's list read, gathered so far.
#[derive(Default)]
struct Gathered {
    rows: Vec<Value>,
    bytes: usize,
    lists: Vec<String>,
    complete: bool,
}

/// Where a `plan --restore` is, kept in its work order's progress.
struct State {
    copy: String,
    commit: String,
    out: PathBuf,
    names: Vec<String>,
    index: usize,
    cursor: Option<String>,
    seen: Vec<String>,
    pages: usize,
    gathered: BTreeMap<String, Gathered>,
}

fn strs(v: &[String]) -> Value {
    Value::Arr(v.iter().map(|x| Value::Str(x.clone())).collect())
}

impl State {
    fn progress(&self) -> Value {
        obj([
            ("copy", Value::Str(self.copy.clone())),
            ("commit", Value::Str(self.commit.clone())),
            ("out", Value::Str(self.out.display().to_string())),
            ("collections", strs(&self.names)),
            ("index", Value::Int(self.index as i64)),
            (
                "cursor",
                self.cursor.clone().map_or(Value::Null, Value::Str),
            ),
            ("seen", strs(&self.seen)),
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
            (
                "lists",
                Value::Obj(
                    self.gathered
                        .iter()
                        .map(|(k, g)| (k.clone(), strs(&g.lists)))
                        .collect(),
                ),
            ),
        ])
    }

    /// The rows gathered so far, one order file per collection.
    fn files(&self) -> Vec<(String, Vec<u8>)> {
        self.gathered
            .iter()
            .map(|(k, g)| (rows_file(k), encode(&g.rows)))
            .collect()
    }

    fn from_order(l: &Loaded) -> Result<State, String> {
        let bad = || "the order's progress is malformed".to_string();
        let Value::Obj(o) = &l.order.progress else {
            return Err(bad());
        };
        let text = |k: &str| match o.get(k) {
            Some(Value::Str(s)) => Ok(s.clone()),
            _ => Err(bad()),
        };
        let list = |v: Option<&Value>| match v {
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
        let (Some(Value::Obj(complete)), Some(Value::Obj(lists))) =
            (o.get("complete"), o.get("lists"))
        else {
            return Err(bad());
        };
        let mut gathered = BTreeMap::new();
        for (k, v) in complete {
            let bytes = l.file(&rows_file(k))?;
            gathered.insert(
                k.clone(),
                Gathered {
                    bytes: bytes.len(),
                    rows: decode(&bytes)?,
                    lists: list(lists.get(k))?,
                    complete: *v == Value::Bool(true),
                },
            );
        }
        if lists.keys().any(|k| !complete.contains_key(k)) {
            return Err(bad());
        }
        Ok(State {
            copy: text("copy")?,
            commit: text("commit")?,
            out: PathBuf::from(text("out")?),
            names: list(o.get("collections"))?,
            index: int("index")?,
            cursor: match o.get("cursor") {
                Some(Value::Str(c)) => Some(c.clone()),
                Some(Value::Null) => None,
                _ => return Err(bad()),
            },
            seen: list(o.get("seen"))?,
            pages: int("pages")?,
            gathered,
        })
    }
}

/// What `plan --restore` planned, and the file it wrote.
pub struct RestorePlanned {
    pub plan: Plan,
    pub out: PathBuf,
}

/// Plan a restore to `copy`. Refuses a copy without a record, an adapter
/// whose `describe` does not say `restore`, and a checkout with uncommitted
/// changes; reads each collection the copy writes with a list read; writes
/// the plan file to `out`. A resumed run continues from its work order.
pub fn plan(
    ctx: &mut Ctx,
    git: &Git,
    out: &Path,
    copy: &str,
    resumed: Option<(&Loaded, Pending)>,
) -> Result<RestorePlanned, Stop> {
    let site = ctx.site;
    site.need_state("plan --restore")?;
    refuse_changes(git, &[])?;
    crate::schema::refuse_mismatch(site, "plan")?;
    let commit = head(git)?;
    let data_commit = crate::publish::data_commit(site, git)?;
    ctx.data = crate::data_root::snapshot(site, git)?;
    let (mut st, mut pend) = match resumed {
        Some((l, p)) => {
            let st = State::from_order(l)?;
            if st.commit != commit {
                return Err(Stop::Failed(
                    "a commit landed after plan --restore stopped for the agent; run it again"
                        .into(),
                ));
            }
            (st, Some((p.request, p.rounds)))
        }
        None => (
            State {
                copy: copy.to_string(),
                commit: commit.clone(),
                out: out.to_path_buf(),
                names: restore_collections(site, copy),
                index: 0,
                cursor: None,
                seen: Vec::new(),
                pages: 0,
                gathered: BTreeMap::new(),
            },
            None,
        ),
    };
    let copy = st.copy.clone();
    site::check_host(&site.manifest, &copy)?;
    if !ctx.describe(&copy)?.restore {
        return Err(Stop::Failed(format!(
            "{copy}: its adapter's describe answer does not say restore, so sitesync cannot restore rows to it"
        )));
    }
    let rec = record::read(site, &copy)?.ok_or_else(|| {
        format!("{copy}: has no record, so there is no host to restore to; publish it first")
    })?;
    let adapter = ctx.entry(&copy)?.program.display().to_string();
    if st.names.is_empty() {
        return Err(Stop::Failed(format!(
            "{copy}: readers write no collection kept in git on this copy, so there is nothing to restore"
        )));
    }
    while st.index < st.names.len() {
        let name = st.names[st.index].clone();
        let col = site
            .manifest
            .collections
            .get(&name)
            .ok_or_else(|| format!("{}: not a collection in the manifest", quoted(&name)))?;
        st.gathered.entry(name.clone()).or_default();
        loop {
            let (req, rounds) = pend.take().unwrap_or_else(|| {
                let mut r = request("pull", site, &copy, Some(&rec));
                if let Value::Obj(o) = &mut r {
                    o.insert("collection".into(), Value::Str(name.clone()));
                    o.insert("kind".into(), Value::Str(kind_name(col.kind).into()));
                    o.insert(
                        "cursor".into(),
                        st.cursor.clone().map_or(Value::Null, Value::Str),
                    );
                    o.insert("lists".into(), Value::Bool(true));
                }
                (r, Vec::new())
            });
            let progress = st.progress();
            let files = st.files();
            let answer =
                ctx.ask_or_stop(COMMAND, &copy, &req, &rounds, false, || progress, &files)?;
            let Answer::Page(page) = answer else {
                unreachable!("a pull request gets a page")
            };
            st.pages += 1;
            if st.pages > MAX_PAGES {
                return Err(Stop::Failed(format!("{name}: more than {MAX_PAGES} pages")));
            }
            let g = st.gathered.get_mut(&name).expect("inserted above");
            for a in page.lists {
                if g.lists.contains(&a) {
                    return Err(Stop::Failed(format!(
                        "{name}: the list read names reader {} twice; nothing was planned",
                        quoted(&a)
                    )));
                }
                g.lists.push(a);
            }
            g.bytes += page.bytes;
            g.rows.extend(page.rows);
            if g.rows.len() > MAX_ROWS || g.bytes > MAX_PULL_BYTES {
                return Err(Stop::Failed(format!(
                    "{name}: the host returned more than {MAX_ROWS} rows or {MAX_PULL_BYTES} bytes; nothing was planned"
                )));
            }
            match page.cursor {
                Some(c) => {
                    if st.seen.contains(&c) {
                        return Err(Stop::Failed(format!(
                            "{name}: the adapter returned the same cursor twice; nothing was planned"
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
    let mut restores = Vec::new();
    let mut notes = Vec::new();
    for name in &st.names {
        let col = &site.manifest.collections[name];
        let g = &st.gathered[name];
        let (git_rows, _) = site.load_rows(name)?;
        let read = ListRead {
            rows: g.rows.iter().map(|r| row_to_input(r, col)).collect(),
            lists: g.lists.clone(),
            complete: g.complete,
        };
        match restore::plan(&git_rows, col, &copy, &read).map_err(|e| format!("{name}: {e}"))? {
            Decision::Skip(why) => notes.push(format!("{name}: nothing planned: {why}")),
            Decision::Restore(p) => {
                if p.readers_left_out > 0 {
                    notes.push(format!(
                        "{name}: left out {} readers whose list exists on the host",
                        p.readers_left_out
                    ));
                }
                if p.no_author > 0 {
                    notes.push(format!(
                        "{name}: left out {} rows without an author id",
                        p.no_author
                    ));
                }
                if p.rows.is_empty() {
                    continue;
                }
                restores.push(RestoreStep {
                    copy: copy.clone(),
                    adapter: adapter.clone(),
                    collection: name.clone(),
                    address: rec.address.clone(),
                    host_id: rec.host_id.clone(),
                    digest: format!("sha256:{}", p.digest),
                    held: p.held,
                    lists: p.lists,
                    rows: p.rows,
                });
            }
        }
    }
    let plan = Plan {
        site: site.manifest.site.clone(),
        commit: st.commit.clone(),
        data_commit,
        steps: Vec::new(),
        pulls: Vec::new(),
        restores,
        restore_notes: notes,
    };
    let mut text = json::to_string(&plan.to_value());
    text.push('\n');
    write_file(&st.out, &text)?;
    Ok(RestorePlanned { plan, out: st.out })
}
