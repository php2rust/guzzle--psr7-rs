//! Port of ReadFailureCapturingStream.php: a decorator that keeps a read
//! failure and gives an empty string instead.
//!
//! `InflateStream` reads through it, so that a failure part way through a
//! decoding read does not drop the bytes decoded before it.
//!
//! Upstream: guzzlehttp/psr7 src/ReadFailureCapturingStream.php

use std::sync::{Arc, Mutex};

use php_value::stream::Resource;
use php_value::{PhpString, Thrown, Value};
use psr_http_message::{Stream as PsrStream, StreamInterface, Whence};

use crate::exception;
use crate::lock::lock;
use crate::non_serializable_stream_trait::NonSerializableStreamTrait;
use crate::stream_decorator_trait::StreamDecoratorTrait;

struct State {
    read_failure: Option<Thrown>,
    capturing: bool,
}

/// `GuzzleHttp\Psr7\ReadFailureCapturingStream` (internal).
pub struct ReadFailureCapturingStream {
    stream: PsrStream,
    state: Mutex<State>,
}

impl ReadFailureCapturingStream {
    /// `GuzzleHttp\Psr7\ReadFailureCapturingStream`.
    pub const CLASS: &'static str = "GuzzleHttp\\Psr7\\ReadFailureCapturingStream";

    /// `new ReadFailureCapturingStream($stream)`.
    #[expect(
        clippy::disallowed_types,
        reason = "a PSR-7 stream is a shared handle (psr_http_message::Stream)"
    )]
    pub fn new(stream: PsrStream) -> Arc<Self> {
        Arc::new(Self {
            stream,
            state: Mutex::new(State {
                read_failure: None,
                capturing: true,
            }),
        })
    }

    /// `stopCapturing()`: reads throw again; a kept failure is dropped.
    pub fn stop_capturing(&self) {
        let mut state = lock(&self.state);
        state.capturing = false;
        state.read_failure = None;
    }

    /// `hasReadFailure()`.
    pub fn has_read_failure(&self) -> bool {
        lock(&self.state).read_failure.is_some()
    }

    /// `takeReadFailure()`: the kept failure, which is dropped.
    pub fn take_read_failure(&self) -> Option<Thrown> {
        lock(&self.state).read_failure.take()
    }

    /// `__toString()`, with what it throws.
    pub fn try_to_string(&self) -> Result<PhpString, Thrown> {
        self.decorated_to_string()
    }
}

impl StreamDecoratorTrait for ReadFailureCapturingStream {
    fn stream(&self) -> Result<PsrStream, Thrown> {
        Ok(self.stream.clone())
    }
}

impl NonSerializableStreamTrait for ReadFailureCapturingStream {
    const CLASS: &'static str = Self::CLASS;
}

impl StreamInterface for ReadFailureCapturingStream {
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

    fn write(&self, string: &[u8]) -> Result<i64, Thrown> {
        self.decorated_write(string)
    }

    fn is_readable(&self) -> bool {
        self.decorated_is_readable()
    }

    /// Reads from the stream; while capturing, an `\Exception` it throws
    /// is kept and the read gives an empty string.
    fn read(&self, length: i64) -> Result<PhpString, Thrown> {
        if !lock(&self.state).capturing {
            return self.stream.read(length);
        }
        match self.stream.read(length) {
            Err(e) if exception::is_exception(&e) => {
                lock(&self.state).read_failure = Some(e);
                Ok(PhpString::default())
            }
            result => result,
        }
    }

    fn get_contents(&self) -> Result<PhpString, Thrown> {
        self.decorated_get_contents()
    }

    fn get_metadata(&self, key: Option<&[u8]>) -> Value {
        self.decorated_get_metadata(key)
    }
}
