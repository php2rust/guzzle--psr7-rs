//! Port of NoSeekStream.php: a decorator that cannot seek.
//!
//! Upstream: guzzlehttp/psr7 src/NoSeekStream.php

#![expect(
    clippy::disallowed_types,
    reason = "a PSR-7 stream is a shared handle (psr_http_message::Stream)"
)]

use std::sync::Arc;

use php_value::stream::Resource;
use php_value::{PhpString, Thrown, Value};
use psr_http_message::{Stream as PsrStream, StreamInterface, Whence};

use crate::exception;
use crate::non_serializable_stream_trait::NonSerializableStreamTrait;
use crate::stream_decorator_trait::StreamDecoratorTrait;

/// `GuzzleHttp\Psr7\NoSeekStream`.
pub struct NoSeekStream {
    stream: PsrStream,
}

impl NoSeekStream {
    /// `GuzzleHttp\Psr7\NoSeekStream`.
    pub const CLASS: &'static str = "GuzzleHttp\\Psr7\\NoSeekStream";

    /// `new NoSeekStream($stream)`.
    pub fn new(stream: PsrStream) -> Arc<Self> {
        Arc::new(Self { stream })
    }

    /// `__toString()`, with what it throws.
    pub fn try_to_string(&self) -> Result<PhpString, Thrown> {
        self.decorated_to_string()
    }
}

impl StreamDecoratorTrait for NoSeekStream {
    fn stream(&self) -> Result<PsrStream, Thrown> {
        Ok(self.stream.clone())
    }
}

impl NonSerializableStreamTrait for NoSeekStream {
    const CLASS: &'static str = Self::CLASS;
}

impl StreamInterface for NoSeekStream {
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
        false
    }

    fn seek(&self, _offset: i64, _whence: Whence) -> Result<(), Thrown> {
        Err(exception::runtime("Cannot seek a NoSeekStream"))
    }

    fn is_writable(&self) -> bool {
        self.decorated_is_writable()
    }

    fn write(&self, string: &[u8]) -> Result<i64, Thrown> {
        self.decorated_write(string)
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
