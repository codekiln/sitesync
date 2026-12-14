//! Finding the JSON object a saved tool result starts with.
//!
//! A result is text an agent saved: usually one JSON object, sometimes after
//! a notice line the tool adds. Everything in it is hostile. The object is
//! found only at a place the adapter names, never by searching later text,
//! so an object inside a title, a row or a reminder cannot stand in for the
//! result; it is then read with the core's strict reader.

use sitesync_sdk::json::{self, Limits, Value};
use std::collections::BTreeMap;

/// The limits for reading one result's JSON.
pub const LIMITS: Limits = Limits {
    max_bytes: 8 << 20,
    max_depth: 32,
    max_values: 1_000_000,
};

/// The end (exclusive) of the balanced JSON value that starts at `start`,
/// skipping brackets inside strings, or `None` if it never closes.
pub fn object_end(b: &[u8], start: usize) -> Option<usize> {
    let (mut depth, mut in_str, mut esc) = (0usize, false, false);
    for (i, &c) in b.iter().enumerate().skip(start) {
        if in_str {
            if esc {
                esc = false;
            } else if c == b'\\' {
                esc = true;
            } else if c == b'"' {
                in_str = false;
            }
            continue;
        }
        match c {
            b'"' => in_str = true,
            b'{' | b'[' => depth += 1,
            b'}' | b']' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(i + 1);
                }
            }
            _ => {}
        }
    }
    None
}

/// The JSON object that starts at byte `start` of `text`, read with the
/// strict reader, and the byte offset just after it.
pub fn object_at(text: &str, start: usize) -> Result<(BTreeMap<String, Value>, usize), String> {
    if text.as_bytes().get(start) != Some(&b'{') {
        return Err("it does not start with a JSON object".into());
    }
    let end = object_end(text.as_bytes(), start).ok_or("its JSON object is not closed")?;
    match json::parse(&text[start..end], LIMITS) {
        Ok(Value::Obj(o)) => Ok((o, end)),
        Ok(_) => Err("it does not start with a JSON object".into()),
        Err(e) => Err(format!("its JSON is malformed: {e}")),
    }
}

/// The offset of the first byte after leading spaces and line breaks.
pub fn skip_space(text: &str) -> usize {
    text.len() - text.trim_start_matches([' ', '\t', '\r', '\n']).len()
}

/// The JSON object the whole result is, with only spaces around it.
pub fn only_object(text: &str) -> Result<BTreeMap<String, Value>, String> {
    let (o, end) = object_at(text, skip_space(text))?;
    if !text[end..].trim().is_empty() {
        return Err("text follows its JSON object".into());
    }
    Ok(o)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn braces_inside_strings_do_not_end_the_object() {
        let (o, end) = object_at(r#"{"a":"}{\"","b":[1,{"c":2}]} tail"#, 0).unwrap();
        assert_eq!(o.len(), 2);
        assert_eq!(end, 28);
    }

    #[test]
    fn an_object_after_other_text_is_not_found() {
        assert!(only_object("Here it is: {\"a\":1}").is_err());
        assert!(only_object("{\"a\":1} and {\"b\":2}").is_err());
        assert!(only_object("  {\"a\":1}\n").is_ok());
    }

    #[test]
    fn an_unclosed_or_malformed_object_is_refused() {
        assert!(only_object("{\"a\":1").is_err());
        assert!(only_object("{a:1}").is_err());
        assert!(only_object("{\"a\":1.5}").is_err());
    }
}
