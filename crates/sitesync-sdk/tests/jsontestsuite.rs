//! Runs the JSONTestSuite parsing files against the JSON reader.
//!
//! The files are in `tests/jsontestsuite/test_parsing`, copied from
//! <https://github.com/nst/JSONTestSuite> at commit
//! 1ef36fa01286573e846ac449e8683f8833c5b26a (MIT license, in
//! `tests/jsontestsuite/LICENSE`). The suite names each file for the outcome
//! RFC 8259 asks of a parser:
//! - `y_` files must be accepted;
//! - `n_` files must be refused;
//! - `i_` files may go either way.
//!
//! The reader reads a stricter subset of JSON than RFC 8259 allows: it refuses
//! fractions, exponents and duplicate keys. `Y_REFUSED` lists the `y_` files
//! refused for those reasons, each with the refusal message. `I_OUTCOMES`
//! records the outcome of every `i_` file. A file missing from either table,
//! or a table entry with no file, fails the test, so a change to the reader's
//! behavior on any file shows up here.

use sitesync_sdk::json;
use std::collections::BTreeMap;
use std::panic::catch_unwind;

const DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/jsontestsuite/test_parsing"
);

const FRACTION: &str = "only integers are accepted";
const DUPLICATE: &str = "duplicate key";
const RANGE: &str = "integer out of range";
const SURROGATE: &str = "lone surrogate";
const NOT_UTF8: &str = "input is not UTF-8";
const DEPTH: &str = "nested too deep";
const BOM: &str = "unexpected character";

/// `y_` files the reader refuses on purpose, with the refusal message.
const Y_REFUSED: &[(&str, &str)] = &[
    ("y_number.json", FRACTION),
    ("y_number_0e+1.json", FRACTION),
    ("y_number_0e1.json", FRACTION),
    ("y_number_double_close_to_zero.json", FRACTION),
    ("y_number_int_with_exp.json", FRACTION),
    ("y_number_real_capital_e.json", FRACTION),
    ("y_number_real_capital_e_neg_exp.json", FRACTION),
    ("y_number_real_capital_e_pos_exp.json", FRACTION),
    ("y_number_real_exponent.json", FRACTION),
    ("y_number_real_fraction_exponent.json", FRACTION),
    ("y_number_real_neg_exp.json", FRACTION),
    ("y_number_real_pos_exponent.json", FRACTION),
    ("y_number_simple_real.json", FRACTION),
    ("y_object_duplicated_key.json", DUPLICATE),
    ("y_object_duplicated_key_and_value.json", DUPLICATE),
    ("y_object_extreme_numbers.json", FRACTION),
    ("y_structure_lonely_negative_real.json", FRACTION),
];

/// The outcome of every `i_` file: `None` for accepted, or the refusal
/// message.
const I_OUTCOMES: &[(&str, Option<&str>)] = &[
    ("i_number_double_huge_neg_exp.json", Some(FRACTION)),
    ("i_number_huge_exp.json", Some(FRACTION)),
    ("i_number_neg_int_huge_exp.json", Some(FRACTION)),
    ("i_number_pos_double_huge_exp.json", Some(FRACTION)),
    ("i_number_real_neg_overflow.json", Some(FRACTION)),
    ("i_number_real_pos_overflow.json", Some(FRACTION)),
    ("i_number_real_underflow.json", Some(FRACTION)),
    ("i_number_too_big_neg_int.json", Some(RANGE)),
    ("i_number_too_big_pos_int.json", Some(RANGE)),
    ("i_number_very_big_negative_int.json", Some(RANGE)),
    ("i_object_key_lone_2nd_surrogate.json", Some(SURROGATE)),
    (
        "i_string_1st_surrogate_but_2nd_missing.json",
        Some(SURROGATE),
    ),
    (
        "i_string_1st_valid_surrogate_2nd_invalid.json",
        Some(SURROGATE),
    ),
    ("i_string_UTF-16LE_with_BOM.json", Some(NOT_UTF8)),
    ("i_string_UTF-8_invalid_sequence.json", Some(NOT_UTF8)),
    ("i_string_UTF8_surrogate_U+D800.json", Some(NOT_UTF8)),
    (
        "i_string_incomplete_surrogate_and_escape_valid.json",
        Some(SURROGATE),
    ),
    ("i_string_incomplete_surrogate_pair.json", Some(SURROGATE)),
    (
        "i_string_incomplete_surrogates_escape_valid.json",
        Some(SURROGATE),
    ),
    ("i_string_invalid_lonely_surrogate.json", Some(SURROGATE)),
    ("i_string_invalid_surrogate.json", Some(SURROGATE)),
    ("i_string_invalid_utf-8.json", Some(NOT_UTF8)),
    ("i_string_inverted_surrogates_U+1D11E.json", Some(SURROGATE)),
    ("i_string_iso_latin_1.json", Some(NOT_UTF8)),
    ("i_string_lone_second_surrogate.json", Some(SURROGATE)),
    ("i_string_lone_utf8_continuation_byte.json", Some(NOT_UTF8)),
    ("i_string_not_in_unicode_range.json", Some(NOT_UTF8)),
    ("i_string_overlong_sequence_2_bytes.json", Some(NOT_UTF8)),
    ("i_string_overlong_sequence_6_bytes.json", Some(NOT_UTF8)),
    (
        "i_string_overlong_sequence_6_bytes_null.json",
        Some(NOT_UTF8),
    ),
    ("i_string_truncated-utf-8.json", Some(NOT_UTF8)),
    ("i_string_utf16BE_no_BOM.json", Some(NOT_UTF8)),
    ("i_string_utf16LE_no_BOM.json", Some(NOT_UTF8)),
    ("i_structure_500_nested_arrays.json", Some(DEPTH)),
    ("i_structure_UTF-8_BOM_empty_object.json", Some(BOM)),
];

/// Reads every file and returns its name with the reader's result. A panic
/// fails the test with the file's name.
fn outcomes() -> BTreeMap<String, Result<json::Value, String>> {
    let mut out = BTreeMap::new();
    for entry in std::fs::read_dir(DIR).expect("the test_parsing folder") {
        let name = entry
            .expect("a folder entry")
            .file_name()
            .into_string()
            .expect("a UTF-8 file name");
        let bytes = std::fs::read(format!("{DIR}/{name}")).expect("a test file");
        let result = catch_unwind(|| json::parse_bytes(&bytes, json::LIMITS))
            .unwrap_or_else(|_| panic!("{name}: the reader panicked"));
        out.insert(name, result);
    }
    out
}

fn with_prefix<'a>(
    all: &'a BTreeMap<String, Result<json::Value, String>>,
    prefix: &'a str,
) -> impl Iterator<Item = (&'a String, &'a Result<json::Value, String>)> {
    all.iter().filter(move |(n, _)| n.starts_with(prefix))
}

#[test]
fn the_suite_is_all_there() {
    let all = outcomes();
    let count = |p| with_prefix(&all, p).count();
    assert_eq!((count("y_"), count("n_"), count("i_")), (95, 188, 35));
    assert_eq!(
        all.len(),
        318,
        "a file in the folder has no y_, n_ or i_ prefix"
    );
}

#[test]
fn every_y_file_is_accepted_unless_listed_as_a_deliberate_refusal() {
    let all = outcomes();
    let listed: BTreeMap<_, _> = Y_REFUSED.iter().copied().collect();
    for (name, result) in with_prefix(&all, "y_") {
        match (listed.get(name.as_str()), result) {
            (None, Ok(v)) => {
                let again = json::parse(&json::to_string(v), json::LIMITS);
                assert_eq!(
                    again.as_ref(),
                    Ok(v),
                    "{name}: written and read again differs"
                );
            }
            (None, Err(e)) => panic!("{name}: refused ({e}) but not listed in Y_REFUSED"),
            (Some(_), Ok(_)) => panic!("{name}: listed in Y_REFUSED but accepted"),
            (Some(want), Err(e)) => {
                assert!(
                    e.starts_with(want),
                    "{name}: refused with {e:?}, want {want:?}"
                )
            }
        }
    }
    for (name, _) in Y_REFUSED {
        assert!(all.contains_key(*name), "{name} is listed but has no file");
    }
}

#[test]
fn every_n_file_is_refused() {
    let all = outcomes();
    for (name, result) in with_prefix(&all, "n_") {
        assert!(result.is_err(), "{name}: accepted {result:?}");
    }
}

#[test]
fn every_i_file_has_its_recorded_outcome() {
    let all = outcomes();
    let recorded: BTreeMap<_, _> = I_OUTCOMES.iter().copied().collect();
    for (name, result) in with_prefix(&all, "i_") {
        let want = recorded
            .get(name.as_str())
            .unwrap_or_else(|| panic!("{name}: no outcome recorded in I_OUTCOMES"));
        match (want, result) {
            (None, Ok(_)) => {}
            (None, Err(e)) => panic!("{name}: recorded as accepted, refused with {e:?}"),
            (Some(_), Ok(_)) => panic!("{name}: recorded as refused, accepted"),
            (Some(w), Err(e)) => {
                assert!(e.starts_with(w), "{name}: refused with {e:?}, want {w:?}")
            }
        }
    }
    assert_eq!(
        recorded.len(),
        with_prefix(&all, "i_").count(),
        "I_OUTCOMES lists a file that is missing"
    );
}
