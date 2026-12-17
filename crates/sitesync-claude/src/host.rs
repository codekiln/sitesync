//! The form in which Claude Code's built-in `Artifact` tool stores a build.
//!
//! The built-in publish stores `index.html` inside a fixed document
//! skeleton and every other file unchanged, so the artifact never shows the
//! build's digest. The adapter computes the digest of the build's host form,
//! the build with `index.html` inside that skeleton, and treats an artifact
//! that shows exactly that digest as showing the build. The skeleton is
//! fixed, so only the build's own page inside it has that SHA-256; a page
//! that only looks wrapped has another. A changed skeleton shows as a
//! mismatch, never as a match.

use crate::artifact::digest_of;
use sitesync_sdk::digest::{Sha256, digest_folder, hex, sha256};
use std::fs;
use std::path::Path;

/// The text the built-in `Artifact` publish puts before the staged
/// `index.html`: one line, then a newline. Observed in a built-in publish
/// reported in issue #83 (github.com/codekiln/sitesync/issues/83).
pub const WRAP_HEAD: &str = "<!doctype html><html><head><meta charset=utf8><meta name=viewport content=\"width=device-width,initial-scale=1\"><style>:root{color-scheme:light}body{margin:0;padding:0;font:14px -apple-system,BlinkMacSystemFont,sans-serif;background:#fff;color:#000}img{max-width:100%}[hidden]:not([hidden=until-found i]){display:none!important}</style></head><body>\n";
/// The text the same publish puts after the staged `index.html`, with no
/// newline at its end. Observed with [`WRAP_HEAD`] in issue #83.
pub const WRAP_TAIL: &str = "\n</body></html>";

/// A build folder, read once: its digest and its host form's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Build {
    /// The build digest, as the core computes it.
    pub digest: String,
    /// The digest of the build with `index.html` inside the built-in
    /// tool's wrapper; `None` when the build has no `index.html`.
    pub host: Option<String>,
    /// The SHA-256 of the build's `index.html` inside the wrapper.
    pub wrapped_page: Option<String>,
    /// Each file of the host form: its path, SHA-256 and size.
    pub files: Vec<HostFile>,
    /// The title a page read of the host form would show, when it shows
    /// one.
    pub title: Option<String>,
}

/// One file of a build's host form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostFile {
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
}

/// The SHA-256 of `page` inside the built-in tool's wrapper.
pub fn wrapped_sha256(page: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(WRAP_HEAD.as_bytes());
    h.update(page);
    h.update(WRAP_TAIL.as_bytes());
    hex(&h.finish())
}

fn plain_absolute(p: &Path) -> bool {
    p.is_absolute()
        && p.components().all(|c| {
            matches!(
                c,
                std::path::Component::RootDir | std::path::Component::Normal(_)
            )
        })
}

/// Read the build folder `dir`, which must hold the build `digest`. Each
/// file is read once, and both digests come from the same bytes, so the
/// host form always belongs to the build whose digest was checked.
pub fn read_build(dir: &str, digest: &str) -> Result<Build, String> {
    let root = Path::new(dir);
    if !plain_absolute(root) {
        return Err("the request's dir is not a plain absolute path".into());
    }
    // The core's walk: no symbolic link, only regular files, within limits.
    let listed = digest_folder(root)?;
    let mut items = Vec::with_capacity(listed.files.len());
    let mut host_items = Vec::with_capacity(listed.files.len());
    let mut wrapped_page = None;
    let mut files = Vec::with_capacity(listed.files.len());
    let mut title = None;
    for f in &listed.files {
        let bytes = fs::read(root.join(f)).map_err(|e| format!("{f}: {e}"))?;
        let h = hex(&sha256(&bytes));
        if f == "index.html" {
            let w = wrapped_sha256(&bytes);
            host_items.push((f.clone(), w.clone()));
            files.push(HostFile {
                path: f.clone(),
                sha256: w.clone(),
                bytes: (WRAP_HEAD.len() + bytes.len() + WRAP_TAIL.len()) as u64,
            });
            wrapped_page = Some(w);
            // Read the title as a page read would, from the stored form.
            let stored = [WRAP_HEAD.as_bytes(), &bytes, WRAP_TAIL.as_bytes()].concat();
            title = crate::builtin::page_title(&stored).ok();
        } else {
            host_items.push((f.clone(), h.clone()));
            files.push(HostFile {
                path: f.clone(),
                sha256: h.clone(),
                bytes: bytes.len() as u64,
            });
        }
        items.push((f.clone(), h));
    }
    let d = digest_of(items);
    if d != digest {
        return Err(format!(
            "the request's dir holds the build {d}, not the request's {digest}; nothing was read from the artifact"
        ));
    }
    Ok(Build {
        digest: d,
        host: wrapped_page.as_ref().map(|_| digest_of(host_items)),
        wrapped_page,
        files,
        title,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!(
            "sitesync-claude-host-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_host_form_is_the_observed_join() {
        let staged = "<!doctype html>\n<html><body><script>x()</script>\n</body>\n</html>\n";
        let stored = format!("{WRAP_HEAD}{staged}{WRAP_TAIL}");
        assert!(stored.starts_with("<!doctype html><html><head><meta charset=utf8>"));
        assert_eq!(WRAP_HEAD.matches('\n').count(), 1);
        assert!(WRAP_HEAD.ends_with("</style></head><body>\n"));
        assert!(stored.ends_with("</script>\n</body>\n</html>\n\n</body></html>"));
        assert_eq!(
            wrapped_sha256(staged.as_bytes()),
            hex(&sha256(stored.as_bytes()))
        );
    }

    #[test]
    fn a_build_gives_its_digest_and_its_host_form() {
        let d = temp("both");
        fs::write(d.join("index.html"), "<title>Reading list</title>\n").unwrap();
        fs::create_dir_all(d.join("data")).unwrap();
        fs::write(d.join("data/a.jsonl"), "{}\n").unwrap();
        let digest = digest_folder(&d).unwrap().digest;
        let b = read_build(d.to_str().unwrap(), &digest).unwrap();
        assert_eq!(b.digest, digest);
        let host = digest_of(vec![
            (
                "index.html".into(),
                wrapped_sha256(b"<title>Reading list</title>\n"),
            ),
            ("data/a.jsonl".into(), hex(&sha256(b"{}\n"))),
        ]);
        assert_eq!(b.host.as_deref(), Some(host.as_str()));
        assert_ne!(b.host.as_deref(), Some(digest.as_str()));
    }

    #[test]
    fn a_build_without_index_html_has_no_host_form() {
        let d = temp("nopage");
        fs::write(d.join("app.js"), "x").unwrap();
        let digest = digest_folder(&d).unwrap().digest;
        let b = read_build(d.to_str().unwrap(), &digest).unwrap();
        assert_eq!(b.host, None);
    }

    #[test]
    fn a_folder_that_does_not_hold_the_requests_digest_is_refused() {
        let d = temp("other");
        fs::write(d.join("index.html"), "a").unwrap();
        let e = read_build(d.to_str().unwrap(), "sha256:00").unwrap_err();
        assert!(e.contains("not the request's"), "{e}");
    }

    #[test]
    fn a_relative_dir_or_one_that_climbs_is_refused() {
        for bad in ["dist/claude", "/tmp/../etc"] {
            let e = read_build(bad, "sha256:00").unwrap_err();
            assert!(e.contains("plain absolute"), "{bad}: {e}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_dir_that_is_a_symbolic_link_is_refused() {
        let d = temp("link");
        fs::create_dir_all(d.join("real")).unwrap();
        fs::write(d.join("real/index.html"), "a").unwrap();
        std::os::unix::fs::symlink(d.join("real"), d.join("link")).unwrap();
        let digest = digest_folder(&d.join("real")).unwrap().digest;
        let e = read_build(d.join("link").to_str().unwrap(), &digest).unwrap_err();
        assert!(e.contains("symbolic link"), "{e}");
    }
}
