//! Port of StreamDecoratorTrait.php: a stream that passes its calls on to
//! another stream.
//!
//! A decorator implements [`StreamDecoratorTrait`] (its `stream()` is
//! PHP's `$this->stream`) and, in its `StreamInterface`, calls the
//! `decorated_*` methods for the methods it does not change, as a PHP
//! class takes the trait's methods it does not declare.
//!
//! Upstream: guzzlehttp/psr7 src/StreamDecoratorTrait.php

use php2rs_compatibility_tools::value::stream::Resource;
use php2rs_compatibility_tools::value::{PhpArray, PhpString, Thrown, Value};
use psr_http_message::{Stream as PsrStream, StreamInterface, Whence};

use crate::diagnostic_value::escape;
use crate::{exception, utils};

/// `GuzzleHttp\Psr7\StreamDecoratorTrait`.
pub trait StreamDecoratorTrait {
    /// `$this->stream`: the decorated stream. A decorator that has none
    /// yet gets it from [`create_stream`](Self::create_stream) (PHP's
    /// `__get('stream')`).
    fn stream(&self) -> Result<PsrStream, Thrown>;

    /// `createStream()`: makes the stream of a decorator that has none
    /// yet; throws `BadMethodCallException` unless the decorator
    /// implements it.
    fn create_stream(&self) -> Result<PsrStream, Thrown> {
        Err(exception::new("BadMethodCallException", "Not implemented"))
    }

    /// `__get($name)`: the property `stream`; any other name throws
    /// `UnexpectedValueException`.
    fn get(&self, name: &[u8]) -> Result<PsrStream, Thrown> {
        if name == b"stream" {
            return self.stream();
        }
        Err(exception::new(
            "UnexpectedValueException",
            format!("{} not found on class", escape(name)),
        ))
    }

    /// `__toString()`, with what it throws: the contents from the start
    /// (from the position when the stream cannot seek).
    fn decorated_to_string(&self) -> Result<PhpString, Thrown>
    where
        Self: StreamInterface + Sized,
    {
        if self.is_seekable() {
            self.seek(0, Whence::Set)?;
        }
        self.get_contents()
    }

    /// `getContents()`: `Utils::copyToString($this)`.
    fn decorated_get_contents(&self) -> Result<PhpString, Thrown>
    where
        Self: StreamInterface + Sized,
    {
        utils::copy_to_string(self, -1)
    }

    /// `close()`.
    fn decorated_close(&self) -> Result<(), Thrown> {
        self.stream()?.close()
    }

    /// `getMetadata($key)`.
    fn decorated_get_metadata(&self, key: Option<&[u8]>) -> Value {
        self.stream().map_or_else(
            |_| key.map_or_else(|| Value::Array(PhpArray::new()), |_| Value::Null),
            |stream| stream.get_metadata(key),
        )
    }

    /// `detach()`.
    fn decorated_detach(&self) -> Option<Resource> {
        self.stream().ok()?.detach()
    }

    /// `(clone $this)->detach()`: a copy shares the decorated stream, so
    /// that stream is detached.
    fn decorated_detach_clone(&self) -> Result<Option<Resource>, Thrown> {
        Ok(self.stream()?.detach())
    }

    /// `getSize()`.
    fn decorated_get_size(&self) -> Result<Option<i64>, Thrown> {
        self.stream()?.get_size()
    }

    /// `eof()`.
    fn decorated_eof(&self) -> bool {
        self.stream().map_or(true, |stream| stream.eof())
    }

    /// `tell()`.
    fn decorated_tell(&self) -> Result<i64, Thrown> {
        self.stream()?.tell()
    }

    /// `isReadable()`.
    fn decorated_is_readable(&self) -> bool {
        self.stream().is_ok_and(|stream| stream.is_readable())
    }

    /// `isWritable()`.
    fn decorated_is_writable(&self) -> bool {
        self.stream().is_ok_and(|stream| stream.is_writable())
    }

    /// `isSeekable()`.
    fn decorated_is_seekable(&self) -> bool {
        self.stream().is_ok_and(|stream| stream.is_seekable())
    }

    /// `seek($offset, $whence)`.
    fn decorated_seek(&self, offset: i64, whence: Whence) -> Result<(), Thrown> {
        self.stream()?.seek(offset, whence)
    }

    /// `read($length)`.
    fn decorated_read(&self, length: i64) -> Result<PhpString, Thrown> {
        if length < 0 {
            return Err(exception::runtime("Length parameter cannot be negative"));
        }
        self.stream()?.read(length)
    }

    /// `write($string)`.
    fn decorated_write(&self, string: &[u8]) -> Result<i64, Thrown> {
        self.stream()?.write(string)
    }
}
