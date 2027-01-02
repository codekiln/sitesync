//! The page reader keeps a row's text as the host returned it.
//!
//! `docs/data-repository.md`, "What a backup holds from a ChatGPT Site",
//! says the adapter passes each field's text on unchanged and that only the
//! core's pull cleans it. These tests hold the adapter to the first half.
//! The refusal of a page that reports a shortened value, even a page of one
//! row, is `a_shortened_page_is_refused` in `src/rows.rs`.

use sitesync_chatgpt::results::structured;
use sitesync_chatgpt::rows::page;
use sitesync_sdk::json::{self, Value};
use sitesync_sdk::protocol::obj;

const PROJECT: &str = "appgprj_0001";

/// A saved `read_database_table_rows` result of one row in collection
/// `notes`, whose `data` holds `text`.
fn one_row(text: &str) -> String {
    let data = json::to_string(&obj([("text", Value::Str(text.into()))]));
    let row = obj([
        ("collection", Value::Str("notes".into())),
        ("id", Value::Str("n-fake-1".into())),
        ("member_id", Value::Str("u_fake0001".into())),
        ("member_name", Value::Str("Reader One".into())),
        ("data", Value::Str(data)),
        ("created_at", Value::Str("2026-12-28T09:00:00Z".into())),
        ("updated_at", Value::Str("2026-12-28T09:00:00Z".into())),
    ]);
    let columns = [
        "collection",
        "id",
        "member_id",
        "member_name",
        "data",
        "created_at",
        "updated_at",
    ]
    .map(|c| Value::Str(c.into()));
    let projection = obj([
        ("truncated", Value::Bool(false)),
        ("truncated_values", Value::Int(0)),
        ("omitted_columns", Value::Int(0)),
        ("omitted_rows", Value::Int(0)),
        ("next_offset", Value::Null),
    ]);
    let content = obj([
        ("project_id", Value::Str(PROJECT.into())),
        ("binding_name", Value::Str("DB".into())),
        ("table_name", Value::Str("rows".into())),
        ("columns", Value::Arr(columns.to_vec())),
        ("rows", Value::Arr(vec![row])),
        ("limit", Value::Int(25)),
        ("offset", Value::Int(0)),
        ("has_more", Value::Bool(false)),
        ("model_projection", projection),
    ]);
    json::to_string(&obj([
        ("content", Value::Arr(vec![])),
        ("structuredContent", content),
        ("isError", Value::Bool(false)),
    ]))
}

fn text_of(saved: &str) -> String {
    let o = structured("read_database_table_rows", saved).unwrap();
    let p = page(&o, PROJECT, "DB", "rows", 0, "notes").unwrap();
    assert!(p.skipped.is_empty(), "{:?}", p.skipped);
    let Value::Obj(row) = &p.rows[0] else {
        panic!("the row is not an object")
    };
    let Some(Value::Obj(fields)) = row.get("fields") else {
        panic!("the row has no fields")
    };
    match fields.get("text") {
        Some(Value::Str(t)) => t.clone(),
        other => panic!("the text field is {other:?}"),
    }
}

#[test]
fn long_multibyte_text_reaches_the_row_unchanged() {
    // Two-, three- and four-byte characters, a newline and a tab, repeated
    // to about 300 KiB, well under the 2 MiB limit on a saved page.
    let unit = "Ünïcödé 日本語の文 😀🌍\n\tend of line ";
    let text = unit.repeat(8_000);
    assert!(text.len() > 300_000);
    assert_eq!(text_of(&one_row(&text)), text);
}

#[test]
fn spaces_and_an_email_address_stay_in_the_adapters_row() {
    // The core's pull trims the spaces and masks the address later, in
    // merge::clean; the adapter leaves both as the host returned them.
    let text = "  reach me at reader@example.com  ";
    assert_eq!(text_of(&one_row(text)), text);
}
