//! Port of the exceptions guzzlehttp/psr7 throws: its own
//! `MalformedUriException` and `TimeoutException`, and helpers for the SPL
//! exceptions.
//!
//! An exception is a php-value [`Thrown`]: its class name, message and
//! code, with the previous exception chained.
//!
//! Upstream: guzzlehttp/psr7 src/Exception/MalformedUriException.php src/Exception/TimeoutException.php

use php2rs_compatibility_tools::value::{PhpString, Thrown};

/// `GuzzleHttp\Psr7\Exception\MalformedUriException`, an
/// `\InvalidArgumentException`.
pub const MALFORMED_URI_EXCEPTION: &str = "GuzzleHttp\\Psr7\\Exception\\MalformedUriException";

/// `GuzzleHttp\Psr7\Exception\TimeoutException`, a
/// `\RuntimeException`.
pub const TIMEOUT_EXCEPTION: &str = "GuzzleHttp\\Psr7\\Exception\\TimeoutException";

/// The parents of the exception classes this package throws and of PHP's
/// own, which a stream, a callable or an error handler may throw, for
/// `instanceof` checks: each class with its parent class.
pub const PARENTS: [(&str, &str); 24] = [
    (MALFORMED_URI_EXCEPTION, "InvalidArgumentException"),
    (TIMEOUT_EXCEPTION, "RuntimeException"),
    ("InvalidArgumentException", "LogicException"),
    ("BadMethodCallException", "BadFunctionCallException"),
    ("BadFunctionCallException", "LogicException"),
    ("LogicException", "Exception"),
    ("RuntimeException", "Exception"),
    ("OverflowException", "RuntimeException"),
    ("UnexpectedValueException", "RuntimeException"),
    ("OutOfBoundsException", "RuntimeException"),
    ("RangeException", "RuntimeException"),
    ("UnderflowException", "RuntimeException"),
    ("DomainException", "LogicException"),
    ("LengthException", "LogicException"),
    ("OutOfRangeException", "LogicException"),
    ("ErrorException", "Exception"),
    ("JsonException", "Exception"),
    ("TypeError", "Error"),
    ("ArgumentCountError", "TypeError"),
    ("ValueError", "Error"),
    ("ArithmeticError", "Error"),
    ("DivisionByZeroError", "ArithmeticError"),
    ("Exception", ""),
    ("Error", ""),
];

/// `$e instanceof $class`, following [`PARENTS`].
pub fn instance_of(thrown: &Thrown, class: &str) -> bool {
    let class = class.trim_start_matches('\\');
    let mut current = thrown.class.as_str();
    loop {
        if current == class || (class == "Throwable" && !current.is_empty()) {
            return true;
        }
        match PARENTS.iter().find(|(c, _)| *c == current) {
            Some((_, parent)) if !parent.is_empty() => current = parent,
            _ => return false,
        }
    }
}

/// `$e instanceof \Exception`: every class but `\Error` and the ones known
/// to extend it, as a class unknown here is an application's exception.
pub fn is_exception(thrown: &Thrown) -> bool {
    !instance_of(thrown, "Error")
}

/// `new $class($message)`.
pub fn new(class: &str, message: impl Into<PhpString>) -> Thrown {
    Thrown::new(class, message, 0)
}

/// `new \InvalidArgumentException($message)`.
pub fn invalid_argument(message: impl Into<PhpString>) -> Thrown {
    new("InvalidArgumentException", message)
}

/// `new \RuntimeException($message)`.
pub fn runtime(message: impl Into<PhpString>) -> Thrown {
    new("RuntimeException", message)
}

/// `new MalformedUriException($message)`.
pub fn malformed_uri(message: impl Into<PhpString>) -> Thrown {
    new(MALFORMED_URI_EXCEPTION, message)
}

/// `new MalformedUriException($e->getMessage(), 0, $e)`.
pub fn malformed_uri_from(previous: Thrown) -> Thrown {
    let mut e = malformed_uri(previous.message.clone());
    e.previous = Some(Box::new(previous));
    e
}

/// `new $class($message, 0, $previous)`.
pub fn with_previous(class: &str, message: impl Into<PhpString>, previous: Thrown) -> Thrown {
    let mut e = new(class, message);
    e.previous = Some(Box::new(previous));
    e
}

/// Concatenates byte strings, as PHP's `.` operator.
pub fn concat(parts: &[&[u8]]) -> PhpString {
    PhpString::from(parts.concat())
}
