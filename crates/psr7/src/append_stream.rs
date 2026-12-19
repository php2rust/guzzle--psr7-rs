//! Port of AppendStream.php: a read-only stream that reads streams one
//! after the other.
//!
//! Upstream: guzzlehttp/psr7 src/AppendStream.php

use std::mem;
use std::sync::{Arc, Mutex};

use php_value::stream::Resource;
use php_value::{PhpArray, PhpString, Thrown, Value};
use psr_http_message::{Stream as PsrStream, StreamInterface, Whence};

use crate::exception::{self, TIMEOUT_EXCEPTION};
use crate::lock::lock;
use crate::non_serializable_stream_trait::NonSerializableStreamTrait;
use crate::{integers, stream_timeout, utils};

struct State {
    streams: Vec<PsrStream>,
    seekable: bool,
    current: usize,
    pos: i64,
}

impl State {
    /// Back to the state without streams, which the caller still has to
    /// take (`close()` and `detach()`).
    fn reset(&mut self) {
        self.pos = 0;
        self.current = 0;
        self.seekable = true;
    }
}

/// `GuzzleHttp\Psr7\AppendStream`.
pub struct AppendStream {
    state: Mutex<State>,
}

/// A byte count as a PHP int.
fn int(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

impl AppendStream {
    /// `GuzzleHttp\Psr7\AppendStream`.
    pub const CLASS: &'static str = "GuzzleHttp\\Psr7\\AppendStream";

    /// `new AppendStream($streams)`: each stream must be readable.
    #[expect(
        clippy::disallowed_types,
        reason = "a PSR-7 stream is a shared handle (psr_http_message::Stream)"
    )]
    pub fn new(streams: impl IntoIterator<Item = PsrStream>) -> Result<Arc<Self>, Thrown> {
        let this = Self {
            state: Mutex::new(State {
                streams: Vec::new(),
                seekable: true,
                current: 0,
                pos: 0,
            }),
        };
        for stream in streams {
            this.add_stream(stream)?;
        }
        Ok(Arc::new(this))
    }

    /// `addStream($stream)`: appends a readable stream; the append stream
    /// can seek only while all of its streams can.
    pub fn add_stream(&self, stream: PsrStream) -> Result<(), Thrown> {
        if !stream.is_readable() {
            return Err(exception::invalid_argument("Each stream must be readable"));
        }
        let seekable = stream.is_seekable();
        let mut state = lock(&self.state);
        if !seekable {
            state.seekable = false;
        }
        state.streams.push(stream);
        drop(state);
        Ok(())
    }

    /// `__toString()`, with what it throws.
    pub fn try_to_string(&self) -> Result<PhpString, Thrown> {
        self.rewind()?;
        self.get_contents()
    }
}

impl NonSerializableStreamTrait for AppendStream {
    const CLASS: &'static str = Self::CLASS;
}

impl StreamInterface for AppendStream {
    fn to_php_string(&self) -> PhpString {
        self.try_to_string().unwrap_or_default()
    }

    /// Closes each stream. After one that throws, the append stream still
    /// has them all.
    fn close(&self) -> Result<(), Thrown> {
        let streams = {
            let mut state = lock(&self.state);
            state.reset();
            state.streams.clone()
        };
        for stream in &streams {
            stream.close()?;
        }
        lock(&self.state).streams.clear();
        Ok(())
    }

    /// Detaches each stream; gives no resource, as there is no one.
    fn detach(&self) -> Option<Resource> {
        let streams = {
            let mut state = lock(&self.state);
            state.reset();
            mem::take(&mut state.streams)
        };
        for stream in streams {
            stream.detach();
        }
        None
    }

    /// A copy shares the streams, which are detached.
    fn detach_clone(&self) -> Result<Option<Resource>, Thrown> {
        let streams = lock(&self.state).streams.clone();
        for stream in streams {
            stream.detach();
        }
        Ok(None)
    }

    /// The sum of the sizes, unknown when one is.
    fn get_size(&self) -> Result<Option<i64>, Thrown> {
        let streams = lock(&self.state).streams.clone();
        let mut size = 0;
        for stream in streams {
            let Some(s) = stream.get_size()? else {
                return Ok(None);
            };
            size = integers::add(size, s)?;
        }
        Ok(Some(size))
    }

    fn tell(&self) -> Result<i64, Thrown> {
        Ok(lock(&self.state).pos)
    }

    fn eof(&self) -> bool {
        let (current, last) = {
            let state = lock(&self.state);
            if state.streams.is_empty() {
                return true;
            }
            (
                state.streams.get(state.current).cloned(),
                state.current + 1 >= state.streams.len(),
            )
        };
        last && current.is_none_or(|stream| stream.eof())
    }

    fn is_seekable(&self) -> bool {
        lock(&self.state).seekable
    }

    /// Seeks with `SEEK_SET` only: rewinds each stream, then reads up to
    /// the offset.
    fn seek(&self, offset: i64, whence: Whence) -> Result<(), Thrown> {
        let streams = {
            let mut state = lock(&self.state);
            if !state.seekable {
                return Err(exception::runtime("This AppendStream is not seekable"));
            }
            if whence != Whence::Set {
                return Err(exception::runtime(
                    "The AppendStream can only seek with SEEK_SET",
                ));
            }
            if offset < 0 {
                return Err(exception::runtime(
                    "The AppendStream cannot seek to a negative offset",
                ));
            }
            state.pos = 0;
            state.current = 0;
            state.streams.clone()
        };
        for (i, stream) in streams.iter().enumerate() {
            if let Err(e) = stream.rewind() {
                if !exception::instance_of(&e, "Exception") {
                    return Err(e);
                }
                return Err(exception::with_previous(
                    "RuntimeException",
                    format!("Unable to seek stream {i} of the AppendStream"),
                    e,
                ));
            }
        }
        // Reach the position by reading.
        while self.tell()? < offset && !self.eof() {
            let result = self.read((offset - self.tell()?).min(8096))?;
            if result.as_bytes().is_empty() {
                break;
            }
        }
        Ok(())
    }

    fn is_writable(&self) -> bool {
        false
    }

    fn write(&self, _string: &[u8]) -> Result<i64, Thrown> {
        Err(exception::runtime("Cannot write to an AppendStream"))
    }

    fn is_readable(&self) -> bool {
        true
    }

    /// Reads from the streams in turn until `length` bytes are read or
    /// the last one ends. A timeout after some bytes were read gives
    /// those bytes; the next read waits on the same stream again.
    fn read(&self, length: i64) -> Result<PhpString, Thrown> {
        if length < 0 {
            return Err(exception::runtime("Length parameter cannot be negative"));
        }
        let mut state = lock(&self.state);
        if state.streams.is_empty() {
            return Ok(PhpString::default());
        }
        let mut buffer = Vec::new();
        let total = state.streams.len() - 1;
        let mut remaining = length;
        let mut progress_to_next = false;
        while remaining > 0 {
            // Move to the next stream when needed.
            if progress_to_next || state.streams[state.current].eof() {
                progress_to_next = false;
                if state.current == total {
                    break;
                }
                state.current += 1;
            }
            let result = match stream_timeout::read(
                &*state.streams[state.current],
                remaining,
                "Unable to read from stream: timed out",
            ) {
                Ok(result) => result,
                Err(e) if exception::instance_of(&e, TIMEOUT_EXCEPTION) => {
                    if buffer.is_empty() {
                        return Err(e);
                    }
                    break;
                }
                Err(e) => return Err(e),
            };
            if result.as_bytes().is_empty() {
                progress_to_next = true;
                continue;
            }
            buffer.extend_from_slice(result.as_bytes());
            remaining = length - int(buffer.len());
        }
        state.pos = integers::add(state.pos, int(buffer.len()))?;
        drop(state);
        Ok(PhpString::from(buffer))
    }

    fn get_contents(&self) -> Result<PhpString, Thrown> {
        utils::copy_to_string(self, -1)
    }

    fn get_metadata(&self, key: Option<&[u8]>) -> Value {
        key.map_or_else(|| Value::Array(PhpArray::new()), |_| Value::Null)
    }
}
