//! Port of LazyOpenStream.php: a file stream that opens the file at its
//! first use.
//!
//! Upstream: guzzlehttp/psr7 src/LazyOpenStream.php

#![expect(
    clippy::disallowed_types,
    reason = "a PSR-7 stream is a shared handle (psr_http_message::Stream)"
)]

use std::collections::HashMap;
use std::ptr;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError, Weak};

use php2rs_compatibility_tools::value::stream::Resource;
use php2rs_compatibility_tools::value::{PhpArray, PhpString, Thrown, Value};
use psr_http_message::{Stream as PsrStream, StreamInterface, Whence};

use crate::lock::lock;
use crate::non_serializable_stream_trait::NonSerializableStreamTrait;
use crate::stream_decorator_trait::StreamDecoratorTrait;
use crate::utils;

/// The live [`LazyOpenStream`]s by address, for `$stream instanceof
/// LazyOpenStream` on a stream trait object.
static LAZY_OPEN_STREAMS: LazyLock<Mutex<HashMap<usize, Weak<LazyOpenStream>>>> =
    LazyLock::new(Mutex::default);

#[expect(
    clippy::disallowed_methods,
    reason = "the map holds plain addresses: a panic elsewhere cannot leave it half-updated"
)]
fn registry() -> MutexGuard<'static, HashMap<usize, Weak<LazyOpenStream>>> {
    LAZY_OPEN_STREAMS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// `GuzzleHttp\Psr7\LazyOpenStream`.
pub struct LazyOpenStream {
    filename: Vec<u8>,
    mode: Vec<u8>,
    stream: Mutex<Option<PsrStream>>,
}

impl Drop for LazyOpenStream {
    fn drop(&mut self) {
        let address = ptr::from_ref::<Self>(self).cast::<()>() as usize;
        registry().remove(&address);
    }
}

impl LazyOpenStream {
    /// `GuzzleHttp\Psr7\LazyOpenStream`.
    pub const CLASS: &'static str = "GuzzleHttp\\Psr7\\LazyOpenStream";

    /// `new LazyOpenStream($filename, $mode)`: nothing is opened yet.
    pub fn new(filename: &[u8], mode: &[u8]) -> Arc<Self> {
        let stream = Arc::new(Self {
            filename: filename.to_vec(),
            mode: mode.to_vec(),
            stream: Mutex::new(None),
        });
        registry().insert(
            Arc::as_ptr(&stream).cast::<()>() as usize,
            Arc::downgrade(&stream),
        );
        stream
    }

    /// The [`LazyOpenStream`] behind a stream trait object, `None` for
    /// other streams (`$stream instanceof LazyOpenStream`).
    pub fn downcast(stream: &PsrStream) -> Option<Arc<Self>> {
        let address = Arc::as_ptr(stream).cast::<()>() as usize;
        registry().get(&address).and_then(Weak::upgrade)
    }

    /// The private property `$filename`, which upstream's tests read by
    /// reflection.
    pub fn filename(&self) -> &[u8] {
        &self.filename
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
    /// PHP's `isSeekable()` reads `$this->stream` first, and `__get()`
    /// throws what opening throws; `is_seekable()` cannot, so the stream is
    /// opened here.
    fn to_php_string(&self) -> Result<PhpString, Thrown> {
        self.stream()?;
        self.decorated_to_string()
    }

    fn close(&self) -> Result<(), Thrown> {
        self.decorated_close()
    }

    fn detach(&self) -> Option<Resource> {
        self.decorated_detach()
    }

    /// A copy made before the stream is opened opens its own.
    fn detach_clone(&self) -> Result<Option<Resource>, Thrown> {
        let opened = lock(&self.stream).clone();
        let stream = opened.map_or_else(|| self.create_stream(), Ok)?;
        Ok(stream.detach())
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

    fn write(&self, string: &[u8]) -> Result<i64, Thrown> {
        self.decorated_write(string)
    }

    fn is_readable(&self) -> bool {
        self.decorated_is_readable()
    }

    fn read(&self, length: i64) -> Result<PhpString, Thrown> {
        self.decorated_read(length)
    }

    /// As [`Self::to_php_string()`]: `copyToString()` asks `eof()` first,
    /// which throws in PHP what opening throws.
    fn get_contents(&self) -> Result<PhpString, Thrown> {
        self.stream()?;
        self.decorated_get_contents()
    }

    fn get_metadata(&self, key: Option<&[u8]>) -> Value {
        self.decorated_get_metadata(key)
    }
}
