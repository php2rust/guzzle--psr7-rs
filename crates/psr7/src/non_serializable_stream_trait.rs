//! Port of NonSerializableStreamTrait.php: streams refuse to be
//! serialized or unserialized.
//!
//! PHP's `serialize()` calls `__serialize()` and `unserialize()` calls
//! `__unserialize()` on an object made without its constructor; here they
//! are [`serialize`](NonSerializableStreamTrait::serialize) and
//! [`unserialize`](NonSerializableStreamTrait::unserialize), which throw
//! the same `LogicException`.
//!
//! Upstream: guzzlehttp/psr7 src/NonSerializableStreamTrait.php

use php_value::{PhpArray, Thrown};

use crate::exception;

/// `GuzzleHttp\Psr7\NonSerializableStreamTrait`.
pub trait NonSerializableStreamTrait {
    /// `static::class`.
    const CLASS: &'static str;

    /// `__serialize()`: throws `LogicException`.
    fn serialize(&self) -> Result<PhpArray, Thrown> {
        Err(exception::new(
            "LogicException",
            format!("{} should never be serialized", Self::CLASS),
        ))
    }

    /// `__unserialize($data)`: throws `LogicException`.
    fn unserialize(_data: &PhpArray) -> Result<Self, Thrown>
    where
        Self: Sized,
    {
        Err(exception::new(
            "LogicException",
            format!("{} should never be unserialized", Self::CLASS),
        ))
    }
}
