//! Reading the text results of Claude Code's built-in `Artifact` and
//! `ArtifactData` tools.
//!
//! Each result is read line by line from its first line, at the places the
//! tool puts each value: a header that must name the artifact, version and
//! owner the adapter expects, then exactly the lines the header counts, then
//! at most one `<artifact-stored-declaration>` block. Text in any other
//! place, and any line that does not match its form, refuses the result.
//! The text after those places, such as a page's HTML or a file's content,
//! is written by the artifact's writers and is never searched for a value,
//! except a page's `<title>`, read as `page` reads a build's.

use crate::config::{
    valid_artifact_url, valid_cursor, valid_path, valid_slug, valid_title, valid_version,
};
use crate::results::{DbPage, Doc, doc_of};
use crate::session::cut;
use sitesync_agent_step::extract::{LIMITS, object_at};
use sitesync_sdk::json::{self, Value};
use sitesync_sdk::text::printable;
use std::collections::{BTreeMap, BTreeSet};

/// The tag around a stored declaration.
const DECL_OPEN: &str = "<artifact-stored-declaration>";
const DECL_CLOSE: &str = "</artifact-stored-declaration>";
/// The separator the tools put between an artifact list line's parts.
const DASH: &str = " — ";
const ARTIFACT_URL: &str = "https://claude.ai/artifact/";

fn show(s: &str) -> String {
    printable(&cut(s, 120))
}

/// The lines of a result, without a trailing `\r`.
fn lines(text: &str) -> Vec<&str> {
    text.split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect()
}

/// A JSON string at the start of `s`, read with the strict reader, and the
/// text after it.
fn quoted(s: &str) -> Result<(String, &str), String> {
    let b = s.as_bytes();
    if b.first() != Some(&b'"') {
        return Err("a quoted name does not start with a quote".into());
    }
    let mut esc = false;
    for (i, &c) in b.iter().enumerate().skip(1) {
        if esc {
            esc = false;
        } else if c == b'\\' {
            esc = true;
        } else if c == b'"' {
            return match json::parse(&s[..=i], LIMITS) {
                Ok(Value::Str(t)) => Ok((t, &s[i + 1..])),
                _ => Err("a quoted name is not a JSON string".into()),
            };
        }
    }
    Err("a quoted name is not closed".into())
}

/// The decimal number at the start of `s` and the text after it.
fn number(s: &str) -> Option<(u64, &str)> {
    let n = s.bytes().take_while(u8::is_ascii_digit).count();
    if n == 0 || n > 15 {
        return None;
    }
    Some((s[..n].parse().ok()?, &s[n..]))
}

fn hex_of(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The version token at the start of `s`, up to `end`.
fn version_until<'a>(s: &'a str, end: &str) -> Result<(&'a str, &'a str), String> {
    let i = s.find(end).ok_or("its header has no version")?;
    let v = &s[..i];
    if !valid_version(v) {
        return Err("its header's version is not a version".into());
    }
    Ok((v, &s[i + end.len()..]))
}

/// Count the lines of `ls` that open a declaration. The tool's note line
/// names the tag inside a sentence; only a line that is the tag opens one.
fn decl_tags(ls: &[&str]) -> usize {
    ls.iter().filter(|l| l.trim() == DECL_OPEN).count()
}

/// Read the declaration block that starts at line `at`: the opening tag
/// alone on its line, one JSON object read with the strict reader, and the
/// closing tag on the line after it. Returns the object and the index of
/// the line after the closing tag.
fn declaration(ls: &[&str], at: usize) -> Result<(BTreeMap<String, Value>, usize), String> {
    if ls.get(at) != Some(&DECL_OPEN) {
        return Err("its declaration does not start where the tool puts it".into());
    }
    // The object may span lines; read it from the joined text that follows.
    let rest = ls[at + 1..].join("\n");
    let (o, end) = object_at(&rest, 0).map_err(|e| format!("its declaration: {e}"))?;
    let after = &rest[end..];
    let after = after
        .strip_prefix('\n')
        .ok_or("text follows its declaration on the same line")?;
    if !after.starts_with(DECL_CLOSE)
        || !after[DECL_CLOSE.len()..]
            .split('\n')
            .next()
            .is_some_and(str::is_empty)
    {
        return Err("its declaration is not closed where the tool closes it".into());
    }
    let used = rest[..end].matches('\n').count() + 1;
    Ok((o, at + 1 + used + 1))
}

// ---------------------------------------------------------------- list

/// One artifact line of an `Artifact` `list` result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// The first word in the parentheses: `mine`, `shared`, …
    pub rel: String,
    pub title: String,
    pub url: String,
}

/// One page of `Artifact` `list`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListPage {
    pub artifacts: Vec<Listed>,
    pub next: Option<String>,
}

fn listed(line: &str) -> Result<Listed, String> {
    let rest = line
        .strip_prefix("- (")
        .ok_or("an artifact line does not start with \"- (\"")?;
    let close = rest
        .find(')')
        .ok_or("an artifact line's kind is not closed")?;
    let tags = &rest[..close];
    let rel = tags.split(", ").next().unwrap_or("").to_string();
    let rest = rest[close + 1..]
        .strip_prefix(' ')
        .ok_or("an artifact line has no title")?;
    // The title is written by the artifact's owner and may hold the
    // separator; the tool's own fields follow the last address, so read from
    // the right.
    let sep = format!("{DASH}{ARTIFACT_URL}");
    let at = rest.rfind(&sep).ok_or("an artifact line has no address")?;
    let title = &rest[..at];
    let tail = &rest[at + DASH.len()..];
    let url_end = tail.find(DASH).ok_or("an artifact line has no date")?;
    let url = &tail[..url_end];
    if !valid_artifact_url(url) {
        return Err(format!(
            "an artifact line's address is malformed: {}",
            show(url)
        ));
    }
    if !tail[url_end..].starts_with(&format!("{DASH}updated ")) {
        return Err("an artifact line's address is not followed by its date".into());
    }
    Ok(Listed {
        rel,
        title: title.to_string(),
        url: url.to_string(),
    })
}

/// Read an `Artifact` `list` result.
pub fn list_page(text: &str) -> Result<ListPage, String> {
    let ls = lines(text);
    let head = ls[0];
    let mut i = 1;
    let mut artifacts = Vec::new();
    if head.starts_with("No ") && head.contains("artifacts") {
        // An account with no artifacts.
    } else {
        let (n, rest) = number(head).ok_or("its first line does not count the artifacts")?;
        if !(rest.starts_with(" published artifact") && head.ends_with(':')) {
            return Err("its first line is not the list's header".into());
        }
        let n = n as usize;
        if n > 1000 {
            return Err("it counts more than 1,000 artifacts in one page".into());
        }
        for _ in 0..n {
            let line = ls
                .get(i)
                .ok_or("it holds fewer artifact lines than its header counts")?;
            artifacts.push(listed(line)?);
            i += 1;
        }
    }
    let mut next = None;
    if let Some(l) = ls.get(i)
        && l.starts_with("(More exist")
    {
        let rest = l
            .strip_prefix("(More exist: pass `page_token` ")
            .ok_or("its page-token line is malformed")?;
        let (tok, after) = quoted(rest)?;
        if after != " with the same `scope` to list the next ones.)" || !valid_cursor(&tok) {
            return Err("its page-token line is malformed".into());
        }
        next = Some(tok);
        i += 1;
    }
    if ls[i..].iter().any(|l| !l.trim().is_empty()) {
        return Err("it holds more lines than its header counts".into());
    }
    Ok(ListPage { artifacts, next })
}

// ---------------------------------------------------------- files listing

/// One file of a files listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedFile {
    pub path: String,
    pub bytes: u64,
    /// The first 32 hexadecimal digits of the file's SHA-256, when shown.
    pub prefix: Option<String>,
}

/// An `Artifact` `list` with `scope: "files"` result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listing {
    pub version: String,
    pub files: Vec<ListedFile>,
    /// The stored declaration; empty when the result shows none.
    pub capabilities: BTreeMap<String, Value>,
}

fn listed_file(line: &str) -> Result<ListedFile, String> {
    let rest = line
        .strip_prefix("- ")
        .ok_or("a file line does not start with \"- \"")?;
    let (path, rest) = quoted(rest)?;
    if !valid_path(&path) {
        return Err(format!(
            "it lists a path sitesync cannot publish: {}",
            show(&path)
        ));
    }
    let parts: Vec<&str> = rest.split("  ").collect();
    let ok_type = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_graphic());
    if !(parts.len() == 3 || parts.len() == 4) || !parts[0].is_empty() || !ok_type(parts[1]) {
        return Err(format!("the line for {} is malformed", show(&path)));
    }
    let bytes = match number(parts[2]) {
        Some((n, " bytes")) => n,
        _ => return Err(format!("the size of {} is malformed", show(&path))),
    };
    let prefix = match parts.get(3) {
        None => None,
        Some(h) => match h.strip_prefix("sha256 ").and_then(|h| h.strip_suffix('…')) {
            Some(h) if hex_of(h, 32) => Some(h.to_string()),
            _ => return Err(format!("the SHA-256 of {} is malformed", show(&path))),
        },
    };
    Ok(ListedFile {
        path,
        bytes,
        prefix,
    })
}

/// Read an `Artifact` `list` with `scope: "files"` result for `url`.
pub fn listing(text: &str, url: &str) -> Result<Listing, String> {
    let ls = lines(text);
    let head = ls[0]
        .strip_prefix("Published files of ")
        .ok_or("it does not start with the files listing's header")?;
    let rest = head
        .strip_prefix(url)
        .and_then(|r| r.strip_prefix(" (version "))
        .ok_or_else(|| format!("its header names another artifact than {url}"))?;
    let (version, rest) = version_until(rest, ") (")?;
    if !rest.starts_with("the user owns it") {
        return Err(format!("its header does not say the user owns {url}"));
    }
    // The count follows the first `), <n> file` after the ownership note.
    let mut count = None;
    for (i, _) in rest.match_indices("), ") {
        if let Some((n, after)) = number(&rest[i + 3..])
            && (after.starts_with(" files by path") || after.starts_with(" file by path"))
        {
            count = Some(n as usize);
            break;
        }
    }
    let n = count.ok_or("its header does not count the files")?;
    if n > 10_000 {
        return Err("it lists more than 10,000 files".into());
    }
    let mut files = Vec::new();
    let mut seen = BTreeSet::new();
    for k in 0..n {
        let line = ls
            .get(1 + k)
            .ok_or("it holds fewer file lines than its header counts")?;
        let f = listed_file(line)?;
        if !seen.insert(f.path.clone()) {
            return Err(format!("it lists {} twice", show(&f.path)));
        }
        files.push(f);
    }
    let mut i = 1 + n;
    let tags = decl_tags(&ls);
    let capabilities = if ls
        .get(i)
        .is_some_and(|l| l.starts_with("[Stored for the live version"))
    {
        if !ls[i].ends_with(']') {
            return Err("its declaration note is malformed".into());
        }
        if tags != 1 {
            return Err("it holds more than one declaration tag".into());
        }
        let (caps, next) = declaration(&ls, i + 1)?;
        i = next;
        caps
    } else {
        if tags != 0 {
            return Err("it holds a declaration tag where the tool puts none".into());
        }
        BTreeMap::new()
    };
    // Notes may follow; a file line there would be one the header did not
    // count.
    if ls[i..].iter().any(|l| l.starts_with("- \"")) {
        return Err("it holds more file lines than its header counts".into());
    }
    Ok(Listing {
        version: version.to_string(),
        files,
        capabilities,
    })
}

// ----------------------------------------------------------------- read

/// An `Artifact` `read` result for an artifact's page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub slug: String,
    pub version: String,
    /// The `<title>` of the page, which Claude keeps equal to the
    /// artifact's title.
    pub title: String,
}

/// Read an `Artifact` `read` result.
pub fn page(text: &str) -> Result<Page, String> {
    let ls = lines(text);
    let head = ls[0]
        .strip_prefix("[Artifact ")
        .ok_or("it does not start with the artifact's header")?;
    if !head.ends_with(']') {
        return Err("its header is not one bracketed line".into());
    }
    let sp = head.find(' ').ok_or("its header has no slug")?;
    let slug = &head[..sp];
    if !valid_slug(slug) {
        return Err("its header's slug is not a slug".into());
    }
    let rest = head[sp..]
        .strip_prefix(" (version ")
        .ok_or("its header has no version")?;
    let (version, rest) = version_until(rest, ")")?;
    if !rest.starts_with(" — owned by you,") {
        return Err("its header does not say the artifact is owned by you".into());
    }
    // Bracketed notes, then at most one declaration, then the page.
    let mut i = 1;
    while ls
        .get(i)
        .is_some_and(|l| l.starts_with('[') && l.ends_with(']'))
    {
        i += 1;
    }
    if ls.get(i) == Some(&DECL_OPEN) {
        let (_, next) = declaration(&ls, i)?;
        i = next;
    }
    let html = ls[i.min(ls.len())..].join("\n");
    let title = page_title(html.as_bytes())?;
    Ok(Page {
        slug: slug.to_string(),
        version: version.to_string(),
        title,
    })
}

/// The artifact's title as a stored page shows it: the one `<title>`
/// before any inline SVG in the page's first 64 KiB.
pub fn page_title(html: &[u8]) -> Result<String, String> {
    let lower = html[..html.len().min(crate::page::MAX_HEAD)].to_ascii_lowercase();
    // An inline SVG may hold its own <title>, its accessible name; only the
    // titles before the first <svg can be the page's.
    let svg = lower
        .windows(4)
        .position(|w| w == b"<svg")
        .unwrap_or(lower.len());
    if lower[..svg].windows(6).filter(|w| w == b"<title").count() != 1 {
        return Err("its page does not hold exactly one <title> element where Claude puts the artifact's title".into());
    }
    let title = crate::page::title_of(html).map_err(|e| format!("its page: {e}"))?;
    if !valid_title(&title) {
        return Err("its page's title is malformed".into());
    }
    Ok(title)
}

// ------------------------------------------------------------ read paths

/// An `Artifact` `read` with `paths` result: each file's size and full
/// SHA-256.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hashes {
    pub version: String,
    pub files: BTreeMap<String, (u64, String)>,
}

/// Read an `Artifact` `read` with `paths` result for `url`, which must
/// report each of `paths` once and no other file.
pub fn hashes(text: &str, url: &str, paths: &[String]) -> Result<Hashes, String> {
    let ls = lines(text);
    let rest = ls[0]
        .strip_prefix("Files saved under ")
        .ok_or("it does not start with the saved files' header")?;
    let (_, rest) = quoted(rest)?;
    let rest = rest
        .strip_prefix(" from version ")
        .ok_or("its header has no version")?;
    let (version, rest) = version_until(rest, " of ")?;
    let rest = rest
        .strip_prefix(url)
        .ok_or_else(|| format!("its header names another artifact than {url}"))?;
    if !(rest == "." || rest.starts_with(". ")) {
        return Err(format!("its header names another artifact than {url}"));
    }
    let want: BTreeSet<&str> = paths.iter().map(String::as_str).collect();
    let mut files = BTreeMap::new();
    for k in 0..paths.len() {
        let line = ls
            .get(1 + k)
            .ok_or("it reports fewer files than the call named")?;
        let rest = line
            .strip_prefix("- ")
            .ok_or("a saved-file line is malformed")?;
        let (path, rest) = quoted(rest)?;
        if !valid_path(&path) {
            return Err(format!(
                "it reports a path sitesync cannot publish: {}",
                show(&path)
            ));
        }
        if !want.contains(path.as_str()) {
            return Err(format!(
                "it reports {}, a file the call did not name",
                show(&path)
            ));
        }
        let rest = rest
            .strip_prefix(" saved (")
            .ok_or("a saved-file line is malformed")?;
        let (bytes, rest) = number(rest).ok_or("a saved file's size is malformed")?;
        let rest = rest
            .strip_prefix(" bytes, ")
            .ok_or("a saved file's size is malformed")?;
        let (_, rest) = quoted(rest)?;
        let rest = rest
            .strip_prefix(", sha256 ")
            .ok_or("a saved file's SHA-256 is missing")?;
        // `get` and not `split_at`: byte 64 may fall inside a character.
        let (hash, tail) = (rest.get(..64).unwrap_or(rest), rest.get(64..).unwrap_or(""));
        if !hex_of(hash, 64) || !(tail == ")" || tail == ") — full text below") {
            return Err(format!("the SHA-256 line of {} is malformed", show(&path)));
        }
        if files
            .insert(path.clone(), (bytes, hash.to_string()))
            .is_some()
        {
            return Err(format!("it reports {} twice", show(&path)));
        }
    }
    if ls
        .get(1 + paths.len())
        .is_some_and(|l| l.starts_with("- \""))
    {
        return Err("it reports more files than the call named".into());
    }
    Ok(Hashes {
        version: version.to_string(),
        files,
    })
}

// ---------------------------------------------------------------- rows

/// Read an `ArtifactData` `list` result for `collection`. The whole page
/// must be the counted documents between the tool's begin and end lines;
/// any text after them, such as a note that more documents remain, refuses
/// the result, since this adapter reads one page with the built-in tools.
pub fn rows_page(text: &str, collection: &str) -> Result<DbPage, String> {
    let ls = lines(text);
    let none = format!(
        "No documents matched in collection {}.",
        json::to_string(&Value::Str(collection.into()))
    );
    if ls[0] == none {
        if ls[1..].iter().any(|l| !l.trim().is_empty()) {
            return Err("text follows its no-documents line".into());
        }
        return Ok(DbPage {
            docs: Vec::new(),
            next: None,
        });
    }
    let (n, rest) = number(ls[0]).ok_or("its first line does not count the documents")?;
    let what = if n == 1 {
        " document from collection "
    } else {
        " documents from collection "
    };
    let rest = rest
        .strip_prefix(what)
        .ok_or("its first line is not the documents' header")?;
    let (c, rest) = quoted(rest)?;
    if c != collection || rest != ":" {
        return Err(format!(
            "its header names another collection than {collection}"
        ));
    }
    let n = n as usize;
    let begin = ls
        .get(1)
        .and_then(|l| l.strip_prefix("=== BEGIN ARTIFACT DB "))
        .ok_or("its documents do not start with the tool's begin line")?;
    let tag: String = begin
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .collect();
    if tag.is_empty()
        || tag.len() > 64
        || !begin[tag.len()..].starts_with(DASH)
        || !begin.ends_with(" ===")
    {
        return Err("its begin line is malformed".into());
    }
    let mut docs = Vec::new();
    for k in 0..n {
        let line = ls
            .get(2 + k)
            .ok_or("it holds fewer document lines than its header counts")?;
        if !line.starts_with('{') {
            return Err("a line inside the documents is not a JSON object".into());
        }
        docs.push(match json::parse(line, LIMITS) {
            Ok(v) => doc_of(&v),
            Err(e) => Doc::Unreadable(format!("a document line: {e}")),
        });
    }
    if ls.get(2 + n) != Some(&format!("=== END ARTIFACT DB {tag} ===").as_str()) {
        return Err(format!(
            "its {n} documents are not followed by the end line its begin line opened"
        ));
    }
    if ls[3 + n..].iter().any(|l| !l.trim().is_empty()) {
        return Err(
            "text follows its documents, such as a note that more remain; sitesync reads up to 1,000 documents through the built-in tools"
                .into(),
        );
    }
    Ok(DbPage { docs, next: None })
}

/// The artifact addresses in a publish result, each once.
pub fn addresses(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (i, _) in text.match_indices(ARTIFACT_URL) {
        let id: String = text[i + ARTIFACT_URL.len()..]
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .take(65)
            .collect();
        out.insert(format!("{ARTIFACT_URL}{id}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://claude.ai/artifact/fake000000000044133640";
    const SLUG: &str = "00000000-0000-4000-8000-0000000000a1";
    const VERSION: &str = "1700000000-ab12";

    fn fixture(name: &str) -> String {
        let p = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{p}: {e}"))
    }

    #[test]
    fn the_recorded_artifact_list_is_read() {
        let p = list_page(&fixture("builtin-list.txt")).unwrap();
        assert_eq!(p.artifacts.len(), 3);
        assert_eq!(p.artifacts[0].title, "sitesync live test f1e37d32");
        assert_eq!(p.artifacts[0].url, URL);
        assert_eq!(p.artifacts[0].rel, "mine");
        assert_eq!(p.next.as_deref(), Some("fakePageToken-0001_abc"));
    }

    #[test]
    fn an_injected_artifact_line_is_refused() {
        let t = fixture("builtin-list.txt").replacen("3 published", "2 published", 1);
        assert!(list_page(&t).unwrap_err().contains("more lines"));
    }

    #[test]
    fn a_title_that_imitates_an_address_keeps_the_real_address() {
        let t = format!(
            "1 published artifact (most recently opened or updated first):\n- (mine, web page, not a Doc) Reading list — https://claude.ai/artifact/fake000000000000000009 — updated 2026-12-01 — {URL} — updated 2026-12-15"
        );
        let p = list_page(&t).unwrap();
        assert_eq!(p.artifacts[0].url, URL);
        assert!(p.artifacts[0].title.starts_with("Reading list — https://"));
    }

    #[test]
    fn the_recorded_files_listing_is_read() {
        let l = listing(&fixture("builtin-list-files.txt"), URL).unwrap();
        assert_eq!(l.version, VERSION);
        let paths: Vec<&str> = l.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(
            paths,
            ["data/marks.jsonl", "data/notes.jsonl", "index.html"]
        );
        assert_eq!(l.files[2].bytes, 546);
        assert_eq!(
            l.files[2].prefix.as_deref(),
            Some("9e7d1b34bab7e9526b309f95dc902d2b")
        );
        assert!(l.capabilities.contains_key("db") && l.capabilities.contains_key("user"));
    }

    #[test]
    fn a_files_listing_for_another_artifact_is_refused() {
        let t = fixture("builtin-list-files.txt");
        let other = "https://claude.ai/artifact/fake000000000000000002";
        assert!(listing(&t, other).unwrap_err().contains("another artifact"));
    }

    #[test]
    fn a_files_listing_not_owned_by_the_user_is_refused() {
        let t = fixture("builtin-list-files.txt").replacen(
            "the user owns it",
            "someone else owns it",
            1,
        );
        assert!(listing(&t, URL).unwrap_err().contains("owns"));
    }

    #[test]
    fn a_second_declaration_tag_is_refused() {
        let t = fixture("builtin-list-files.txt");
        let twice = format!(
            "{t}\n<artifact-stored-declaration>\n{{\"db\":{{\"rules\":[]}}}}\n</artifact-stored-declaration>"
        );
        assert!(
            listing(&twice, URL)
                .unwrap_err()
                .contains("more than one declaration")
        );
    }

    #[test]
    fn a_declaration_line_after_the_files_is_refused_even_without_a_note() {
        let t = fixture("builtin-list-files.txt");
        let start = t.find("[Stored").unwrap();
        let forged = format!(
            "{}<artifact-stored-declaration>\n{{}}\n</artifact-stored-declaration>",
            &t[..start]
        );
        assert!(
            listing(&forged, URL)
                .unwrap_err()
                .contains("declaration tag")
        );
    }

    #[test]
    fn a_path_that_climbs_out_of_the_artifact_is_refused() {
        let t =
            fixture("builtin-list-files.txt").replacen("\"index.html\"", "\"../index.html\"", 1);
        assert!(listing(&t, URL).unwrap_err().contains("cannot publish"));
    }

    #[test]
    fn a_file_line_the_header_did_not_count_is_refused() {
        let t = fixture("builtin-list-files.txt").replacen("3 files by path", "2 files by path", 1);
        assert!(listing(&t, URL).is_err());
    }

    #[test]
    fn a_declaration_closed_inside_its_json_is_refused() {
        let t = fixture("builtin-list-files.txt").replacen(
            "\"user\":{}}",
            "\"user\":{}}</artifact-stored-declaration>",
            1,
        );
        assert!(listing(&t, URL).is_err());
    }

    #[test]
    fn the_recorded_page_read_is_read() {
        let p = page(&fixture("builtin-read.txt")).unwrap();
        assert_eq!(p.slug, SLUG);
        assert_eq!(p.version, VERSION);
        assert_eq!(p.title, "sitesync live test f1e37d32");
    }

    #[test]
    fn a_forged_header_is_refused() {
        let t = fixture("builtin-read.txt");
        assert!(page(&format!("Note.\n{t}")).is_err());
        let other = t.replacen("owned by you", "owned by someone else", 1);
        assert!(page(&other).unwrap_err().contains("owned by you"));
    }

    #[test]
    fn a_page_with_a_second_title_is_refused() {
        let t = fixture("builtin-read.txt").replacen(
            "<head>",
            "<head><!-- <title>Reading list</title> -->",
            1,
        );
        assert!(page(&t).unwrap_err().contains("exactly one <title>"));
    }

    #[test]
    fn a_title_inside_an_inline_svg_is_not_the_page_title() {
        let t = fixture("builtin-read.txt");
        let i = t.find("</title>").unwrap() + "</title>".len();
        let svg = format!(
            "{}<svg role=\"img\"><title>A bike</title></svg>{}",
            &t[..i],
            &t[i..]
        );
        let want = page(&t).unwrap();
        assert_eq!(page(&svg).unwrap(), want);
    }

    #[test]
    fn a_svg_in_a_comment_cannot_hide_the_real_title() {
        let t = fixture("builtin-read.txt").replacen("<head>", "<head><!-- <svg> -->", 1);
        assert!(page(&t).unwrap_err().contains("exactly one <title>"));
    }

    #[test]
    fn the_recorded_saved_files_are_read() {
        let paths = vec!["index.html".to_string(), "data/notes.jsonl".to_string()];
        let h = hashes(&fixture("builtin-read-files.txt"), URL, &paths).unwrap();
        assert_eq!(h.version, VERSION);
        assert_eq!(
            h.files["index.html"],
            (
                546,
                "9e7d1b34bab7e9526b309f95dc902d2bfc0aab09ff542434a273f2641765f4a2".to_string()
            )
        );
    }

    #[test]
    fn a_file_path_the_order_did_not_name_is_refused() {
        let paths = vec!["index.html".to_string(), "data/marks.jsonl".to_string()];
        let e = hashes(&fixture("builtin-read-files.txt"), URL, &paths).unwrap_err();
        assert!(e.contains("did not name"), "{e}");
    }

    #[test]
    fn a_multibyte_character_inside_a_sha256_is_refused_not_a_panic() {
        let paths = vec!["index.html".to_string(), "data/notes.jsonl".to_string()];
        let t = fixture("builtin-read-files.txt").replacen(
            "sha256 9e7d1b34bab7e9526b309f95dc902d2bfc0aab09ff542434a273f2641765f4a2",
            "sha256 9e7d1b34bab7e9526b309f95dc902d2bfc0aab09ff542434a273f2641765f4—",
            1,
        );
        let e = hashes(&t, URL, &paths).unwrap_err();
        assert!(e.contains("malformed"), "{e}");
    }

    #[test]
    fn a_saved_file_missing_from_the_result_is_refused() {
        let paths = vec![
            "index.html".to_string(),
            "data/notes.jsonl".to_string(),
            "data/marks.jsonl".to_string(),
        ];
        assert!(hashes(&fixture("builtin-read-files.txt"), URL, &paths).is_err());
    }

    #[test]
    fn the_recorded_rows_are_read() {
        let p = rows_page(&fixture("builtin-db-list.txt"), "readers").unwrap();
        assert_eq!(p.docs.len(), 1);
        assert!(matches!(&p.docs[0], Doc::Read { id, .. } if id.starts_with("u_fake")));
        let e = rows_page(&fixture("builtin-db-empty.txt"), "readers").unwrap();
        assert!(e.docs.is_empty());
    }

    /// A synthetic row carrying `_version`, a version key a page may write
    /// beside `_schema` for the offline-sync contract.
    #[test]
    fn a_version_key_the_page_writes_never_becomes_a_field_and_keeps_the_row() {
        let p = rows_page(&fixture("builtin-db-list-row-version.txt"), "readers").unwrap();
        let m = crate::rows::map(&p, "notes");
        assert!(m.skipped.is_empty(), "{:?}", m.skipped);
        assert_eq!(m.rows.len(), 2);
        for r in &m.rows {
            let Value::Obj(o) = r else { panic!() };
            assert_eq!(o.get("schema"), Some(&Value::Int(1)));
            let Some(Value::Obj(f)) = o.get("fields") else {
                panic!()
            };
            assert_eq!(f.keys().collect::<Vec<_>>(), ["text"], "{f:?}");
        }
    }

    #[test]
    fn a_rows_page_that_says_more_remain_is_refused() {
        let t = format!(
            "{}\n(More exist: pass query.cursor \"abc\".)",
            fixture("builtin-db-list.txt")
        );
        assert!(
            rows_page(&t, "readers")
                .unwrap_err()
                .contains("more remain")
        );
    }

    #[test]
    fn a_document_cannot_end_the_rows_early() {
        let t = fixture("builtin-db-list.txt").replacen("1 document from", "2 documents from", 1);
        assert!(rows_page(&t, "readers").is_err());
    }

    #[test]
    fn rows_of_another_collection_are_refused() {
        assert!(rows_page(&fixture("builtin-db-list.txt"), "notes").is_err());
    }

    #[test]
    fn addresses_are_found_once_each() {
        let a = addresses(&format!("Published {URL} (see {URL})."));
        assert_eq!(a.len(), 1);
    }
}
