//! `apply`'s restore steps: put back on a copy's host the rows a plan from
//! `plan --restore` lists, and check by reading the host that it holds them.
//!
//! Each step reads the host with a list read before it writes, goes on only
//! when the host holds the plan's rows plus some planned rows, sends only
//! the planned rows the host still lacks, and reads the host again after
//! the adapter answers. That last read, not the adapter's count, decides
//! whether the step succeeded.

use crate::agent::{Ctx, Loaded, Round, Stop};
use crate::json::Value;
use crate::manifest::Collection;
use crate::merge::{Row, author_id};
use crate::protocol::{Answer, MAX_PAGES, MAX_PULL_BYTES, MAX_ROWS, kind_name, obj, row_to_input};
use crate::publish::{ApplyReport, Checked, RestoreStep, request};
use crate::record::{self, Record};
use crate::restore::{self, Decision, ListRead, host_digest};
use crate::restore_plan::restore_collections;
use crate::site::quoted;
use crate::sync::{decode, encode, rows_file};
use std::collections::{BTreeMap, BTreeSet};

/// Where a restore step is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// The list read before the write.
    Before,
    /// The `restore` request.
    Write,
    /// The list read after the write.
    After,
}

impl Phase {
    fn name(self) -> &'static str {
        match self {
            Phase::Before => "before",
            Phase::Write => "write",
            Phase::After => "after",
        }
    }
    fn from_name(s: &str) -> Option<Phase> {
        match s {
            "before" => Some(Phase::Before),
            "write" => Some(Phase::Write),
            "after" => Some(Phase::After),
            _ => None,
        }
    }
}

/// One list read, gathered so far.
#[derive(Default, Clone)]
struct Gathered {
    rows: Vec<Value>,
    bytes: usize,
    lists: Vec<String>,
    cursor: Option<String>,
    seen: Vec<String>,
    pages: usize,
}

fn strs(v: &[String]) -> Value {
    Value::Arr(v.iter().map(|x| Value::Str(x.clone())).collect())
}

/// Where a resumed `apply` goes on among the restore steps.
pub struct RestoreResume {
    pub index: usize,
    phase: Phase,
    pending: Option<(Value, Vec<Round>)>,
    read: Gathered,
}

/// Read a restore order's progress. With no `pending` request, a write
/// call has no saved result, so the step starts again from its read
/// before the write, which finds the rows the host already holds.
pub fn resume_of(
    progress: &BTreeMap<String, Value>,
    loaded: &Loaded,
    pending: Option<(Value, Vec<Round>)>,
) -> Result<RestoreResume, String> {
    let bad = || "the order's progress is malformed".to_string();
    let (Some(Value::Int(index)), Some(Value::Str(phase))) =
        (progress.get("restore"), progress.get("phase"))
    else {
        return Err(bad());
    };
    let index = usize::try_from(*index).map_err(|_| bad())?;
    let phase = Phase::from_name(phase).ok_or_else(bad)?;
    let Some(pending) = pending else {
        return Ok(RestoreResume {
            index,
            phase: Phase::Before,
            pending: None,
            read: Gathered::default(),
        });
    };
    let read = if phase == Phase::Write {
        Gathered::default()
    } else {
        let Some(Value::Obj(r)) = progress.get("read") else {
            return Err(bad());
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
        let (Some(Value::Str(collection)), Some(Value::Int(pages))) =
            (r.get("collection"), r.get("pages"))
        else {
            return Err(bad());
        };
        let bytes = loaded.file(&rows_file(collection))?;
        Gathered {
            bytes: bytes.len(),
            rows: decode(&bytes)?,
            lists: list(r.get("lists"))?,
            cursor: match r.get("cursor") {
                Some(Value::Str(c)) => Some(c.clone()),
                Some(Value::Null) => None,
                _ => return Err(bad()),
            },
            seen: list(r.get("seen"))?,
            pages: usize::try_from(*pages).map_err(|_| bad())?,
        }
    };
    Ok(RestoreResume {
        index,
        phase,
        pending: Some(pending),
        read,
    })
}

fn s<'a>(r: &'a Row, k: &str) -> &'a str {
    match r.get(k) {
        Some(Value::Str(v)) => v,
        _ => "",
    }
}

/// Check a restore step from the plan file against git, which has not
/// changed since the plan: every row to write is git's row with that id,
/// came from this copy by a pull and names its author; every held row is in
/// git; and the step's digest is the digest of the held rows and the lists.
fn check_step(step: &RestoreStep, git: &[Row]) -> Result<(), String> {
    let what = format!("{} {}", step.copy, step.collection);
    let by_id: BTreeMap<&str, &Row> = git.iter().map(|r| (s(r, "id"), r)).collect();
    let mut ids = BTreeSet::new();
    for r in &step.rows {
        let id = s(r, "id");
        if !ids.insert(id) {
            return Err(format!(
                "{what}: the plan lists {} twice; run plan --restore again",
                quoted(id)
            ));
        }
        if by_id.get(id) != Some(&r) {
            return Err(format!(
                "{what}: the plan's row {} is not the row git holds; run plan --restore again",
                quoted(id)
            ));
        }
        if s(r, "host") != step.copy
            || s(r, "host_id").is_empty()
            || id != format!("{}:{}", step.copy, s(r, "host_id"))
            || !author_id(s(r, "author_id"))
        {
            return Err(format!(
                "{what}: the plan's row {} did not come from {} with an author id, so it is never restored",
                quoted(id),
                step.copy
            ));
        }
    }
    let mut held = Vec::new();
    for id in &step.held {
        match by_id.get(id.as_str()) {
            Some(r) if !ids.contains(id.as_str()) => held.push(*r),
            _ => {
                return Err(format!(
                    "{what}: the plan says the host held {}, which git lacks or the plan also writes; run plan --restore again",
                    quoted(id)
                ));
            }
        }
    }
    let lists: BTreeSet<String> = step.lists.iter().cloned().collect();
    if lists.len() != step.lists.len() || held.len() != step.held.len() {
        return Err(format!(
            "{what}: the plan names a held row or a list twice; run plan --restore again"
        ));
    }
    if step.digest != format!("sha256:{}", host_digest(&held, &lists)) {
        return Err(format!(
            "{what}: the step's digest does not match the rows and lists it names; run plan --restore again"
        ));
    }
    Ok(())
}

/// What a list read shows of the host, through the restore planner: the ids
/// of the rows it holds and the readers whose list exists. Anything the
/// planner would not plan from, such as a row git lacks, means the host
/// changed since the plan.
fn host_view(
    git: &[Row],
    col: &Collection,
    step: &RestoreStep,
    read: &Gathered,
) -> Result<(BTreeSet<String>, BTreeSet<String>), String> {
    let what = format!("{} {}", step.copy, step.collection);
    let lr = ListRead {
        rows: read.rows.iter().map(|r| row_to_input(r, col)).collect(),
        lists: read.lists.clone(),
        complete: true,
    };
    match restore::host_now(git, col, &step.copy, &lr).map_err(|e| format!("{what}: {e}"))? {
        Decision::Restore(p) => Ok((p.held.into_iter().collect(), p.lists.into_iter().collect())),
        Decision::Skip(why) => Err(format!(
            "{what}: the host changed since the plan: {why}; run plan --restore again"
        )),
    }
}

/// The planned rows the host still lacks, when the host holds the plan's
/// rows plus some planned rows and each planned reader whose list now
/// exists holds exactly that reader's planned rows; otherwise why not.
fn missing(
    step: &RestoreStep,
    held: &BTreeSet<String>,
    lists: &BTreeSet<String>,
) -> Result<Vec<Row>, String> {
    let what = format!("{} {}", step.copy, step.collection);
    let changed = |why: String| {
        Err(format!(
            "{what}: the host changed since the plan: {why}; run plan --restore again"
        ))
    };
    let planned: BTreeMap<&str, &str> = step
        .rows
        .iter()
        .map(|r| (s(r, "id"), s(r, "author_id")))
        .collect();
    if let Some(id) = step.held.iter().find(|i| !held.contains(*i)) {
        return changed(format!("it no longer holds {}", quoted(id)));
    }
    if let Some(a) = step.lists.iter().find(|a| !lists.contains(*a)) {
        return changed(format!("reader {}'s list is gone", quoted(a)));
    }
    let was: BTreeSet<&str> = step.held.iter().map(String::as_str).collect();
    let mut by_author: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for id in held.iter().map(String::as_str).filter(|i| !was.contains(i)) {
        let Some(a) = planned.get(id) else {
            return changed(format!("it holds {}, which the plan does not", quoted(id)));
        };
        by_author.entry(a).or_default().insert(id);
    }
    let old: BTreeSet<&str> = step.lists.iter().map(String::as_str).collect();
    for a in lists
        .iter()
        .map(String::as_str)
        .filter(|a| !old.contains(a))
    {
        let want: BTreeSet<&str> = planned
            .iter()
            .filter(|(_, au)| **au == a)
            .map(|(id, _)| *id)
            .collect();
        if want.is_empty() {
            return changed(format!("reader {} started a list", quoted(a)));
        }
        if by_author.get(a) != Some(&want) {
            return changed(format!(
                "reader {} started a list that is not exactly the planned rows",
                quoted(a)
            ));
        }
    }
    Ok(step
        .rows
        .iter()
        .filter(|r| !held.contains(s(r, "id")))
        .cloned()
        .collect())
}

/// Require the host to hold exactly the plan's rows plus every planned row,
/// and lists for exactly the plan's readers plus every planned reader.
fn check_after(
    step: &RestoreStep,
    held: &BTreeSet<String>,
    lists: &BTreeSet<String>,
) -> Result<(), String> {
    let what = format!("{} {}", step.copy, step.collection);
    let want_held: BTreeSet<String> = step
        .held
        .iter()
        .cloned()
        .chain(step.rows.iter().map(|r| s(r, "id").to_string()))
        .collect();
    if let Some(id) = want_held.iter().find(|i| !held.contains(*i)) {
        return Err(format!(
            "{what}: after the restore the host lacks {}, so the restore is incomplete",
            quoted(id)
        ));
    }
    if let Some(id) = held.iter().find(|i| !want_held.contains(*i)) {
        return Err(format!(
            "{what}: after the restore the host holds {}, which the plan did not write",
            quoted(id)
        ));
    }
    let want_lists: BTreeSet<String> = step
        .lists
        .iter()
        .cloned()
        .chain(step.rows.iter().map(|r| s(r, "author_id").to_string()))
        .collect();
    if &want_lists != lists {
        return Err(format!(
            "{what}: after the restore the host's reader lists are not the plan's readers and the planned readers"
        ));
    }
    Ok(())
}

/// The progress a restore order carries.
fn progress(
    checked: &Checked,
    index: usize,
    phase: Phase,
    step: &RestoreStep,
    g: &Gathered,
) -> Value {
    obj([
        ("plan", Value::Str(checked.plan_path.display().to_string())),
        ("plan_digest", Value::Str(checked.plan_digest.clone())),
        ("restore", Value::Int(index as i64)),
        ("phase", Value::Str(phase.name().into())),
        (
            "read",
            obj([
                ("collection", Value::Str(step.collection.clone())),
                ("cursor", g.cursor.clone().map_or(Value::Null, Value::Str)),
                ("seen", strs(&g.seen)),
                ("pages", Value::Int(g.pages as i64)),
                ("lists", strs(&g.lists)),
            ]),
        ),
    ])
}

/// Make one list read of the step's collection, continuing from `g` and a
/// pending request when resumed.
#[allow(clippy::too_many_arguments)]
fn list_read(
    ctx: &mut Ctx,
    checked: &Checked,
    index: usize,
    phase: Phase,
    step: &RestoreStep,
    col: &Collection,
    rec: &Record,
    g: &mut Gathered,
    pend: &mut Option<(Value, Vec<Round>)>,
) -> Result<(), Stop> {
    let site = ctx.site;
    let name = &step.collection;
    loop {
        let (req, rounds) = pend.take().unwrap_or_else(|| {
            let mut r = request("pull", site, &step.copy, Some(rec));
            if let Value::Obj(o) = &mut r {
                o.insert("collection".into(), Value::Str(name.clone()));
                o.insert("kind".into(), Value::Str(kind_name(col.kind).into()));
                o.insert(
                    "cursor".into(),
                    g.cursor.clone().map_or(Value::Null, Value::Str),
                );
                o.insert("lists".into(), Value::Bool(true));
            }
            (r, Vec::new())
        });
        let pr = progress(checked, index, phase, step, g);
        let files = vec![(rows_file(name), encode(&g.rows))];
        let answer = ctx.ask_or_stop("apply", &step.copy, &req, &rounds, false, || pr, &files)?;
        let Answer::Page(page) = answer else {
            unreachable!("a pull request gets a page")
        };
        g.pages += 1;
        if g.pages > MAX_PAGES {
            return Err(Stop::Failed(format!("{name}: more than {MAX_PAGES} pages")));
        }
        for a in page.lists {
            if g.lists.contains(&a) {
                return Err(Stop::Failed(format!(
                    "{name}: the list read names reader {} twice; nothing more was written",
                    quoted(&a)
                )));
            }
            g.lists.push(a);
        }
        g.bytes += page.bytes;
        g.rows.extend(page.rows);
        if g.rows.len() > MAX_ROWS || g.bytes > MAX_PULL_BYTES {
            return Err(Stop::Failed(format!(
                "{name}: the host returned more than {MAX_ROWS} rows or {MAX_PULL_BYTES} bytes; nothing more was written"
            )));
        }
        match page.cursor {
            Some(c) => {
                if g.seen.contains(&c) {
                    return Err(Stop::Failed(format!(
                        "{name}: the adapter returned the same cursor twice; nothing more was written"
                    )));
                }
                g.seen.push(c.clone());
                g.cursor = Some(c);
            }
            None => {
                if !page.complete {
                    return Err(Stop::Failed(format!(
                        "{} {name}: the host's read is not complete, so sitesync cannot tell what it holds; nothing more was written",
                        step.copy
                    )));
                }
                return Ok(());
            }
        }
    }
}

/// Carry out the plan's restore steps from `resume`, or from the first.
pub fn run(
    ctx: &mut Ctx,
    checked: &Checked,
    report: &mut ApplyReport,
    mut resume: Option<RestoreResume>,
) -> Result<(), Stop> {
    let site = ctx.site;
    let plan = &checked.plan;
    let start = resume.as_ref().map_or(0, |r| r.index);
    for (i, step) in plan.restores.iter().enumerate().skip(start) {
        let (mut phase, mut pend, mut g) = match resume.take() {
            Some(r) if r.index == i => (r.phase, r.pending, r.read),
            _ => (Phase::Before, None, Gathered::default()),
        };
        let copy = &step.copy;
        let name = &step.collection;
        let what = format!("{copy} {name}");
        if !restore_collections(site, copy).contains(name) {
            return Err(Stop::Failed(format!(
                "{what}: readers do not write this collection kept in git on {copy}, so it is never restored"
            )));
        }
        let col = &site.manifest.collections[name];
        let rec = record::read(site, copy)?
            .ok_or_else(|| format!("{copy}: has no record, so there is no host to restore to"))?;
        if rec.host_id != step.host_id {
            return Err(Stop::Failed(format!(
                "{what}: the record now names host_id {}, and the plan was made for {}; run plan --restore again",
                quoted(&rec.host_id),
                quoted(&step.host_id)
            )));
        }
        if !ctx.describe(copy)?.restore {
            return Err(Stop::Failed(format!(
                "{copy}: its adapter's describe answer does not say restore, so sitesync cannot restore rows to it"
            )));
        }
        let (git, _) = site.load_rows(name)?;
        let hide = |r: Result<(), String>| hidden(site, &what, r);
        hide(check_step(step, &git))?;
        let mut sent = None;
        if phase == Phase::Before {
            list_read(ctx, checked, i, phase, step, col, &rec, &mut g, &mut pend)?;
            let (held, lists) = host_view(&git, col, step, &g)
                .map_err(|e| hidden(site, &what, Err(e)).expect_err("an error stays an error"))?;
            let rows = missing(step, &held, &lists)
                .map_err(|e| hidden(site, &what, Err(e)).expect_err("an error stays an error"))?;
            if rows.is_empty() {
                hide(check_after(step, &held, &lists))?;
                report.lines.push(format!(
                    "{what}: the host already holds all {} planned rows",
                    step.rows.len()
                ));
                continue;
            }
            sent = Some(rows);
            phase = Phase::Write;
            g = Gathered::default();
        }
        if phase == Phase::Write {
            // A resumed write sends the request that stopped, with the
            // saved results, and repeats no read of the host before it.
            let (req, rounds) = match pend.take() {
                Some(p) => p,
                None => {
                    let rows = sent.as_deref().unwrap_or(&step.rows);
                    let schema = ctx
                        .describe(copy)?
                        .row_schema
                        .then_some(site.manifest.schema);
                    (
                        step.request_rows(&site.manifest.site, &rec, rows, schema)?,
                        Vec::new(),
                    )
                }
            };
            let n = sent_rows(step, &req)?;
            let pr = progress(checked, i, Phase::Write, step, &g);
            let answer = ctx.ask_or_stop("apply", copy, &req, &rounds, true, || pr, &[])?;
            step.check_answer_for(&answer, n)?;
            phase = Phase::After;
        }
        if phase == Phase::After {
            list_read(ctx, checked, i, phase, step, col, &rec, &mut g, &mut pend)?;
            let (held, lists) = host_view(&git, col, step, &g)
                .map_err(|e| hidden(site, &what, Err(e)).expect_err("an error stays an error"))?;
            hide(check_after(step, &held, &lists))?;
            report.lines.push(format!(
                "{what}: restored; the host now holds all {} planned rows",
                step.rows.len()
            ));
        }
    }
    Ok(())
}

/// For a site with `data` without --show-ids, a check's error, which names
/// rows, is saved under the state folder and replaced by its file's path.
fn hidden(site: &crate::site::Site, what: &str, r: Result<(), String>) -> Result<(), String> {
    match r {
        Err(e) if !site.shows_ids() => Err(
            match crate::agent::save_program_text(site, "restore", "apply", &e) {
                Ok(p) => format!(
                    "{what}: the restore check failed; the reason names rows, so it is saved in {}",
                    p.display()
                ),
                Err(save) => format!(
                    "{what}: the restore check failed; the reason names rows and could not be saved: {save}"
                ),
            },
        ),
        r => r,
    }
}

/// The number of rows a `restore` request carries, each a planned row.
fn sent_rows(step: &RestoreStep, req: &Value) -> Result<usize, String> {
    let bad = || {
        format!(
            "{} {}: the restore request is malformed",
            step.copy, step.collection
        )
    };
    let Value::Obj(o) = req else {
        return Err(bad());
    };
    let Some(Value::Arr(rows)) = o.get("rows") else {
        return Err(bad());
    };
    for r in rows {
        let Value::Obj(r) = r else { return Err(bad()) };
        if !step.rows.contains(r) {
            return Err(bad());
        }
    }
    Ok(rows.len())
}
