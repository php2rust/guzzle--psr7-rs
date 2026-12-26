//! Port of tests/IntegersTest.php.
//!
//! Upstream: guzzlehttp/psr7 tests/IntegersTest.php

use php2rs_compatibility_tools::value::Value;
use php2rs_guzzle_psr7::integers;

use crate::support::{assert_thrown, provider};

const CLASS: &str = "IntegersTest";

#[test]
fn test_add_allows_maximum_integer_result() {
    assert_eq!(i64::MAX, integers::add(i64::MAX - 1, 1).unwrap());
}

#[test]
fn test_add_rejects_overflow() {
    assert_thrown(
        integers::add(i64::MAX, 1),
        "OverflowException",
        "Stream byte count exceeds the maximum integer size supported on this platform",
    );
}

#[test]
fn test_add_rejects_negative_operands() {
    assert_thrown(
        integers::add(-1, 0),
        "InvalidArgumentException",
        "Integer operands must be non-negative",
    );
}

#[test]
fn test_add_signed_allows_negative_delta_within_bounds() {
    assert_eq!(3, integers::add_signed(5, -2).unwrap());
}

#[test]
fn test_add_signed_rejects_negative_base() {
    assert_thrown(
        integers::add_signed(-1, 1),
        "InvalidArgumentException",
        "Stream offset must be non-negative",
    );
}

#[test]
fn test_add_signed_rejects_positive_overflow() {
    assert_thrown(
        integers::add_signed(i64::MAX, 1),
        "OverflowException",
        "Stream offset exceeds the maximum integer size supported on this platform",
    );
}

#[test]
fn test_add_signed_rejects_negative_result() {
    assert_thrown(
        integers::add_signed(0, -1),
        "RuntimeException",
        "Stream offset must be non-negative",
    );
}

#[test]
fn test_assert_engine_integer_accepts_unavailable_values() {
    assert_eq!(
        None,
        integers::assert_engine_integer(&Value::Bool(false), "Stream size").unwrap()
    );
    assert_eq!(
        None,
        integers::assert_engine_integer(&Value::Null, "Stream size").unwrap()
    );
}

#[test]
fn test_assert_engine_integer_accepts_non_negative_integer() {
    assert_eq!(
        Some(10),
        integers::assert_engine_integer(&Value::Int(10), "Stream size").unwrap()
    );
}

#[test]
fn test_assert_engine_integer_rejects_invalid_values() {
    for case in provider(CLASS, "invalidEngineIntegers") {
        assert_thrown(
            integers::assert_engine_integer(&case.args[0], "Stream size"),
            "OverflowException",
            "Stream size exceeds the maximum integer size supported on this platform",
        );
    }
}

#[test]
fn test_assert_optional_non_negative_size_accepts_null_and_integers() {
    let check = |v: Value| integers::assert_optional_non_negative_size(&v, "Stream size").unwrap();
    assert_eq!(None, check(Value::Null));
    assert_eq!(Some(0), check(Value::Int(0)));
    assert_eq!(Some(10), check(Value::Int(10)));
}

#[test]
fn test_assert_optional_non_negative_size_rejects_invalid_values() {
    for case in provider(CLASS, "invalidNonNegativeIntegers") {
        assert_thrown(
            integers::assert_optional_non_negative_size(&case.args[0], "Stream size"),
            "InvalidArgumentException",
            "Stream size must be a non-negative integer or null",
        );
    }
}

#[test]
fn test_assert_non_negative_integer_rejects_invalid_values() {
    for case in provider(CLASS, "invalidNonNegativeIntegers") {
        assert_thrown(
            integers::assert_non_negative_integer(&case.args[0], "High water mark"),
            "InvalidArgumentException",
            "High water mark must be a non-negative integer",
        );
    }
}

#[test]
fn test_assert_limit_integer_accepts_minus_one_and_non_negative_integers() {
    let check = |n: i64| integers::assert_limit_integer(&Value::Int(n), "Limit").unwrap();
    assert_eq!(-1, check(-1));
    assert_eq!(0, check(0));
    assert_eq!(10, check(10));
}

#[test]
fn test_assert_limit_integer_rejects_invalid_values() {
    for case in provider(CLASS, "invalidLimits") {
        assert_thrown(
            integers::assert_limit_integer(&case.args[0], "Limit"),
            "InvalidArgumentException",
            "Limit must be -1 or a non-negative integer",
        );
    }
}
