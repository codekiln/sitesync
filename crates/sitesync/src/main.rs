#![forbid(unsafe_code)]
//! The `sitesync` command. It parses arguments, calls the SDK and prints.

use sitesync_sdk::json::{self, Value};
use sitesync_sdk::manifest::{Kind, Reach};
use sitesync_sdk::site::{self, PullFrom, Site, quoted};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const HELP: &str = "\
sitesync: publish one web application to several hosts and keep its readers' data in git

Usage: sitesync <command> [options]

Commands:
  check  Check a site's manifest and rows
  pull   Merge rows that one host returned into the site's data folder
  help   Print help for sitesync or for one command

Options:
  -h, --help     Print help
  -V, --version  Print the version

A site is a folder that holds sitesync.json and data/<collection>.jsonl.
Run `sitesync help <command>` for a command's options.";

const CHECK_HELP: &str = "\
Check a site's manifest and rows

Usage: sitesync check [SITE]

Arguments:
  [SITE]  The site folder [default: .]

Reads SITE/sitesync.json and SITE/data/*.jsonl and reports every row or
file that breaks the manifest. Exits 1 when it finds a problem. Opens no
network connection and writes nothing.";

const PULL_HELP: &str = "\
Merge rows that one host returned into the site's data folder

Usage: sitesync pull [SITE] --from <HOST> [--collection <NAME>] [--complete] [--allow-removal] <ROWS_FILE>

Arguments:
  [SITE]       The site folder [default: .]
  <ROWS_FILE>  A JSON list of rows, or {\"rows\": [...], \"complete\": true}

Options:
  --from <HOST>        The copy the rows came from; sitesync stamps it on every row
  --collection <NAME>  The collection; defaults to the file name HOST-NAME.json
  --complete           The rows are everything the host holds; needed for a state collection
  --allow-removal      Accept a read that removes more than half of the host's rows

An append collection gains the rows git lacks. A state collection's rows
from HOST are replaced by the rows given. Writes only
SITE/data/<collection>.jsonl. Prints + for a new row, ~ for a changed
row, - for a removed row, and ! for a skipped row with the reason.";

fn kind_text(k: Kind) -> &'static str {
    match k {
        Kind::Append => "append",
        Kind::State => "state",
    }
}

fn check(dir: &Path) -> Result<bool, String> {
    let s = Site::open(dir)?;
    let r = site::check(&s)?;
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
    for p in &r.problems {
        println!("problem: {p}");
    }
    if r.problems.is_empty() {
        println!("check {}: ok", r.site);
    } else {
        println!("check {}: {} problems", r.site, r.problems.len());
    }
    Ok(r.problems.is_empty())
}

fn pull(dir: &Path, from: &PullFrom) -> Result<(), String> {
    let s = Site::open(dir)?;
    let r = site::pull(&s, from)?;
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
    for row in &r.new {
        println!("+ {}", json::to_string(&Value::Obj(row.clone())));
    }
    for row in &r.changed {
        println!("~ {}", json::to_string(&Value::Obj(row.clone())));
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
    match r.written {
        Some(n) => println!("{}: wrote {n} rows", r.path.display()),
        None => println!("{}: unchanged", r.path.display()),
    }
    Ok(())
}

enum Run {
    Help(&'static str),
    Check(PathBuf),
    Pull {
        dir: PathBuf,
        host: String,
        collection: Option<String>,
        file: PathBuf,
        complete: bool,
        allow_removal: bool,
    },
}

fn parse(args: Vec<String>) -> Result<Run, String> {
    let mut it = args.into_iter();
    let cmd = match it.next() {
        None => return Ok(Run::Help(HELP)),
        Some(c) => c,
    };
    let topic = |c: &str| match c {
        "check" => Some(CHECK_HELP),
        "pull" => Some(PULL_HELP),
        _ => None,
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
        "check" | "pull" => {}
        other => return Err(format!("no command {}\n\n{HELP}", quoted(other))),
    }
    let usage = topic(&cmd).unwrap_or(HELP);
    let (mut positional, mut host, mut collection) = (Vec::new(), None, None);
    let (mut complete, mut allow_removal) = (false, false);
    while let Some(a) = it.next() {
        let mut val = || it.next().ok_or(format!("{a} needs a value"));
        match a.as_str() {
            "-h" | "--help" => return Ok(Run::Help(usage)),
            "--from" if cmd == "pull" => host = Some(val()?),
            "--collection" if cmd == "pull" => collection = Some(val()?),
            "--complete" if cmd == "pull" => complete = true,
            "--allow-removal" if cmd == "pull" => allow_removal = true,
            s if s.starts_with('-') => {
                return Err(format!("unknown option {}\n\n{usage}", quoted(s)));
            }
            _ => positional.push(PathBuf::from(a)),
        }
    }
    if cmd == "check" {
        return match positional.len() {
            0 => Ok(Run::Check(PathBuf::from("."))),
            1 => Ok(Run::Check(positional.remove(0))),
            _ => Err(format!("check takes one site folder\n\n{usage}")),
        };
    }
    let (dir, file) = match positional.len() {
        1 => (PathBuf::from("."), positional.remove(0)),
        2 => {
            let file = positional.remove(1);
            (positional.remove(0), file)
        }
        _ => {
            return Err(format!(
                "pull takes a site folder and one rows file\n\n{usage}"
            ));
        }
    };
    let host = host.ok_or(format!("pull needs --from HOST\n\n{usage}"))?;
    Ok(Run::Pull {
        dir,
        host,
        collection,
        file,
        complete,
        allow_removal,
    })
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
            Ok(true)
        }
        Run::Check(dir) => check(&dir),
        Run::Pull {
            dir,
            host,
            collection,
            file,
            complete,
            allow_removal,
        } => pull(
            &dir,
            &PullFrom {
                host: &host,
                collection: collection.as_deref(),
                file: &file,
                complete,
                allow_removal,
            },
        )
        .map(|_| true),
    });
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            // Messages quote input through quoted(), which escapes control characters.
            eprintln!("sitesync: {e}");
            ExitCode::from(2)
        }
    }
}
