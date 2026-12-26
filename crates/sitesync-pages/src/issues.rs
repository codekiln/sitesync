//! Rows from issues sent through an issue form.
//!
//! GitHub writes a form's answers into the issue body as `### <label>`, a
//! blank line, the value and a blank line, for each answering element in
//! the template's order, with `_No response_` for an empty answer. Any
//! reader can edit their issue's body afterwards, so a body is hostile
//! input: one that the form could not have written gives no row, and the
//! other issues still give theirs.

use crate::template::{Kind, Template};
use sitesync_sdk::json::{self, Value};
use sitesync_sdk::protocol::obj;
use sitesync_sdk::text::timestamp_shape;
use std::collections::BTreeMap;

/// The longest body GitHub keeps.
pub const MAX_BODY: usize = 65_536;
/// Issues per page.
pub const PER_PAGE: i64 = 100;
/// The highest page the adapter asks for, as the core reads at most 1,000.
pub const MAX_PAGE: i64 = 1000;

/// Map a form's body to fields keyed by element id, or say why the form
/// could not have written it.
pub fn fields(t: &Template, body: &str) -> Result<BTreeMap<String, String>, String> {
    if body.len() > MAX_BODY {
        return Err("the body is longer than GitHub allows".into());
    }
    let body = body.replace("\r\n", "\n");
    let mut values: Vec<Vec<&str>> = Vec::new();
    let mut next = 0usize;
    for line in body.split('\n') {
        if let Some(h) = line.strip_prefix("### ") {
            match t.elements.get(next) {
                Some(e) if e.label == h => {
                    values.push(Vec::new());
                    next += 1;
                }
                _ => {
                    return Err(format!(
                        "the heading {:?} is not the form's next label",
                        h.chars().take(80).collect::<String>()
                    ));
                }
            }
        } else if let Some(v) = values.last_mut() {
            v.push(line);
        } else if !line.trim().is_empty() {
            return Err("text before the form's first heading".into());
        }
    }
    if next != t.elements.len() {
        return Err("the body lacks some of the form's headings".into());
    }
    let mut out = BTreeMap::new();
    for (e, lines) in t.elements.iter().zip(values) {
        let start = lines.iter().position(|l| !l.trim().is_empty());
        let end = lines.iter().rposition(|l| !l.trim().is_empty());
        let value = match (start, end) {
            (Some(s), Some(en)) => lines[s..=en].join("\n"),
            _ => String::new(),
        };
        if value.is_empty() || value == "_No response_" {
            continue;
        }
        match &e.kind {
            Kind::Input if value.contains('\n') => {
                return Err(format!("{}: a one-line answer holds a line break", e.id));
            }
            Kind::Dropdown(opts) if !opts.contains(&value) => {
                return Err(format!(
                    "{}: the answer is not one of the form's options",
                    e.id
                ));
            }
            _ => {}
        }
        out.insert(e.id.clone(), value);
    }
    Ok(out)
}

/// The `--jq` expression that keeps only what a row needs, so GitHub's
/// floats and unknown keys never reach the strict reader.
pub const JQ: &str = "{n: length, items: [.[] | {number, created_at, body: (.body // \"\"), pr: (.pull_request != null), uid: (.user.id // null), login: (.user.login // null), labels: [(.labels // [])[] | (.name? // .) | strings]}]}";

/// One page of issues, as `--jq` shapes it.
pub struct Page {
    /// How many items GitHub returned, pull requests included.
    pub n: i64,
    pub items: Vec<Value>,
}

pub fn parse_page(bytes: &[u8]) -> Result<Page, String> {
    let lim = json::Limits {
        max_bytes: 64 << 20,
        max_depth: 8,
        max_values: 1_000_000,
    };
    let v =
        json::parse_bytes(bytes, lim).map_err(|e| format!("gh api gave unexpected output: {e}"))?;
    let Value::Obj(o) = v else {
        return Err("gh api gave unexpected output".into());
    };
    match (o.get("n"), o.get("items")) {
        (Some(Value::Int(n)), Some(Value::Arr(items))) => Ok(Page {
            n: *n,
            items: items.clone(),
        }),
        _ => Err("gh api gave unexpected output".into()),
    }
}

/// Turn one issue into a row, or say why it gives none. `Ok(None)` is a
/// pull request, which is not a row.
pub fn row(t: &Template, item: &Value) -> Result<Option<Value>, String> {
    let Value::Obj(o) = item else {
        return Err("an item is not an object".into());
    };
    if o.get("pr") == Some(&Value::Bool(true)) {
        return Ok(None);
    }
    let number = match o.get("number") {
        Some(Value::Int(n)) if *n > 0 => *n,
        _ => return Err("an item has no issue number".into()),
    };
    let at = match o.get("created_at") {
        Some(Value::Str(s)) if timestamp_shape(s) => s.clone(),
        _ => return Err(format!("#{number}: no creation time")),
    };
    let body = match o.get("body") {
        Some(Value::Str(s)) => s.as_str(),
        _ => "",
    };
    let f = fields(t, body).map_err(|e| format!("#{number}: {e}"))?;
    let mut row = BTreeMap::new();
    row.insert("id".to_string(), Value::Str(number.to_string()));
    row.insert("at".to_string(), Value::Str(at));
    if let (Some(Value::Int(uid)), Some(Value::Str(login))) = (o.get("uid"), o.get("login")) {
        row.insert(
            "author".to_string(),
            obj([
                ("id", Value::Str(uid.to_string())),
                ("name", Value::Str(login.clone())),
            ]),
        );
    }
    if let Some(n) = schema_label(o.get("labels")) {
        row.insert("schema".to_string(), Value::Int(n));
    }
    row.insert(
        "fields".to_string(),
        Value::Obj(f.into_iter().map(|(k, v)| (k, Value::Str(v))).collect()),
    );
    Ok(Some(Value::Obj(row)))
}

/// The schema an issue form applied: N when the issue carries exactly one
/// label `schema:<N>` with N a positive integer written without a leading
/// zero, and none otherwise.
pub fn schema_label(labels: Option<&Value>) -> Option<i64> {
    let Some(Value::Arr(list)) = labels else {
        return None;
    };
    let found: Vec<&str> = list
        .iter()
        .filter_map(|l| match l {
            Value::Str(s) => s.strip_prefix("schema:"),
            _ => None,
        })
        .collect();
    match found.as_slice() {
        [one] => match one.parse::<i64>() {
            Ok(n) if n > 0 && n.to_string() == *one => Some(n),
            _ => None,
        },
        _ => None,
    }
}

/// Read a cursor: a page number from 2 to [`MAX_PAGE`]; no cursor is page 1.
pub fn page_of(cursor: Option<&str>) -> Result<i64, String> {
    match cursor {
        None => Ok(1),
        Some(c) => match c.parse::<i64>() {
            Ok(n) if (2..=MAX_PAGE).contains(&n) && n.to_string() == c => Ok(n),
            _ => Err("the cursor is not a page number this adapter gave".into()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::template::parse;

    fn comment() -> Template {
        parse(include_str!(
            "../../../.github/ISSUE_TEMPLATE/doc-comment.yml"
        ))
        .unwrap()
    }

    fn edit() -> Template {
        parse(include_str!("../../../.github/ISSUE_TEMPLATE/doc-edit.yml")).unwrap()
    }

    #[test]
    fn a_comment_sent_through_the_form() {
        let f = fields(
            &comment(),
            "### block\r\n\r\nb5\r\n\r\n### text\r\n\r\nNice.\r\nTwo lines.\r\n",
        )
        .unwrap();
        assert_eq!(f["block"], "b5");
        assert_eq!(f["text"], "Nice.\nTwo lines.");
    }

    #[test]
    fn no_response_is_no_field() {
        let f = fields(
            &edit(),
            "### block\n\nb4\n\n### op\n\nremove\n\n### text\n\n_No response_\n\n### new_block\n\n_No response_",
        )
        .unwrap();
        assert_eq!(f.len(), 2);
        assert_eq!(f["op"], "remove");
    }

    #[test]
    fn an_issue_body_with_extra_headings_is_skipped() {
        let e = fields(
            &comment(),
            "### block\n\nb5\n\n### author\n\nsam\n\n### text\n\nhi",
        )
        .unwrap_err();
        assert!(e.contains("next label"), "{e}");
    }

    #[test]
    fn a_field_label_not_in_the_template_is_skipped() {
        fields(&comment(), "### block\n\nb5\n\n### owner\n\nhi").unwrap_err();
    }

    #[test]
    fn headings_out_of_order_or_missing_are_skipped() {
        fields(&comment(), "### text\n\nhi\n\n### block\n\nb5").unwrap_err();
        fields(&comment(), "### block\n\nb5").unwrap_err();
        fields(&comment(), "hello\n### block\n\nb5\n\n### text\n\nhi").unwrap_err();
    }

    #[test]
    fn a_multi_line_input_is_skipped() {
        fields(&comment(), "### block\n\nb5\nb6\n\n### text\n\nhi").unwrap_err();
    }

    #[test]
    fn a_value_outside_a_dropdown_is_skipped() {
        fields(
            &edit(),
            "### block\n\nb4\n\n### op\n\ndelete-all\n\n### text\n\nx\n\n### new_block\n\n_No response_",
        )
        .unwrap_err();
    }

    #[test]
    fn a_body_over_the_limit_is_skipped() {
        let body = format!("### block\n\nb5\n\n### text\n\n{}", "a".repeat(MAX_BODY));
        fields(&comment(), &body).unwrap_err();
    }

    #[test]
    fn control_characters_are_left_for_the_core() {
        let f = fields(&comment(), "### block\n\nb5\n\n### text\n\nhi\u{1b}[31m").unwrap();
        assert!(f["text"].contains('\u{1b}'));
    }

    #[test]
    fn rows_carry_the_issue_number_time_and_author() {
        let item = json::parse(
            r####"{"number":7,"created_at":"2026-12-14T15:04:05Z","body":"### block\n\nb5\n\n### text\n\nok","pr":false,"uid":42,"login":"sam"}"####,
            json::LIMITS,
        )
        .unwrap();
        let r = row(&comment(), &item).unwrap().unwrap();
        assert_eq!(
            json::to_string(&r),
            r#"{"at":"2026-12-14T15:04:05Z","author":{"id":"42","name":"sam"},"fields":{"block":"b5","text":"ok"},"id":"7"}"#
        );
    }

    fn with_labels(labels: &str) -> Value {
        let item = json::parse(
            &format!(
                r####"{{"number":7,"created_at":"2026-12-14T15:04:05Z","body":"### block\n\nb5\n\n### text\n\nok","pr":false,"uid":42,"login":"sam","labels":{labels}}}"####
            ),
            json::LIMITS,
        )
        .unwrap();
        row(&comment(), &item).unwrap().unwrap()
    }

    fn schema_of(r: &Value) -> Option<Value> {
        match r {
            Value::Obj(o) => o.get("schema").cloned(),
            _ => None,
        }
    }

    #[test]
    fn issue_with_one_schema_label_sends_it() {
        let r = with_labels(r#"["sitesync row","site:recipes","collection:comments","schema:2"]"#);
        assert_eq!(schema_of(&r), Some(Value::Int(2)));
    }

    #[test]
    fn issue_with_two_schema_labels_sends_none() {
        for labels in [
            r#"["schema:1","schema:2"]"#,
            r#"["schema:02"]"#,
            r#"["schema:0"]"#,
            r#"["schema:two"]"#,
            r#"["sitesync row"]"#,
            "[]",
        ] {
            assert_eq!(schema_of(&with_labels(labels)), None, "{labels}");
        }
    }

    #[test]
    fn a_deleted_account_gives_no_author_and_a_pull_request_no_row() {
        let item = json::parse(
            r####"{"number":8,"created_at":"2026-12-14T15:04:05Z","body":"### block\n\nb5\n\n### text\n\nok","pr":false,"uid":null,"login":null}"####,
            json::LIMITS,
        )
        .unwrap();
        let r = row(&comment(), &item).unwrap().unwrap();
        assert!(!json::to_string(&r).contains("author"));
        let pr = json::parse(r#"{"number":9,"pr":true}"#, json::LIMITS).unwrap();
        assert!(row(&comment(), &pr).unwrap().is_none());
    }

    #[test]
    fn a_cursor_must_be_a_page_number() {
        assert_eq!(page_of(None).unwrap(), 1);
        assert_eq!(page_of(Some("3")).unwrap(), 3);
        for bad in ["1", "03", "-2", "1001", "x", "2 "] {
            assert!(page_of(Some(bad)).is_err(), "{bad}");
        }
    }
}
