//! Port of StreamTimeout.php: read and write timeouts, from the
//! `timed_out` stream metadata.
//!
//! php-value streams (memory, temp, data and files) never time out, so
//! their `timed_out` is always false; a [`StreamInterface`] of another
//! implementation may report one.
//!
//! Upstream: guzzlehttp/psr7 src/StreamTimeout.php

use php2rs_compatibility_tools::value::stream::{self, Resource};
use php2rs_compatibility_tools::value::{PhpString, Thrown, Value};
use psr_http_message::StreamInterface;

use crate::exception::{self, TIMEOUT_EXCEPTION};

/// `StreamTimeout::read($stream, $length, $timeoutMessage)`: reads, and
/// turns a failed or empty read on a timed-out stream into a
/// `TimeoutException`.
pub fn read(
    stream: &dyn StreamInterface,
    length: i64,
    timeout_message: &str,
) -> Result<PhpString, Thrown> {
    let buffer = match stream.read(length) {
        Ok(buffer) => buffer,
        Err(e) if exception::instance_of(&e, TIMEOUT_EXCEPTION) => return Err(e),
        Err(e) if exception::instance_of(&e, "RuntimeException") => {
            if is_read_timed_out(stream) {
                return Err(exception::with_previous(
                    TIMEOUT_EXCEPTION,
                    timeout_message,
                    e,
                ));
            }
            return Err(e);
        }
        Err(e) => return Err(e),
    };
    if buffer.as_bytes().is_empty() {
        throw_if_read_timed_out(stream, timeout_message, None)?;
    }
    Ok(buffer)
}

/// `StreamTimeout::throwIfReadTimedOut($stream, $message, $previous)`.
pub fn throw_if_read_timed_out(
    stream: &dyn StreamInterface,
    message: &str,
    previous: Option<Thrown>,
) -> Result<(), Thrown> {
    if !is_read_timed_out(stream) {
        return Ok(());
    }
    Err(previous.map_or_else(
        || exception::new(TIMEOUT_EXCEPTION, message),
        |previous| exception::with_previous(TIMEOUT_EXCEPTION, message, previous),
    ))
}

/// `StreamTimeout::throwIfWriteTimedOut($stream, $previous)`.
pub fn throw_if_write_timed_out(
    stream: &dyn StreamInterface,
    previous: Option<Thrown>,
) -> Result<(), Thrown> {
    if !is_write_timed_out(stream) {
        return Ok(());
    }
    let message = "Unable to write to stream: timed out";
    Err(previous.map_or_else(
        || exception::new(TIMEOUT_EXCEPTION, message),
        |previous| exception::with_previous(TIMEOUT_EXCEPTION, message, previous),
    ))
}

/// `StreamTimeout::isReadTimedOut($stream)`: timed out and not at the
/// end.
pub fn is_read_timed_out(stream: &dyn StreamInterface) -> bool {
    matches!(stream.get_metadata(Some(b"timed_out")), Value::Bool(true)) && !stream.eof()
}

/// `StreamTimeout::isWriteTimedOut($stream)`.
pub fn is_write_timed_out(stream: &dyn StreamInterface) -> bool {
    matches!(stream.get_metadata(Some(b"timed_out")), Value::Bool(true))
}

/// `StreamTimeout::isResourceReadTimedOut($resource)`.
pub fn is_resource_read_timed_out(resource: &Resource) -> bool {
    is_resource_write_timed_out(resource) && matches!(stream::feof(resource), Ok(false))
}

/// `StreamTimeout::isResourceWriteTimedOut($resource)`.
pub fn is_resource_write_timed_out(resource: &Resource) -> bool {
    stream::stream_get_meta_data(resource)
        .is_ok_and(|meta| matches!(meta.get(&"timed_out".into()), Some(Value::Bool(true))))
}
