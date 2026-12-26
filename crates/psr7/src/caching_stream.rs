//! Port of CachingStream.php: a decorator that caches what it reads from a
//! stream read in order, so that it can seek back.
//!
//! Upstream: guzzlehttp/psr7 src/CachingStream.php

use std::sync::{Arc, Mutex};

use php2rs_compatibility_tools::value::stream::Resource;
use php2rs_compatibility_tools::value::{PhpArray, PhpString, Thrown, Value};
use psr_http_message::{Stream as PsrStream, StreamInterface, Whence};

use crate::exception::TIMEOUT_EXCEPTION;
use crate::fn_stream::{FnMethods, FnStream};
use crate::lock::lock;
use crate::non_serializable_stream_trait::NonSerializableStreamTrait;
use crate::stream::Stream;
use crate::stream_decorator_trait::StreamDecoratorTrait;
use crate::{exception, integers, stream_timeout, utils};

#[derive(Default, Clone)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the flags of PHP's properties"
)]
struct State {
    /// Bytes to skip on the remote stream, as a write replaced them.
    skip_read_bytes: i64,
    detached: bool,
    closed: bool,
}

/// `GuzzleHttp\Psr7\CachingStream`.
pub struct CachingStream {
    remote_stream: PsrStream,
    stream: PsrStream,
    state: Mutex<State>,
}

/// A byte count as a PHP int.
fn int(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

impl CachingStream {
    /// `GuzzleHttp\Psr7\CachingStream`.
    pub const CLASS: &'static str = "GuzzleHttp\\Psr7\\CachingStream";

    /// `new CachingStream($stream, $target)`: caches `stream` (read from
    /// its current position) in `target`, by default a `php://temp`
    /// stream. A target must be readable, writable and seekable, and keep
    /// every byte written.
    #[expect(
        clippy::disallowed_types,
        reason = "a PSR-7 stream is a shared handle (psr_http_message::Stream)"
    )]
    pub fn new(stream: PsrStream, target: Option<PsrStream>) -> Result<Arc<Self>, Thrown> {
        let target = match target {
            Some(target) => target,
            None => Stream::new(
                &Value::Resource(utils::try_fopen(b"php://temp", b"r+")?),
                &PhpArray::new(),
            )?,
        };
        Ok(Arc::new(Self {
            remote_stream: stream,
            stream: target,
            state: Mutex::new(State::default()),
        }))
    }

    /// `cacheEntireStream()`: reads the remote stream to its end and
    /// gives the position then.
    fn cache_entire_stream(&self) -> Result<i64, Thrown> {
        let target = FnStream::new(FnMethods::new().write(|string| Ok(int(string.len()))));
        utils::copy_to_stream(self, &*target, -1)?;
        self.tell()
    }

    /// `detach()`, with what it throws.
    pub fn try_detach(&self) -> Result<Option<Resource>, Thrown> {
        if lock(&self.state).detached {
            return Ok(None);
        }
        let position = self.tell()?;
        self.cache_entire_stream()?;
        self.stream.seek(position, Whence::Set)?;
        let resource = self.stream.detach();
        lock(&self.state).detached = true;
        Ok(resource)
    }
}

impl StreamDecoratorTrait for CachingStream {
    fn stream(&self) -> Result<PsrStream, Thrown> {
        Ok(self.stream.clone())
    }
}

impl NonSerializableStreamTrait for CachingStream {
    const CLASS: &'static str = Self::CLASS;
}

impl StreamInterface for CachingStream {
    fn to_php_string(&self) -> Result<PhpString, Thrown> {
        self.decorated_to_string()
    }

    /// Closes the remote stream, and the cache unless it was detached;
    /// only the first call does, also when one of them throws. The remote
    /// stream's exception goes before the cache's.
    fn close(&self) -> Result<(), Thrown> {
        let close_cache = {
            let mut state = lock(&self.state);
            if state.closed {
                return Ok(());
            }
            let close_cache = !state.detached;
            state.closed = true;
            state.detached = true;
            close_cache
        };
        let remote = self.remote_stream.close();
        let cache = if close_cache {
            self.stream.close()
        } else {
            Ok(())
        };
        remote.and(cache)
    }

    /// The cache's resource, holding the whole remote stream; the
    /// position is kept.
    fn detach(&self) -> Option<Resource> {
        self.try_detach().ok().flatten()
    }

    /// A copy shares the cache, which is filled and detached, but not
    /// this stream's own state.
    fn detach_clone(&self) -> Result<Option<Resource>, Thrown> {
        let copy = Self {
            remote_stream: self.remote_stream.clone(),
            stream: self.stream.clone(),
            state: Mutex::new(lock(&self.state).clone()),
        };
        copy.try_detach()
    }

    /// The larger of the cache's and the remote stream's sizes; unknown
    /// when the remote's is.
    fn get_size(&self) -> Result<Option<i64>, Thrown> {
        if lock(&self.state).detached {
            return Ok(None);
        }
        let Some(remote_size) = self.remote_stream.get_size()? else {
            return Ok(None);
        };
        let size = self.stream.get_size()?;
        Ok(Some(size.map_or(remote_size, |s| s.max(remote_size))))
    }

    fn tell(&self) -> Result<i64, Thrown> {
        self.decorated_tell()
    }

    fn eof(&self) -> bool {
        self.stream.eof() && self.remote_stream.eof()
    }

    fn is_seekable(&self) -> bool {
        self.decorated_is_seekable()
    }

    /// Seeks in the cache, reading the remote stream up to the target
    /// first.
    fn seek(&self, offset: i64, whence: Whence) -> Result<(), Thrown> {
        let byte = match whence {
            Whence::Set => offset,
            Whence::Cur => integers::add_signed(self.tell()?, offset)?,
            Whence::End => {
                if let Some(size) = self.remote_stream.get_size()? {
                    integers::add_signed(size, offset)?
                } else {
                    // Finding the size reads the remote stream to its end
                    // and moves the cursor: a rejected target puts it back.
                    let position = self.tell()?;
                    let size = self.cache_entire_stream()?;
                    match integers::add_signed(size, offset) {
                        Ok(byte) => byte,
                        Err(e) => {
                            self.stream.seek(position, Whence::Set)?;
                            return Err(e);
                        }
                    }
                }
            }
        };
        let mut diff = byte - self.stream.get_size()?.unwrap_or(0);
        if diff > 0 {
            // Read the remote stream until the byte is cached, or its end.
            while diff > 0 && !self.remote_stream.eof() {
                let previous_size = self.stream.get_size()?;
                let data = self.read(diff)?;
                let current_size = self.stream.get_size()?;
                if data.as_bytes().is_empty() && current_size == previous_size {
                    break;
                }
                diff = byte - current_size.unwrap_or(0);
            }
        } else {
            // A byte already seen: seek in the cache.
            self.stream.seek(byte, Whence::Set)?;
        }
        Ok(())
    }

    fn is_writable(&self) -> bool {
        self.decorated_is_writable()
    }

    /// Writes to the cache; bytes written past what was read from the
    /// remote stream are skipped there, as other stream wrappers replace
    /// them.
    fn write(&self, string: &[u8]) -> Result<i64, Thrown> {
        let overflow =
            integers::add(int(string.len()), self.tell()?)? - self.remote_stream.tell()?;
        if overflow > 0 {
            let mut state = lock(&self.state);
            state.skip_read_bytes = state.skip_read_bytes.max(overflow);
        }
        self.stream.write(string)
    }

    fn is_readable(&self) -> bool {
        self.decorated_is_readable()
    }

    /// Reads from the cache, then from the remote stream, caching what
    /// it gives.
    ///
    /// A timeout after some cached bytes were read returns those bytes, and
    /// the next read waits on the remote stream again.
    fn read(&self, length: i64) -> Result<PhpString, Thrown> {
        if length < 0 {
            return Err(exception::runtime("Length parameter cannot be negative"));
        }
        let data = self.stream.read(length)?;
        let mut data = data.as_bytes().to_vec();
        let remaining = length - int(data.len());
        if remaining != 0 {
            // An empty result for skipped bytes alone would stop callers
            // early.
            let remote_data = loop {
                let skip_read_bytes = lock(&self.state).skip_read_bytes;
                let remote_data = match stream_timeout::read(
                    &*self.remote_stream,
                    integers::add(remaining, skip_read_bytes)?,
                    "Unable to read from stream: timed out",
                ) {
                    Err(e) if !data.is_empty() && exception::instance_of(&e, TIMEOUT_EXCEPTION) => {
                        return Ok(PhpString::from(data));
                    }
                    remote_data => remote_data?,
                };
                let remote_data = remote_data.as_bytes();
                let len = remote_data.len();
                let skip = usize::try_from(skip_read_bytes)
                    .unwrap_or(usize::MAX)
                    .min(len);
                if skip_read_bytes != 0 {
                    lock(&self.state).skip_read_bytes = (skip_read_bytes - int(len)).max(0);
                }
                if !data.is_empty() || skip < len || len == 0 {
                    break remote_data[skip..].to_vec();
                }
            };
            data.extend_from_slice(&remote_data);
            // A short cache write would corrupt later replays.
            if self.stream.write(&remote_data)? != int(remote_data.len()) {
                return Err(exception::runtime(
                    "Unable to cache the entire read from the remote stream",
                ));
            }
        }
        Ok(PhpString::from(data))
    }

    fn get_contents(&self) -> Result<PhpString, Thrown> {
        self.decorated_get_contents()
    }

    fn get_metadata(&self, key: Option<&[u8]>) -> Value {
        self.decorated_get_metadata(key)
    }
}
