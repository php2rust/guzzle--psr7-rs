//! Port of LazyOpenStream.php: a file stream that opens the file at its
//! first use.
//!
//! Upstream: guzzlehttp/psr7 src/LazyOpenStream.php

use std::sync::{Arc, Mutex};

use php_value::stream::Resource;
use php_value::{PhpArray, PhpString, Thrown, Value};
use psr_http_message::{Stream as PsrStream, StreamInterface, Whence};

use crate::lock::lock;
use crate::non_serializable_stream_trait::NonSerializableStreamTrait;
use crate::stream_decorator_trait::StreamDecoratorTrait;
use crate::utils;

/// `GuzzleHttp\Psr7\LazyOpenStream`.
pub struct LazyOpenStream {
    filename: Vec<u8>,
    mode: Vec<u8>,
    stream: Mutex<Option<PsrStream>>,
}

impl LazyOpenStream {
    /// `GuzzleHttp\Psr7\LazyOpenStream`.
    pub const CLASS: &'static str = "GuzzleHttp\\Psr7\\LazyOpenStream";

    /// `new LazyOpenStream($filename, $mode)`: nothing is opened yet.
    #[expect(
        clippy::disallowed_types,
        reason = "a PSR-7 stream is a shared handle (psr_http_message::Stream)"
    )]
    pub fn new(filename: &[u8], mode: &[u8]) -> Arc<Self> {
        Arc::new(Self {
            filename: filename.to_vec(),
            mode: mode.to_vec(),
            stream: Mutex::new(None),
        })
    }

    /// `__toString()`, with what it throws.
    pub fn try_to_string(&self) -> Result<PhpString, Thrown> {
        self.decorated_to_string()
    }
}

impl StreamDecoratorTrait for LazyOpenStream {
    /// The stream, opened at the first call.
    fn stream(&self) -> Result<PsrStream, Thrown> {
        let mut stream = lock(&self.stream);
        if let Some(stream) = stream.as_ref() {
            return Ok(stream.clone());
        }
        let created = self.create_stream()?;
        *stream = Some(created.clone());
        drop(stream);
        Ok(created)
    }

    /// `Utils::streamFor(Utils::tryFopen($this->filename, $this->mode))`.
    fn create_stream(&self) -> Result<PsrStream, Thrown> {
        utils::stream_for(
            utils::try_fopen(&self.filename, &self.mode)?.into(),
            &PhpArray::new(),
        )
    }
}

impl NonSerializableStreamTrait for LazyOpenStream {
    const CLASS: &'static str = Self::CLASS;
}

impl StreamInterface for LazyOpenStream {
    fn to_php_string(&self) -> PhpString {
        self.try_to_string().unwrap_or_default()
    }

    fn close(&self) {
        self.decorated_close();
    }

    fn detach(&self) -> Option<Resource> {
        self.decorated_detach()
    }

    fn get_size(&self) -> Option<i64> {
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
