//! Port of BufferStream.php: a read-write buffer with a high water mark.
//!
//! Upstream: guzzlehttp/psr7 src/BufferStream.php

use std::mem;
use std::sync::Mutex;

use php2rs_compatibility_tools::value::stream::Resource;
use php2rs_compatibility_tools::value::{PhpArray, PhpString, Thrown, Value};
use psr_http_message::{StreamInterface, Whence};

use crate::lock::lock;
use crate::non_serializable_stream_trait::NonSerializableStreamTrait;
use crate::{exception, integers};

/// `GuzzleHttp\Psr7\BufferStream`: writes append; reads take from the
/// start. Once the buffer holds the high water mark or more, `write()`
/// returns 0, to tell the writer to wait.
pub struct BufferStream {
    hwm: i64,
    buffer: Mutex<Vec<u8>>,
}

impl BufferStream {
    /// The default high water mark.
    pub const DEFAULT_HWM: i64 = 16384;

    /// `new BufferStream($hwm)`.
    pub fn new(hwm: &Value) -> Result<Self, Thrown> {
        Ok(Self {
            hwm: integers::assert_non_negative_integer(hwm, "High water mark")?,
            buffer: Mutex::new(Vec::new()),
        })
    }

    /// `new BufferStream()`.
    pub const fn with_default_hwm() -> Self {
        Self {
            hwm: Self::DEFAULT_HWM,
            buffer: Mutex::new(Vec::new()),
        }
    }

    /// `$this->buffer = ''`.
    pub(crate) fn clear(&self) {
        lock(&self.buffer).clear();
    }

    /// `strlen($this->buffer)`.
    fn len(&self) -> usize {
        lock(&self.buffer).len()
    }
}

/// A byte count as a PHP int.
fn int(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

impl NonSerializableStreamTrait for BufferStream {
    const CLASS: &'static str = "GuzzleHttp\\Psr7\\BufferStream";
}

impl StreamInterface for BufferStream {
    fn to_php_string(&self) -> Result<PhpString, Thrown> {
        self.get_contents()
    }

    fn close(&self) -> Result<(), Thrown> {
        self.clear();
        Ok(())
    }

    fn detach(&self) -> Option<Resource> {
        self.clear();
        None
    }

    fn detach_clone(&self) -> Result<Option<Resource>, Thrown> {
        Ok(None)
    }

    fn get_size(&self) -> Result<Option<i64>, Thrown> {
        Ok(Some(int(self.len())))
    }

    fn tell(&self) -> Result<i64, Thrown> {
        Err(exception::runtime(
            "Cannot determine the position of a BufferStream",
        ))
    }

    fn eof(&self) -> bool {
        self.len() == 0
    }

    fn is_seekable(&self) -> bool {
        false
    }

    fn seek(&self, _offset: i64, _whence: Whence) -> Result<(), Thrown> {
        Err(exception::runtime("Cannot seek a BufferStream"))
    }

    fn is_writable(&self) -> bool {
        true
    }

    fn write(&self, string: &[u8]) -> Result<i64, Thrown> {
        let len = {
            let mut buffer = lock(&self.buffer);
            buffer.extend_from_slice(string);
            buffer.len()
        };
        if int(len) >= self.hwm {
            return Ok(0);
        }
        Ok(int(string.len()))
    }

    fn is_readable(&self) -> bool {
        true
    }

    fn read(&self, length: i64) -> Result<PhpString, Thrown> {
        if length < 0 {
            return Err(exception::runtime("Length parameter cannot be negative"));
        }
        let mut buffer = lock(&self.buffer);
        let length = usize::try_from(length).unwrap_or(usize::MAX);
        if length >= buffer.len() {
            return Ok(PhpString::from(mem::take(&mut *buffer)));
        }
        let rest = buffer.split_off(length);
        Ok(PhpString::from(mem::replace(&mut *buffer, rest)))
    }

    fn get_contents(&self) -> Result<PhpString, Thrown> {
        Ok(PhpString::from(mem::take(&mut *lock(&self.buffer))))
    }

    fn get_metadata(&self, key: Option<&[u8]>) -> Value {
        match key {
            Some(b"hwm") => Value::Int(self.hwm),
            Some(_) => Value::Null,
            None => Value::Array(PhpArray::new()),
        }
    }
}
