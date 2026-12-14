//! Running `git` and `gh`: argument lists, never a shell, and only the
//! environment the adapter chooses.

use crate::config::Config;
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

/// What a program wrote and how it ended.
#[derive(Debug)]
pub struct Out {
    pub ok: bool,
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: String,
}

/// Options every `git` call carries: no hooks, no automatic garbage
/// collection, no line-ending or signing surprises, object checks on every
/// fetch, and only the `https` and local-file transports, with no
/// redirects.
const GIT_OPTIONS: [&str; 20] = [
    "-c",
    "core.hooksPath=/dev/null",
    "-c",
    "gc.auto=0",
    "-c",
    "core.autocrlf=false",
    "-c",
    "commit.gpgsign=false",
    "-c",
    "transfer.fsckObjects=true",
    "-c",
    "fetch.fsckObjects=true",
    "-c",
    "protocol.allow=never",
    "-c",
    "protocol.https.allow=always",
    "-c",
    "protocol.file.allow=always",
    "-c",
    "http.followRedirects=false",
];

/// Run `program` with `args`, the environment `env` and nothing else,
/// writing `input` to its standard input from a separate thread so a large
/// answer cannot block it.
pub fn run(
    program: &str,
    args: &[&str],
    env: &BTreeMap<String, String>,
    input: Option<Vec<u8>>,
) -> Result<Out, String> {
    let mut cmd = Command::new(program);
    cmd.env_clear()
        .envs(env)
        .args(args)
        .current_dir("/")
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("cannot run {program}: {e}"))?;
    let writer = match (input, child.stdin.take()) {
        (Some(bytes), Some(mut stdin)) => Some(std::thread::spawn(move || {
            let _ = stdin.write_all(&bytes);
        })),
        _ => None,
    };
    let mut stderr_pipe = child.stderr.take();
    let err_reader = std::thread::spawn(move || {
        let mut s = Vec::new();
        if let Some(p) = stderr_pipe.as_mut() {
            let _ = p.take(64 << 10).read_to_end(&mut s);
            // Drain the rest so the child never blocks on a full pipe.
            let _ = std::io::copy(p, &mut std::io::sink());
        }
        s
    });
    let mut stdout = Vec::new();
    if let Some(mut p) = child.stdout.take() {
        p.read_to_end(&mut stdout)
            .map_err(|e| format!("{program}: {e}"))?;
    }
    let status = child.wait().map_err(|e| format!("{program}: {e}"))?;
    if let Some(w) = writer {
        let _ = w.join();
    }
    let stderr = err_reader.join().unwrap_or_default();
    Ok(Out {
        ok: status.success(),
        code: status.code(),
        stdout,
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
    })
}

/// A unique suffix for this process's temporary refs and index files.
pub fn unique() -> String {
    static N: AtomicU64 = AtomicU64::new(0);
    format!(
        "{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    )
}

/// The adapter's own bare repository, and how to run `git` in it.
pub struct Repo {
    pub dir: PathBuf,
    work: PathBuf,
    env: BTreeMap<String, String>,
}

impl Repo {
    /// Prepare the work folder and its repository. Refuses a folder that is
    /// a symbolic link, is not a folder, can be written by group or others,
    /// or belongs to another user.
    pub fn open(cfg: &Config) -> Result<Repo, String> {
        let work = &cfg.work;
        if fs::symlink_metadata(work).is_err() {
            fs::create_dir_all(work).map_err(|e| format!("{}: {e}", work.display()))?;
            set_private(work)?;
        }
        check_private(work)?;
        let dir = work.join("repo.git");
        let mut env = cfg.env.clone();
        env.insert("GIT_TERMINAL_PROMPT".into(), "0".into());
        let repo = Repo {
            dir: dir.clone(),
            work: work.clone(),
            env,
        };
        match fs::symlink_metadata(&dir) {
            Ok(m) if m.file_type().is_symlink() || !m.is_dir() => {
                return Err(format!(
                    "{}: not a folder; remove it and run again",
                    dir.display()
                ));
            }
            Ok(_) => {}
            Err(_) => {
                let d = dir.to_string_lossy().into_owned();
                let out = run(
                    "git",
                    &["init", "--quiet", "--bare", "--", &d],
                    &repo.env,
                    None,
                )?;
                if !out.ok {
                    return Err(format!("git init {d} failed: {}", out.stderr.trim()));
                }
            }
        }
        Ok(repo)
    }

    /// Run `git` in the repository with the fixed options, plus `extra`
    /// environment.
    pub fn git(
        &self,
        args: &[&str],
        input: Option<Vec<u8>>,
        extra: &[(&str, &str)],
    ) -> Result<Out, String> {
        let git_dir = format!("--git-dir={}", self.dir.display());
        let mut all: Vec<&str> = GIT_OPTIONS.to_vec();
        all.push(&git_dir);
        all.extend_from_slice(args);
        let mut env = self.env.clone();
        for (k, v) in extra {
            env.insert(k.to_string(), v.to_string());
        }
        run("git", &all, &env, input)
    }

    /// Like [`Repo::git`], and an error naming the command when it fails.
    pub fn need(
        &self,
        args: &[&str],
        input: Option<Vec<u8>>,
        extra: &[(&str, &str)],
    ) -> Result<Vec<u8>, String> {
        let out = self.git(args, input, extra)?;
        if out.ok {
            Ok(out.stdout)
        } else {
            Err(format!(
                "git {} failed: {}",
                args.first().copied().unwrap_or(""),
                out.stderr.trim()
            ))
        }
    }

    /// A path in the work folder for a temporary file, removed first if a
    /// file of that name was left behind.
    pub fn temp_path(&self, stem: &str) -> Result<PathBuf, String> {
        let p = self.work.join(format!("{stem}-{}", unique()));
        if fs::symlink_metadata(&p).is_ok() {
            fs::remove_file(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        }
        Ok(p)
    }

    /// Run `gh` with the adapter's environment.
    pub fn gh(&self, args: &[&str]) -> Result<Out, String> {
        let mut env = self.env.clone();
        env.remove("GIT_TERMINAL_PROMPT");
        env.insert("GH_PROMPT_DISABLED".into(), "1".into());
        env.insert("GH_NO_UPDATE_NOTIFIER".into(), "1".into());
        env.insert("NO_COLOR".into(), "1".into());
        run("gh", args, &env, None)
    }
}

#[cfg(unix)]
fn set_private(p: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(p, fs::Permissions::from_mode(0o700))
        .map_err(|e| format!("{}: {e}", p.display()))
}

#[cfg(unix)]
fn check_private(p: &Path) -> Result<(), String> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let m = fs::symlink_metadata(p).map_err(|e| format!("{}: {e}", p.display()))?;
    if m.file_type().is_symlink() {
        return Err(format!(
            "SITESYNC_PAGES_WORK {}: a symbolic link",
            p.display()
        ));
    }
    if !m.is_dir() {
        return Err(format!("SITESYNC_PAGES_WORK {}: not a folder", p.display()));
    }
    if m.permissions().mode() & 0o022 != 0 {
        return Err(format!(
            "SITESYNC_PAGES_WORK {}: users other than its owner can write it (mode {:o})",
            p.display(),
            m.permissions().mode() & 0o7777
        ));
    }
    // The standard library cannot ask for this process's user id, so make a
    // file and compare its owner with the folder's.
    let probe = p.join(format!(".owner-{}", unique()));
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .map_err(|e| format!("SITESYNC_PAGES_WORK {}: {e}", p.display()))?;
    let mine = fs::metadata(&probe).map(|m| m.uid());
    let _ = fs::remove_file(&probe);
    if mine.map_err(|e| e.to_string())? != m.uid() {
        return Err(format!(
            "SITESYNC_PAGES_WORK {}: belongs to another user",
            p.display()
        ));
    }
    Ok(())
}

#[cfg(not(unix))]
fn set_private(_: &Path) -> Result<(), String> {
    Err("the Pages adapter runs only on Unix".into())
}

#[cfg(not(unix))]
fn check_private(_: &Path) -> Result<(), String> {
    Err("the Pages adapter runs only on Unix".into())
}
