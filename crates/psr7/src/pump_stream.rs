//! Port of PumpStream.php: a read-only stream that pulls its data from a
//! source callable.
//!
//! The source gets the number of bytes wanted and returns a chunk of any
//! size, or `None` (PHP's `false` or `null`) at the end.
//!
//! Upstream: guzzlehttp/psr7 src/PumpStream.php

use std::sync::{Arc, Mutex};

use php2rs_compatibility_tools::value::stream::Resource;
use php2rs_compatibility_tools::value::{Key, PhpArray, PhpString, Thrown, Value};
use psr_http_message::{Stream as PsrStream, StreamInterface, Whence};

use crate::buffer_stream::BufferStream;
use crate::lock::lock;
use crate::non_serializable_stream_trait::NonSerializableStreamTrait;
use crate::{exception, integers, utils};

/// The source callable: `function (int $length): string|false|null`.
pub type PumpSource = Box<dyn FnMut(i64) -> Result<Option<PhpString>, Thrown> + Send>;

struct State {
    source: Option<PumpSource>,
    tell_pos: i64,
}

/// `GuzzleHttp\Psr7\PumpStream`.
pub struct PumpStream {
    size: Option<i64>,
    metadata: PhpArray,
    state: Mutex<State>,
    buffer: BufferStream,
}

impl PumpStream {
    /// `GuzzleHttp\Psr7\PumpStream`.
    pub const CLASS: &'static str = "GuzzleHttp\\Psr7\\PumpStream";

    /// `new PumpStream($source, $options)` as a PSR-7 handle: see
    /// [`create`](Self::create).
    #[expect(
        clippy::new_ret_no_self,
        reason = "a stream is used as a PSR-7 handle (psr_http_message::Stream)"
    )]
    pub fn new(source: PumpSource, options: &PhpArray) -> Result<PsrStream, Thrown> {
        Ok(Self::create(source, options)?)
    }

    /// `new PumpStream($source, $options)`: the options are `size` (a
    /// non-negative int or null) and `metadata` (an array).
    #[expect(
        clippy::disallowed_types,
        reason = "a PSR-7 stream is a shared handle (psr_http_message::Stream)"
    )]
    pub fn create(source: PumpSource, options: &PhpArray) -> Result<Arc<Self>, Thrown> {
        let size = integers::assert_optional_non_negative_size(
            options.get(&Key::from("size")).unwrap_or(&Value::Null),
            "Stream size",
        )?;
        let metadata = match options.get(&Key::from("metadata")) {
            Some(Value::Array(metadata)) => metadata.clone(),
            _ => PhpArray::new(),
        };
        Ok(Arc::new(Self {
            size,
            metadata,
            state: Mutex::new(State {
                source: Some(source),
                tell_pos: 0,
            }),
            buffer: BufferStream::with_default_hwm(),
        }))
    }

    /// `pump($length)`: calls the source until `length` more bytes are
    /// buffered or the source ends.
    fn pump(&self, state: &mut State, mut length: i64) -> Result<(), Thrown> {
        let Some(source) = state.source.as_mut() else {
            return Ok(());
        };
        loop {
            let Some(data) = source(length)? else {
                state.source = None;
                return Ok(());
            };
            if data.as_bytes().is_empty() {
                return Err(exception::runtime(
                    "PumpStream source returned an empty string",
                ));
            }
            self.buffer.write(data.as_bytes())?;
            length -= i64::try_from(data.len()).unwrap_or(i64::MAX);
            if length <= 0 {
                return Ok(());
            }
        }
    }
}

impl NonSerializableStreamTrait for PumpStream {
    const CLASS: &'static str = Self::CLASS;
}

impl StreamInterface for PumpStream {
    fn to_php_string(&self) -> Result<PhpString, Thrown> {
        utils::copy_to_string(self, -1)
    }

    fn close(&self) -> Result<(), Thrown> {
        self.detach();
        Ok(())
    }

    fn detach(&self) -> Option<Resource> {
        {
            let mut state = lock(&self.state);
            state.tell_pos = 0;
            state.source = None;
        }
        self.buffer.clear();
        None
    }

    /// A copy shares the buffer, which is emptied.
    fn detach_clone(&self) -> Result<Option<Resource>, Thrown> {
        self.buffer.clear();
        Ok(None)
    }

    fn get_size(&self) -> Result<Option<i64>, Thrown> {
        Ok(self.size)
    }

    fn tell(&self) -> Result<i64, Thrown> {
        Ok(lock(&self.state).tell_pos)
    }

    fn eof(&self) -> bool {
        lock(&self.state).source.is_none()
    }

    fn is_seekable(&self) -> bool {
        false
    }

    fn seek(&self, _offset: i64, _whence: Whence) -> Result<(), Thrown> {
        Err(exception::runtime("Cannot seek a PumpStream"))
    }

    fn is_writable(&self) -> bool {
        false
    }

    fn write(&self, _string: &[u8]) -> Result<i64, Thrown> {
        Err(exception::runtime("Cannot write to a PumpStream"))
    }

    fn is_readable(&self) -> bool {
        true
    }

    fn read(&self, length: i64) -> Result<PhpString, Thrown> {
        if length < 0 {
            return Err(exception::runtime("Length parameter cannot be negative"));
        }
        let mut state = lock(&self.state);
        let buffer_length = self.buffer.get_size()?.unwrap_or(0);
        if length > buffer_length {
            self.pump(&mut state, length - buffer_length)?;
        }
        let data = self.buffer.read(length)?;
        state.tell_pos = integers::add(
            state.tell_pos,
            i64::try_from(data.len()).unwrap_or(i64::MAX),
        )?;
        drop(state);
        Ok(data)
    }

    fn get_contents(&self) -> Result<PhpString, Thrown> {
        utils::copy_to_string(self, -1)
    }

    fn get_metadata(&self, key: Option<&[u8]>) -> Value {
        key.map_or_else(
            || Value::Array(self.metadata.clone()),
            |key| {
                self.metadata
                    .get(&Key::from(PhpString::from(key)))
                    .cloned()
                    .unwrap_or(Value::Null)
            },
        )
    }
}
