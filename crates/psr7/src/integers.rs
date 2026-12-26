//! Port of Integers.php: checked integer arithmetic and argument checks
//! for stream sizes and offsets.
//!
//! Upstream: guzzlehttp/psr7 src/Integers.php

use php2rs_compatibility_tools::value::{Thrown, Value};

use crate::exception;

/// `Integers::add($a, $b)`: the sum of two non-negative byte counts.
pub fn add(a: i64, b: i64) -> Result<i64, Thrown> {
    if a < 0 || b < 0 {
        return Err(exception::invalid_argument(
            "Integer operands must be non-negative",
        ));
    }
    a.checked_add(b).ok_or_else(|| {
        exception::new(
            "OverflowException",
            "Stream byte count exceeds the maximum integer size supported on this platform",
        )
    })
}

/// `Integers::addSigned($base, $delta)`: a stream offset moved by a
/// signed delta.
pub fn add_signed(base: i64, delta: i64) -> Result<i64, Thrown> {
    if base < 0 {
        return Err(exception::invalid_argument(
            "Stream offset must be non-negative",
        ));
    }
    match base.checked_add(delta) {
        None => Err(exception::new(
            "OverflowException",
            "Stream offset exceeds the maximum integer size supported on this platform",
        )),
        Some(value) if value < 0 => Err(exception::runtime("Stream offset must be non-negative")),
        Some(value) => Ok(value),
    }
}

/// `Integers::assertEngineInteger($value, $what)`: an integer a PHP
/// function returned, `null` for `false` or `null`.
pub fn assert_engine_integer(value: &Value, what: &str) -> Result<Option<i64>, Thrown> {
    match value {
        Value::Bool(false) | Value::Null => Ok(None),
        Value::Int(i) if *i >= 0 => Ok(Some(*i)),
        _ => Err(exception::new(
            "OverflowException",
            format!("{what} exceeds the maximum integer size supported on this platform"),
        )),
    }
}

/// `Integers::assertOptionalNonNegativeSize($value, $name)`.
pub fn assert_optional_non_negative_size(value: &Value, name: &str) -> Result<Option<i64>, Thrown> {
    match value {
        Value::Null => Ok(None),
        Value::Int(i) if *i >= 0 => Ok(Some(*i)),
        _ => Err(exception::invalid_argument(format!(
            "{name} must be a non-negative integer or null"
        ))),
    }
}

/// `Integers::assertNonNegativeInteger($value, $name)`.
pub fn assert_non_negative_integer(value: &Value, name: &str) -> Result<i64, Thrown> {
    match value {
        Value::Int(i) if *i >= 0 => Ok(*i),
        _ => Err(exception::invalid_argument(format!(
            "{name} must be a non-negative integer"
        ))),
    }
}

/// `Integers::assertLimitInteger($value, $name)`.
pub fn assert_limit_integer(value: &Value, name: &str) -> Result<i64, Thrown> {
    match value {
        Value::Int(i) if *i >= -1 => Ok(*i),
        _ => Err(exception::invalid_argument(format!(
            "{name} must be -1 or a non-negative integer"
        ))),
    }
}
