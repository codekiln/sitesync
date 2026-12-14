//! A reader for the small subset of YAML that issue form templates use.
//!
//! It reads line by line and refuses anything outside the subset: tabs,
//! anchors, aliases, tags, flow mappings, several documents, keys it does
//! not know, and element types other than `markdown`, `input`, `textarea`
//! and `dropdown`. A refusal names the line, since the template is the
//! maintainer's file and a broken one should stop the pull.

use sitesync_sdk::manifest::valid_name;

/// What kind of answer an element takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Input,
    Textarea,
    Dropdown(Vec<String>),
}

/// One element that writes an answer into the issue body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
    pub kind: Kind,
    pub id: String,
    pub label: String,
}

/// A parsed template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Template {
    pub labels: Vec<String>,
    /// The answering elements, in the order GitHub writes them.
    pub elements: Vec<Element>,
}

enum Scalar {
    Text(String),
    Block,
}

fn scalar(v: &str) -> Result<Scalar, String> {
    let v = v.trim_end();
    if let Some(rest) = v.strip_prefix(['|', '>']) {
        return if matches!(rest, "" | "-" | "+") {
            Ok(Scalar::Block)
        } else {
            Err("a block scalar with an indentation or other indicator".into())
        };
    }
    if let Some(inner) = v.strip_prefix('"') {
        let inner = inner
            .strip_suffix('"')
            .ok_or("a double-quoted value that does not end on its line")?;
        if inner.contains(['"', '\\']) {
            return Err("a double-quoted value with an escape".into());
        }
        return Ok(Scalar::Text(inner.to_string()));
    }
    if let Some(inner) = v.strip_prefix('\'') {
        let inner = inner
            .strip_suffix('\'')
            .ok_or("a single-quoted value that does not end on its line")?;
        if inner.replace("''", "").contains('\'') {
            return Err("a single-quoted value with a lone quote".into());
        }
        return Ok(Scalar::Text(inner.replace("''", "'")));
    }
    if v.starts_with(['&', '*', '!', '{', '[', '%', '@', '`', ',', '?']) {
        return Err(format!("a value starting with {:?}", &v[..1]));
    }
    let v = match v.find(" #") {
        Some(i) => v[..i].trim_end(),
        None => v,
    };
    Ok(Scalar::Text(v.to_string()))
}

fn text(v: &str) -> Result<String, String> {
    match scalar(v)? {
        Scalar::Text(t) => Ok(t),
        Scalar::Block => Err("a block value where one line is expected".into()),
    }
}

/// A one-line flow list of double-quoted strings without escapes.
pub fn flow_list(v: &str) -> Result<Vec<String>, String> {
    let inner = v
        .trim_end()
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .ok_or("expected a one-line list such as [\"a\", \"b\"]")?;
    if inner.trim().is_empty() {
        return Ok(Vec::new());
    }
    inner
        .split(',')
        .map(|item| {
            let item = item.trim();
            item.strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .filter(|s| !s.contains(['"', '\\']))
                .map(str::to_string)
                .ok_or_else(|| "a list item that is not a plain double-quoted string".to_string())
        })
        .collect()
}

/// Split `key: value` and check the key.
fn key_value(s: &str) -> Result<(&str, &str), String> {
    let (k, v) = match s.split_once(':') {
        Some((k, v)) if v.is_empty() || v.starts_with(' ') => (k, v.trim_start()),
        _ => return Err("expected key: value".into()),
    };
    if k.is_empty() || !k.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') {
        return Err(format!("{k:?} is not a plain key"));
    }
    Ok((k, v))
}

/// The labels a template applies, read from its top-level `labels:` line
/// only. `None` when there is no such line or it is not a one-line list.
pub fn labels_line(src: &str) -> Option<Vec<String>> {
    src.lines()
        .find_map(|l| l.strip_prefix("labels:"))
        .and_then(|v| flow_list(v.trim_start()).ok())
}

#[derive(Default)]
struct Item {
    ty: String,
    id: Option<String>,
    label: Option<String>,
    options: Vec<String>,
    line: usize,
}

#[derive(PartialEq)]
enum Sub {
    None,
    Attributes,
    Options,
    Validations,
}

/// Read a template, refusing anything outside the subset.
pub fn parse(src: &str) -> Result<Template, String> {
    let mut labels = None;
    let mut in_body = false;
    let mut items: Vec<Item> = Vec::new();
    let mut sub = Sub::None;
    let mut skip_above: Option<usize> = None;
    for (n, raw) in src.lines().enumerate() {
        let at = |e: String| format!("line {}: {e}", n + 1);
        if raw.contains('\t') {
            return Err(at("a tab".into()));
        }
        let indent = raw.len() - raw.trim_start_matches(' ').len();
        let content = &raw[indent..];
        if let Some(k) = skip_above {
            if content.is_empty() || indent > k {
                continue;
            }
            skip_above = None;
        }
        if content.is_empty() || content.starts_with('#') {
            continue;
        }
        if content.starts_with("---") || content.starts_with("...") {
            return Err(at("more than one document".into()));
        }
        if indent % 2 != 0 {
            return Err(at("indentation that is not a multiple of two".into()));
        }
        let mut block = |v: &str, key_indent: usize| -> Result<bool, String> {
            match scalar(v)? {
                Scalar::Block => {
                    skip_above = Some(key_indent);
                    Ok(true)
                }
                Scalar::Text(_) => Ok(false),
            }
        };
        match indent {
            0 => {
                let (k, v) = key_value(content).map_err(at)?;
                in_body = false;
                match k {
                    "name" | "description" | "title" => {
                        block(v, 0).map_err(at)?;
                    }
                    "labels" => labels = Some(flow_list(v).map_err(at)?),
                    "assignees" => {
                        flow_list(v).map_err(at)?;
                    }
                    "body" if v.is_empty() => in_body = true,
                    _ => return Err(at(format!("the key {k} is not in the subset"))),
                }
            }
            2 if in_body => {
                let rest = content
                    .strip_prefix("- ")
                    .ok_or_else(|| at("expected a body item starting with - type:".into()))?;
                let (k, v) = key_value(rest).map_err(at)?;
                if k != "type" {
                    return Err(at("a body item must start with type".into()));
                }
                let ty = text(v).map_err(at)?;
                if !matches!(ty.as_str(), "markdown" | "input" | "textarea" | "dropdown") {
                    return Err(at(format!(
                        "the element type {ty} is not in the subset (markdown, input, textarea, dropdown)"
                    )));
                }
                items.push(Item {
                    ty,
                    line: n + 1,
                    ..Item::default()
                });
                sub = Sub::None;
            }
            4 if in_body && !items.is_empty() => {
                let (k, v) = key_value(content).map_err(at)?;
                let item = items.last_mut().expect("checked above");
                match k {
                    "id" => item.id = Some(text(v).map_err(at)?),
                    "attributes" if v.is_empty() => sub = Sub::Attributes,
                    "validations" if v.is_empty() => sub = Sub::Validations,
                    _ => return Err(at(format!("the key {k} is not in the subset"))),
                }
            }
            6 if sub == Sub::Attributes || sub == Sub::Options => {
                sub = Sub::Attributes;
                let (k, v) = key_value(content).map_err(at)?;
                let item = items.last_mut().expect("an item holds the attributes");
                match k {
                    "label" => item.label = Some(text(v).map_err(at)?),
                    "description" | "placeholder" | "value" => {
                        block(v, 6).map_err(at)?;
                    }
                    "default" => {
                        text(v).map_err(at)?;
                    }
                    "options" if v.is_empty() => sub = Sub::Options,
                    "render" => {
                        return Err(at(
                            "render is not in the subset: GitHub puts the answer in a code block"
                                .into(),
                        ));
                    }
                    _ => return Err(at(format!("the key {k} is not in the subset"))),
                }
            }
            6 if sub == Sub::Validations => {
                let (k, v) = key_value(content).map_err(at)?;
                if k != "required" || !matches!(v.trim_end(), "true" | "false") {
                    return Err(at("validations takes only required: true or false".into()));
                }
            }
            8 if sub == Sub::Options => {
                let v = content
                    .strip_prefix("- ")
                    .ok_or_else(|| at("expected an option starting with -".into()))?;
                let o = text(v).map_err(at)?;
                items
                    .last_mut()
                    .expect("an item holds the options")
                    .options
                    .push(o);
            }
            _ => return Err(at("a line outside the subset".into())),
        }
    }
    let labels = labels.ok_or("the template has no labels")?;
    let mut elements: Vec<Element> = Vec::new();
    for it in items {
        let at = |e: &str| format!("line {}: {e}", it.line);
        if it.ty == "markdown" {
            continue;
        }
        let id = it
            .id
            .ok_or_else(|| at("an answering element needs an id"))?;
        if !valid_name(&id) {
            return Err(at(&format!("{id:?} is not a field name")));
        }
        let label = it
            .label
            .ok_or_else(|| at("an answering element needs a label"))?;
        if label.trim().is_empty() || label.chars().any(char::is_control) {
            return Err(at("an empty label"));
        }
        if elements.iter().any(|e| e.label == label || e.id == id) {
            return Err(at("two elements share a label or an id"));
        }
        let kind = match it.ty.as_str() {
            "input" => Kind::Input,
            "textarea" => Kind::Textarea,
            _ if it.options.is_empty() => return Err(at("a dropdown needs options")),
            _ => Kind::Dropdown(it.options),
        };
        elements.push(Element { kind, id, label });
    }
    Ok(Template { labels, elements })
}

#[cfg(test)]
mod tests {
    use super::*;

    const EDIT: &str = include_str!("../../../.github/ISSUE_TEMPLATE/doc-edit.yml");
    const CHAT: &str = include_str!("../../../.github/ISSUE_TEMPLATE/chat-message.yml");

    #[test]
    fn reads_the_repository_templates() {
        let t = parse(EDIT).unwrap();
        assert!(t.labels.contains(&"sitesync row".to_string()));
        let ids: Vec<&str> = t.elements.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["block", "op", "text", "new_block"]);
        assert_eq!(
            t.elements[1].kind,
            Kind::Dropdown(vec![
                "replace".into(),
                "insert-after".into(),
                "remove".into()
            ])
        );
        let c = parse(CHAT).unwrap();
        assert_eq!(c.elements[1].label, "Message");
        assert_eq!(c.elements[1].id, "text");
        for f in [
            include_str!("../../../.github/ISSUE_TEMPLATE/doc-comment.yml"),
            include_str!("../../../.github/ISSUE_TEMPLATE/game-tip.yml"),
        ] {
            parse(f).unwrap();
        }
        let coach = parse(include_str!(
            "../../../.github/ISSUE_TEMPLATE/coach-tip.yml"
        ))
        .unwrap();
        for l in ["sitesync row", "site:coach", "collection:tips"] {
            assert!(coach.labels.contains(&l.to_string()), "{l}");
        }
        assert_eq!(coach.elements[0].id, "text");
    }

    fn refused(src: &str) -> String {
        parse(src).expect_err("the template should be refused")
    }

    const OK: &str = "name: x\nlabels: [\"a\"]\nbody:\n  - type: input\n    id: f\n    attributes:\n      label: F\n";

    #[test]
    fn the_minimal_template_is_read() {
        assert_eq!(parse(OK).unwrap().elements.len(), 1);
    }

    #[test]
    fn a_template_outside_the_subset_is_refused() {
        for (bad, what) in [
            (OK.replace("name: x", "name: &x x"), "&"),
            (OK.replace("label: F", "label: *x"), "*"),
            (OK.replace("name: x", "name: !tag x"), "!"),
            (OK.replace("label: F", "label: {a: b}"), "{"),
            (OK.replace("      label: F", "\tlabel: F"), "tab"),
            (format!("{OK}---\n"), "documents"),
            (OK.replace("type: input", "type: checkboxes"), "checkboxes"),
            (format!("{OK}      render: shell\n"), "render"),
            (format!("{OK}      multiple: true\n"), "multiple"),
            (OK.replace("name: x", "projects: x"), "projects"),
            (
                OK.replace("labels: [\"a\"]", "labels:\n  - a"),
                "block labels",
            ),
            (OK.replace("label: F", "label: \"F\\n\""), "escape"),
            (OK.replace("    id: f\n", ""), "no id"),
            (OK.replace("    id: f\n", "    id: ../x\n"), "id path"),
            (OK.replace("   id: f", "  id: f"), "odd indent"),
        ] {
            let e = refused(&bad);
            assert!(
                e.starts_with("line ") || e.contains("labels"),
                "{what}: {e}"
            );
        }
    }

    #[test]
    fn two_elements_with_one_label_are_refused() {
        let src = format!("{OK}  - type: textarea\n    id: g\n    attributes:\n      label: F\n");
        refused(&src);
    }

    #[test]
    fn block_values_are_skipped_by_indentation() {
        let src = "name: x\nlabels: [\"a\"]\nbody:\n  - type: markdown\n    attributes:\n      value: |\n        ### Not a heading: [x] {y}\n\n        &more\n  - type: textarea\n    id: t\n    attributes:\n      label: T\n";
        let t = parse(src).unwrap();
        assert_eq!(t.elements[0].id, "t");
    }

    #[test]
    fn labels_line_reads_only_the_one_line_form() {
        assert_eq!(labels_line(OK), Some(vec!["a".to_string()]));
        assert_eq!(labels_line("labels:\n  - a\n"), None);
    }
}
