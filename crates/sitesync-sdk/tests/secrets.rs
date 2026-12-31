//! A manifest's `secrets`: which secrets a site needs and each copy's
//! answer. Each test name says what a manifest tries and what must happen.
//! Every value here is made up.

use sitesync_sdk::json;
use sitesync_sdk::manifest::{self, Answer, Manifest};

const LINK: &str = r#"{"link": "claude", "reason": "Only the Claude copy has the coach."}"#;
const UNSUPPORTED: &str =
    r#"{"unsupported": true, "reason": "A static page runs no server code to keep a secret."}"#;

/// A manifest with the three copies, `secrets` and `features`.
fn site(secrets: &str, features: &str) -> String {
    format!(
        r#"{{
  "site": "coach",
  "copies": ["claude", "chatgpt", "pages"],
  "collections": {{}},
  "secrets": {secrets},
  "features": {features}
}}"#
    )
}

fn parse(text: &str) -> Result<Manifest, Vec<String>> {
    manifest::parse(&json::parse(text, json::LIMITS).unwrap())
}

fn refused(secrets: &str, features: &str) -> String {
    match parse(&site(secrets, features)) {
        Ok(_) => panic!("the manifest should be refused: {secrets} {features}"),
        Err(e) => e.join("\n"),
    }
}

/// One secret, `OPENAI_API_KEY`, with the given answers.
fn key(claude: &str, chatgpt: &str, pages: &str) -> String {
    format!(
        r#"{{"OPENAI_API_KEY": {{"purpose": "Lets the coach route on the ChatGPT copy call the model.",
            "on": {{"claude": {claude}, "chatgpt": {chatgpt}, "pages": {pages}}}}}}}"#
    )
}

/// The `coach` feature, needing `OPENAI_API_KEY`, with the given entries.
fn coach(claude: &str, chatgpt: &str, pages: &str) -> String {
    format!(
        r#"{{"coach": {{"needs": "ai", "secrets": ["OPENAI_API_KEY"],
            "on": {{"claude": {claude}, "chatgpt": {chatgpt}, "pages": {pages}}}}}}}"#
    )
}

fn good_key() -> String {
    key(r#""not-needed""#, r#""use""#, UNSUPPORTED)
}

#[test]
fn a_full_manifest_with_secrets_is_read() {
    let m = parse(&site(&good_key(), &coach(r#""use""#, r#""use""#, LINK))).unwrap();
    let s = &m.secrets["OPENAI_API_KEY"];
    assert_eq!(
        s.purpose(),
        "Lets the coach route on the ChatGPT copy call the model."
    );
    assert_eq!(s.on()["chatgpt"], Answer::Use);
    assert_eq!(s.on()["claude"], Answer::NotNeeded);
    assert!(
        matches!(&s.on()["pages"], Answer::Unsupported { reason } if reason.contains("static"))
    );
    assert_eq!(m.features["coach"].secrets(), ["OPENAI_API_KEY"]);
}

#[test]
fn a_manifest_without_secrets_is_read() {
    let m = parse(r#"{"site": "s", "copies": ["pages"], "collections": {}}"#).unwrap();
    assert!(m.secrets.is_empty());
}

#[test]
fn a_secret_that_leaves_a_copy_out_is_refused_and_names_it() {
    let e = refused(
        r#"{"OPENAI_API_KEY": {"purpose": "Calls the model.", "on": {"chatgpt": "use", "pages": "not-needed"}}}"#,
        "{}",
    );
    assert!(e.contains("OPENAI_API_KEY"), "{e}");
    assert!(e.contains("\"claude\""), "{e}");
}

#[test]
fn a_secret_answer_for_an_unknown_copy_is_refused() {
    let e = refused(
        r#"{"OPENAI_API_KEY": {"purpose": "Calls the model.", "on": {"claude": "use", "chatgpt": "use", "pages": "use", "worker": "use"}}}"#,
        "{}",
    );
    assert!(e.contains("on.worker: not one of the copies"), "{e}");
}

#[test]
fn a_secret_without_a_purpose_is_refused() {
    let e = refused(
        r#"{"OPENAI_API_KEY": {"on": {"claude": "use", "chatgpt": "use", "pages": "use"}}}"#,
        "{}",
    );
    assert!(e.contains("secrets.OPENAI_API_KEY.purpose"), "{e}");
    let e = refused(
        r#"{"OPENAI_API_KEY": {"purpose": "  ", "on": {"claude": "use", "chatgpt": "use", "pages": "use"}}}"#,
        "{}",
    );
    assert!(e.contains("purpose"), "{e}");
}

#[test]
fn a_purpose_over_the_limit_or_on_two_lines_is_refused() {
    let long = "a ".repeat(300);
    let e = refused(
        &format!(
            r#"{{"OPENAI_API_KEY": {{"purpose": "{long}", "on": {{"claude": "use", "chatgpt": "use", "pages": "use"}}}}}}"#
        ),
        "{}",
    );
    assert!(e.contains("at most 500"), "{e}");
    let e = refused(
        r#"{"OPENAI_API_KEY": {"purpose": "one\ntwo", "on": {"claude": "use", "chatgpt": "use", "pages": "use"}}}"#,
        "{}",
    );
    assert!(e.contains("one line"), "{e}");
}

#[test]
fn unsupported_without_a_reason_is_refused() {
    let e = refused(
        &key(r#""use""#, r#""use""#, r#"{"unsupported": true}"#),
        "{}",
    );
    assert!(e.contains("on.pages.reason"), "{e}");
    let e = refused(
        &key(
            r#""use""#,
            r#""use""#,
            r#"{"unsupported": false, "reason": "No."}"#,
        ),
        "{}",
    );
    assert!(e.contains("unsupported: expected true"), "{e}");
}

#[test]
fn an_unknown_answer_is_refused_and_the_three_answers_are_listed() {
    for bad in [
        r#""maybe""#,
        r#""write""#,
        r#"{"link": "chatgpt", "reason": "Ask there."}"#,
        r#"{"none": true, "reason": "Not here."}"#,
        r#"{"form": "ask"}"#,
        r#"{"not-needed": true}"#,
    ] {
        let e = refused(&key(bad, r#""use""#, r#""use""#), "{}");
        assert!(
            e.contains(r#"expected "use", "not-needed" or {"unsupported": true, "reason"}"#),
            "{bad}: {e}"
        );
    }
}

#[test]
fn an_unsupported_answer_with_another_key_is_refused() {
    let e = refused(
        &key(
            r#""use""#,
            r#""use""#,
            r#"{"unsupported": true, "reason": "No server.", "link": "claude"}"#,
        ),
        "{}",
    );
    assert!(e.contains("unknown key \"link\""), "{e}");
}

#[test]
fn a_secret_no_copy_uses_is_refused_as_unused() {
    let e = refused(
        &key(r#""not-needed""#, r#""not-needed""#, UNSUPPORTED),
        "{}",
    );
    assert!(e.contains("no copy uses the secret"), "{e}");
}

#[test]
fn a_lowercase_secret_name_is_refused_with_the_rule() {
    let e = refused(
        r#"{"openai_api_key": {"purpose": "Calls the model.", "on": {"claude": "use", "chatgpt": "use", "pages": "use"}}}"#,
        "{}",
    );
    assert!(e.contains("A-Z, 0-9 and _"), "{e}");
}

#[test]
fn a_secret_name_shaped_like_a_path_is_refused() {
    for bad in ["../KEY", "KEY/OTHER", "", "1KEY", "KEY-NAME", "KEY NAME"] {
        let e = refused(
            &format!(
                r#"{{"{bad}": {{"purpose": "Calls the model.", "on": {{"claude": "use", "chatgpt": "use", "pages": "use"}}}}}}"#
            ),
            "{}",
        );
        assert!(e.contains("secrets: a name must be"), "{bad}: {e}");
    }
    let long = "K".repeat(65);
    let e = refused(
        &format!(
            r#"{{"{long}": {{"purpose": "Calls the model.", "on": {{"claude": "use", "chatgpt": "use", "pages": "use"}}}}}}"#
        ),
        "{}",
    );
    assert!(e.contains("at most 64"), "{e}");
}

#[test]
fn secrets_that_are_not_an_object_are_refused() {
    let e = refused(r#"["OPENAI_API_KEY"]"#, "{}");
    assert!(e.contains("secrets: expected an object"), "{e}");
}

// ---------- the manifest holds no secret value ----------

const MADE_UP_VALUE: &str = "made-up-value-do-not-print";

#[test]
fn a_value_beside_the_name_is_refused_without_printing_it() {
    for k in [
        "value", "values", "default", "secret", "token", "key", "password", "env",
    ] {
        let e = refused(
            &format!(
                r#"{{"OPENAI_API_KEY": {{"purpose": "Calls the model.", "{k}": "{MADE_UP_VALUE}",
                    "on": {{"claude": "use", "chatgpt": "use", "pages": "use"}}}}}}"#
            ),
            "{}",
        );
        assert!(e.contains("never holds a value"), "{k}: {e}");
        assert!(!e.contains(MADE_UP_VALUE), "{k}: {e}");
    }
}

/// A made-up token: letters and digits, the shape of a pasted API key.
const MADE_UP_TOKEN: &str = "aB3dE5fG7hJ9kL1mN3pQ5rS7";

#[test]
fn a_token_pasted_into_the_purpose_is_refused_without_printing_it() {
    for purpose in [
        format!("Key {MADE_UP_TOKEN}"),
        format!("sk-{MADE_UP_TOKEN}"),
        "-----BEGIN PRIVATE KEY-----".to_string(),
    ] {
        let e = refused(
            &format!(
                r#"{{"OPENAI_API_KEY": {{"purpose": "{purpose}", "on": {{"claude": "use", "chatgpt": "use", "pages": "use"}}}}}}"#
            ),
            "{}",
        );
        assert!(e.contains("looks like a secret value"), "{purpose}: {e}");
        assert!(!e.contains(MADE_UP_TOKEN), "{e}");
    }
}

#[test]
fn a_token_pasted_into_a_reason_is_refused_without_printing_it() {
    let e = refused(
        &key(
            r#""use""#,
            r#""use""#,
            &format!(r#"{{"unsupported": true, "reason": "Use {MADE_UP_TOKEN} instead."}}"#),
        ),
        "{}",
    );
    assert!(
        e.contains("on.pages.reason: looks like a secret value"),
        "{e}"
    );
    assert!(!e.contains(MADE_UP_TOKEN), "{e}");
}

#[test]
fn a_secret_name_shaped_like_a_token_is_refused_without_printing_it() {
    let name = "KEY_ABCDEFGHIJ1234567890XYZ";
    let e = refused(
        &format!(
            r#"{{"{name}": {{"purpose": "Calls the model.", "on": {{"claude": "use", "chatgpt": "use", "pages": "use"}}}}}}"#
        ),
        "{}",
    );
    assert!(e.contains("not look like a value"), "{e}");
    assert!(!e.contains(name), "{e}");
}

#[test]
fn an_ordinary_purpose_with_a_year_and_a_long_word_is_read() {
    let m = parse(&site(
        r#"{"VAPID_PRIVATE_KEY": {"purpose": "Signs Web Push messages for the 2026 reminders, internationalization included.",
            "on": {"claude": {"unsupported": true, "reason": "An artifact has no server to sign from."}, "chatgpt": "use", "pages": "not-needed"}}}"#,
        "{}",
    ))
    .unwrap();
    assert!(m.secrets.contains_key("VAPID_PRIVATE_KEY"));
}

// ---------- a feature's secrets ----------

#[test]
fn a_feature_that_names_an_undeclared_secret_is_refused() {
    let e = refused("{}", &coach(r#""use""#, LINK, LINK));
    assert!(e.contains("features.coach.secrets[0]"), "{e}");
    assert!(e.contains("OPENAI_API_KEY"), "{e}");
    assert!(e.contains("not declared"), "{e}");
}

#[test]
fn a_feature_that_lists_a_secret_twice_is_refused() {
    let e = refused(
        &good_key(),
        &format!(
            r#"{{"coach": {{"needs": "ai", "secrets": ["OPENAI_API_KEY", "OPENAI_API_KEY"],
                "on": {{"claude": "use", "chatgpt": "use", "pages": {LINK}}}}}}}"#
        ),
    );
    assert!(e.contains("listed twice"), "{e}");
}

#[test]
fn a_feature_secret_that_is_not_a_name_is_refused() {
    let e = refused(
        &good_key(),
        &format!(
            r#"{{"coach": {{"needs": "ai", "secrets": ["../key"],
                "on": {{"claude": "use", "chatgpt": "use", "pages": {LINK}}}}}}}"#
        ),
    );
    assert!(e.contains("not a secret name"), "{e}");
    let e = refused(
        &good_key(),
        &format!(
            r#"{{"coach": {{"needs": "ai", "secrets": "OPENAI_API_KEY",
                "on": {{"claude": "use", "chatgpt": "use", "pages": {LINK}}}}}}}"#
        ),
    );
    assert!(e.contains("expected a list of secret names"), "{e}");
}

#[test]
fn a_feature_used_where_its_secret_is_unsupported_is_refused_and_names_all_three() {
    let e = refused(&good_key(), &coach(r#""use""#, r#""use""#, r#""use""#));
    assert!(e.contains("features.coach.on.pages"), "{e}");
    assert!(e.contains("OPENAI_API_KEY"), "{e}");
    assert!(e.contains("link or none"), "{e}");
}

#[test]
fn a_feature_that_links_away_where_its_secret_is_unsupported_is_read() {
    parse(&site(&good_key(), &coach(r#""use""#, r#""use""#, LINK))).unwrap();
    parse(&site(
        &good_key(),
        &coach(
            r#""use""#,
            r#""use""#,
            r#"{"none": true, "reason": "No coach on a static page."}"#,
        ),
    ))
    .unwrap();
}

#[test]
fn a_feature_used_where_its_secret_is_not_needed_is_read() {
    let m = parse(&site(&good_key(), &coach(r#""use""#, LINK, LINK))).unwrap();
    assert_eq!(
        m.secrets["OPENAI_API_KEY"].on()["claude"],
        Answer::NotNeeded
    );
}

#[test]
fn a_secret_named_like_a_feature_is_refused_by_the_name_rule() {
    // Secret names are uppercase and collection and feature names lowercase,
    // so the two never clash: a lowercase secret name is refused.
    let e = refused(
        r#"{"coach": {"purpose": "Calls the model.", "on": {"claude": "use", "chatgpt": "use", "pages": "use"}}}"#,
        "{}",
    );
    assert!(e.contains("secrets: a name must be"), "{e}");
}
