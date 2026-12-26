//! Port of NonSerializableStreamTrait.php: streams refuse to be
//! serialized or unserialized.
//!
//! PHP's `serialize()` calls `__serialize()` and `unserialize()` calls
//! `__unserialize()` on an object made without its constructor; here they
//! are [`serialize`](NonSerializableStreamTrait::serialize) and
//! [`unserialize`](NonSerializableStreamTrait::unserialize), which throw
//! the same `LogicException`. php-value's `unserialize()` knows only the
//! classes of its table:
//! [`allow_class`](NonSerializableStreamTrait::allow_class) adds a stream
//! class to it.
//!
//! Upstream: guzzlehttp/psr7 src/NonSerializableStreamTrait.php

use std::sync;

use php2rs_compatibility_tools::value::serialize::Classes;
use php2rs_compatibility_tools::value::{PhpArray, Thrown};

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

    /// Declares the class for php-value's `unserialize()`, which then
    /// throws what [`unserialize`](Self::unserialize) throws.
    #[expect(
        clippy::disallowed_types,
        reason = "php-value's class table shares its constructors"
    )]
    fn allow_class(classes: &mut Classes)
    where
        Self: Sized,
    {
        let constructor = |properties| {
            let thrown = Self::unserialize(&properties).err();
            Err(thrown.unwrap_or_else(|| exception::new("LogicException", Self::CLASS)))
        };
        classes.allow_with_try(Self::CLASS, sync::Arc::new(constructor));
    }
}
