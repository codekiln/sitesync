//! The live-id list of #44: `live-ids.txt` in the configuration folder, one
//! id per line, mode 600. The pre-commit guard refuses staged text that
//! holds a listed id, so the harness appends every private id it sees
//! before any record, state or report names it.

use crate::fsx;
use std::path::Path;

/// The shortest id the list keeps; #44's scripts ignore shorter lines, so
/// a short line cannot match every file.
pub const MIN_LEN: usize = 8;

/// The ids already listed: `#` starts a comment, blank space is dropped.
pub fn read(list: &Path) -> Result<Vec<String>, String> {
    let bytes = fsx::read_private(list)?.unwrap_or_default();
    let text = String::from_utf8(bytes).map_err(|_| format!("{}: not UTF-8", list.display()))?;
    Ok(text
        .lines()
        .map(|l| {
            l.split('#')
                .next()
                .unwrap_or("")
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect::<String>()
        })
        .filter(|l| l.len() >= MIN_LEN)
        .collect())
}

/// Whether an id is one the list holds: a private copy's id. A GitHub Pages
/// address or host id is public, so it is never listed.
pub fn private(id: &str) -> bool {
    id.len() >= MIN_LEN
        && !id.contains(".github.io")
        && !id.contains(":gh-pages:")
        && !id.chars().any(|c| c.is_whitespace() || c == '#')
}

/// Append each private id not yet listed, keeping the lines already there.
/// Returns how many were added.
pub fn add(list: &Path, found: &[String]) -> Result<usize, String> {
    let dir = list
        .parent()
        .ok_or_else(|| format!("{}: has no folder", list.display()))?;
    fsx::secure_dir(dir)?;
    let mut text = String::from_utf8(fsx::read_private(list)?.unwrap_or_default())
        .map_err(|_| format!("{}: not UTF-8", list.display()))?;
    let mut have = read(list)?;
    let mut added = 0;
    for id in found {
        if !private(id) || have.contains(id) {
            continue;
        }
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(id);
        text.push('\n');
        have.push(id.clone());
        added += 1;
    }
    if added > 0 || fsx::read_private(list)?.is_none() {
        fsx::write_private(list, text.as_bytes())?;
    }
    Ok(added)
}

/// The ids of private copies in a saved tool result: Claude artifact slugs
/// (UUIDs) and addresses, ChatGPT project, version and deployment ids, and
/// addresses under `chatgpt.site`. A result can list every artifact or Site
/// the person owns; each of those is private too.
pub fn scan(text: &str) -> Vec<String> {
    let b = text.as_bytes();
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c == b'-' || c == b'.';
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if !word(b[i]) || (i > 0 && word(b[i - 1])) {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < b.len() && word(b[j]) {
            j += 1;
        }
        let w = text[i..j].trim_end_matches('.');
        for part in w.split('.').collect::<Vec<_>>().windows(1) {
            let p = part[0];
            if is_uuid(p) || is_appg(p) {
                out.push(p.to_string());
            }
        }
        if w.ends_with(".chatgpt.site") {
            out.push(w.to_string());
            out.push(format!("https://{w}"));
        }
        i = j;
    }
    for (k, _) in text.match_indices("https://claude.ai/artifact/") {
        let rest = &text[k..];
        let end = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || "-:/._".contains(c)))
            .unwrap_or(rest.len());
        out.push(rest[..end].to_string());
    }
    let mut seen = Vec::new();
    for id in out {
        if !seen.contains(&id) {
            seen.push(id);
        }
    }
    seen
}

fn is_uuid(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    parts.len() == 5
        && parts
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(p, n)| p.len() == n && p.bytes().all(|c| c.is_ascii_hexdigit()))
}

fn is_appg(s: &str) -> bool {
    s.len() > 12
        && s.starts_with("appg")
        && s.as_bytes().get(7) == Some(&b'_')
        && s[4..7].bytes().all(|c| c.is_ascii_lowercase())
        && s[8..]
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_result_gives_up_every_private_id_it_holds() {
        let t = r#"{"slug":"00000000-0000-4000-8000-0000000000a1","url":"https://claude.ai/artifact/00000000-0000-4000-8000-0000000000a1","id":"appgprj_fake0000example","current_live_url":"https://fake-site-1.example.chatgpt.site/"}"#;
        let ids = super::scan(t);
        for want in [
            "00000000-0000-4000-8000-0000000000a1",
            "https://claude.ai/artifact/00000000-0000-4000-8000-0000000000a1",
            "appgprj_fake0000example",
            "fake-site-1.example.chatgpt.site",
            "https://fake-site-1.example.chatgpt.site",
        ] {
            assert!(ids.contains(&want.to_string()), "{want} in {ids:?}");
        }
        assert!(super::scan("a plain sentence with no id").is_empty());
    }

    use super::*;
    use std::fs;

    fn list(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("sitesync-live-ids-{name}"));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        fs::canonicalize(&d).unwrap().join("cfg/live-ids.txt")
    }

    #[test]
    fn an_id_is_added_once_and_the_old_lines_stay() {
        let l = list("once");
        add(&l, &["fake-slug-0000000001".into()]).unwrap();
        fsx::write_private(
            &l,
            format!(
                "# mine\n{}keep-this-id-0001\n",
                fs::read_to_string(&l).unwrap()
            )
            .as_bytes(),
        )
        .unwrap();
        assert_eq!(
            add(
                &l,
                &["fake-slug-0000000001".into(), "fake-slug-0000000002".into()]
            )
            .unwrap(),
            1
        );
        let text = fs::read_to_string(&l).unwrap();
        assert!(text.starts_with("# mine\n"), "{text}");
        assert_eq!(text.matches("fake-slug-0000000001").count(), 1);
        assert!(text.contains("keep-this-id-0001"));
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&l).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn a_pages_address_is_not_listed() {
        let l = list("pages");
        let n = add(
            &l,
            &[
                "https://example-person.github.io/sitesync/live-test/".into(),
                "example-person/sitesync:gh-pages:live-test".into(),
                "short".into(),
            ],
        )
        .unwrap();
        assert_eq!(n, 0);
        assert!(read(&l).unwrap().is_empty());
    }
}
