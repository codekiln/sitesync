//! Reading the raw output of a Sites plugin tool call, as an agent saved it
//! with `sitesync result`.
//!
//! A result is one JSON object. Codex saves the tool's whole answer:
//! `{"content":[…],"structuredContent":{…},"isError":false}`; the adapter
//! reads `structuredContent` and ignores the `content` text. Another client
//! may save the structured object alone. Everything in a result is hostile:
//! it is read with the core's strict reader, its size is bounded per tool,
//! and a result that holds a credential is refused.

use sitesync_agent_step::extract::only_object;
use sitesync_sdk::json::Value;
use std::collections::BTreeMap;

/// The largest saved result the adapter reads for a tool.
pub fn max_result(tool: &str) -> usize {
    match tool {
        // Codex's wrapper repeats a page's JSON in its content text.
        "read_database_table_rows" => 2 << 20,
        "list_sites" => 1 << 20,
        _ => 256 << 10,
    }
}

/// Keys whose value is a credential when it is not null. A result holding
/// one is refused, since the work order on disk now keeps it.
const CREDENTIAL_KEYS: [&str; 5] = [
    "siwc_bypass_bearer_token",
    "source_repository_credential",
    "token",
    "credential",
    "bearer_token",
];

/// The first credential key found in `v`, outside the `rows` of a table
/// page, whose content is readers' data.
fn credential_key(v: &Value) -> Option<String> {
    match v {
        Value::Obj(o) => {
            for (k, x) in o {
                if CREDENTIAL_KEYS.contains(&k.as_str()) && !matches!(x, Value::Null) {
                    return Some(k.clone());
                }
                if k == "rows" {
                    continue;
                }
                if let Some(f) = credential_key(x) {
                    return Some(f);
                }
            }
            None
        }
        Value::Arr(a) => a.iter().find_map(credential_key),
        _ => None,
    }
}

/// Read a saved result of `tool`: the structured object it carries.
pub fn structured(tool: &str, text: &str) -> Result<BTreeMap<String, Value>, String> {
    let what = |e: String| format!("the {tool} result: {e}");
    let mut o = only_object(text).map_err(what)?;
    if let Some(k) = credential_key(&Value::Obj(o.clone())) {
        return Err(format!(
            "the {tool} result holds a credential ({k}). Delete the work order folder, which now keeps it, and rotate the credential with the Sites plugin"
        ));
    }
    if o.contains_key("structuredContent") || o.contains_key("isError") {
        match o.get("isError") {
            None | Some(Value::Bool(false)) => {}
            _ => return Err(format!("the {tool} result reports an error")),
        }
        if o.keys()
            .any(|k| !["content", "structuredContent", "isError", "_meta"].contains(&k.as_str()))
        {
            return Err(what("its wrapper has a key Codex does not write".into()));
        }
        match o.remove("structuredContent") {
            Some(Value::Obj(s)) => o = s,
            _ => return Err(what("it has no structuredContent object".into())),
        }
    }
    Ok(o)
}

/// A text value of a result object.
pub fn text<'a>(o: &'a BTreeMap<String, Value>, k: &str, tool: &str) -> Result<&'a str, String> {
    match o.get(k) {
        Some(Value::Str(t)) => Ok(t),
        _ => Err(format!("the {tool} result has no {k}")),
    }
}

/// An optional text value: missing or null is `None`.
pub fn opt_text<'a>(
    o: &'a BTreeMap<String, Value>,
    k: &str,
    tool: &str,
) -> Result<Option<&'a str>, String> {
    match o.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Str(t)) => Ok(Some(t)),
        _ => Err(format!("the {tool} result's {k} is not text")),
    }
}

/// An integer value of a result object.
pub fn int(o: &BTreeMap<String, Value>, k: &str, tool: &str) -> Result<i64, String> {
    match o.get(k) {
        Some(Value::Int(n)) => Ok(*n),
        _ => Err(format!("the {tool} result's {k} is not a whole number")),
    }
}

/// Check that a result names the project it was asked about.
pub fn same_project(o: &BTreeMap<String, Value>, project: &str, tool: &str) -> Result<(), String> {
    if text(o, "project_id", tool)? != project {
        return Err(format!(
            "the {tool} result names another Site than {project}; refusing it"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_s_wrapper_gives_its_structured_content() {
        let o = structured(
            "get_environment_variables",
            r#"{"content":[{"type":"text","text":"Action completed. {\"project_id\":\"other\"}"}],"structuredContent":{"project_id":"p1","entries":[],"revision":0},"isError":false}"#,
        )
        .unwrap();
        assert_eq!(o.get("project_id"), Some(&Value::Str("p1".into())));
    }

    #[test]
    fn a_bare_object_is_read_as_is() {
        let o = structured("x", r#"{"project_id":"p1"}"#).unwrap();
        assert_eq!(o.len(), 1);
    }

    #[test]
    fn an_error_result_is_refused() {
        let e = structured(
            "list_sites",
            r#"{"content":[{"type":"text","text":"denied"}],"structuredContent":{},"isError":true}"#,
        )
        .unwrap_err();
        assert!(e.contains("reports an error"), "{e}");
    }

    #[test]
    fn a_result_with_a_service_token_is_refused() {
        let e = structured(
            "list_sites",
            r#"{"structuredContent":{"items":[{"id":"p1","siwc_bypass_bearer_token":"secret"}]},"isError":false}"#,
        )
        .unwrap_err();
        assert!(
            e.contains("siwc_bypass_bearer_token") && e.contains("Delete the work order"),
            "{e}"
        );
        assert!(!e.contains("secret"));
        let ok = structured(
            "list_sites",
            r#"{"structuredContent":{"items":[{"id":"p1","source_repository_credential":null}]},"isError":false}"#,
        );
        assert!(ok.is_ok());
    }

    #[test]
    fn a_row_named_token_is_data_not_a_credential() {
        let ok = structured(
            "read_database_table_rows",
            r#"{"project_id":"p1","rows":[{"token":"a reader's text"}]}"#,
        );
        assert!(ok.is_ok());
    }

    #[test]
    fn text_after_the_object_is_refused() {
        assert!(structured("x", r#"{"a":1} {"project_id":"p2"}"#).is_err());
        assert!(structured("x", r#"Result: {"a":1}"#).is_err());
    }
}
