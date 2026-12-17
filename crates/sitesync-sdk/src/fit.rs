//! Whether a copy's build fits what its host can serve.
//!
//! An adapter's `describe` answer may report the most files, bytes and
//! bytes in one file a copy may hold, the file types the host serves, and
//! whether the host serves a file only at its own path. [`problems`]
//! checks a build folder against those reports before any write, so a
//! build the host would refuse, or one whose links would answer 404, stops
//! at `plan` and `check --adapters`.
//!
//! The link check reads the build's HTML as hostile text: it takes only
//! `href` and `src` values, never follows or fetches one, and compares each
//! with the list of the build's files, so nothing outside the build is
//! read.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use crate::digest::list_folder;
use crate::protocol::{Describe, Paths};

/// The most files or links one problem names; the rest are counted.
pub const MAX_NAMED: usize = 20;

/// The longest `href` or `src` value the link check reads. A longer one
/// stops the check with an error.
pub const MAX_ATTRIBUTE: usize = 8192;

/// Whether `d` reports anything [`problems`] would check.
pub fn checks_anything(d: &Describe) -> bool {
    d.limit_files.is_some()
        || d.limit_bytes.is_some()
        || d.limit_file_bytes.is_some()
        || d.limit_types.is_some()
        || d.paths == Paths::Exact
}

/// Every way the build in `dir` breaks what `d` reports, one message per
/// broken limit. An error, in place of a list, means the check could not
/// be made: the folder can't be read, or a page holds an attribute longer
/// than [`MAX_ATTRIBUTE`].
pub fn problems(dir: &Path, d: &Describe) -> Result<Vec<String>, String> {
    if !checks_anything(d) {
        return Ok(Vec::new());
    }
    let files = list_folder(dir)?;
    let mut out = Vec::new();
    if let Some(max) = d.limit_files
        && files.len() as u64 > max as u64
    {
        out.push(format!(
            "the build holds {} files where its host takes {max}",
            files.len()
        ));
    }
    if let Some(max) = d.limit_bytes {
        let total: u64 = files.iter().map(|(_, n)| *n).sum();
        if total > max as u64 {
            out.push(format!(
                "the build holds {total} bytes where its host takes {max}"
            ));
        }
    }
    if let Some(max) = d.limit_file_bytes {
        let mut list = Named::default();
        for (rel, n) in &files {
            if *n > max as u64 {
                list.push(format!("{rel} ({n} bytes)"));
            }
        }
        if let Some(names) = list.finish() {
            out.push(format!(
                "files larger than the {max} bytes its host takes in one file: {names}"
            ));
        }
    }
    if let Some(types) = &d.limit_types {
        let mut list = Named::default();
        for (rel, _) in &files {
            let ty = extension(rel);
            if !types.iter().any(|t| t == ty) {
                if ty.is_empty() {
                    list.push(format!("{rel} (no type)"));
                } else {
                    list.push(format!("{rel} (.{ty})"));
                }
            }
        }
        if let Some(names) = list.finish() {
            out.push(format!("files of a type its host does not serve: {names}"));
        }
    }
    if d.paths == Paths::Exact {
        let names: BTreeSet<&str> = files.iter().map(|(r, _)| r.as_str()).collect();
        let mut list = Named::default();
        for (rel, _) in &files {
            if !rel.ends_with(".html") {
                continue;
            }
            let html = fs::read(dir.join(rel)).map_err(|e| format!("{rel}: {e}"))?;
            for link in links(&html).map_err(|e| format!("{rel}: {e}"))? {
                if let Some(why) = broken(rel, &link, &names) {
                    list.push(format!("{rel} links to {} ({why})", quoted(&link)));
                }
            }
        }
        if let Some(names) = list.finish() {
            out.push(format!(
                "links that name no file in the build, where its host serves a file only at its own path: {names}"
            ));
        }
    }
    Ok(out)
}

/// Up to [`MAX_NAMED`] names and a count of the rest.
#[derive(Default)]
struct Named {
    names: Vec<String>,
    more: usize,
}

impl Named {
    fn push(&mut self, s: String) {
        if self.names.len() < MAX_NAMED {
            self.names.push(s);
        } else {
            self.more += 1;
        }
    }

    fn finish(self) -> Option<String> {
        if self.names.is_empty() {
            return None;
        }
        let mut s = self.names.join(", ");
        if self.more > 0 {
            s.push_str(&format!(", and {} more", self.more));
        }
        Some(s)
    }
}

/// A file's type: the text after the last dot of its name, or the empty
/// string when the name has no dot after its first character.
pub fn extension(rel: &str) -> &str {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    match name.rfind('.') {
        Some(i) if i > 0 => &name[i + 1..],
        _ => "",
    }
}

fn quoted(s: &str) -> String {
    format!("\"{}\"", s.escape_debug())
}

/// Why `link`, found in the page `page`, names no file of the build, or
/// `None` when it names one or is not checked.
pub fn broken(page: &str, link: &str, names: &BTreeSet<&str>) -> Option<&'static str> {
    let link = link.trim_matches(|c: char| c.is_ascii_whitespace());
    let link: String = link
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
        .map(|c| if c == '\\' { '/' } else { c })
        .collect();
    if link.starts_with("//") || has_scheme(&link) || link.starts_with('#') {
        return None;
    }
    let path = link.split(['#', '?']).next().unwrap_or("");
    if path.starts_with('/') {
        return Some("root-relative; the host serves the copy below a prefix");
    }
    if path.is_empty() {
        // Only a query: the page itself.
        return None;
    }
    let mut parts: Vec<String> = page.split('/').map(str::to_string).collect();
    parts.pop();
    let raw: Vec<&str> = path.split('/').collect();
    let mut folder = false;
    for (i, seg) in raw.iter().enumerate() {
        let last = i + 1 == raw.len();
        let Some(seg) = percent_decode(seg) else {
            return Some("no such file");
        };
        if seg.contains('/') {
            return Some("no such file");
        }
        match seg.as_str() {
            "." => folder = last,
            ".." => {
                if parts.pop().is_none() {
                    return Some("climbs out of the build");
                }
                folder = last;
            }
            "" if last => folder = true,
            _ => {
                parts.push(seg);
                folder = false;
            }
        }
    }
    let target = if folder {
        let mut p = parts.join("/");
        if !p.is_empty() {
            p.push('/');
        }
        p.push_str("index.html");
        p
    } else {
        parts.join("/")
    };
    if names.contains(target.as_str()) {
        None
    } else if !folder && names.contains(format!("{target}.html").as_str()) {
        Some("no such file; the page is at this address with .html")
    } else if !folder && names.contains(format!("{target}/index.html").as_str()) {
        Some("no such file; the folder needs a closing slash")
    } else {
        Some("no such file")
    }
}

/// Whether `s` starts with a URL scheme: a letter, then letters, digits,
/// `+`, `-` or `.`, then `:`.
fn has_scheme(s: &str) -> bool {
    let b = s.as_bytes();
    if !b.first().is_some_and(u8::is_ascii_alphabetic) {
        return false;
    }
    for &c in &b[1..] {
        if c == b':' {
            return true;
        }
        if !(c.is_ascii_alphanumeric() || matches!(c, b'+' | b'-' | b'.')) {
            return false;
        }
    }
    false
}

fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let h = b.get(i + 1..i + 3)?;
            let h = std::str::from_utf8(h).ok()?;
            out.push(u8::from_str_radix(h, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Every `href` and `src` value in an HTML page, decoded. Skips comments
/// and the text of `script` and `style` elements, which hold no
/// attributes. Fails on a value longer than [`MAX_ATTRIBUTE`] bytes.
pub fn links(html: &[u8]) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut i = 0;
    let n = html.len();
    while i < n {
        if html[i] != b'<' {
            i += 1;
            continue;
        }
        if html[i..].starts_with(b"<!--") {
            i = match find(html, i + 4, b"-->") {
                Some(j) => j + 3,
                None => n,
            };
            continue;
        }
        if !html.get(i + 1).is_some_and(u8::is_ascii_alphabetic) {
            i += 1;
            continue;
        }
        // A start tag: its name, then attributes up to `>`.
        let start = i + 1;
        i = start;
        while i < n && !is_space(html[i]) && html[i] != b'>' && html[i] != b'/' {
            i += 1;
        }
        let name = html[start..i].to_ascii_lowercase();
        loop {
            while i < n && (is_space(html[i]) || html[i] == b'/') {
                i += 1;
            }
            if i >= n || html[i] == b'>' {
                i += 1;
                break;
            }
            let a = i;
            while i < n && !is_space(html[i]) && !matches!(html[i], b'>' | b'=' | b'/') {
                i += 1;
            }
            let attr = html[a..i].to_ascii_lowercase();
            while i < n && is_space(html[i]) {
                i += 1;
            }
            if i >= n || html[i] != b'=' {
                continue;
            }
            i += 1;
            while i < n && is_space(html[i]) {
                i += 1;
            }
            let (v0, v1);
            if i < n && (html[i] == b'"' || html[i] == b'\'') {
                let q = html[i];
                v0 = i + 1;
                let end = html[v0..].iter().position(|&c| c == q).map(|p| v0 + p);
                v1 = end.unwrap_or(n);
                i = (v1 + 1).min(n);
            } else {
                v0 = i;
                while i < n && !is_space(html[i]) && html[i] != b'>' {
                    i += 1;
                }
                v1 = i;
            }
            if attr == b"href" || attr == b"src" {
                if v1 - v0 > MAX_ATTRIBUTE {
                    return Err(format!(
                        "an {} value of {} bytes, longer than the {MAX_ATTRIBUTE} the link check reads",
                        String::from_utf8_lossy(&attr),
                        v1 - v0
                    ));
                }
                out.push(decode(&String::from_utf8_lossy(&html[v0..v1])));
            }
        }
        if name == b"script" || name == b"style" {
            let mut close = b"</".to_vec();
            close.extend_from_slice(&name);
            i = find_ci(html, i, &close).unwrap_or(n);
        }
    }
    Ok(out)
}

fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r' | b'\x0c')
}

fn find(h: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    h.get(from..)?
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| from + p)
}

fn find_ci(h: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    h.get(from..)?
        .windows(needle.len())
        .position(|w| w.eq_ignore_ascii_case(needle))
        .map(|p| from + p)
}

/// Decode `&amp;`, `&quot;`, `&#39;` and numeric character references;
/// leave every other `&` as it is.
fn decode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let semi = rest.as_bytes()[..rest.len().min(12)]
            .iter()
            .position(|&b| b == b';');
        let ent = semi.map(|j| &rest[1..j]);
        let ch = match ent {
            Some("amp") => Some('&'),
            Some("quot") => Some('"'),
            Some(e) if e.starts_with("#x") || e.starts_with("#X") => {
                u32::from_str_radix(&e[2..], 16)
                    .ok()
                    .and_then(char::from_u32)
            }
            Some(e) if e.starts_with('#') => e[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match (ch, semi) {
            (Some(c), Some(j)) => {
                out.push(c);
                rest = &rest[j + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}
