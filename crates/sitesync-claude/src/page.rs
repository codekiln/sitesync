//! Reading the `<title>` of a build's `index.html`. Claude keeps a page's
//! title equal to the artifact's title and rewrites `index.html` when they
//! differ, so a publish checks the page's title first. The page is hostile
//! input: the reader looks at a bounded prefix, decodes only character
//! references, and refuses a title it cannot read plainly.

use crate::config::valid_title;
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// The most bytes of `index.html` the reader looks at.
pub const MAX_HEAD: usize = 64 << 10;

/// The title of the page in `path`, read from its first [`MAX_HEAD`] bytes.
pub fn title_of_file(path: &Path) -> Result<String, String> {
    let mut head = Vec::new();
    File::open(path)
        .and_then(|f| f.take(MAX_HEAD as u64).read_to_end(&mut head))
        .map_err(|e| format!("index.html: {e}"))?;
    title_of(&head)
}

/// The decoded text of the first `<title>` element in `html`.
pub fn title_of(html: &[u8]) -> Result<String, String> {
    let head = &html[..html.len().min(MAX_HEAD)];
    let lower = head.to_ascii_lowercase();
    let missing = || {
        format!(
            "the build's index.html has no complete <title> element in its first {MAX_HEAD} bytes; Claude titles the page with the artifact's title, so give the page that title"
        )
    };
    let open = (0..lower.len())
        .find(|&i| {
            lower[i..].starts_with(b"<title")
                && matches!(
                    lower.get(i + 6),
                    Some(b'>' | b' ' | b'\t' | b'\n' | b'\r' | b'\x0c' | b'/')
                )
        })
        .ok_or_else(missing)?;
    let start = open
        + lower[open..]
            .iter()
            .position(|&b| b == b'>')
            .ok_or_else(missing)?
        + 1;
    let len = lower[start..]
        .windows(7)
        .position(|w| w == b"</title")
        .ok_or_else(missing)?;
    let raw = std::str::from_utf8(&head[start..start + len])
        .map_err(|_| "the build's <title> is not UTF-8".to_string())?;
    if raw.contains('<') {
        return Err("the build's <title> holds markup; write the title as plain text".into());
    }
    let title = decode(raw)?;
    if title.trim() != title {
        return Err(
            "the build's <title> starts or ends with white space; remove it, since Claude may not keep it"
                .into(),
        );
    }
    if !valid_title(&title) {
        return Err(
            "the build's <title> must be 1 to 200 characters with no control character".into(),
        );
    }
    Ok(title)
}

/// Decode character references: numeric ones and `amp`, `lt`, `gt`,
/// `quot` and `apos`. Any other `&` is refused, so the adapter never guesses
/// what the host makes of it.
fn decode(raw: &str) -> Result<String, String> {
    let bad = || {
        "the build's <title> holds a character reference sitesync does not read; write the character itself, or use &amp;, &lt;, &gt;, &quot;, &apos; or a numeric reference"
            .to_string()
    };
    let mut out = String::new();
    let mut rest = raw;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let end = after.find(';').filter(|&e| e <= 10).ok_or_else(bad)?;
        let name = &after[..end];
        let c = match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let n = if let Some(h) = name.strip_prefix("#x").or(name.strip_prefix("#X")) {
                    u32::from_str_radix(h, 16).ok()
                } else if let Some(d) = name.strip_prefix('#') {
                    d.parse::<u32>().ok()
                } else {
                    None
                };
                n.filter(|_| name.len() > 1)
                    .and_then(char::from_u32)
                    .ok_or_else(bad)?
            }
        };
        out.push(c);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(html: &str) -> Result<String, String> {
        title_of(html.as_bytes())
    }

    #[test]
    fn the_first_title_element_is_read_and_decoded() {
        assert_eq!(
            t(
                "<!doctype html><html><head><TITLE lang=en>Tea &amp; toast &#8212; &#x41;</TITLE><title>no</title>"
            ),
            Ok("Tea & toast \u{2014} A".into())
        );
        assert_eq!(t("<titlebar></titlebar><title>x</title>"), Ok("x".into()));
    }

    #[test]
    fn a_page_without_a_title_is_refused() {
        for p in ["<p>reading list</p>", "<title>never closed", "<title"] {
            assert!(t(p).unwrap_err().contains("no complete <title>"), "{p}");
        }
    }

    #[test]
    fn a_title_past_the_bounded_prefix_is_refused() {
        let p = format!("{}<title>x</title>", " ".repeat(MAX_HEAD));
        assert!(t(&p).is_err());
    }

    #[test]
    fn an_oversized_title_is_refused() {
        assert!(t(&format!("<title>{}</title>", "x".repeat(201))).is_err());
        assert!(t(&format!("<title>{}</title>", "x".repeat(200))).is_ok());
    }

    #[test]
    fn a_title_with_control_characters_is_refused() {
        for p in [
            "<title>a&#27;[2Jb</title>",
            "<title>a\u{7}b</title>",
            "<title>a\nb</title>",
            "<title>a&#x202e;b</title>",
        ] {
            assert!(t(p).is_err(), "{p:?}");
        }
    }

    #[test]
    fn a_title_with_markup_is_refused() {
        assert!(
            t("<title>a<b>c</b></title>")
                .unwrap_err()
                .contains("markup")
        );
    }

    #[test]
    fn a_title_with_an_unknown_reference_is_refused() {
        for p in [
            "<title>a&nbsp;b</title>",
            "<title>a & b</title>",
            "<title>a&#;b</title>",
            "<title>a&#xD800;b</title>",
        ] {
            assert!(t(p).is_err(), "{p:?}");
        }
    }

    #[test]
    fn a_title_with_white_space_at_an_end_is_refused() {
        assert!(t("<title> a</title>").is_err());
        assert!(t("<title></title>").is_err());
    }

    #[test]
    fn a_title_that_is_not_utf8_is_refused() {
        assert!(title_of(b"<title>a\xffb</title>").is_err());
    }
}
