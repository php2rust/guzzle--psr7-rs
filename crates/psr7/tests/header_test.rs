//! Port of tests/HeaderTest.php.
//!
//! Upstream: guzzlehttp/psr7 tests/HeaderTest.php

use php2rs_compatibility_tools::regex::ini_set;
use php2rs_compatibility_tools::value::{Key, PhpArray, Value};
use php2rs_guzzle_psr7::header;

use crate::support::{assert_thrown, provider};

const CLASS: &str = "HeaderTest";

#[test]
fn test_parse_params() {
    for case in provider(CLASS, "parseParamsProvider") {
        let parsed = header::parse(&case.args[0]).unwrap();
        assert!(
            case.args[1].identical(&Value::Array(parsed.clone())),
            "{}: {parsed:?}",
            case.name
        );
    }
}

#[test]
fn test_parse_reports_pcre_failures() {
    let limit = ini_set("pcre.backtrack_limit", "0").unwrap();
    let parsed = header::parse(&Value::from("rel=front"));
    ini_set("pcre.backtrack_limit", &limit).unwrap();

    assert_thrown(
        parsed,
        "RuntimeException",
        "Unable to parse header parameters: Backtrack limit exhausted",
    );
}

#[test]
fn test_parse_many_quoted_semicolon_parameters() {
    let mut parameters = Vec::new();
    let mut expected = PhpArray::new();
    for i in 0..200 {
        parameters.push(format!("p{i}=\"v{i};x\""));
        expected.insert(
            Key::from(format!("p{i}").as_str()),
            Value::from(format!("v{i};x")),
        );
    }
    let parsed = header::parse(&Value::from(parameters.join("; "))).unwrap();
    assert!(
        Value::Array(PhpArray::list([Value::Array(expected)])).identical(&Value::Array(parsed))
    );
}

#[test]
fn test_split_list() {
    for case in provider(CLASS, "normalizeProvider") {
        let split = header::split_list(&case.args[0]).unwrap();
        let split = Value::Array(PhpArray::list(split.into_iter().map(Value::String)));
        assert!(case.args[1].identical(&split), "{}: {split:?}", case.name);
    }
}

#[test]
fn test_split_list_rejects_non_string_values() {
    for case in provider(CLASS, "nonStringSplitListValueProvider") {
        assert_thrown(
            header::split_list(&case.args[0]),
            "TypeError",
            "$header must either be a string or an array containing strings.",
        );
    }
}
