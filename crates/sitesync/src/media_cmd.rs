//! `sitesync media`: check, fetch, push and import a site's stored files.
//! It parses arguments, calls `sitesync_sdk::media` and prints.

use crate::{AdapterOpts, Done, load_adapters, open_site};
use sitesync_sdk::adapter;
use sitesync_sdk::media;
use sitesync_sdk::site::{Show, quoted};
use sitesync_sdk::store::{self, Store};
use sitesync_sdk::text::printable;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const HELP: &str = "\
Check, fetch, push and import the files a site keeps in its media store

Usage: sitesync media check [SITE] [options]
       sitesync media fetch [SITE] [--fresh] [options]
       sitesync media push [SITE] [--from <DIR>] [--repair] [options]
       sitesync media import [SITE] <FILE>... [options]

Arguments:
  [SITE]  The site folder [default: .]
  <FILE>  A PDF, MP3, MP4 or WAV file on this computer

Options:
  --fresh                    fetch: read every named file again, not only the
                             ones the verified media folder lacks
  --from <DIR>               push: take files from DIR, such as SITE/data/files,
                             before the verified media folder
  --repair                   push: also read every stored object and send again
                             each one whose content does not hash to its name
  --adapters <FILE>          The adapters file, whose stores entry names the
                             store program
  --adapter-timeout <SECS>   Stop the store program after this many seconds [default: 300]
  --state <DIR>              Keep the verified media folder in DIR/media/ in place
                             of SITE/.sitesync/media/
  --data <DIR>               For a site whose manifest says data: the data root
                             that holds its rows; such a site also needs --state
  --data-default-branch <NAME>
                             The data checkout's default branch
  --show-ids                 For a site with data, also print each file's name

A site whose manifest says \"media\": {\"store\": NAME} keeps each upload in
that store under the name its row holds, <sha256>.<ext>. The store program
comes from the stores entry NAME in the adapters file.

check   asks the store for every name the rows hold, names each one it
        lacks and exits 1; it lists objects no row names without failing.
fetch   copies each named file the verified media folder lacks into it,
        keeping a file only when it hashes to its name and passes its
        type's rules. Exits 1 and names each object missing or failing.
push    sends each named file the store lacks, after the same checks, and
        reads each one back. Exits 1 and names each file with no good source.
import  hashes each FILE while reading it, accepts it by its leading
        signature among the file types the manifest declares, stores it,
        reads it back and prints the value to put in a row. An image arrives
        only through an image field, so import refuses one.

No command removes an object from the store.";

struct Args {
    action: String,
    dir: PathBuf,
    files: Vec<PathBuf>,
    fresh: bool,
    from: Option<PathBuf>,
    repair: bool,
    opts: AdapterOpts,
}

fn parse(args: Vec<String>) -> Result<Option<Args>, String> {
    let mut it = args.into_iter();
    let action = match it.next() {
        None => return Ok(None),
        Some(a) if a == "-h" || a == "--help" => return Ok(None),
        Some(a) if matches!(a.as_str(), "check" | "fetch" | "push" | "import") => a,
        Some(a) => return Err(format!("no media command {}\n\n{HELP}", quoted(&a))),
    };
    let (mut fresh, mut repair) = (false, false);
    let (mut from, mut file, mut state, mut timeout) = (None, None, None, None);
    let (mut data, mut data_branch, mut show) = (None, None, Show::default());
    let mut positional: Vec<PathBuf> = Vec::new();
    while let Some(a) = it.next() {
        let mut val = || it.next().ok_or(format!("{a} needs a value"));
        match a.as_str() {
            "-h" | "--help" => return Ok(None),
            "--fresh" if action == "fetch" => fresh = true,
            "--repair" if action == "push" => repair = true,
            "--from" if action == "push" => from = Some(PathBuf::from(val()?)),
            "--adapters" => file = Some(PathBuf::from(val()?)),
            "--state" => state = Some(PathBuf::from(val()?)),
            "--data" => data = Some(PathBuf::from(val()?)),
            "--data-default-branch" => data_branch = Some(val()?),
            "--show-ids" => show.ids = true,
            "--adapter-timeout" => {
                let v = val()?;
                let secs: u64 = v.parse().ok().filter(|s| *s > 0).ok_or(format!(
                    "--adapter-timeout: {} is not a number of seconds",
                    quoted(&v)
                ))?;
                timeout = Some(Duration::from_secs(secs));
            }
            s if s.starts_with('-') => {
                return Err(format!("unknown option {}\n\n{HELP}", quoted(s)));
            }
            _ => positional.push(PathBuf::from(a)),
        }
    }
    let (dir, files) = if action == "import" {
        // A folder first is the site; every other argument is a file.
        if positional.first().is_some_and(|p| p.is_dir()) {
            let dir = positional.remove(0);
            (dir, positional)
        } else {
            (PathBuf::from("."), positional)
        }
    } else {
        match positional.len() {
            0 => (PathBuf::from("."), Vec::new()),
            1 => (positional.remove(0), Vec::new()),
            _ => return Err(format!("media {action} takes one site folder\n\n{HELP}")),
        }
    };
    if action == "import" && files.is_empty() {
        return Err(format!("media import needs at least one file\n\n{HELP}"));
    }
    Ok(Some(Args {
        action,
        dir,
        files,
        fresh,
        from,
        repair,
        opts: AdapterOpts {
            file,
            timeout: timeout.unwrap_or(adapter::DEFAULT_TIMEOUT),
            state,
            data,
            data_branch,
            show,
        },
    }))
}

/// Run `sitesync media ...` with the arguments after `media`.
pub fn run(args: Vec<String>) -> Result<Done, String> {
    let Some(a) = parse(args)? else {
        println!("{HELP}");
        return Ok(Done::Ok);
    };
    let site = open_site(&a.dir, &a.opts)?;
    let site_dir =
        std::fs::canonicalize(&a.dir).map_err(|e| format!("{}: {e}", a.dir.display()))?;
    let adapters = load_adapters(&a.dir, &a.opts)?;
    let entry = store::entry_for(&site, &site_dir, &adapters)?;
    let mut st = Store::new(&site, entry, a.opts.timeout)?;
    let name = st.name().to_string();
    // A file's name is a row's value: a site with `data` prints counts,
    // and names only with --show-ids.
    let names = site.shows_ids();
    match a.action.as_str() {
        "check" => {
            let r = media::check(&site, &mut st)?;
            for n in r.missing.iter().filter(|_| names) {
                println!("missing {n}: a row names it and the store lacks it");
            }
            for n in r.unnamed.iter().filter(|_| names) {
                println!("unnamed {n}: the store holds it and no row names it");
            }
            println!(
                "media check {name}: {} named, {} missing, {} unnamed",
                r.named,
                r.missing.len(),
                r.unnamed.len()
            );
            Ok(if r.missing.is_empty() {
                Done::Ok
            } else {
                Done::Problems
            })
        }
        "fetch" => {
            let r = media::fetch(&site, &mut st, a.fresh)?;
            for n in r.fetched.iter().filter(|_| names) {
                println!("fetched {n}");
            }
            for (n, why) in r.failed.iter().filter(|_| names) {
                println!("failed {n}: {}", printable(why));
            }
            println!(
                "media fetch {name}: {} fetched, {} failed, {} already held",
                r.fetched.len(),
                r.failed.len(),
                r.kept
            );
            Ok(if r.failed.is_empty() {
                Done::Ok
            } else {
                Done::Problems
            })
        }
        "push" => {
            let r = media::push(&site, &mut st, a.from.as_deref(), a.repair)?;
            for n in r.sent.iter().filter(|_| names) {
                println!("sent {n}");
            }
            for n in r.repaired.iter().filter(|_| names) {
                println!("repaired {n}");
            }
            for (n, why) in r.failed.iter().filter(|_| names) {
                println!("no good source for {n}: {}", printable(why));
            }
            println!(
                "media push {name}: {} sent, {} repaired, {} failed, {} already stored",
                r.sent.len(),
                r.repaired.len(),
                r.failed.len(),
                r.held
            );
            Ok(if r.failed.is_empty() {
                Done::Ok
            } else {
                Done::Problems
            })
        }
        _ => {
            let files: Vec<PathBuf> = a.files.iter().map(|f| absolute(f)).collect();
            for n in media::import(&site, &mut st, &files)? {
                println!("{n}");
            }
            Ok(Done::Ok)
        }
    }
}

fn absolute(p: &Path) -> PathBuf {
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|d| d.join(p))
            .unwrap_or_else(|_| p.to_path_buf())
    }
}
