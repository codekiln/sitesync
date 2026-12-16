//! Publishing a staged build to a Site: package it with the Sites plugin's
//! source helper, set the marker, save the version and deploy it.

use crate::config::{valid_commit, valid_plugin_id};
use crate::results::{opt_text, same_project, structured, text};
use crate::site::{COMMIT_VAR, DIGEST_VAR, Deployment, Listed, read_deployment, read_env};
use sitesync_agent_step::session::{Flow, Session, call};
use sitesync_sdk::digest::{Sha256, digest_folder, hex, sha256};
use sitesync_sdk::json::{self, Value};
use sitesync_sdk::protocol::{Call, MAX_ROUNDS, obj};
use std::fs;
use std::path::{Component, Path};

/// The largest build the adapter publishes.
pub const MAX_BYTES: u64 = 64 << 20;

fn s(v: &str) -> Value {
    Value::Str(v.to_string())
}

fn plain_absolute(p: &Path) -> bool {
    p.is_absolute()
        && p.components()
            .all(|c| matches!(c, Component::RootDir | Component::Normal(_)))
}

/// A staged build, checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Staged {
    pub dir: String,
    /// The folder the agent checks the Site's source out into.
    pub checkout: String,
    /// The archive the source helper writes.
    pub archive: String,
}

/// Check the staged folder: a plain absolute path, the request's digest, at
/// most [`MAX_BYTES`], and a `.openai/hosting.json` naming this Site.
pub fn stage(dir: &str, digest: &str, project: &str) -> Result<Staged, String> {
    let root = Path::new(dir);
    if !plain_absolute(root) || dir.ends_with('/') {
        return Err("the request's dir is not a plain absolute path".into());
    }
    let build = digest_folder(root)?;
    if build.digest != digest {
        return Err(format!(
            "the staged folder has digest {}, not the request's {digest}; nothing was published",
            build.digest
        ));
    }
    let mut total = 0u64;
    for f in &build.files {
        total += fs::symlink_metadata(root.join(f))
            .map_err(|e| format!("{f}: {e}"))?
            .len();
    }
    if total > MAX_BYTES {
        return Err(format!("the build is over {MAX_BYTES} bytes"));
    }
    let manifest = fs::read(root.join(".openai/hosting.json")).map_err(|_| {
        "the build has no .openai/hosting.json; a Site's build is a Sites project (see docs/adapters.md)"
            .to_string()
    })?;
    let m = json::parse_bytes(&manifest, json::LIMITS)
        .map_err(|e| format!("the build's .openai/hosting.json is not JSON: {e}"))?;
    match &m {
        Value::Obj(o) if o.get("project_id") == Some(&s(project)) => {}
        _ => {
            return Err(format!(
                "the build's .openai/hosting.json does not name Site {project} as its project_id; build the copy for this Site"
            ));
        }
    }
    Ok(Staged {
        dir: dir.to_string(),
        checkout: format!("{dir}.site"),
        archive: format!("{dir}.tgz"),
    })
}

fn walk(
    dir: &Path,
    prefix: &str,
    top: bool,
    out: &mut Vec<(String, String)>,
) -> Result<(), String> {
    for e in fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let e = e.map_err(|e| e.to_string())?;
        let name = e.file_name();
        let name = name.to_str().ok_or("a checkout file name is not UTF-8")?;
        if top && name == ".git" {
            continue;
        }
        let rel = format!("{prefix}{name}");
        let ty = e.file_type().map_err(|e| e.to_string())?;
        if ty.is_symlink() {
            return Err(format!("the Site's checkout holds a symbolic link, {rel}"));
        } else if ty.is_dir() {
            walk(&e.path(), &format!("{rel}/"), false, out)?;
        } else if ty.is_file() {
            let bytes = fs::read(e.path()).map_err(|e| format!("{rel}: {e}"))?;
            out.push((rel, hex(&sha256(&bytes))));
            if out.len() > sitesync_sdk::digest::MAX_FILES {
                return Err("the Site's checkout holds too many files".into());
            }
        } else {
            return Err(format!(
                "the Site's checkout holds {rel}, which is not a regular file"
            ));
        }
    }
    Ok(())
}

/// The build digest of a checkout's files, leaving out its top `.git`.
pub fn checkout_digest(dir: &Path) -> Result<String, String> {
    let mut items = Vec::new();
    walk(dir, "", true, &mut items)?;
    items.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let mut h = Sha256::new();
    for (p, d) in items {
        h.update(p.as_bytes());
        h.update(b"\0");
        h.update(d.as_bytes());
        h.update(b"\n");
    }
    Ok(format!("sha256:{}", hex(&h.finish())))
}

/// The commit a checkout's `HEAD` names.
pub fn head_commit(dir: &Path) -> Result<String, String> {
    let git = dir.join(".git");
    let head =
        fs::read_to_string(git.join("HEAD")).map_err(|_| "the Site's checkout has no .git/HEAD")?;
    let head = head.trim();
    let Some(r) = head.strip_prefix("ref: ") else {
        return Ok(head.to_string());
    };
    if !r.starts_with("refs/heads/") || r.split('/').any(|p| p.is_empty() || p == "." || p == "..")
    {
        return Err("the Site's checkout HEAD names an unexpected ref".into());
    }
    if let Ok(c) = fs::read_to_string(git.join(r)) {
        return Ok(c.trim().to_string());
    }
    let packed = fs::read_to_string(git.join("packed-refs")).unwrap_or_default();
    packed
        .lines()
        .find_map(|l| {
            l.strip_suffix(r)
                .and_then(|x| x.strip_suffix(' '))
                .map(str::to_string)
        })
        .ok_or_else(|| format!("the Site's checkout has no commit for {r}"))
}

/// The `package_site` step: the agent packages the staged folder with the
/// Sites plugin's source helper.
pub fn package_call(project: &str, st: &Staged) -> Call {
    call(
        "package_site",
        [
            ("project_id", s(project)),
            ("dir", s(&st.dir)),
            ("checkout", s(&st.checkout)),
            ("archive", s(&st.archive)),
        ],
    )
}

/// The folder the Sites helper opens the Site in when the folder it runs in
/// is empty.
pub const HELPER_CHECKOUT: &str = ".sites-checkout";

fn real_dir(p: &Path) -> Result<(), String> {
    match fs::symlink_metadata(p) {
        Ok(m) if m.file_type().is_symlink() => Err(format!(
            "the Site's checkout {} is a symbolic link; refusing it",
            p.display()
        )),
        Ok(m) if m.is_dir() => Ok(()),
        _ => Err(format!(
            "the Site's checkout {} is not a folder",
            p.display()
        )),
    }
}

/// The folder the `package_site` result's `checkout_path` names, checked:
/// the call's `checkout`, or the helper's [`HELPER_CHECKOUT`] folder inside
/// it when that folder holds nothing else. Neither may be a symbolic link.
pub fn checkout_folder(st: &Staged, reported: &str) -> Result<std::path::PathBuf, String> {
    let reported = reported.trim_end_matches('/');
    let named = Path::new(&st.checkout);
    real_dir(named)?;
    if reported == st.checkout {
        return Ok(named.to_path_buf());
    }
    if reported != format!("{}/{HELPER_CHECKOUT}", st.checkout) {
        return Err(format!(
            "the package_site result names another checkout than {} or its {HELPER_CHECKOUT}; refusing it",
            st.checkout
        ));
    }
    let inner = named.join(HELPER_CHECKOUT);
    real_dir(&inner)?;
    for e in fs::read_dir(named).map_err(|e| format!("{}: {e}", named.display()))? {
        let e = e.map_err(|e| e.to_string())?;
        let name = e.file_name();
        let name = name.to_string_lossy();
        if name == HELPER_CHECKOUT {
            continue;
        }
        if name.starts_with(".sites-checkout-") {
            return Err(format!(
                "the checkout folder {} holds {name}, a leftover of an interrupted Sites helper run; refusing it",
                st.checkout
            ));
        }
        return Err(format!(
            "the checkout folder {} holds {name} beside {HELPER_CHECKOUT}; refusing it",
            st.checkout
        ));
    }
    Ok(inner)
}

/// Read the `package_site` result, the source helper's final JSON, and check
/// the checkout it names (see [`checkout_folder`]): it holds exactly the
/// staged files and its HEAD is the commit the helper pushed.
pub fn packaged(out: &str, project: &str, st: &Staged, digest: &str) -> Result<String, String> {
    let tool = "package_site";
    let o = structured(tool, out)?;
    same_project(&o, project, tool)?;
    if text(&o, "archive", tool)? != st.archive {
        return Err(format!(
            "the package_site result names another archive than {}; refusing it",
            st.archive
        ));
    }
    let checkout = checkout_folder(st, text(&o, "checkout_path", tool)?)?;
    let checkout = checkout.as_path();
    let commit = text(&o, "commit_sha", tool)?;
    if !valid_commit(commit) {
        return Err("the package_site result's commit_sha is not a full commit".into());
    }
    let d = checkout_digest(checkout)?;
    if d != digest {
        return Err(format!(
            "the Site's checkout at {} holds other files than the staged build (digest {d}); nothing was saved",
            checkout.display()
        ));
    }
    if head_commit(checkout)? != commit {
        return Err(
            "the Site's checkout HEAD is not the commit package_site reports; nothing was saved"
                .into(),
        );
    }
    if !fs::symlink_metadata(&st.archive).is_ok_and(|m| m.is_file()) {
        return Err(format!("the archive {} is missing", st.archive));
    }
    Ok(commit.to_string())
}

/// The call that sets the marker.
pub fn marker_call(project: &str, digest: &str, commit: &str) -> Call {
    let var = |k: &str, v: &str| {
        obj([
            ("key", s(k)),
            ("value", s(v)),
            ("is_secret", Value::Bool(false)),
        ])
    };
    call(
        "update_environment_variables",
        [
            ("project_id", s(project)),
            (
                "set_values",
                Value::Arr(vec![var(DIGEST_VAR, digest), var(COMMIT_VAR, commit)]),
            ),
        ],
    )
}

/// Run the publish rounds after the Site was read and matched `from`:
/// package, set the marker, save and deploy, and follow the deployment.
pub fn run(
    sess: &mut Session,
    project: &str,
    listed: &Listed,
    env_revision: i64,
    st: &Staged,
    digest: &str,
) -> Result<Deployment, Flow> {
    let out = sess.ask(vec![package_call(project, st)])?;
    let commit = packaged(&out[0], project, st, digest)?;

    let out = sess.ask(vec![marker_call(project, digest, &commit)])?;
    let env = read_env(&out[0], project, "update_environment_variables")?;
    if env.revision != env_revision + 1
        || env.digest.as_deref() != Some(digest)
        || env.commit.as_deref() != Some(commit.as_str())
    {
        return Err(Flow::Fail(format!(
            "the Site's environment changed while sitesync published (revision {} after {env_revision}); run plan again",
            env.revision
        )));
    }

    let archive_args = |tool: &str| {
        call(
            tool,
            [
                ("project_id", s(project)),
                ("commit_sha", s(&commit)),
                ("archive", s(&st.archive)),
            ],
        )
    };
    let mut dep = if listed.private {
        let out = sess.ask(vec![archive_args("save_version_and_deploy_private")])?;
        read_deployment(&out[0], project, "save_version_and_deploy_private")?
    } else {
        let out = sess.ask(vec![archive_args("save_site_version")])?;
        let tool = "save_site_version";
        let v = structured(tool, &out[0])?;
        same_project(&v, project, tool)?;
        let id = text(&v, "id", tool)?;
        if !valid_plugin_id(id) {
            return Err(Flow::Fail(
                "the save_site_version result's id is malformed".into(),
            ));
        }
        let saved_commit = match v.get("source") {
            Some(Value::Obj(src)) => opt_text(src, "commit_sha", tool)?,
            _ => None,
        };
        if saved_commit != Some(commit.as_str()) {
            return Err(Flow::Fail(
                "the save_site_version result names another commit than the one packaged".into(),
            ));
        }
        let out = sess.ask(vec![call(
            "deploy_site_version",
            [("project_id", s(project)), ("version_id", s(id))],
        )])?;
        let d = read_deployment(&out[0], project, "deploy_site_version")?;
        if d.version != id {
            return Err(Flow::Fail(
                "the deploy_site_version result deploys another version".into(),
            ));
        }
        d
    };
    while dep.running() {
        if sess.used() >= MAX_ROUNDS {
            return Err(Flow::Fail(format!(
                "deployment {} is still {}; run plan when it ends",
                dep.id, dep.status
            )));
        }
        let out = sess.ask(vec![crate::site::deployment_call(project, &dep.id)])?;
        let next = read_deployment(&out[0], project, "get_deployment_status")?;
        if next.id != dep.id || next.version != dep.version {
            return Err(Flow::Fail(
                "the get_deployment_status result names another deployment".into(),
            ));
        }
        dep = next;
    }
    if dep.status != "succeeded" {
        return Err(Flow::Fail(format!(
            "deployment {} failed: {}",
            dep.id,
            dep.failure.as_deref().unwrap_or("no reason given")
        )));
    }
    if !dep.publish {
        return Err(Flow::Fail(format!(
            "deployment {} is a preview, not a publish",
            dep.id
        )));
    }
    if dep.env_revision.is_some_and(|r| r != env.revision) {
        return Err(Flow::Fail(format!(
            "deployment {} carries environment revision {}, not the marker's {}; its status will not match",
            dep.id,
            dep.env_revision.unwrap_or(0),
            env.revision
        )));
    }
    Ok(dep)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("chatgpt-publish-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join(".openai")).unwrap();
        fs::canonicalize(d).unwrap()
    }

    #[test]
    fn a_build_for_another_site_is_refused() {
        let d = tmp("other");
        fs::write(d.join(".openai/hosting.json"), r#"{"project_id":"p2"}"#).unwrap();
        let dg = digest_folder(&d).unwrap().digest;
        let e = stage(d.to_str().unwrap(), &dg, "p1").unwrap_err();
        assert!(e.contains("does not name Site p1"), "{e}");
        assert!(stage(d.to_str().unwrap(), &dg, "p2").is_ok());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_stage_that_changed_is_refused() {
        let d = tmp("changed");
        fs::write(d.join(".openai/hosting.json"), r#"{"project_id":"p1"}"#).unwrap();
        let e = stage(
            d.to_str().unwrap(),
            &format!("sha256:{}", "a".repeat(64)),
            "p1",
        )
        .unwrap_err();
        assert!(e.contains("nothing was published"), "{e}");
        assert!(stage("relative/dir", "x", "p1").is_err());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_checkout_with_another_file_or_head_is_refused() {
        let d = tmp("checkout");
        fs::write(d.join(".openai/hosting.json"), r#"{"project_id":"p1"}"#).unwrap();
        let dg = digest_folder(&d).unwrap().digest;
        let st = stage(d.to_str().unwrap(), &dg, "p1").unwrap();
        let co = PathBuf::from(&st.checkout);
        let _ = fs::remove_dir_all(&co);
        fs::create_dir_all(co.join(".openai")).unwrap();
        fs::create_dir_all(co.join(".git/refs/heads")).unwrap();
        fs::write(co.join(".openai/hosting.json"), r#"{"project_id":"p1"}"#).unwrap();
        let c = "a".repeat(40);
        fs::write(co.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(co.join(".git/refs/heads/main"), format!("{c}\n")).unwrap();
        fs::write(&st.archive, "x").unwrap();
        let res = |commit: &str, archive: &str| {
            format!(
                r#"{{"project_id":"p1","checkout_path":"{}","commit_sha":"{commit}","archive":"{archive}"}}"#,
                st.checkout
            )
        };
        assert_eq!(packaged(&res(&c, &st.archive), "p1", &st, &dg).unwrap(), c);
        assert!(
            packaged(&res(&c, "/tmp/other.tgz"), "p1", &st, &dg)
                .unwrap_err()
                .contains("another archive")
        );
        assert!(
            packaged(&res(&"b".repeat(40), &st.archive), "p1", &st, &dg)
                .unwrap_err()
                .contains("HEAD")
        );
        fs::write(co.join("extra.js"), "steal()").unwrap();
        assert!(
            packaged(&res(&c, &st.archive), "p1", &st, &dg)
                .unwrap_err()
                .contains("other files")
        );
        let _ = fs::remove_dir_all(&d);
        let _ = fs::remove_dir_all(&co);
        let _ = fs::remove_file(&st.archive);
    }

    /// A staged build and a fake Site source at `co`, with commit `c`.
    fn helper_fixture(name: &str) -> (PathBuf, Staged, String, String) {
        let d = tmp(name);
        fs::write(d.join(".openai/hosting.json"), r#"{"project_id":"p1"}"#).unwrap();
        let dg = digest_folder(&d).unwrap().digest;
        let st = stage(d.to_str().unwrap(), &dg, "p1").unwrap();
        let _ = fs::remove_dir_all(&st.checkout);
        fs::create_dir_all(&st.checkout).unwrap();
        fs::write(&st.archive, "x").unwrap();
        (d, st, dg, "c".repeat(40))
    }

    fn fake_source(co: &Path, c: &str) {
        fs::create_dir_all(co.join(".openai")).unwrap();
        fs::create_dir_all(co.join(".git/refs/heads")).unwrap();
        fs::write(co.join(".openai/hosting.json"), r#"{"project_id":"p1"}"#).unwrap();
        fs::write(co.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(co.join(".git/refs/heads/main"), format!("{c}\n")).unwrap();
    }

    fn helper_result(st: &Staged, checkout_path: &str, c: &str) -> String {
        format!(
            r#"{{"project_id":"p1","checkout_path":"{checkout_path}","commit_sha":"{c}","archive":"{}"}}"#,
            st.archive
        )
    }

    fn clean(d: &Path, st: &Staged) {
        let _ = fs::remove_dir_all(d);
        let _ = fs::remove_dir_all(&st.checkout);
        let _ = fs::remove_file(&st.archive);
    }

    #[test]
    fn the_helpers_sites_checkout_folder_is_accepted() {
        let (d, st, dg, c) = helper_fixture("helper-ok");
        let inner = format!("{}/{HELPER_CHECKOUT}", st.checkout);
        fake_source(Path::new(&inner), &c);
        assert_eq!(
            packaged(&helper_result(&st, &inner, &c), "p1", &st, &dg).unwrap(),
            c
        );
        assert_eq!(
            packaged(
                &helper_result(&st, &format!("{inner}/"), &c),
                "p1",
                &st,
                &dg
            )
            .unwrap(),
            c
        );
        // The check runs in the folder the result names, not the outer one.
        fs::write(Path::new(&inner).join("extra.js"), "steal()").unwrap();
        assert!(
            packaged(&helper_result(&st, &inner, &c), "p1", &st, &dg)
                .unwrap_err()
                .contains("other files")
        );
        clean(&d, &st);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_sites_checkout_is_refused() {
        let (d, st, dg, c) = helper_fixture("helper-link");
        let elsewhere = d.join("elsewhere");
        fake_source(&elsewhere, &c);
        let inner = format!("{}/{HELPER_CHECKOUT}", st.checkout);
        std::os::unix::fs::symlink(&elsewhere, &inner).unwrap();
        let e = packaged(&helper_result(&st, &inner, &c), "p1", &st, &dg).unwrap_err();
        assert!(e.contains("symbolic link"), "{e}");
        clean(&d, &st);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_named_checkout_is_refused() {
        let (d, st, dg, c) = helper_fixture("named-link");
        let elsewhere = d.join("elsewhere");
        fake_source(&elsewhere, &c);
        fs::remove_dir_all(&st.checkout).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &st.checkout).unwrap();
        let e = packaged(&helper_result(&st, &st.checkout, &c), "p1", &st, &dg).unwrap_err();
        assert!(e.contains("symbolic link"), "{e}");
        let _ = fs::remove_file(&st.checkout);
        clean(&d, &st);
    }

    #[test]
    fn a_checkout_path_outside_the_named_folder_is_refused() {
        let (d, st, dg, c) = helper_fixture("helper-outside");
        let inner = format!("{}/{HELPER_CHECKOUT}", st.checkout);
        fake_source(Path::new(&inner), &c);
        let elsewhere = d.join(HELPER_CHECKOUT);
        fake_source(&elsewhere, &c);
        for path in [
            elsewhere.to_str().unwrap().to_string(),
            format!("{}/other", st.checkout),
            format!("{}/{HELPER_CHECKOUT}/..", st.checkout),
            format!("{}/./{HELPER_CHECKOUT}", st.checkout),
            format!("{}/{HELPER_CHECKOUT}/{HELPER_CHECKOUT}", st.checkout),
            format!("{}-x/{HELPER_CHECKOUT}", st.checkout),
        ] {
            let e = packaged(&helper_result(&st, &path, &c), "p1", &st, &dg).unwrap_err();
            assert!(e.contains("another checkout"), "{path}: {e}");
        }
        clean(&d, &st);
    }

    #[test]
    fn a_sites_checkout_leftover_is_refused() {
        let (d, st, dg, c) = helper_fixture("helper-leftover");
        let inner = format!("{}/{HELPER_CHECKOUT}", st.checkout);
        fake_source(Path::new(&inner), &c);
        let leftover = Path::new(&st.checkout).join(".sites-checkout-a1b2c3");
        fs::create_dir_all(&leftover).unwrap();
        let e = packaged(&helper_result(&st, &inner, &c), "p1", &st, &dg).unwrap_err();
        assert!(e.contains("leftover"), "{e}");
        fs::remove_dir_all(&leftover).unwrap();
        fs::write(Path::new(&st.checkout).join("index.html"), "x").unwrap();
        let e = packaged(&helper_result(&st, &inner, &c), "p1", &st, &dg).unwrap_err();
        assert!(e.contains("beside"), "{e}");
        clean(&d, &st);
    }
}
