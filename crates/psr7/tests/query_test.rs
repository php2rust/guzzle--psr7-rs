//! Port of tests/QueryTest.php.
//!
//! Upstream: guzzlehttp/psr7 tests/QueryTest.php

use php2rs_compatibility_tools::value::object::StdClass;
use php2rs_compatibility_tools::value::{Key, PhpArray, PhpObject, PhpString, Value};
use php2rs_guzzle_psr7::query::{self, PHP_QUERY_RFC1738, PHP_QUERY_RFC3986};

use crate::support::{assert_thrown, provider};

const CLASS: &str = "QueryTest";

/// `new class { public function __toString(): string { ... } }`.
#[derive(Debug)]
struct Stringable(&'static str);

impl PhpObject for Stringable {
    fn class(&self) -> &'static str {
        "class@anonymous"
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }

    fn to_php_string(&self) -> Option<PhpString> {
        Some(PhpString::from(self.0))
    }
}

fn array<const N: usize>(entries: [(&str, Value); N]) -> PhpArray {
    let mut array = PhpArray::new();
    for (key, value) in entries {
        array.insert(Key::from(key), value);
    }
    array
}

/// `Query::build($params, $encoding)` with `$treatBoolsAsInts = true`.
fn build(params: &PhpArray, encoding: &Value) -> PhpString {
    query::build(params, encoding, true).unwrap()
}

const RFC3986: Value = Value::Int(PHP_QUERY_RFC3986);

#[test]
fn test_parses_queries() {
    for case in provider(CLASS, "parseQueryProvider") {
        let result = query::parse(&case.bytes(0), &Value::Bool(true));
        assert!(
            case.args[1].identical(&Value::Array(result.clone())),
            "{}: {result:?}",
            case.name
        );
    }
}

#[test]
fn test_does_not_decode() {
    let data = query::parse(b"foo%20=bar", &Value::Bool(false));
    assert!(Value::Array(array([("foo%20", Value::from("bar"))])).identical(&Value::Array(data)));
}

#[test]
fn test_parses_and_builds_queries() {
    for case in provider(CLASS, "parseQueryProvider") {
        let result = query::parse(&case.bytes(0), &Value::Bool(false));
        assert_eq!(
            case.bytes(0),
            build(&result, &Value::Bool(false)).as_bytes(),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_encodes_with_rfc1738() {
    let str = build(
        &array([("foo bar", Value::from("baz+"))]),
        &Value::Int(PHP_QUERY_RFC1738),
    );
    assert_eq!(b"foo+bar=baz%2B", str.as_bytes());
}

#[test]
fn test_encodes_with_rfc3986() {
    let str = build(&array([("foo bar", Value::from("baz+"))]), &RFC3986);
    assert_eq!(b"foo%20bar=baz%2B", str.as_bytes());
}

#[test]
fn test_does_not_encode() {
    let str = build(
        &array([("foo bar", Value::from("baz+"))]),
        &Value::Bool(false),
    );
    assert_eq!(b"foo bar=baz+", str.as_bytes());
}

#[test]
fn test_can_control_decoding_type() {
    let var = Key::from("var");
    let result = query::parse(b"var=foo+bar", &RFC3986);
    assert!(Value::from("foo+bar").identical(&result.get(&var).cloned().unwrap()));
    let result = query::parse(b"var=foo+bar", &Value::Int(PHP_QUERY_RFC1738));
    assert!(Value::from("foo bar").identical(&result.get(&var).cloned().unwrap()));
}

#[test]
fn test_build_booleans() {
    let data = array([("true", Value::Bool(true)), ("false", Value::Bool(false))]);
    // http_build_query($data)
    assert_eq!(b"true=1&false=0", build(&data, &RFC3986).as_bytes());

    let data = array([
        (
            "foo",
            Value::Array(PhpArray::list([Value::Bool(true), Value::from("true")])),
        ),
        (
            "bar",
            Value::Array(PhpArray::list([Value::Bool(false), Value::from("false")])),
        ),
    ]);
    assert_eq!(
        b"foo=1&foo=true&bar=0&bar=false",
        build(&data, &Value::Int(PHP_QUERY_RFC1738)).as_bytes()
    );

    let data = array([("foo", Value::Bool(true)), ("bar", Value::Bool(false))]);
    assert_eq!(
        b"foo=true&bar=false",
        query::build(&data, &RFC3986, false).unwrap().as_bytes()
    );
}

#[test]
fn test_build_accepts_stringable_object_value() {
    let value = Value::new_object(Stringable("bar baz"));
    assert_eq!(
        b"foo=bar%20baz",
        build(&array([("foo", value)]), &RFC3986).as_bytes()
    );
}

#[test]
fn test_build_accepts_stringable_object_array_value() {
    let value = Value::new_object(Stringable("bar"));
    let list = Value::Array(PhpArray::list([value, Value::from("baz")]));
    assert_eq!(
        b"foo=bar&foo=baz",
        build(&array([("foo", list)]), &RFC3986).as_bytes()
    );
}

const NOT_SCALAR: &str = "Query string values must be scalar, null, or stringable objects";

#[test]
fn test_build_rejects_nested_array_value() {
    let inner = array([("bar", Value::Array(PhpArray::list([Value::from("baz")])))]);
    let params = array([("foo", Value::Array(inner))]);
    assert_thrown(
        query::build(&params, &RFC3986, true),
        "InvalidArgumentException",
        NOT_SCALAR,
    );
}

#[test]
fn test_build_rejects_nested_list_value() {
    let inner = PhpArray::list([Value::Array(PhpArray::list([Value::from("bar")]))]);
    let params = array([("foo", Value::Array(inner))]);
    assert_thrown(
        query::build(&params, &RFC3986, true),
        "InvalidArgumentException",
        NOT_SCALAR,
    );
}

#[test]
fn test_build_rejects_unsupported_object_value() {
    let params = array([("foo", StdClass::object(PhpArray::new()))]);
    assert_thrown(
        query::build(&params, &RFC3986, true),
        "InvalidArgumentException",
        NOT_SCALAR,
    );
}

#[test]
fn test_build_rejects_unsupported_object_array_value() {
    let list = PhpArray::list([Value::from("bar"), StdClass::object(PhpArray::new())]);
    let params = array([("foo", Value::Array(list))]);
    assert_thrown(
        query::build(&params, &RFC3986, true),
        "InvalidArgumentException",
        NOT_SCALAR,
    );
}

const NON_FINITE: &str = "Query string values must be finite; non-finite floats are not supported.";

#[test]
fn test_build_rejects_non_finite_float_value() {
    for case in provider(CLASS, "nonFiniteFloatProvider") {
        let params = array([("foo", case.args[0].clone())]);
        assert_thrown(
            query::build(&params, &RFC3986, true),
            "InvalidArgumentException",
            NON_FINITE,
        );
    }
}

#[test]
fn test_build_rejects_non_finite_float_value_in_array() {
    for case in provider(CLASS, "nonFiniteFloatProvider") {
        let params = array([("foo", Value::Array(PhpArray::list([case.args[0].clone()])))]);
        assert_thrown(
            query::build(&params, &RFC3986, true),
            "InvalidArgumentException",
            NON_FINITE,
        );
    }
}
