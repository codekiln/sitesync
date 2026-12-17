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

/// A document skeleton the built-in `Artifact` publish has stored the
/// staged `index.html` in: the text before the page and the text after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wrapper {
    pub head: &'static str,
    pub tail: &'static str,
}

/// The text the built-in publish puts after the staged `index.html`, with
/// no newline at its end. Every known skeleton ends with it.
const TAIL: &str = "\n</body></html>";

/// Every skeleton the built-in `Artifact` publish is known to have used,
/// newest first. Each head is one line, then a newline. A copy published
/// before the tool changed its skeleton is still stored in the older one,
/// so an older entry stays until no copy uses it.
pub const WRAPPERS: &[Wrapper] = &[
    // Observed in a built-in read on 2026-12-17, issue #129
    // (github.com/codekiln/sitesync/issues/129).
    Wrapper {
        head: "<!doctype html><html><head><meta charset=utf8><meta name=viewport content=\"width=device-width,initial-scale=1,viewport-fit=cover\"><style>:root{color-scheme:light;box-sizing:border-box;padding-top:env(safe-area-inset-top,0px);padding-bottom:env(safe-area-inset-bottom,0px)}html{scroll-padding-top:env(safe-area-inset-top,0px)}body{margin:0;padding:0;font:14px -apple-system,BlinkMacSystemFont,sans-serif;background:#fff;color:#000}img{max-width:100%}[hidden]:not([hidden=until-found i]){display:none!important}</style></head><body>\n",
        tail: TAIL,
    },
    // Observed in a built-in publish reported in issue #83
    // (github.com/codekiln/sitesync/issues/83).
    Wrapper {
        head: "<!doctype html><html><head><meta charset=utf8><meta name=viewport content=\"width=device-width,initial-scale=1\"><style>:root{color-scheme:light}body{margin:0;padding:0;font:14px -apple-system,BlinkMacSystemFont,sans-serif;background:#fff;color:#000}img{max-width:100%}[hidden]:not([hidden=until-found i]){display:none!important}</style></head><body>\n",
        tail: TAIL,
    },
];

/// A build folder, read once: its digest and its host form in each known
/// skeleton.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Build {
    /// The build digest, as the core computes it.
    pub digest: String,
    /// The build with `index.html` inside each of [`WRAPPERS`], in the
    /// same order; empty when the build has no `index.html`.
    pub hosts: Vec<HostForm>,
    /// The title a page read of the host form would show, when it shows
    /// one.
    pub title: Option<String>,
}

impl Build {
    /// The host form whose digest is `digest`, if any.
    pub fn host_with(&self, digest: &str) -> Option<&HostForm> {
        self.hosts.iter().find(|h| h.digest == digest)
    }

    /// The host form in the newest skeleton.
    pub fn newest(&self) -> Option<&HostForm> {
        self.hosts.first()
    }
}

/// The build in one skeleton.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostForm {
    /// The digest of the build with `index.html` inside the skeleton.
    pub digest: String,
    /// The SHA-256 of the build's `index.html` inside the skeleton.
    pub wrapped_page: String,
    /// Each file: its path, SHA-256 and size.
    pub files: Vec<HostFile>,
}

/// One file of a build's host form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostFile {
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
}

/// The SHA-256 of `page` inside the skeleton `w`.
pub fn wrapped_sha256(w: &Wrapper, page: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(w.head.as_bytes());
    h.update(page);
    h.update(w.tail.as_bytes());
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
/// file is read once, and every digest comes from the same bytes, so each
/// host form always belongs to the build whose digest was checked.
pub fn read_build(dir: &str, digest: &str) -> Result<Build, String> {
    let root = Path::new(dir);
    if !plain_absolute(root) {
        return Err("the request's dir is not a plain absolute path".into());
    }
    // The core's walk: no symbolic link, only regular files, within limits.
    let listed = digest_folder(root)?;
    let mut items = Vec::with_capacity(listed.files.len());
    // Per skeleton: each file's path and SHA-256 for the digest, each
    // host file, and the wrapped page's SHA-256.
    type Partial = (Vec<(String, String)>, Vec<HostFile>, Option<String>);
    let mut forms: Vec<Partial> = WRAPPERS
        .iter()
        .map(|_| (Vec::new(), Vec::new(), None))
        .collect();
    let mut has_page = false;
    let mut title = None;
    for f in &listed.files {
        let bytes = fs::read(root.join(f)).map_err(|e| format!("{f}: {e}"))?;
        let h = hex(&sha256(&bytes));
        for (w, (host_items, files, wrapped_page)) in WRAPPERS.iter().zip(forms.iter_mut()) {
            let (sha, size) = if f == "index.html" {
                let s = wrapped_sha256(w, &bytes);
                *wrapped_page = Some(s.clone());
                (s, (w.head.len() + bytes.len() + w.tail.len()) as u64)
            } else {
                (h.clone(), bytes.len() as u64)
            };
            host_items.push((f.clone(), sha.clone()));
            files.push(HostFile {
                path: f.clone(),
                sha256: sha,
                bytes: size,
            });
        }
        if f == "index.html" {
            has_page = true;
            // Read the title as a page read would, from the stored form in
            // the newest skeleton.
            let w = &WRAPPERS[0];
            let stored = [w.head.as_bytes(), &bytes, w.tail.as_bytes()].concat();
            title = crate::builtin::page_title(&stored).ok();
        }
        items.push((f.clone(), h));
    }
    let d = digest_of(items);
    if d != digest {
        return Err(format!(
            "the request's dir holds the build {d}, not the request's {digest}; nothing was read from the artifact"
        ));
    }
    let hosts = if has_page {
        forms
            .into_iter()
            .map(|(host_items, files, wrapped_page)| HostForm {
                digest: digest_of(host_items),
                wrapped_page: wrapped_page.unwrap_or_default(),
                files,
            })
            .collect()
    } else {
        Vec::new()
    };
    Ok(Build {
        digest: d,
        hosts,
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
        for w in WRAPPERS {
            let stored = format!("{}{staged}{}", w.head, w.tail);
            assert!(stored.starts_with("<!doctype html><html><head><meta charset=utf8>"));
            assert_eq!(w.head.matches('\n').count(), 1);
            assert!(w.head.ends_with("</style></head><body>\n"));
            assert!(stored.ends_with("</script>\n</body>\n</html>\n\n</body></html>"));
            assert_eq!(
                wrapped_sha256(w, staged.as_bytes()),
                hex(&sha256(stored.as_bytes()))
            );
        }
    }

    #[test]
    fn the_newest_skeleton_is_the_one_read_on_2026_12_17() {
        let w = &WRAPPERS[0];
        assert!(w.head.contains("initial-scale=1,viewport-fit=cover\""));
        assert!(w.head.contains("padding-top:env(safe-area-inset-top,0px)"));
        assert!(
            w.head
                .contains("html{scroll-padding-top:env(safe-area-inset-top,0px)}")
        );
        assert_eq!(w.tail, "\n</body></html>");
        // The skeleton from issue #83 stays known, for copies stored in it.
        assert!(WRAPPERS[1..].iter().any(|o| {
            o.head
                .contains("initial-scale=1\"><style>:root{color-scheme:light}body")
        }));
        // No two entries are the same skeleton.
        for (i, a) in WRAPPERS.iter().enumerate() {
            assert!(WRAPPERS[i + 1..].iter().all(|b| b != a));
        }
    }

    #[test]
    fn a_build_gives_its_digest_and_a_host_form_per_skeleton() {
        let d = temp("both");
        fs::write(d.join("index.html"), "<title>Reading list</title>\n").unwrap();
        fs::create_dir_all(d.join("data")).unwrap();
        fs::write(d.join("data/a.jsonl"), "{}\n").unwrap();
        let digest = digest_folder(&d).unwrap().digest;
        let b = read_build(d.to_str().unwrap(), &digest).unwrap();
        assert_eq!(b.digest, digest);
        assert_eq!(b.hosts.len(), WRAPPERS.len());
        assert_eq!(b.title.as_deref(), Some("Reading list"));
        for (w, h) in WRAPPERS.iter().zip(&b.hosts) {
            let host = digest_of(vec![
                (
                    "index.html".into(),
                    wrapped_sha256(w, b"<title>Reading list</title>\n"),
                ),
                ("data/a.jsonl".into(), hex(&sha256(b"{}\n"))),
            ]);
            assert_eq!(h.digest, host);
            assert_ne!(h.digest, digest);
            assert_eq!(b.host_with(&host), Some(h));
        }
        assert_ne!(b.hosts[0].digest, b.hosts[1].digest);
    }

    #[test]
    fn a_build_without_index_html_has_no_host_form() {
        let d = temp("nopage");
        fs::write(d.join("app.js"), "x").unwrap();
        let digest = digest_folder(&d).unwrap().digest;
        let b = read_build(d.to_str().unwrap(), &digest).unwrap();
        assert!(b.hosts.is_empty());
        assert_eq!(b.newest(), None);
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
