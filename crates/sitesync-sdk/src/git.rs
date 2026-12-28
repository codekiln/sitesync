//! The few questions the core asks `git`: where the checkout is, which
//! commit and branch it is on, what the default branch is, and whether it
//! has changes. `git` runs with an argument list and no shell, with only the
//! environment the caller gives it and never a `GIT_*` variable, so a value
//! in the user's shell cannot point it at another repository.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

/// How to run `git` for one site.
#[derive(Debug, Clone)]
pub struct Git {
    /// The folder `git` runs in.
    pub dir: PathBuf,
    pub env: BTreeMap<String, String>,
}

/// The default branch: a name given with `--default-branch`, or
/// `refs/remotes/origin/HEAD`.
#[derive(Debug, Clone)]
pub struct DefaultBranch {
    pub name: String,
    /// The commit at its tip, when the branch exists.
    pub tip: Option<String>,
}

impl Git {
    /// `env` is the adapters file's `git` environment, or else `PATH` and
    /// `HOME` from the caller's environment. `GIT_*` names are removed.
    pub fn new(dir: &Path, env: BTreeMap<String, String>) -> Git {
        let env = env
            .into_iter()
            .filter(|(k, _)| !k.starts_with("GIT_"))
            .collect();
        Git {
            dir: dir.to_path_buf(),
            env,
        }
    }

    fn run(&self, args: &[&str]) -> Result<(bool, String), String> {
        let o = Command::new("git")
            .env_clear()
            .envs(&self.env)
            .current_dir(&self.dir)
            .args(args)
            .output()
            .map_err(|e| format!("cannot run git: {e}"))?;
        Ok((
            o.status.success(),
            String::from_utf8_lossy(&o.stdout)
                .trim_end_matches('\n')
                .to_string(),
        ))
    }

    fn run_bytes(&self, args: &[&str]) -> Result<(bool, Vec<u8>), String> {
        let o = Command::new("git")
            .env_clear()
            .envs(&self.env)
            .current_dir(&self.dir)
            .args(args)
            .output()
            .map_err(|e| format!("cannot run git: {e}"))?;
        Ok((o.status.success(), o.stdout))
    }

    fn need(&self, args: &[&str]) -> Result<String, String> {
        match self.run(args)? {
            (true, out) => Ok(out),
            (false, _) => Err(format!(
                "git {} failed in {}",
                args.join(" "),
                self.dir.display()
            )),
        }
    }

    /// The top of the working tree, or an error when the folder is not in a
    /// git checkout.
    pub fn toplevel(&self) -> Result<PathBuf, String> {
        match self.run(&["rev-parse", "--show-toplevel"])? {
            (true, out) if !out.is_empty() => Ok(PathBuf::from(out)),
            _ => Err(format!("{}: not in a git checkout", self.dir.display())),
        }
    }

    /// This working tree's own git folder, absolute: `.git`, or for a
    /// linked worktree its folder under the repository's `worktrees/`.
    pub fn git_dir(&self) -> Result<PathBuf, String> {
        match self.run(&["rev-parse", "--absolute-git-dir"])? {
            (true, out) if !out.is_empty() => Ok(PathBuf::from(out)),
            _ => Err(format!("{}: not in a git checkout", self.dir.display())),
        }
    }

    /// The commit HEAD names, or `None` before the first commit.
    pub fn head(&self) -> Result<Option<String>, String> {
        match self.run(&["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])? {
            (true, out) => Ok(Some(out)),
            (false, _) => Ok(None),
        }
    }

    /// The current branch's short name, or `None` for a detached HEAD.
    pub fn branch(&self) -> Result<Option<String>, String> {
        match self.run(&["symbolic-ref", "--quiet", "HEAD"])? {
            (true, out) => Ok(out.strip_prefix("refs/heads/").map(str::to_string)),
            (false, _) => Ok(None),
        }
    }

    fn commit_of(&self, reference: &str) -> Result<Option<String>, String> {
        let spec = format!("{reference}^{{commit}}");
        match self.run(&["rev-parse", "--verify", "--quiet", &spec])? {
            (true, out) => Ok(Some(out)),
            (false, _) => Ok(None),
        }
    }

    /// The default branch: `flag`, or the branch `refs/remotes/origin/HEAD`
    /// points to. With neither, an error.
    pub fn default_branch(&self, flag: Option<&str>) -> Result<DefaultBranch, String> {
        if let Some(name) = flag {
            if name.is_empty() || name.starts_with('-') || name.contains("..") {
                return Err(format!("{}: not a branch name", crate::site::quoted(name)));
            }
            let mut tip = self.commit_of(&format!("refs/heads/{name}"))?;
            if tip.is_none() {
                tip = self.commit_of(&format!("refs/remotes/origin/{name}"))?;
            }
            return Ok(DefaultBranch {
                name: name.to_string(),
                tip,
            });
        }
        match self.run(&["symbolic-ref", "--quiet", "refs/remotes/origin/HEAD"])? {
            (true, target) => {
                let name = target
                    .strip_prefix("refs/remotes/origin/")
                    .unwrap_or(&target)
                    .to_string();
                let tip = self.commit_of(&target)?;
                Ok(DefaultBranch { name, tip })
            }
            (false, _) => Err(
                "cannot tell which branch is the default: give --default-branch NAME, or set refs/remotes/origin/HEAD (git remote set-head origin --auto)"
                    .into(),
            ),
        }
    }

    /// Paths with uncommitted changes, untracked files included, relative
    /// to the top of the working tree. Ignored files are left out.
    pub fn changes(&self) -> Result<Vec<String>, String> {
        let out = self.need(&["status", "--porcelain=v1", "-z", "--untracked-files=all"])?;
        let mut paths = Vec::new();
        let mut parts = out.split('\0').filter(|p| !p.is_empty());
        while let Some(entry) = parts.next() {
            let (code, path) = entry.split_at(entry.len().min(3));
            paths.push(path.to_string());
            // A rename or copy is followed by its old path.
            if (code.starts_with('R') || code.starts_with('C'))
                && let Some(old) = parts.next()
            {
                paths.push(old.to_string());
            }
        }
        Ok(paths)
    }

    /// Whether a path is ignored by git.
    pub fn ignored(&self, path: &Path) -> Result<bool, String> {
        let p = path.to_string_lossy();
        Ok(self.run(&["check-ignore", "--quiet", "--", &p])?.0)
    }
}

/// Whether `rev` may name a commit on `git`'s command line: 1 to 256
/// printable ASCII characters without a space or `:`, not starting with
/// `-`, so it can be neither an option nor a path inside a commit.
pub fn valid_rev(rev: &str) -> bool {
    (1..=256).contains(&rev.len())
        && !rev.starts_with('-')
        && rev.bytes().all(|b| b.is_ascii_graphic() && b != b':')
}

/// One entry of a tree at a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeEntry {
    /// The mode as `git ls-tree` prints it, such as `100644`.
    pub mode: String,
    /// `blob`, `tree` or `commit`.
    pub kind: String,
    /// The path from the top of the working tree.
    pub path: String,
}

impl Git {
    /// The commit `rev` names. Refuses a `rev` that breaks [`valid_rev`]
    /// before `git` runs.
    pub fn commit_at(&self, rev: &str) -> Result<String, String> {
        if !valid_rev(rev) {
            return Err(format!(
                "{}: not a revision; a revision does not start with - and holds no space or :",
                crate::site::quoted(rev)
            ));
        }
        self.commit_of(rev)?
            .ok_or_else(|| format!("{}: names no commit", crate::site::quoted(rev)))
    }

    /// The entries at `path` in `commit`: the entries of a folder when
    /// `path` ends in `/`, else the one entry at `path`, if any. `path`
    /// runs from the top of the working tree and is read literally.
    pub fn entries_at(&self, commit: &str, path: &str) -> Result<Vec<TreeEntry>, String> {
        if !valid_rev(commit) {
            return Err(format!("{}: not a revision", crate::site::quoted(commit)));
        }
        let (ok, out) = self.run_bytes(&[
            "--literal-pathspecs",
            "ls-tree",
            "-z",
            "--full-tree",
            commit,
            "--",
            path,
        ])?;
        if !ok {
            return Err(format!("git ls-tree failed in {}", self.dir.display()));
        }
        let mut list = Vec::new();
        for item in out.split(|b| *b == 0).filter(|i| !i.is_empty()) {
            let item = String::from_utf8(item.to_vec())
                .map_err(|_| "a path at that commit is not UTF-8".to_string())?;
            let (meta, p) = item
                .split_once('\t')
                .ok_or("git ls-tree printed a line without a tab")?;
            let mut parts = meta.split(' ');
            let (Some(mode), Some(kind)) = (parts.next(), parts.next()) else {
                return Err("git ls-tree printed a line without a mode".into());
            };
            list.push(TreeEntry {
                mode: mode.to_string(),
                kind: kind.to_string(),
                path: p.to_string(),
            });
        }
        Ok(list)
    }

    /// The bytes of the regular file at `path` in `commit`, or `None` when
    /// the commit holds nothing there. Refuses a symbolic link, a folder and
    /// a file over `max` bytes.
    pub fn file_at(&self, commit: &str, path: &str, max: u64) -> Result<Option<Vec<u8>>, String> {
        let entries = self.entries_at(commit, path)?;
        let Some(e) = entries.iter().find(|e| e.path == path) else {
            return Ok(None);
        };
        if e.kind != "blob" || !(e.mode == "100644" || e.mode == "100755") {
            return Err(format!(
                "{path} at {commit}: not a regular file (mode {})",
                e.mode
            ));
        }
        let spec = format!("{commit}:{path}");
        let size = self.need(&["cat-file", "-s", &spec])?;
        let size: u64 = size
            .parse()
            .map_err(|_| "git cat-file printed no size".to_string())?;
        if size > max {
            return Err(format!("{path} at {commit}: larger than {max} bytes"));
        }
        match self.run_bytes(&["cat-file", "blob", &spec])? {
            (true, bytes) => Ok(Some(bytes)),
            (false, _) => Err(format!("git cat-file failed for {path} at {commit}")),
        }
    }
}

/// Refuse to go on when the checkout is on its default branch: its current
/// branch is the default, or HEAD is detached at the default branch's tip.
pub fn refuse_default_branch(git: &Git, flag: Option<&str>, what: &str) -> Result<(), String> {
    git.toplevel()?;
    let default = git.default_branch(flag)?;
    let on_default = match git.branch()? {
        Some(b) => b == default.name,
        None => default.tip.is_some() && git.head()? == default.tip,
    };
    if on_default {
        return Err(format!(
            "{what} writes rows for a pull request, so it does not run on the default branch {}; create a branch first (git switch -c pull-rows)",
            crate::site::quoted(&default.name)
        ));
    }
    Ok(())
}

/// One commit as `git log` lists it for a changelog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    pub commit: String,
    /// The committer time, in seconds since 1970.
    pub time: i64,
    /// The title: the message's first paragraph on one line.
    pub subject: String,
}

/// The questions `sitesync stamp` asks about history. Every pathspec
/// comes from [`crate::stamp`], which builds it with `top` and `literal`
/// magic, so a file name is never read as a pattern.
impl Git {
    /// Whether the repository is a shallow clone, whose history stops
    /// before the commits a stamp needs.
    pub fn is_shallow(&self) -> Result<bool, String> {
        Ok(self.need(&["rev-parse", "--is-shallow-repository"])? == "true")
    }

    fn log_args<'a>(head: &'a [&'a str], rev: &'a str, specs: &'a [String]) -> Vec<&'a str> {
        let mut args: Vec<&str> = head.to_vec();
        args.push(rev);
        args.push("--");
        args.extend(specs.iter().map(String::as_str));
        args
    }

    /// The last commit from HEAD that changed `specs`, with its committer
    /// time, or `None` when no commit did or there is no commit yet.
    pub fn last_change(&self, specs: &[String]) -> Result<Option<(String, i64)>, String> {
        if self.head()?.is_none() {
            return Ok(None);
        }
        let out = self.need(&Self::log_args(
            &["log", "-1", "--format=%H %ct"],
            "HEAD",
            specs,
        ))?;
        if out.is_empty() {
            return Ok(None);
        }
        let (commit, time) = out
            .split_once(' ')
            .ok_or("git log printed a line without a time")?;
        let time: i64 = time
            .parse()
            .map_err(|_| "git log printed a time that is not a number".to_string())?;
        Ok(Some((commit.to_string(), time)))
    }

    /// The full message of `commit`, at most `max` bytes, read as UTF-8
    /// with any invalid bytes replaced.
    pub fn message(&self, commit: &str, max: usize) -> Result<String, String> {
        if !valid_rev(commit) {
            return Err(format!("{}: not a revision", crate::site::quoted(commit)));
        }
        match self.run_bytes(&["log", "-1", "--format=%B", commit])? {
            (true, mut bytes) => {
                bytes.truncate(max);
                Ok(String::from_utf8_lossy(&bytes).into_owned())
            }
            (false, _) => Err(format!("git log failed for {commit}")),
        }
    }

    /// `git describe --tags --always --abbrev=12` of `commit`.
    pub fn describe(&self, commit: &str) -> Result<String, String> {
        if !valid_rev(commit) {
            return Err(format!("{}: not a revision", crate::site::quoted(commit)));
        }
        self.need(&["describe", "--tags", "--always", "--abbrev=12", commit])
    }

    /// Up to `n` commits, newest first, that changed `specs`, from `commit`
    /// back, leaving out merges.
    pub fn changes_log(
        &self,
        commit: &str,
        specs: &[String],
        n: usize,
    ) -> Result<Vec<LogEntry>, String> {
        if !valid_rev(commit) {
            return Err(format!("{}: not a revision", crate::site::quoted(commit)));
        }
        let limit = format!("-n{n}");
        let head = ["log", "--no-merges", &limit, "--format=%H%x1f%ct%x1f%s%x1e"];
        let args = Self::log_args(&head, commit, specs);
        let (ok, out) = self.run_bytes(&args)?;
        if !ok {
            return Err(format!("git log failed in {}", self.dir.display()));
        }
        let mut list = Vec::new();
        for rec in out.split(|b| *b == 0x1e) {
            let rec = String::from_utf8_lossy(rec);
            let rec = rec.trim_start_matches('\n');
            if rec.is_empty() {
                continue;
            }
            let mut parts = rec.splitn(3, '\u{1f}');
            let (Some(c), Some(t), Some(s)) = (parts.next(), parts.next(), parts.next()) else {
                return Err("git log printed an entry without its fields".into());
            };
            let time: i64 = t
                .parse()
                .map_err(|_| "git log printed a time that is not a number".to_string())?;
            list.push(LogEntry {
                commit: c.to_string(),
                time,
                subject: s.to_string(),
            });
        }
        Ok(list)
    }

    /// Paths under `specs` with uncommitted changes, untracked files
    /// included and ignored files left out.
    pub fn changes_in(&self, specs: &[String]) -> Result<Vec<String>, String> {
        let mut args = vec![
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--",
        ];
        args.extend(specs.iter().map(String::as_str));
        let out = self.need(&args)?;
        Ok(out
            .split('\0')
            .filter(|p| p.len() > 3)
            .map(|p| p[3..].to_string())
            .collect())
    }
}
