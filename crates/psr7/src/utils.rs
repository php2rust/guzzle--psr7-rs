//! Port of the parts of Utils.php that the ported classes use:
//! `asciiToLower()`, `asciiToUpper()`, `copyToString()`, `streamFor()`,
//! `tryFopen()` and `tryGetContents()`.
//!
//! `tryFopen()` and `tryGetContents()` collect PHP's warnings with an
//! `ErrorScope`; here they are php-value's stream warnings
//! ([`stream::take_warnings`]).
//!
//! Upstream: guzzlehttp/psr7 src/Utils.php

use php_value::stream::{self, Resource};
use php_value::{PhpArray, PhpString, Thrown, Value};
use psr_http_message::{Stream as PsrStream, StreamInterface};

use crate::diagnostic_value::escape;
use crate::exception::{self, TIMEOUT_EXCEPTION};
use crate::pump_stream::{PumpSource, PumpStream};
use crate::stream::Stream;
use crate::stream_timeout;

/// `Utils::asciiToLower($string)`: ASCII letters only, whatever the
/// locale.
pub fn ascii_to_lower(string: &[u8]) -> Vec<u8> {
    string.to_ascii_lowercase()
}

/// `Utils::asciiToUpper($string)`.
pub fn ascii_to_upper(string: &[u8]) -> Vec<u8> {
    string.to_ascii_uppercase()
}

/// `Utils::copyToString($stream, $maxLen)`: reads to the end, or at most
/// `max_len` bytes (-1: no limit).
pub fn copy_to_string(stream: &dyn StreamInterface, max_len: i64) -> Result<PhpString, Thrown> {
    const TIMEOUT: &str = "Unable to read from stream: timed out";
    let mut buffer = Vec::new();
    if max_len == -1 {
        while !stream.eof() {
            let buf = stream_timeout::read(stream, 1_048_576, TIMEOUT)?;
            if buf.as_bytes().is_empty() {
                break;
            }
            buffer.extend_from_slice(buf.as_bytes());
        }
        return Ok(PhpString::from(buffer));
    }
    let mut len = 0;
    while !stream.eof() && len < max_len {
        let buf = stream_timeout::read(stream, max_len - len, TIMEOUT)?;
        if buf.as_bytes().is_empty() {
            break;
        }
        buffer.extend_from_slice(buf.as_bytes());
        len = i64::try_from(buffer.len()).unwrap_or(i64::MAX);
    }
    Ok(PhpString::from(buffer))
}

/// What `Utils::streamFor()` makes a stream of.
pub enum StreamSource {
    /// A PHP value: a string, a resource or null makes a stream; any
    /// other value is refused, as upstream refuses it.
    Value(Value),
    /// A `StreamInterface`, returned as it is.
    Stream(PsrStream),
    /// An `\Iterator`: a [`PumpStream`] over the values it yields.
    Iterator(Box<dyn Iterator<Item = Result<Value, Thrown>> + Send>),
    /// A callable: a [`PumpStream`] with it as the source.
    Callable(PumpSource),
}

impl From<Value> for StreamSource {
    fn from(value: Value) -> Self {
        Self::Value(value)
    }
}

impl From<&str> for StreamSource {
    fn from(value: &str) -> Self {
        Self::Value(Value::from(value))
    }
}

impl From<&[u8]> for StreamSource {
    fn from(value: &[u8]) -> Self {
        Self::Value(Value::String(PhpString::from(value)))
    }
}

impl From<PhpString> for StreamSource {
    fn from(value: PhpString) -> Self {
        Self::Value(Value::String(value))
    }
}

impl From<Resource> for StreamSource {
    fn from(value: Resource) -> Self {
        Self::Value(Value::Resource(value))
    }
}

impl From<PsrStream> for StreamSource {
    fn from(value: PsrStream) -> Self {
        Self::Stream(value)
    }
}

/// `Utils::streamFor($resource, $options)`: a stream for a string, a
/// resource, a stream, an iterator, a callable or null.
pub fn stream_for(resource: StreamSource, options: &PhpArray) -> Result<PsrStream, Thrown> {
    match resource {
        StreamSource::Value(Value::String(string)) => {
            let stream = try_fopen(b"php://temp", b"r+")?;
            if !string.as_bytes().is_empty() {
                stream::fwrite(&stream, string.as_bytes())?;
                stream::fseek(&stream, 0, 0)?;
            }
            Stream::new(&Value::Resource(stream), options)
        }
        StreamSource::Value(value @ (Value::Bool(_) | Value::Int(_) | Value::Float(_))) => {
            Err(exception::invalid_argument(format!(
                "Cannot create a stream from {}; pass a string, resource, StreamInterface, Stringable, Iterator, callable, or null.",
                value.debug_type()
            )))
        }
        StreamSource::Value(value @ Value::Resource(_)) => Stream::new(&value, options),
        StreamSource::Value(Value::Null) => {
            Stream::new(&Value::Resource(try_fopen(b"php://temp", b"r+")?), options)
        }
        StreamSource::Value(value) => {
            // A Stringable object becomes a string stream.
            if let (Value::Object(_), Some(string)) = (&value, value.to_php_string_or_stringable())
            {
                return stream_for(StreamSource::Value(Value::String(string)), options);
            }
            Err(exception::invalid_argument(format!(
                "Invalid resource type: {}",
                value.debug_type()
            )))
        }
        StreamSource::Stream(stream) => Ok(stream),
        StreamSource::Iterator(mut iterator) => PumpStream::new(
            Box::new(move |_length| {
                for result in iterator.by_ref() {
                    let data = iterator_chunk(&result?)?;
                    if !data.as_bytes().is_empty() {
                        return Ok(Some(data));
                    }
                }
                Ok(None)
            }),
            options,
        ),
        StreamSource::Callable(source) => PumpStream::new(source, options),
    }
}

/// `(string) $result` of a value an iterator body yields.
fn iterator_chunk(result: &Value) -> Result<PhpString, Thrown> {
    if let Value::Float(f) = result
        && !f.is_finite()
    {
        return Err(exception::new(
            "UnexpectedValueException",
            "Iterator must not yield non-finite float values",
        ));
    }
    match result {
        Value::Null | Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::String(_) => {
            Ok(result.to_php_string().unwrap_or_default())
        }
        Value::Object(_) => result.to_php_string_or_stringable().ok_or_else(|| {
            exception::new(
                "UnexpectedValueException",
                "Iterator must yield scalar, null, or stringable values",
            )
        }),
        _ => Err(exception::new(
            "UnexpectedValueException",
            "Iterator must yield scalar, null, or stringable values",
        )),
    }
}

/// `Utils::tryFopen($filename, $mode)`: `fopen()`, with a failure or a
/// warning as a `RuntimeException`.
pub fn try_fopen(filename: &[u8], mode: &[u8]) -> Result<Resource, Thrown> {
    let _ = stream::take_warnings();
    let prefix = || {
        format!(
            "Unable to open {} using mode {}: ",
            escape(filename),
            escape(mode)
        )
    };
    let handle = stream::fopen(filename, mode)
        .map_err(|unsupported| exception::runtime(format!("{}{}", prefix(), unsupported.0)))?;
    let warnings = stream::take_warnings();
    if let Some(error) = warnings.last() {
        return Err(exception::runtime(format!(
            "{}{}",
            prefix(),
            escape(error.as_bytes())
        )));
    }
    handle.ok_or_else(|| exception::runtime(format!("{}fopen() failed", prefix())))
}

/// `Utils::tryGetContents($stream)`: `stream_get_contents()`, with a
/// failure, a timeout or a warning as an exception.
pub fn try_get_contents(stream: &Resource) -> Result<PhpString, Thrown> {
    let _ = stream::take_warnings();
    let contents = match stream::stream_get_contents(stream, None, -1) {
        Ok(contents) => contents,
        Err(e) => {
            let message = String::from_utf8_lossy(e.message.as_bytes()).into_owned();
            return Err(if stream_timeout::is_resource_read_timed_out(stream) {
                exception::with_previous(
                    TIMEOUT_EXCEPTION,
                    "Unable to read stream contents: timed out",
                    e,
                )
            } else {
                exception::with_previous(
                    "RuntimeException",
                    format!("Unable to read stream contents: {message}"),
                    e,
                )
            });
        }
    };
    let warnings = stream::take_warnings();
    let Some(contents) = contents else {
        return Err(if stream_timeout::is_resource_read_timed_out(stream) {
            exception::new(
                TIMEOUT_EXCEPTION,
                "Unable to read stream contents: timed out",
            )
        } else {
            exception::runtime("Unable to read stream contents")
        });
    };
    if stream_timeout::is_resource_read_timed_out(stream) {
        return Err(exception::new(
            TIMEOUT_EXCEPTION,
            "Unable to read stream contents: timed out",
        ));
    }
    if let Some(error) = warnings.last() {
        return Err(exception::runtime(format!(
            "Unable to read stream contents: {}",
            escape(error.as_bytes())
        )));
    }
    Ok(contents)
}
