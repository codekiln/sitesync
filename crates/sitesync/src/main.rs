#![forbid(unsafe_code)]
//! The `sitesync` command. It parses arguments, calls the SDK and prints.

use sitesync_sdk::adapter::{self, Adapters};
use sitesync_sdk::agent::{self, Ctx, Stop};
use sitesync_sdk::git::Git;
use sitesync_sdk::json::{self, Value};
use sitesync_sdk::manifest::{Kind, Reach};
use sitesync_sdk::publish::{self, Plan, StepOp};
use sitesync_sdk::restore_plan;
use sitesync_sdk::schema;
use sitesync_sdk::site::{self, PullFrom, PullOutcome, PullReport, Show, Site, quoted};
use sitesync_sdk::sync::{self, AdapterPull, AdapterPullReport, ResumeDone};
use sitesync_sdk::text::printable;
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

mod backup_cmd;
mod media_cmd;
mod stamp_cmd;

const HELP: &str = "\
sitesync: publish one web application to several hosts and keep its readers' data in git

Usage: sitesync <command> [options]

Commands:
  check   Check a site's manifest, rows and records
  pull    Merge one host's rows into the site's data folder
  plan    List the copies whose host does not show their build
  apply   Publish the copies a plan lists, through their adapters
  export  Write the published collections of a site with data for its build
  stamp   Write a build's version, source commit and changelog into the build
  result  Save the output of one tool call of a work order
  resume  Continue a command that stopped for an agent
  order   Show a work order's calls as JSON, for an agent
  media   Check, fetch, push and import the files a site keeps in its media store
  backup  Write or verify a backup folder of a site's rows and uploads
  help    Print help for sitesync or for one command

Options:
  -h, --help     Print help
  -V, --version  Print the version

A site is a folder that holds sitesync.json and data/<collection>.jsonl.
check, pull, plan, apply and resume take --state DIR: a folder outside the
repository that holds the records, plans, work orders and stage in place of
SITE/records/ and SITE/.sitesync/.
A site whose manifest says data keeps its rows in a checkout of their own:
check, pull, plan, apply and export then need --data DIR, and pull, plan,
apply and export need --state DIR outside both checkouts. Such a site prints
counts, ids only with --show-ids and rows only with --show-rows, and its
build reads only the collections that say publish, through sitesync export.
Adapters are chosen in the user's adapters file; see docs/adapters.md.
Run `sitesync help <command>` for a command's options.

Exit status: 0 done, 1 check found problems, 2 error, 3 plan has steps or
pull changed rows (with --detailed-exitcode), 4 an agent must make tool calls.";

const CHECK_HELP: &str = "\
Check a site's manifest, rows and records

Usage: sitesync check [SITE] [--adapters <FILE>]
       sitesync check [SITE] --migrated-from <REV> [--retire <COLLECTION.FIELD>]... [--allow-removal]

Arguments:
  [SITE]  The site folder [default: .]

Options:
  --migrated-from <REV>      Also compare the rows and sitesync-data.json at
                             commit REV with the working files, as a check of a
                             schema migration. For a site with data, REV is a
                             commit of the data checkout
  --retire <COLLECTION.FIELD>
                             With --migrated-from: the migration drops this
                             field's values on purpose; give it once per field
  --allow-removal            With --migrated-from: the migration removes rows
                             on purpose
  --adapters <FILE>          Also ask each copy's adapter what it supports, and
                             compare that with the access and the features the
                             manifest declares
  --adapter-timeout <SECS>   Stop an adapter after this many seconds [default: 300]
  --state <DIR>              Read the records from DIR/records/ instead
  --data <DIR>               For a site whose manifest says data: the folder, in
                             a checkout of the data repository, that holds
                             sitesync-data.json and data/
  --data-default-branch <NAME>
                             The data checkout's default branch
                             [default: its refs/remotes/origin/HEAD]
  --show-ids                 For a site with data, also print row ids
  --show-rows                For a site with data, also print rows

Reads SITE/sitesync.json, SITE/data/*.jsonl, SITE/records/*.json and the
instructions SITE/ai/<feature>.md of each ai feature, and reports every
row, record or file that breaks the manifest. Exits 1 when
it finds a problem. Without --adapters it starts no program, opens no
network connection and writes nothing.

check reports a problem when the manifest's schema and the schema in
sitesync-data.json differ: the data root's file for a site with data,
else SITE/sitesync-data.json (a site with no such file is at schema 1).

With --migrated-from REV, check also reports a schema that did not go up
by exactly one, a row at REV missing now (unless --allow-removal), a row
or tombstone REV lacks, a tombstone at REV missing now, a row whose
author_id, author_name, created_at or source_url changed, and a field that
held a value at REV and holds none now unless --retire names it. It
prints, for each collection, how many rows changed and how many rows held
each retired field. It names the rows only for a site without data, or
with --show-ids.";

const PULL_HELP: &str = "\
Merge one host's rows into the site's data folder

Usage: sitesync pull [SITE] --from <COPY> [options] [ROWS_FILE]

Arguments:
  [SITE]       The site folder [default: .]
  [ROWS_FILE]  A JSON list of rows, or {\"rows\": [...], \"complete\": true}.
               Without it, the rows are read through the copy's adapter.

Options:
  --from <COPY>              The copy the rows came from; sitesync stamps it on every row
  --collection <NAME>        Pull only this collection. With a rows file it defaults
                             to the file name COPY-NAME.json
  --complete                 The rows file is everything the host holds; needed for a
                             state collection
  --allow-removal            Accept a read that removes more than half of the host's rows
  --allow-large-files        Accept a pull that adds more than 200 files or 64 MiB of files
  --allow-dirty              For a site with data, pull into rows files that have
                             uncommitted changes
  --detailed-exitcode        Exit 3 when the pull changed a file in the data folder, and 1
                             when it was not a full copy of the host; see below
  --default-branch <NAME>    The default branch [default: refs/remotes/origin/HEAD]
  --adapters <FILE>          The adapters file [default: $XDG_CONFIG_HOME/sitesync/adapters.json,
                             then ~/.config/sitesync/adapters.json]
  --adapter-timeout <SECS>   Stop an adapter after this many seconds [default: 300]
  --state <DIR>              Keep records, plans, work orders and the stage in DIR,
                             a folder outside the repository, in place of
                             SITE/records/ and SITE/.sitesync/
  --data <DIR>               For a site whose manifest says data: the folder, in
                             a checkout of the data repository, that holds
                             sitesync-data.json and data/
  --data-default-branch <NAME>
                             The data checkout's default branch
                             [default: its refs/remotes/origin/HEAD]
  --show-ids                 For a site with data, also print row ids
  --show-rows                For a site with data, also print rows

pull refuses to run on the default branch: run it on a branch and merge
its rows through a pull request. For a site with data, the branch that
matters is the data checkout's, and pull stops, writing nothing, when the
data checkout's branch, commit or rows files change while it runs.

Through an adapter, pull reads every collection kept in git whose access
on COPY is write or form, follows every page, and writes all the rows
files together only after every collection was read and checked. A state
collection whose read the adapter did not call complete is left unchanged.

An append collection gains the rows git lacks. A state collection's rows
from COPY are replaced by the rows read. Writes only
SITE/data/<collection>.jsonl, and SITE/data/files/ for an uploaded image.

For a site whose manifest names a media store, pull writes nothing to
SITE/data/files/. Before it writes any rows file it asks the store which
files the rows newly name it holds, sends the others, then reads every one
of them back and requires the hash in its name; when any step fails it
writes no rows file and exits 2. The store program comes from the stores
entry of the adapters file; without one, pull starts no program. Prints + for a new row, ~ for a changed
row, - for a removed row, and ! for a skipped row with the reason.

With --detailed-exitcode, pull exits 0 when it changed no file and 3 when
it changed at least one, in both cases only when every collection's read
was complete and no row was skipped for its schema. Otherwise it exits 1,
whether or not it wrote rows. Exit 2 and exit 4 keep their meaning. A
rows file is a complete read only with --complete or \"complete\": true.";

const PLAN_HELP: &str = "\
List the copies whose host does not show their build

Usage: sitesync plan [SITE] [--copy <COPY>]... [--out <FILE>] [--detailed-exitcode]
       sitesync plan [SITE] --restore <COPY> [--out <FILE>] [--detailed-exitcode]

Arguments:
  [SITE]  The site folder [default: .]

Options:
  --copy <COPY>              Plan only this copy; give it once per copy [default: every copy]
  --restore <COPY>           Plan putting back the rows git holds from COPY that its
                             host lost, in place of publishing
  --out <FILE>               Where to write the plan [default: plan.json in the state folder,
                             SITE/.sitesync/ or --state DIR]
  --detailed-exitcode        Exit 3 when the plan has steps
  --adapters <FILE>          The adapters file
  --adapter-timeout <SECS>   Stop an adapter after this many seconds [default: 300]
  --state <DIR>              Keep records, plans, work orders and the stage in DIR,
                             a folder outside the repository, in place of
                             SITE/records/ and SITE/.sitesync/
  --data <DIR>               For a site whose manifest says data: the folder, in
                             a checkout of the data repository, that holds
                             sitesync-data.json and data/
  --data-default-branch <NAME>
                             The data checkout's default branch
                             [default: its refs/remotes/origin/HEAD]
  --show-ids                 For a site with data, also print row ids
  --show-rows                For a site with data, also print rows

The build of each copy is SITE/dist/<copy>/, or DIR/dist/<copy>/ with
--state DIR. plan asks each copy's
adapter for the digest the host shows and compares it with the build's
digest and the copy's record in SITE/records/<copy>.json. A copy the host
does not show gets a publish step; a copy that shows the build but has a
missing or stale record gets a record step. plan writes to no host and
refuses a checkout with uncommitted changes. It prints each step with
its adapter's path, and nothing when there is nothing to do.

Under each publish, plan prints the host abilities the copy will be
granted, with every connector server and tool; apply grants exactly those.
plan refuses a copy whose adapter does not serve a feature the manifest
gives it as use, and a copy that uses a feature whose build lacks
sitesync.json byte for byte.

With --restore COPY, plan reads each collection readers write on COPY
through its adapter, which must say restore, and plans a restore step for
each collection where git holds every row the host holds. A step lists the
rows git holds from COPY that the host lacks, leaving out every reader
whose list exists on the host and every row without an author id. plan
prints COPY's record address and host id, then every row each step would
write, and why it planned nothing for a collection.

For a site with data, plan needs the data checkout clean on its default
branch and records its commit as data_commit. It computes the export from
that commit's rows and refuses, exiting 2, when DIR/export/ is missing or
differs: run sitesync export and build again. plan --restore needs no export.";

const EXPORT_HELP: &str = "\
Write the published collections of a site with data for its build

Usage: sitesync export [SITE] --data <DIR> --state <DIR>

Arguments:
  [SITE]  The site folder [default: .]

Options:
  --data <DIR>               The folder, in a checkout of the data repository,
                             that holds sitesync-data.json and data/
  --data-default-branch <NAME>
                             The data checkout's default branch
  --state <DIR>              The state folder; the export is DIR/export/

A collection of a site whose manifest says data is private unless it says
\"publish\": true. export writes DIR/export/ anew, replacing what an earlier
export left:

  data/<collection>.jsonl  each published collection's rows, without tombstones
  files/<sha256>.<ext>     each upload those rows name, from the verified media
                           folder (DIR/media/), or from the data root's
                           data/files/ for a site without media

Nothing of a private collection enters it, not even a file only a private
row names. Give the build this folder as its only data input, such as
mise run site:build --export DIR/export. plan refuses an export that differs
from the data checkout's commit.

A published row keeps its author metadata (author_id, author_name,
created_at, source_url), which a build can show.

export removes the earlier export first, so a failed export leaves none.
Exits 2 when a published rows file holds a row check would report, naming
the collection and a count only. Exits 1 and names each upload that is
missing or does not hash to its name.";

const APPLY_HELP: &str = "\
Publish the copies a plan lists, through their adapters

Usage: sitesync apply [SITE] <PLAN> [--default-branch <NAME>]

Arguments:
  [SITE]  The site folder [default: .]
  <PLAN>  A plan file that sitesync plan wrote

Options:
  --default-branch <NAME>    The default branch [default: refs/remotes/origin/HEAD]
  --adapters <FILE>          The adapters file
  --adapter-timeout <SECS>   Stop an adapter after this many seconds [default: 300]
  --state <DIR>              Keep records, plans, work orders and the stage in DIR,
                             a folder outside the repository, in place of
                             SITE/records/ and SITE/.sitesync/
  --data <DIR>               For a site whose manifest says data: the folder, in
                             a checkout of the data repository, that holds
                             sitesync-data.json and data/
  --data-default-branch <NAME>
                             The data checkout's default branch
                             [default: its refs/remotes/origin/HEAD]
  --show-ids                 For a site with data, also print row ids
  --show-rows                For a site with data, also print rows

apply refuses a plan when HEAD is not the plan's commit, when the
checkout has changes other than the records the plan writes, when HEAD
is not the tip of the default branch, and when a build's digest differs
from the plan's. For each step it asks the host for status first, so a
copy that already shows the build is not published again. It writes a
copy's record only after the host shows the planned digest, and leaves
the records as uncommitted changes for you to commit. With --state, it
writes the records to DIR/records/ and nothing inside the checkout.

For a site with data, apply also refuses a plan when the data checkout is
not at the plan's data_commit, has uncommitted changes or is off its
default branch.";

const RESULT_HELP: &str = "\
Save the output of one tool call of a work order

Usage: sitesync result <ORDER> <N> [FILE] [--failed]

Arguments:
  <ORDER>  The work order's folder, as the last line of the stopped command named it
  <N>      The call's number, counted from 1
  [FILE]   The tool's raw output [default: standard input]. An agent passes
           the output on standard input, so it is never written to a file

Options:
  --failed  The call failed; FILE holds its error

A result is saved once. Save the output exactly as the tool returned it.

sitesync keeps each work order's hash in $XDG_STATE_HOME/sitesync/orders, or
~/.local/state/sitesync/orders, and accepts an order only when its hash
there matches. Run every command of one order with the same HOME and
XDG_STATE_HOME.";

const RESUME_HELP: &str = "\
Continue a command that stopped for an agent

Usage: sitesync resume <ORDER> [--adapters <FILE>] [--default-branch <NAME>]

Arguments:
  <ORDER>  The work order's folder

Options:
  --adapters <FILE>          The adapters file the stopped command's last line names
  --default-branch <NAME>    The default branch, for a resumed apply whose order recorded none
  --adapter-timeout <SECS>   Stop an adapter after this many seconds [default: 300]
  --state <DIR>              Must be the state folder the order recorded; resume uses
                             that folder without it
  --show-ids                 For a site with data, also print row ids
  --show-rows                For a site with data, also print rows

resume refuses an order that changed after sitesync wrote it. It checks
every call against the adapter's allowlist again, and for a publish it
repeats every check apply makes. For a site with data it uses the data
root the order recorded, and refuses the order when either checkout moved
or the data checkout changed since. When a call has no saved result it lists
the missing calls; when a write call has none it asks the host for status
before anything is written again. Then it sends the results to the
adapter and continues plan, apply or pull where it stopped.

When a command stops for an agent, its last line is
{\"order\":…,\"adapters\":…}. Pass that adapters file to --adapters.
resume refuses an order written with another adapters file than the one
it loads, before it starts any adapter, and names both files. It never
loads the file an order names.

An order names the program that resumes it. resume refuses an order that
names sitesync-live: continue it with `sitesync-live resume ORDER`.

sitesync keeps each work order's hash in $XDG_STATE_HOME/sitesync/orders, or
~/.local/state/sitesync/orders, and accepts an order only when its hash
there matches. Run every command of one order with the same HOME and
XDG_STATE_HOME.";

const ORDER_HELP: &str = "\
Show a work order's calls as JSON, for an agent

Usage: sitesync order show <ORDER>

Arguments:
  <ORDER>  The work order's folder

After the same hash check resume makes, prints one JSON object:
{\"by\":…,\"agent\":…,\"adapters\":…,\"calls\":[{\"n\":1,\"tool\":…,\"args\":{…},\"write\":…,\"missing\":…},…]}
by is the program that resumes the order, sitesync or sitesync-live.
agent is claude-code or codex, the agent whose tools the calls name.
adapters is the adapters file the order was written with; resume refuses
the order with any other file. It is null for a live harness order.
missing is true for a call whose result is not saved yet. order show
changes nothing.

sitesync keeps each work order's hash in $XDG_STATE_HOME/sitesync/orders, or
~/.local/state/sitesync/orders, and accepts an order only when its hash
there matches. Run every command of one order with the same HOME and
XDG_STATE_HOME.";

fn kind_text(k: Kind) -> &'static str {
    match k {
        Kind::Append => "append",
        Kind::State => "state",
    }
}

/// How a command ended, when it did not fail.
enum Done {
    Ok,
    Problems,
    Steps,
    Agent,
}

/// The options that choose and run adapters, and the folders a command
/// reads and writes beside the site.
struct AdapterOpts {
    file: Option<PathBuf>,
    timeout: Duration,
    state: Option<PathBuf>,
    /// `--data`: the data root of a site whose manifest says `data`.
    data: Option<PathBuf>,
    /// `--data-default-branch`.
    data_branch: Option<String>,
    show: Show,
}

/// Open a site with the `--state` folder and the `--data` root, if given.
fn open_site(dir: &Path, opts: &AdapterOpts) -> Result<Site, String> {
    Ok(Site::open(dir)?
        .with_data(opts.data.as_deref(), opts.data_branch.as_deref())?
        .with_state(opts.state.as_deref())?
        .with_show(opts.show))
}

fn caller_env() -> BTreeMap<String, String> {
    ["PATH", "HOME"]
        .iter()
        .filter_map(|k| std::env::var(k).ok().map(|v| (k.to_string(), v)))
        .collect()
}

fn git_for(dir: &Path, adapters: Option<&Adapters>) -> Git {
    let env = adapters
        .and_then(|a| a.git_env.clone())
        .unwrap_or_else(caller_env);
    Git::new(dir, env)
}

/// The person's order-hash folder, from `XDG_STATE_HOME` and `HOME` alone.
fn orders_dir() -> Result<PathBuf, String> {
    let xdg = std::env::var("XDG_STATE_HOME").ok();
    let home = std::env::var("HOME").ok();
    agent::locate_orders(xdg.as_deref(), home.as_deref()).ok_or_else(|| {
        "no folder for work order hashes: set HOME or XDG_STATE_HOME to an absolute folder"
            .to_string()
    })
}

fn load_adapters(dir: &Path, opts: &AdapterOpts) -> Result<Adapters, String> {
    let xdg = std::env::var("XDG_CONFIG_HOME").ok();
    let home = std::env::var("HOME").ok();
    let path = adapter::locate(opts.file.as_deref(), xdg.as_deref(), home.as_deref())
        .ok_or("no adapters file: give --adapters FILE")?;
    let tree = git_for(dir, None)
        .toplevel()
        .or_else(|_| std::fs::canonicalize(dir).map_err(|e| e.to_string()))?;
    Adapters::load(&path, &tree)
}

/// The options of `check --migrated-from`.
struct MigratedFrom {
    rev: String,
    retire: Vec<schema::Retired>,
    allow_removal: bool,
}

fn print_migration(r: &schema::MigrationReport, show_ids: bool) {
    println!(
        "migration from {}: schema {} to {}",
        &r.commit[..r.commit.len().min(12)],
        r.from,
        r.to
    );
    for c in &r.collections {
        println!(
            "  {}: {} changed, {} missing, {} added, {} tombstones missing, {} with a changed identity",
            c.name,
            c.changed,
            c.missing.len(),
            c.added.len(),
            c.missing_tombstones.len(),
            c.identity_changed.len()
        );
        for (f, n) in &c.retired {
            println!("  {}.{f}: retired; {n} rows held a value", c.name);
        }
        if !show_ids {
            continue;
        }
        for (label, ids) in [
            ("missing", &c.missing),
            ("added", &c.added),
            ("tombstone missing", &c.missing_tombstones),
            ("identity changed", &c.identity_changed),
        ] {
            for id in ids {
                println!("  {label} {}", quoted(id));
            }
        }
    }
}

fn check(
    dir: &Path,
    adapters: bool,
    migrated: Option<&MigratedFrom>,
    opts: &AdapterOpts,
) -> Result<Done, String> {
    let s = open_site(dir, opts)?;
    let mut r = site::check(&s)?;
    if let Some(m) = migrated {
        // check_migration moves to the data checkout for a site with data.
        let git = git_for(dir, None);
        let mr = schema::check_migration(
            &s,
            &git,
            &schema::Migration {
                rev: &m.rev,
                retire: &m.retire,
                allow_removal: m.allow_removal,
            },
        )?;
        print_migration(&mr, s.shows_ids());
        r.problems.extend(mr.problems);
    }
    if adapters {
        let a = load_adapters(dir, opts)?;
        let mut ctx = Ctx::new(&s, &a, &orders_dir()?, opts.timeout)?;
        r.problems.extend(sync::check_adapters(&mut ctx));
    }
    println!("check {}: copies {}", r.site, r.copies.join(", "));
    for c in &r.collections {
        let on: Vec<String> = c.on.iter().map(|(h, a)| format!("{h} {a}")).collect();
        let rows = if c.reach == Reach::HostOnly {
            "kept on its host".to_string()
        } else if c.rows.is_empty() {
            "no rows".to_string()
        } else {
            let n: Vec<String> = c
                .rows
                .iter()
                .map(|(h, n)| format!("{n} from {h}"))
                .collect();
            format!("rows: {}", n.join(", "))
        };
        println!(
            "  {} ({}): {}; {rows}",
            c.name,
            kind_text(c.kind),
            on.join("; ")
        );
    }
    for f in &r.features {
        let on: Vec<String> = f.on.iter().map(|(h, e)| format!("{h} {e}")).collect();
        let needs = match &f.connector {
            Some((server, tools)) => format!(
                "{}: {} ({})",
                f.ability.name(),
                printable(server),
                tools.join(", ")
            ),
            None => f.ability.name().to_string(),
        };
        println!("  {} (feature, needs {needs}): {}", f.name, on.join("; "));
    }
    for s in &r.secrets {
        let on: Vec<String> = s.on.iter().map(|(h, a)| format!("{h} {a}")).collect();
        println!("  {} (secret): {}", s.name, on.join("; "));
    }
    for p in &grouped(&s, &r.problems) {
        println!("problem: {}", printable(p));
    }
    if r.problems.is_empty() {
        println!("check {}: ok", r.site);
        Ok(Done::Ok)
    } else {
        println!("check {}: {} problems", r.site, r.problems.len());
        Ok(Done::Problems)
    }
}

/// The problems to print: as they are, or, for a site with `data` without
/// --show-ids, each distinct problem once with how many rows it holds for,
/// since a problem names no row there.
fn grouped(s: &Site, problems: &[String]) -> Vec<String> {
    if s.shows_ids() {
        return problems.to_vec();
    }
    let mut counts: Vec<(String, usize)> = Vec::new();
    for p in problems {
        match counts.iter_mut().find(|(q, _)| q == p) {
            Some((_, n)) => *n += 1,
            None => counts.push((p.clone(), 1)),
        }
    }
    counts
        .into_iter()
        .map(|(p, n)| {
            if n == 1 {
                p
            } else {
                format!("{p} ({n} times)")
            }
        })
        .collect()
}

fn print_pull(s: &Site, r: &PullReport) {
    if !s.shows_ids() {
        print_private_pull(r);
        return;
    }
    println!(
        "pull {} {} from {}: {} rows in, {} new, {} changed, {} removed, {} skipped",
        r.site,
        r.collection,
        r.host,
        r.rows_in,
        r.new.len(),
        r.changed.len(),
        r.removed.len(),
        r.skipped.len()
    );
    // A site with `data` given --show-ids and not --show-rows prints each
    // row's id alone.
    let line = |row: &sitesync_sdk::merge::Row| {
        if s.shows_rows() {
            printable(&json::to_string(&Value::Obj(row.clone())))
        } else {
            match row.get("id") {
                Some(Value::Str(id)) => quoted(id),
                _ => "-".into(),
            }
        }
    };
    for row in &r.new {
        println!("+ {}", line(row));
    }
    for row in &r.changed {
        println!("~ {}", line(row));
    }
    for id in &r.removed {
        println!("- {}", quoted(id));
    }
    for (id, why) in &r.skipped {
        let which = if id.is_empty() {
            "a row".into()
        } else {
            quoted(id)
        };
        println!("! skipped {which}: {}", quoted(why));
    }
    print_left_out(r);
    match r.written {
        Some(n) => println!("{}: wrote {n} rows", r.path.display()),
        None => println!("{}: unchanged", r.path.display()),
    }
}

/// The rows a pull left out: those git holds a tombstone for, and those
/// written under another schema. Counts only, so a site with `data` may
/// print them.
fn print_left_out(r: &PullReport) {
    if r.left_out > 0 {
        println!(
            "left out {} removed {}: git holds a tombstone for each",
            r.left_out,
            if r.left_out == 1 { "row" } else { "rows" }
        );
    }
    for (schema, n) in &r.schema_skipped {
        println!(
            "skipped {n} {} written under schema {schema}; bring {} in through a rows file in the current shape",
            if *n == 1 { "row" } else { "rows" },
            if *n == 1 { "it" } else { "them" }
        );
    }
}

/// A pull of a site with `data`: counts per collection and rule, ids only
/// with --show-ids, rows only with --show-rows.
fn print_private_pull(r: &PullReport) {
    println!(
        "pull {} {} from {}: {} rows in, {} new, {} changed, {} removed, {} skipped",
        r.site,
        r.collection,
        r.host,
        r.rows_in,
        r.new.len(),
        r.changed.len(),
        r.removed.len(),
        r.skipped.len()
    );
    let mut why: BTreeMap<&str, usize> = BTreeMap::new();
    for (_, reason) in &r.skipped {
        *why.entry(reason.as_str()).or_default() += 1;
    }
    for (reason, n) in why {
        let rows = if n == 1 { "row" } else { "rows" };
        println!("! skipped {n} {rows}: {}", quoted(reason));
    }
    print_left_out(r);
    match r.written {
        Some(n) => println!("{}: wrote {n} rows", r.path.display()),
        None => println!("{}: unchanged", r.path.display()),
    }
}

fn print_adapter_pull(s: &Site, r: &AdapterPullReport) {
    for p in &r.reports {
        print_pull(s, p);
    }
    for n in &r.notes {
        println!("{}", printable(n));
    }
    if r.files_written > 0 {
        println!("data/files: wrote {} files", r.files_written);
    }
    if r.files_read_back > 0 {
        println!(
            "media store: sent {} files, read back {} with the hash in their name",
            r.files_stored, r.files_read_back
        );
    }
    if s.shows_ids() {
        for n in &r.files_removed {
            println!("data/files: removed {n}, which no row names");
        }
    } else if !r.files_removed.is_empty() {
        println!(
            "data/files: removed {} files, which no row names",
            r.files_removed.len()
        );
    }
    if r.ignored_files > 0 {
        println!("ignored file lines that no row names: {}", r.ignored_files);
    }
}

fn print_plan(site: &Site, p: &Plan, out: &Path) {
    for s in &p.steps {
        let what = match s.op {
            StepOp::Publish => format!(
                "publish {} -> {}",
                s.from.as_deref().unwrap_or("(no copy)"),
                s.to
            ),
            StepOp::Record => format!("record {}", s.to),
        };
        println!("{}: {what} (adapter {})", s.copy, printable(&s.adapter));
        let uses = site.manifest.uses(&s.copy);
        if s.op == StepOp::Publish && !uses.is_empty() {
            println!("  grants: {}", printable(&uses.text()));
        }
    }
    if !p.steps.is_empty() {
        println!(
            "plan {}: {} steps; wrote {}",
            p.site,
            p.steps.len(),
            out.display()
        );
    }
}

/// A row's printed form: its id, author id and time, then its fields.
fn restore_row_line(row: &sitesync_sdk::merge::Row) -> String {
    let s = |k: &str| match row.get(k) {
        Some(Value::Str(v)) => v.clone(),
        _ => "-".to_string(),
    };
    let fields: BTreeMap<String, Value> = row
        .iter()
        .filter(|(k, _)| {
            !matches!(
                k.as_str(),
                "id" | "host" | "host_id" | "author_id" | "created_at"
            )
        })
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    format!(
        "  {} author {} time {}: {}",
        s("id"),
        s("author_id"),
        s("created_at"),
        json::to_string(&Value::Obj(fields))
    )
}

fn print_restore_plan(s: &Site, p: &Plan, out: &Path) {
    if !s.shows_ids() {
        print_private_restore_plan(p, out);
        return;
    }
    if let Some(first) = p.restores.first() {
        println!(
            "{}: record address {} host_id {}",
            first.copy,
            printable(&first.address),
            printable(&first.host_id)
        );
    }
    for r in &p.restores {
        println!(
            "{}: restore {}, {} rows (adapter {})",
            r.copy,
            r.collection,
            r.rows.len(),
            printable(&r.adapter)
        );
        for row in &r.rows {
            if s.shows_rows() {
                println!("{}", printable(&restore_row_line(row)));
            } else {
                let id = match row.get("id") {
                    Some(Value::Str(v)) => v.as_str(),
                    _ => "-",
                };
                println!("  {}", printable(id));
            }
        }
    }
    for n in &p.restore_notes {
        println!("{}", printable(n));
    }
    if p.restores.is_empty() {
        println!("plan {}: nothing to restore", p.site);
    } else {
        println!(
            "plan {}: {} restore steps; wrote {}",
            p.site,
            p.restores.len(),
            out.display()
        );
    }
}

/// A restore plan of a site with `data`: how many rows each step writes,
/// and no id, field value or author.
fn print_private_restore_plan(p: &Plan, out: &Path) {
    for r in &p.restores {
        println!(
            "{}: restore {}, {} rows (adapter {})",
            r.copy,
            r.collection,
            r.rows.len(),
            printable(&r.adapter)
        );
    }
    if !p.restore_notes.is_empty() {
        println!(
            "{} collections not planned; --show-ids prints why",
            p.restore_notes.len()
        );
    }
    if p.restores.is_empty() {
        println!("plan {}: nothing to restore", p.site);
    } else {
        println!(
            "plan {}: {} restore steps; wrote {}",
            p.site,
            p.restores.len(),
            out.display()
        );
    }
}

fn print_apply(r: &publish::ApplyReport) {
    for l in &r.lines {
        println!("{}", printable(l));
    }
    if !r.records.is_empty() {
        println!("commit these records:");
        for p in &r.records {
            println!("  {}", p.display());
        }
    }
}

/// Print the calls an agent must make, then, as the last line, the work
/// order's folder and the adapters file the command loaded, as a JSON object.
fn print_agent(dir: &Path, adapters: &Path, calls: &[sitesync_sdk::protocol::Call]) {
    println!("An agent must make these tool calls exactly as written (`sitesync order show ORDER`");
    println!("prints them as JSON), save each raw output on standard input with");
    println!("`sitesync result ORDER N` (add --failed for a call that failed), then run");
    println!("`sitesync resume ORDER --adapters FILE` with the adapters file the last line names.");
    for (n, c) in calls.iter().enumerate() {
        println!(
            "call {}: {} {}",
            n + 1,
            printable(&c.tool),
            printable(&json::to_string(&c.args))
        );
    }
    let mut o = BTreeMap::new();
    o.insert("order".to_string(), Value::Str(dir.display().to_string()));
    o.insert(
        "adapters".to_string(),
        Value::Str(adapters.display().to_string()),
    );
    println!("{}", printable(&json::to_string(&Value::Obj(o))));
}

fn stopped<T>(r: Result<T, Stop>, adapters: &Adapters) -> Result<Result<T, Done>, String> {
    match r {
        Ok(t) => Ok(Ok(t)),
        Err(Stop::Failed(e)) => Err(e),
        Err(Stop::Agent { dir, calls }) => {
            print_agent(&dir, &adapters.path, &calls);
            Ok(Err(Done::Agent))
        }
    }
}

struct PullArgs {
    dir: PathBuf,
    copy: String,
    collection: Option<String>,
    file: Option<PathBuf>,
    complete: bool,
    allow_removal: bool,
    allow_large_files: bool,
    default_branch: Option<String>,
    allow_dirty: bool,
    detailed: bool,
}

/// The exit a pull ends with: with `--detailed-exitcode`, 0 for a full copy
/// that changed nothing, 3 for a full copy that changed a file, and 1 for a
/// pull that was not a full copy. The line printed names collections and
/// counts only, never a row.
fn pull_done(detailed: bool, outcome: PullOutcome, incomplete: &[String], schema: usize) -> Done {
    if !detailed {
        return Done::Ok;
    }
    match outcome {
        PullOutcome::Unchanged => Done::Ok,
        PullOutcome::Changed => Done::Steps,
        PullOutcome::Partial => {
            let mut why = Vec::new();
            if !incomplete.is_empty() {
                why.push(format!("incomplete read of {}", incomplete.join(", ")));
            }
            if schema > 0 {
                why.push(format!("{schema} rows skipped for their schema"));
            }
            println!("pull: not a full copy: {}", why.join("; "));
            Done::Problems
        }
    }
}

fn adapter_pull_done(r: &AdapterPullReport) -> Done {
    pull_done(
        r.detailed_exitcode,
        r.outcome(),
        &r.incomplete,
        r.schema_skipped(),
    )
}

fn pull(a: &PullArgs, opts: &AdapterOpts) -> Result<Done, String> {
    let s = open_site(&a.dir, opts)?;
    if let Some(file) = &a.file {
        let git = git_for(&a.dir, None);
        let r = site::pull(
            &s,
            &PullFrom {
                host: &a.copy,
                collection: a.collection.as_deref(),
                file,
                complete: a.complete,
                allow_removal: a.allow_removal,
                git: &git,
                default_branch: a.default_branch.as_deref(),
                allow_dirty: a.allow_dirty,
            },
        )?;
        print_pull(&s, &r);
        let incomplete = if r.complete {
            Vec::new()
        } else {
            vec![r.collection.clone()]
        };
        let schema = r.schema_skipped.values().sum();
        return Ok(pull_done(a.detailed, r.outcome(), &incomplete, schema));
    }
    if a.complete {
        return Err("--complete applies to a rows file; an adapter says itself whether its read is complete".into());
    }
    // The state folder and the default branch are refused before any
    // adapter starts.
    s.need_state("pull")?;
    site::refuse_pull_on_default(&s, &git_for(&a.dir, None), a.default_branch.as_deref())?;
    let adapters = load_adapters(&a.dir, opts)?;
    let git = git_for(&a.dir, Some(&adapters));
    let mut ctx = Ctx::new(&s, &adapters, &orders_dir()?, opts.timeout)?;
    ctx.default_branch = a.default_branch.clone();
    let r = sync::pull(
        &mut ctx,
        &git,
        &AdapterPull {
            copy: &a.copy,
            collection: a.collection.as_deref(),
            allow_removal: a.allow_removal,
            allow_large_files: a.allow_large_files,
            default_branch: a.default_branch.as_deref(),
            allow_dirty: a.allow_dirty,
            detailed_exitcode: a.detailed,
        },
        None,
    );
    Ok(match stopped(r, &adapters)? {
        Ok(r) => {
            print_adapter_pull(&s, &r);
            adapter_pull_done(&r)
        }
        Err(d) => d,
    })
}

fn plan(a: &PlanArgs, opts: &AdapterOpts) -> Result<Done, String> {
    let dir = &a.dir;
    let s = open_site(dir, opts)?;
    let adapters = load_adapters(dir, opts)?;
    let git = git_for(dir, Some(&adapters));
    let out = match &a.out {
        Some(o) => o.clone(),
        None => publish::default_plan_path(&s)?,
    };
    let (detailed, only) = (a.detailed, &a.only);
    let mut ctx = Ctx::new(&s, &adapters, &orders_dir()?, opts.timeout)?;
    if let Some(copy) = &a.restore {
        return Ok(
            match stopped(
                restore_plan::plan(&mut ctx, &git, &out, copy, None),
                &adapters,
            )? {
                Ok(r) => {
                    print_restore_plan(&s, &r.plan, &r.out);
                    if detailed && !r.plan.restores.is_empty() {
                        Done::Steps
                    } else {
                        Done::Ok
                    }
                }
                Err(d) => d,
            },
        );
    }
    Ok(
        match stopped(publish::plan(&mut ctx, &git, &out, only, None), &adapters)? {
            Ok((p, out)) => {
                print_plan(&s, &p, &out);
                if detailed && !p.steps.is_empty() {
                    Done::Steps
                } else {
                    Done::Ok
                }
            }
            Err(d) => d,
        },
    )
}

fn apply(
    dir: &Path,
    plan_file: &Path,
    default_branch: Option<&str>,
    opts: &AdapterOpts,
) -> Result<Done, String> {
    let s = open_site(dir, opts)?;
    let adapters = load_adapters(dir, opts)?;
    let git = git_for(dir, Some(&adapters));
    let mut ctx = Ctx::new(&s, &adapters, &orders_dir()?, opts.timeout)?;
    ctx.default_branch = default_branch.map(str::to_string);
    Ok(
        match stopped(
            publish::apply(&mut ctx, &git, plan_file, default_branch, None),
            &adapters,
        )? {
            Ok(r) => {
                print_apply(&r);
                Done::Ok
            }
            Err(d) => d,
        },
    )
}

fn result(order: &Path, n: &str, file: Option<&Path>, failed: bool) -> Result<Done, String> {
    let n: usize = n
        .parse()
        .map_err(|_| format!("{}: not a call number", quoted(n)))?;
    let orders = orders_dir()?;
    let s = sync::order_site(&orders, order)?;
    let cap = sitesync_sdk::protocol::MAX_RESULT as u64 + 1;
    let mut bytes = Vec::new();
    match file {
        Some(f) => {
            std::fs::File::open(f)
                .and_then(|h| h.take(cap).read_to_end(&mut bytes))
                .map_err(|e| format!("{}: {e}", f.display()))?;
        }
        None => {
            std::io::stdin()
                .take(cap)
                .read_to_end(&mut bytes)
                .map_err(|e| format!("standard input: {e}"))?;
        }
    }
    let p = agent::save_result(&s, &orders, order, n, &bytes, failed)?;
    println!("saved {}", p.display());
    Ok(Done::Ok)
}

fn resume(order: &Path, default_branch: Option<&str>, opts: &AdapterOpts) -> Result<Done, String> {
    let s = sync::order_site(&orders_dir()?, order)?.with_show(opts.show);
    if let Some(given) = &opts.state
        && Some(given) != s.state.as_ref()
    {
        return Err(format!(
            "--state {}: the order was written with another state folder",
            given.display()
        ));
    }
    let dir = s.dir.clone();
    let adapters = load_adapters(&dir, opts)?;
    let git = git_for(&dir, Some(&adapters));
    let mut ctx = Ctx::new(&s, &adapters, &orders_dir()?, opts.timeout)?;
    Ok(
        match stopped(
            sync::resume(&mut ctx, &git, order, default_branch),
            &adapters,
        )? {
            Ok(ResumeDone::Plan(p, out)) => {
                print_plan(&s, &p, &out);
                Done::Ok
            }
            Ok(ResumeDone::RestorePlan(p, out)) => {
                print_restore_plan(&s, &p, &out);
                Done::Ok
            }
            Ok(ResumeDone::Apply(r)) => {
                print_apply(&r);
                Done::Ok
            }
            Ok(ResumeDone::Pull(r)) => {
                print_adapter_pull(&s, &r);
                adapter_pull_done(&r)
            }
            Err(d) => d,
        },
    )
}

/// `sitesync export`: print counts per collection and the folder. A
/// missing upload is named: a published row names it, so the build would
/// show the name anyway.
fn export(dir: &Path, opts: &AdapterOpts) -> Result<Done, String> {
    let site = open_site(dir, opts)?;
    let r = sitesync_sdk::export::export(&site)?;
    if !r.missing.is_empty() {
        for (_, why) in &r.missing {
            eprintln!("missing upload {}", printable(why));
        }
        println!(
            "export: {} uploads the published rows name are missing or damaged; wrote no export to {}",
            r.missing.len(),
            r.dir.display()
        );
        return Ok(Done::Problems);
    }
    for (name, n) in &r.contents.counts {
        println!("published {name}: {n} rows");
    }
    for name in &r.contents.private {
        println!("private {name}: left out");
    }
    println!(
        "export: {} files, written to {}",
        r.contents.files.len(),
        r.dir.display()
    );
    Ok(Done::Ok)
}

fn order_show(order: &Path) -> Result<Done, String> {
    let l = agent::read_order(&orders_dir()?, order)?;
    println!("{}", json::to_string(&agent::show(&l)?));
    Ok(Done::Ok)
}

struct PlanArgs {
    dir: PathBuf,
    out: Option<PathBuf>,
    detailed: bool,
    only: Vec<String>,
    restore: Option<String>,
}

enum Run {
    Help(&'static str),
    Check(PathBuf, bool, Option<MigratedFrom>, AdapterOpts),
    OrderShow(PathBuf),
    Pull(PullArgs, AdapterOpts),
    Plan(PlanArgs, AdapterOpts),
    Apply(PathBuf, PathBuf, Option<String>, AdapterOpts),
    Result(PathBuf, String, Option<PathBuf>, bool),
    Resume(PathBuf, Option<String>, AdapterOpts),
    Media(Vec<String>),
    Export(PathBuf, AdapterOpts),
    Backup(Vec<String>),
    Stamp(Vec<String>),
}

fn topic(c: &str) -> Option<&'static str> {
    match c {
        "check" => Some(CHECK_HELP),
        "pull" => Some(PULL_HELP),
        "plan" => Some(PLAN_HELP),
        "apply" => Some(APPLY_HELP),
        "export" => Some(EXPORT_HELP),
        "result" => Some(RESULT_HELP),
        "resume" => Some(RESUME_HELP),
        "order" => Some(ORDER_HELP),
        "media" => Some(media_cmd::HELP),
        "backup" => Some(backup_cmd::HELP),
        "stamp" => Some(stamp_cmd::HELP),
        _ => None,
    }
}

fn parse(args: Vec<String>) -> Result<Run, String> {
    let mut it = args.into_iter();
    let cmd = match it.next() {
        None => return Ok(Run::Help(HELP)),
        Some(c) => c,
    };
    match cmd.as_str() {
        "-h" | "--help" => return Ok(Run::Help(HELP)),
        "help" => {
            return match it.next() {
                None => Ok(Run::Help(HELP)),
                Some(c) => topic(&c)
                    .map(Run::Help)
                    .ok_or(format!("no command {}", quoted(&c))),
            };
        }
        "media" => return Ok(Run::Media(it.collect())),
        "backup" => return Ok(Run::Backup(it.collect())),
        "stamp" => return Ok(Run::Stamp(it.collect())),
        c if topic(c).is_some() => {}
        other => return Err(format!("no command {}\n\n{HELP}", quoted(other))),
    }
    let usage = topic(&cmd).unwrap_or(HELP);
    let c = cmd.as_str();
    let mut positional: Vec<PathBuf> = Vec::new();
    let (mut host, mut collection, mut out, mut branch, mut adapters, mut timeout) =
        (None, None, None, None, None, None);
    let (mut complete, mut allow_removal, mut detailed, mut failed) = (false, false, false, false);
    let mut allow_large_files = false;
    let mut used_adapters = false;
    let mut only: Vec<String> = Vec::new();
    let mut restore: Option<String> = None;
    let mut state: Option<PathBuf> = None;
    let (mut data, mut data_branch) = (None, None);
    let (mut allow_dirty, mut show) = (false, Show::default());
    let mut migrated_from: Option<String> = None;
    let mut retire: Vec<schema::Retired> = Vec::new();
    while let Some(a) = it.next() {
        let mut val = || it.next().ok_or(format!("{a} needs a value"));
        let adapter_cmd = matches!(c, "check" | "pull" | "plan" | "apply" | "resume");
        match a.as_str() {
            "-h" | "--help" => return Ok(Run::Help(usage)),
            "--from" if c == "pull" => host = Some(val()?),
            "--collection" if c == "pull" => collection = Some(val()?),
            "--complete" if c == "pull" => complete = true,
            "--allow-removal" if matches!(c, "pull" | "check") => allow_removal = true,
            "--migrated-from" if c == "check" => migrated_from = Some(val()?),
            "--retire" if c == "check" => retire.push(schema::Retired::parse(&val()?)?),
            "--allow-large-files" if c == "pull" => allow_large_files = true,
            "--default-branch" if matches!(c, "pull" | "apply" | "resume") => branch = Some(val()?),
            "--out" if c == "plan" => out = Some(PathBuf::from(val()?)),
            "--detailed-exitcode" if matches!(c, "plan" | "pull") => detailed = true,
            "--copy" if c == "plan" => only.push(val()?),
            "--restore" if c == "plan" => restore = Some(val()?),
            "--failed" if c == "result" => failed = true,
            "--data" if matches!(c, "check" | "pull" | "plan" | "apply" | "export") => {
                data = Some(PathBuf::from(val()?));
            }
            "--data-default-branch"
                if matches!(c, "check" | "pull" | "plan" | "apply" | "export") =>
            {
                data_branch = Some(val()?);
            }
            "--allow-dirty" if c == "pull" => allow_dirty = true,
            "--show-ids" if adapter_cmd => show.ids = true,
            "--show-rows" if adapter_cmd => show.rows = true,
            "--state" if adapter_cmd || c == "export" => state = Some(PathBuf::from(val()?)),
            "--adapters" if adapter_cmd => {
                adapters = Some(PathBuf::from(val()?));
                used_adapters = true;
            }
            "--adapter-timeout" if adapter_cmd => {
                let v = val()?;
                let secs: u64 = v.parse().ok().filter(|s| *s > 0).ok_or(format!(
                    "--adapter-timeout: {} is not a number of seconds",
                    quoted(&v)
                ))?;
                timeout = Some(Duration::from_secs(secs));
            }
            s if s.starts_with('-') => {
                return Err(format!("unknown option {}\n\n{usage}", quoted(s)));
            }
            _ => positional.push(PathBuf::from(a)),
        }
    }
    let opts = AdapterOpts {
        file: adapters,
        timeout: timeout.unwrap_or(adapter::DEFAULT_TIMEOUT),
        state,
        data,
        data_branch,
        show,
    };
    let site_and =
        |mut p: Vec<PathBuf>, what: &str| -> Result<(PathBuf, Option<PathBuf>), String> {
            match p.len() {
                0 => Ok((PathBuf::from("."), None)),
                1 => Ok((PathBuf::from("."), Some(p.remove(0)))),
                2 => {
                    let second = p.remove(1);
                    Ok((p.remove(0), Some(second)))
                }
                _ => Err(format!("{cmd} takes a site folder and {what}\n\n{usage}")),
            }
        };
    match c {
        "check" => {
            let dir = match positional.len() {
                0 => PathBuf::from("."),
                1 => positional.remove(0),
                _ => return Err(format!("check takes one site folder\n\n{usage}")),
            };
            let migrated = match migrated_from {
                Some(rev) => Some(MigratedFrom {
                    rev,
                    retire,
                    allow_removal,
                }),
                None if !retire.is_empty() || allow_removal => {
                    return Err(format!(
                        "--retire and --allow-removal go with --migrated-from REV\n\n{usage}"
                    ));
                }
                None => None,
            };
            Ok(Run::Check(dir, used_adapters, migrated, opts))
        }
        "plan" => {
            let dir = match positional.len() {
                0 => PathBuf::from("."),
                1 => positional.remove(0),
                _ => return Err(format!("plan takes one site folder\n\n{usage}")),
            };
            if restore.is_some() && !only.is_empty() {
                return Err(format!(
                    "plan takes --restore or --copy, not both\n\n{usage}"
                ));
            }
            Ok(Run::Plan(
                PlanArgs {
                    dir,
                    out,
                    detailed,
                    only,
                    restore,
                },
                opts,
            ))
        }
        "export" => match positional.len() {
            0 => Ok(Run::Export(PathBuf::from("."), opts)),
            1 => Ok(Run::Export(positional.remove(0), opts)),
            _ => Err(format!("export takes one site folder\n\n{usage}")),
        },
        "apply" => match site_and(positional, "one plan file")? {
            (dir, Some(plan)) => Ok(Run::Apply(dir, plan, branch, opts)),
            _ => Err(format!("apply needs a plan file\n\n{usage}")),
        },
        "result" => {
            if !(2..=3).contains(&positional.len()) {
                return Err(format!(
                    "result takes an order folder, a call number and a file\n\n{usage}"
                ));
            }
            let order = positional.remove(0);
            let n = positional.remove(0).to_string_lossy().into_owned();
            Ok(Run::Result(order, n, positional.pop(), failed))
        }
        "order" => match positional.len() {
            2 if positional[0] == Path::new("show") => Ok(Run::OrderShow(positional.remove(1))),
            _ => Err(format!("usage: sitesync order show ORDER\n\n{usage}")),
        },
        "resume" => match positional.len() {
            1 => Ok(Run::Resume(positional.remove(0), branch, opts)),
            _ => Err(format!("resume takes one order folder\n\n{usage}")),
        },
        _ => {
            // pull: [SITE] [ROWS_FILE]. With one argument, a folder is the
            // site and a file is the rows file.
            let (dir, file) = match positional.len() {
                0 => (PathBuf::from("."), None),
                1 if positional[0].is_dir() => (positional.remove(0), None),
                1 => (PathBuf::from("."), Some(positional.remove(0))),
                2 => {
                    let file = positional.remove(1);
                    (positional.remove(0), Some(file))
                }
                _ => {
                    return Err(format!(
                        "pull takes a site folder and at most one rows file\n\n{usage}"
                    ));
                }
            };
            let copy = host.ok_or(format!("pull needs --from COPY\n\n{usage}"))?;
            Ok(Run::Pull(
                PullArgs {
                    dir,
                    copy,
                    collection,
                    file,
                    complete,
                    allow_removal,
                    allow_large_files,
                    default_branch: branch,
                    allow_dirty,
                    detailed,
                },
                opts,
            ))
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if matches!(args.first().map(String::as_str), Some("-V" | "--version")) {
        println!("sitesync {}", sitesync_sdk::VERSION);
        return ExitCode::SUCCESS;
    }
    let result = parse(args).and_then(|run| match run {
        Run::Help(text) => {
            println!("{text}");
            Ok(Done::Ok)
        }
        Run::Check(dir, adapters, migrated, opts) => {
            check(&dir, adapters, migrated.as_ref(), &opts)
        }
        Run::OrderShow(order) => order_show(&order),
        Run::Pull(a, opts) => pull(&a, &opts),
        Run::Plan(a, opts) => plan(&a, &opts),
        Run::Apply(dir, plan_file, branch, opts) => {
            apply(&dir, &plan_file, branch.as_deref(), &opts)
        }
        Run::Result(order, n, file, failed) => result(&order, &n, file.as_deref(), failed),
        Run::Resume(order, branch, opts) => resume(&order, branch.as_deref(), &opts),
        Run::Media(args) => media_cmd::run(args),
        Run::Export(dir, opts) => export(&dir, &opts),
        Run::Backup(args) => backup_cmd::run(args),
        Run::Stamp(args) => stamp_cmd::run(args),
    });
    match result {
        Ok(Done::Ok) => ExitCode::SUCCESS,
        Ok(Done::Problems) => ExitCode::from(1),
        Ok(Done::Steps) => ExitCode::from(3),
        Ok(Done::Agent) => ExitCode::from(4),
        Err(e) => {
            // Messages quote input through quoted(), and adapter text goes
            // through printable(), so neither can write raw escape sequences.
            eprintln!("sitesync: {}", printable(&e));
            ExitCode::from(2)
        }
    }
}
