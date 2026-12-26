//! `sitesync backup`: write and verify a plain backup folder of a site's
//! rows and uploads. It parses arguments, calls `sitesync_sdk::backup` and
//! prints.

use crate::{AdapterOpts, Done, git_for, grouped, open_site};
use sitesync_sdk::adapter;
use sitesync_sdk::backup;
use sitesync_sdk::site::{Show, quoted};
use sitesync_sdk::text::printable;
use std::path::{Path, PathBuf};

pub const HELP: &str = "\
Write or verify a backup folder of a site's rows and uploads

Usage: sitesync backup [SITE] --out <OUT> --data <DIR> --state <DIR> [options]
       sitesync backup [SITE] --verify <OUT> [options]

Arguments:
  [SITE]  The site folder [default: .]

Options:
  --out <OUT>                Write a new folder OUT holding sitesync-data.json,
                             data/ and media/
  --verify <OUT>             Check the backup folder OUT against the manifest
  --data <DIR>               The data root that holds the rows (for --out)
  --data-default-branch <NAME>
                             The data checkout's default branch
  --state <DIR>              The state folder whose media/ holds the verified
                             uploads (for --out)
  --show-ids                 Also print row ids in problems

backup is for a site whose manifest says data. --out writes, into a folder
that does not exist yet and lies outside both checkouts:
  OUT/sitesync-data.json        as the data root holds it
  OUT/data/<collection>.jsonl   each rows file as stored, tombstones included
  OUT/media/<sha256>.<ext>      every upload a row names, for a site with a
                                media store; a site without one keeps its
                                uploads in OUT/data/files/
It writes no time, no credential and no file of the state folder, so one
data commit always gives the same folder. It holds the data checkout's
write lock, and writes nothing, exiting 2, when the checkouts or the rows
change while it runs. It writes nothing, and exits 1,
when the data root fails check or an upload is not in the verified media
folder with the hash in its name; run sitesync media fetch first. It exits
2 when OUT exists or the rows have uncommitted changes.

--verify reads OUT and writes nothing. It exits 1 and reports a data id
that differs, a row that breaks the manifest, a named upload that is
missing or does not hash to its name, an entry that is not a regular file,
and a file no row names. It cannot notice a valid row that went missing:
keep a SHA256SUMS list of the folder elsewhere and check it with
sha256sum -c, as docs/data-repository.md describes.

To restore, copy OUT/sitesync-data.json and OUT/data/ into a data checkout
on a branch, run sitesync check --data DIR, then sitesync media push --from
OUT/media. See docs/data-repository.md.";

struct Args {
    dir: PathBuf,
    out: Option<PathBuf>,
    verify: Option<PathBuf>,
    opts: AdapterOpts,
}

fn absolute(p: PathBuf) -> PathBuf {
    if p.is_absolute() {
        p
    } else {
        std::env::current_dir().map(|d| d.join(&p)).unwrap_or(p)
    }
}

fn parse(args: Vec<String>) -> Result<Option<Args>, String> {
    let mut it = args.into_iter();
    let (mut out, mut verify, mut state, mut data, mut data_branch) =
        (None, None, None, None, None);
    let mut show = Show::default();
    let mut positional: Vec<PathBuf> = Vec::new();
    while let Some(a) = it.next() {
        let mut val = || it.next().ok_or(format!("{a} needs a value"));
        match a.as_str() {
            "-h" | "--help" => return Ok(None),
            "--out" => out = Some(absolute(PathBuf::from(val()?))),
            "--verify" => verify = Some(absolute(PathBuf::from(val()?))),
            "--state" => state = Some(PathBuf::from(val()?)),
            "--data" => data = Some(PathBuf::from(val()?)),
            "--data-default-branch" => data_branch = Some(val()?),
            "--show-ids" => show.ids = true,
            s if s.starts_with('-') => {
                return Err(format!("unknown option {}\n\n{HELP}", quoted(s)));
            }
            _ => positional.push(PathBuf::from(a)),
        }
    }
    let dir = match positional.len() {
        0 => PathBuf::from("."),
        1 => positional.remove(0),
        _ => return Err(format!("backup takes one site folder\n\n{HELP}")),
    };
    match (&out, &verify) {
        (Some(_), Some(_)) => return Err("give --out or --verify, not both".into()),
        (None, None) => return Err(format!("backup needs --out or --verify\n\n{HELP}")),
        (None, Some(_)) if data.is_some() || state.is_some() || data_branch.is_some() => {
            return Err(
                "--verify reads only the backup folder; leave out --data and --state".into(),
            );
        }
        _ => {}
    }
    Ok(Some(Args {
        dir,
        out,
        verify,
        opts: AdapterOpts {
            file: None,
            timeout: adapter::DEFAULT_TIMEOUT,
            state,
            data,
            data_branch,
            show,
        },
    }))
}

/// Run `sitesync backup ...` with the arguments after `backup`.
pub fn run(args: Vec<String>) -> Result<Done, String> {
    let Some(a) = parse(args)? else {
        println!("{HELP}");
        return Ok(Done::Ok);
    };
    if let Some(out) = &a.verify {
        return verify(&a.dir, out, &a.opts);
    }
    let out = a.out.as_deref().unwrap_or(Path::new(""));
    let site = open_site(&a.dir, &a.opts)?;
    let git = git_for(&a.dir, None);
    match backup::write(&site, &git, out)? {
        Ok(w) => {
            for (c, n) in &w.collections {
                println!("  {c}: {n} lines");
            }
            println!(
                "backup {}: wrote {} with {} rows files and {} uploads",
                site.manifest.site,
                w.out.display(),
                w.collections.len(),
                w.files
            );
            Ok(Done::Ok)
        }
        Err(r) => {
            for p in &grouped(&site, &r.problems) {
                println!("problem: {}", printable(p));
            }
            for (n, why) in &r.missing {
                println!("missing {n}: {}", printable(why));
            }
            if !r.missing.is_empty() {
                println!(
                    "backup {}: {} uploads are not in the verified media folder with the hash in their name; run sitesync media fetch, then backup again",
                    site.manifest.site,
                    r.missing.len()
                );
            }
            println!(
                "backup {}: wrote nothing; {} problems",
                site.manifest.site,
                r.problems.len() + r.missing.len()
            );
            Ok(Done::Problems)
        }
    }
}

fn verify(dir: &Path, out: &Path, opts: &AdapterOpts) -> Result<Done, String> {
    // A backup stands in for the data root, so the site opens without one.
    let site = sitesync_sdk::site::Site::open(dir)?.with_show(opts.show);
    let v = backup::verify(&site, out)?;
    for (c, n) in &v.collections {
        println!("  {c}: {n} lines");
    }
    for p in &grouped(&site, &v.problems) {
        println!("problem: {}", printable(p));
    }
    if v.problems.is_empty() {
        println!(
            "backup --verify {}: ok, {} rows files and {} uploads",
            out.display(),
            v.collections.len(),
            v.files
        );
        Ok(Done::Ok)
    } else {
        println!(
            "backup --verify {}: {} problems",
            out.display(),
            v.problems.len()
        );
        Ok(Done::Problems)
    }
}
