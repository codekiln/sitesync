//! `sitesync stamp`: write a build's `sitesync-build.json`,
//! `sitesync-changelog.json` and `sitesync-changelog.html`. It parses arguments, calls
//! `sitesync_sdk::stamp` and prints.

use crate::{Done, git_for};
use sitesync_sdk::site::{Site, quoted};
use sitesync_sdk::stamp;
use std::path::PathBuf;

pub const HELP: &str = "\
Write a build's version, source commit and changelog into the build

Usage: sitesync stamp [SITE] --out <BUILD> [options]

Arguments:
  [SITE]  The site folder [default: .]

Options:
  --out <BUILD>          The build folder, such as SITE/dist/pages, that
                         receives sitesync-build.json, sitesync-changelog.json
                         and sitesync-changelog.html
  --input <PATH>         A file or folder the build reads; give it once per
                         path. With --input, only these paths count, in
                         place of the site folder
  --repository <URL>     https://github.com/OWNER/REPO: link the pull request
                         and issue the source commit names
  --label <TEXT>         The label a page shows [default: the version and
                         the source commit's date]

The source commit is the last commit from HEAD that changed the build's
inputs. Commits that change only SITE/records/, SITE/dist/ or
SITE/.sitesync/ never count, so recording a copy never changes its build.
sitesync-build.json holds v, site, source_commit, source_date_epoch (that
commit's time), version (git describe --tags --always of that commit) and
label, and pull_request and issue when --repository is given and the
commit names them. It holds no digest of the build. sitesync-changelog.json
lists up to 100 Conventional Commit titles of the commits that changed the
inputs, newest first. sitesync-changelog.html shows the same list as a page
a reader can open: every value is escaped, it holds no script and loads
nothing, and it links only to the repository's commits and pull requests
when --repository is given, and back to the site.

stamp reads only local git history and never the clock. It writes nothing
and exits 2 for a shallow clone, uncommitted changes to the inputs, an input
outside the checkout, a label or tag that could carry markup, a repository
that is not a GitHub address, or a build that already holds any of the
three files.
See docs/static-sites.md.";

struct Args {
    dir: PathBuf,
    out: PathBuf,
    opts: stamp::Options,
}

fn parse(args: Vec<String>) -> Result<Option<Args>, String> {
    let mut it = args.into_iter();
    let mut out = None;
    let mut opts = stamp::Options::default();
    let mut positional: Vec<PathBuf> = Vec::new();
    while let Some(a) = it.next() {
        let mut val = || it.next().ok_or(format!("{a} needs a value"));
        match a.as_str() {
            "-h" | "--help" => return Ok(None),
            "--out" => out = Some(PathBuf::from(val()?)),
            "--input" => opts.inputs.push(PathBuf::from(val()?)),
            "--repository" => opts.repository = Some(val()?),
            "--label" => opts.label = Some(val()?),
            s if s.starts_with('-') => {
                return Err(format!("unknown option {}\n\n{HELP}", quoted(s)));
            }
            _ => positional.push(PathBuf::from(a)),
        }
    }
    let dir = match positional.len() {
        0 => PathBuf::from("."),
        1 => positional.remove(0),
        _ => return Err(format!("stamp takes one site folder\n\n{HELP}")),
    };
    let out = out.ok_or(format!("stamp needs --out BUILD\n\n{HELP}"))?;
    Ok(Some(Args { dir, out, opts }))
}

pub fn run(args: Vec<String>) -> Result<Done, String> {
    let Some(a) = parse(args)? else {
        println!("{HELP}");
        return Ok(Done::Ok);
    };
    let site = Site::open(&a.dir)?;
    let git = git_for(&a.dir, None);
    let cwd = std::env::current_dir().map_err(|e| format!("the working folder: {e}"))?;
    let st = stamp::derive(&site, &git, &cwd, &a.opts)?;
    stamp::write(&st, &a.out)?;
    println!(
        "stamp: {} at {} ({}), {} changelog entries, written to {}",
        quoted(&st.label),
        st.source_commit,
        st.version,
        st.changelog.len(),
        a.out.display()
    );
    Ok(Done::Ok)
}
