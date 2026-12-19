//! Port of DroppingStream.php: a decorator that drops what is written once
//! the decorated stream holds a maximum length.
//!
//! Upstream: guzzlehttp/psr7 src/DroppingStream.php

#![expect(
    clippy::disallowed_types,
    reason = "a PSR-7 stream is a shared handle (psr_http_message::Stream)"
)]

use std::sync::Arc;

use php_value::stream::Resource;
use php_value::{PhpString, Thrown, Value};
use psr_http_message::{Stream as PsrStream, StreamInterface, Whence};

use crate::integers;
use crate::non_serializable_stream_trait::NonSerializableStreamTrait;
use crate::stream_decorator_trait::StreamDecoratorTrait;

/// `GuzzleHttp\Psr7\DroppingStream`.
pub struct DroppingStream {
    max_length: i64,
    stream: PsrStream,
}

impl DroppingStream {
    /// `GuzzleHttp\Psr7\DroppingStream`.
    pub const CLASS: &'static str = "GuzzleHttp\\Psr7\\DroppingStream";

    /// `new DroppingStream($stream, $maxLength)`: the maximum length must
    /// be a non-negative integer.
    pub fn new(stream: PsrStream, max_length: i64) -> Result<Arc<Self>, Thrown> {
        Ok(Arc::new(Self {
            max_length: integers::assert_non_negative_integer(
                &Value::Int(max_length),
                "Maximum length",
            )?,
            stream,
        }))
    }

    /// `__toString()`, with what it throws.
    pub fn try_to_string(&self) -> Result<PhpString, Thrown> {
        self.decorated_to_string()
    }
}

impl StreamDecoratorTrait for DroppingStream {
    fn stream(&self) -> Result<PsrStream, Thrown> {
        Ok(self.stream.clone())
    }
}

impl NonSerializableStreamTrait for DroppingStream {
    const CLASS: &'static str = Self::CLASS;
}

impl StreamInterface for DroppingStream {
    fn to_php_string(&self) -> PhpString {
        self.try_to_string().unwrap_or_default()
    }

    fn close(&self) -> Result<(), Thrown> {
        self.decorated_close()
    }

    fn detach(&self) -> Option<Resource> {
        self.decorated_detach()
    }

    fn detach_clone(&self) -> Result<Option<Resource>, Thrown> {
        self.decorated_detach_clone()
    }

    fn get_size(&self) -> Result<Option<i64>, Thrown> {
        self.decorated_get_size()
    }

    fn tell(&self) -> Result<i64, Thrown> {
        self.decorated_tell()
    }

    fn eof(&self) -> bool {
        self.decorated_eof()
    }

    fn is_seekable(&self) -> bool {
        self.decorated_is_seekable()
    }

    fn seek(&self, offset: i64, whence: Whence) -> Result<(), Thrown> {
        self.decorated_seek(offset, whence)
    }

    fn is_writable(&self) -> bool {
        self.decorated_is_writable()
    }

    /// Writes what fits under the maximum length; 0 once the decorated
    /// stream holds it (an unknown size counts as 0, as PHP's `null`).
    fn write(&self, string: &[u8]) -> Result<i64, Thrown> {
        let diff = self
            .max_length
            .saturating_sub(self.stream.get_size()?.unwrap_or(0));
        if diff <= 0 {
            return Ok(0);
        }
        let len = i64::try_from(string.len()).unwrap_or(i64::MAX);
        if len < diff {
            return self.stream.write(string);
        }
        let end = usize::try_from(diff).unwrap_or(usize::MAX);
        self.stream.write(&string[..end])
    }

    fn is_readable(&self) -> bool {
        self.decorated_is_readable()
    }

    fn read(&self, length: i64) -> Result<PhpString, Thrown> {
        self.decorated_read(length)
    }

    fn get_contents(&self) -> Result<PhpString, Thrown> {
        self.decorated_get_contents()
    }

    fn get_metadata(&self, key: Option<&[u8]>) -> Value {
        self.decorated_get_metadata(key)
    }
}
