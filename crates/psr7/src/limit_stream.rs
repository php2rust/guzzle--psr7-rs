//! Port of LimitStream.php: a decorator that gives a part of a stream, from
//! an offset and up to a limit.
//!
//! Upstream: guzzlehttp/psr7 src/LimitStream.php

use std::sync::{Arc, Mutex};

use php_value::stream::Resource;
use php_value::{PhpString, Thrown, Value};
use psr_http_message::{Stream as PsrStream, StreamInterface, Whence};

use crate::lock::lock;
use crate::non_serializable_stream_trait::NonSerializableStreamTrait;
use crate::stream_decorator_trait::StreamDecoratorTrait;
use crate::{exception, integers};

#[derive(Clone, Copy)]
struct Bounds {
    offset: i64,
    limit: i64,
}

/// `GuzzleHttp\Psr7\LimitStream`.
pub struct LimitStream {
    stream: PsrStream,
    bounds: Mutex<Bounds>,
}

/// A byte count as a PHP int.
fn int(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

impl LimitStream {
    /// `GuzzleHttp\Psr7\LimitStream`.
    pub const CLASS: &'static str = "GuzzleHttp\\Psr7\\LimitStream";

    /// `new LimitStream($stream, $limit, $offset)`: at most `limit` bytes
    /// (-1: no limit) from `offset`, which is sought (or read up to, when
    /// the stream cannot seek) at once.
    #[expect(
        clippy::disallowed_types,
        reason = "a PSR-7 stream is a shared handle (psr_http_message::Stream)"
    )]
    pub fn new(stream: PsrStream, limit: i64, offset: i64) -> Result<Arc<Self>, Thrown> {
        let this = Self {
            stream,
            bounds: Mutex::new(Bounds {
                offset: 0,
                limit: -1,
            }),
        };
        this.set_limit(limit)?;
        this.set_offset(offset)?;
        Ok(Arc::new(this))
    }

    /// `new LimitStream($stream)`: the whole stream.
    #[expect(
        clippy::disallowed_types,
        reason = "a PSR-7 stream is a shared handle (psr_http_message::Stream)"
    )]
    pub fn unlimited(stream: PsrStream) -> Result<Arc<Self>, Thrown> {
        Self::new(stream, -1, 0)
    }

    fn offset(&self) -> i64 {
        lock(&self.bounds).offset
    }

    fn limit(&self) -> i64 {
        lock(&self.bounds).limit
    }

    /// `setOffset($offset)`: moves the decorated stream to `offset`, by
    /// seeking or, when it cannot seek, by reading up to it.
    pub fn set_offset(&self, offset: i64) -> Result<(), Thrown> {
        let offset = integers::assert_non_negative_integer(&Value::Int(offset), "Offset")?;
        let mut current = self.stream.tell()?;
        if current == offset {
            lock(&self.bounds).offset = offset;
            return Ok(());
        }
        if self.stream.is_seekable() {
            self.stream.seek(offset, Whence::Set)?;
            lock(&self.bounds).offset = offset;
            return Ok(());
        }
        if current > offset {
            return Err(exception::runtime(format!(
                "Could not seek to stream offset {offset}"
            )));
        }
        while current < offset {
            if self.stream.eof() {
                lock(&self.bounds).offset = current;
                return Ok(());
            }
            let result = self.stream.read(offset - current)?;
            if result.as_bytes().is_empty() {
                if self.stream.eof() {
                    lock(&self.bounds).offset = current;
                    return Ok(());
                }
                return Err(exception::runtime(format!(
                    "Could not seek to stream offset {offset}"
                )));
            }
            current = integers::add(current, int(result.len()))?;
        }
        lock(&self.bounds).offset = offset;
        Ok(())
    }

    /// `setLimit($limit)`: -1 for no limit.
    pub fn set_limit(&self, limit: i64) -> Result<(), Thrown> {
        lock(&self.bounds).limit = integers::assert_limit_integer(&Value::Int(limit), "Limit")?;
        Ok(())
    }

    /// `eof()`, with what it throws.
    pub fn try_eof(&self) -> Result<bool, Thrown> {
        if self.stream.eof() {
            return Ok(true);
        }
        let limit = self.limit();
        if limit == -1 {
            return Ok(false);
        }
        Ok(self.stream.tell()? >= integers::add(self.offset(), limit)?)
    }

    /// `__toString()`, with what it throws.
    pub fn try_to_string(&self) -> Result<PhpString, Thrown> {
        self.decorated_to_string()
    }
}

impl StreamDecoratorTrait for LimitStream {
    fn stream(&self) -> Result<PsrStream, Thrown> {
        Ok(self.stream.clone())
    }
}

impl NonSerializableStreamTrait for LimitStream {
    const CLASS: &'static str = Self::CLASS;
}

impl StreamInterface for LimitStream {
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

    /// The size of the part: what is left after the offset, at most the
    /// limit.
    fn get_size(&self) -> Result<Option<i64>, Thrown> {
        let Some(length) = self.stream.get_size()? else {
            return Ok(None);
        };
        let Bounds { offset, limit } = *lock(&self.bounds);
        let mut size = length - offset;
        if limit != -1 {
            size = size.min(limit);
        }
        Ok(Some(size.max(0)))
    }

    /// The position in the part.
    fn tell(&self) -> Result<i64, Thrown> {
        Ok(self.stream.tell()? - self.offset())
    }

    /// The end of the decorated stream or of the limit; an `eof()` that
    /// throws ends the stream.
    fn eof(&self) -> bool {
        self.try_eof().unwrap_or(true)
    }

    fn is_seekable(&self) -> bool {
        self.decorated_is_seekable()
    }

    /// Seeks in the part (`SEEK_SET` only), up to its limit.
    fn seek(&self, offset: i64, whence: Whence) -> Result<(), Thrown> {
        if whence != Whence::Set || offset < 0 {
            return Err(exception::runtime(format!(
                "Cannot seek to offset {offset} with whence {}",
                whence.as_int()
            )));
        }
        let Bounds {
            offset: start,
            limit,
        } = *lock(&self.bounds);
        let mut offset = integers::add(start, offset)?;
        if limit != -1 {
            let upper_bound = integers::add(start, limit)?;
            if offset > upper_bound {
                offset = upper_bound;
            }
        }
        self.stream.seek(offset, Whence::Set)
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

    /// Reads at most what is left before the limit.
    fn read(&self, length: i64) -> Result<PhpString, Thrown> {
        if length < 0 {
            return Err(exception::runtime("Length parameter cannot be negative"));
        }
        let Bounds { offset, limit } = *lock(&self.bounds);
        if limit == -1 {
            return self.stream.read(length);
        }
        let remaining = integers::add(offset, limit)? - self.stream.tell()?;
        if remaining > 0 {
            return self.stream.read(remaining.min(length));
        }
        Ok(PhpString::default())
    }

    fn get_contents(&self) -> Result<PhpString, Thrown> {
        self.decorated_get_contents()
    }

    fn get_metadata(&self, key: Option<&[u8]>) -> Value {
        self.decorated_get_metadata(key)
    }
}
