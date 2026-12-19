//! Port of Stream.php: a PSR-7 stream over a PHP stream resource.
//!
//! The resource is a php-value [`Resource`]. `getSize()` is its `fstat()`
//! size. php-value has no `fstat()` for a file on a system other than Unix
//! and for another crate's stream that does not answer it: there the size
//! is the end offset, found by seeking, and the position and end-of-file
//! state are put back afterwards.
//!
//! Upstream: guzzlehttp/psr7 src/Stream.php

use std::sync::{Arc, Mutex};

use php_value::stream::{self, Resource};
use php_value::{Key, PhpArray, PhpString, Thrown, Value, error_handler};
use psr_http_message::{Stream as PsrStream, StreamInterface, Whence};

use crate::exception::{self, TIMEOUT_EXCEPTION};
use crate::lock::lock;
use crate::non_serializable_stream_trait::NonSerializableStreamTrait;
use crate::{integers, stream_timeout, utils};

/// What the stream's mode allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Access {
    None,
    Read,
    Write,
    ReadWrite,
}

impl Access {
    /// `isReadableMode()` and `isWritableMode()` of a `fopen()` mode.
    fn of_mode(mode: &[u8]) -> Self {
        let plus = mode.contains(&b'+');
        let readable = mode.starts_with(b"r") || plus;
        let writable = matches!(mode.first(), Some(b'a' | b'w' | b'x' | b'c')) || plus;
        match (readable, writable) {
            (true, true) => Self::ReadWrite,
            (true, false) => Self::Read,
            (false, true) => Self::Write,
            (false, false) => Self::None,
        }
    }

    const fn readable(self) -> bool {
        matches!(self, Self::Read | Self::ReadWrite)
    }

    const fn writable(self) -> bool {
        matches!(self, Self::Write | Self::ReadWrite)
    }
}

struct State {
    stream: Option<Resource>,
    size: Option<i64>,
    seekable: bool,
    access: Access,
    uri: Option<PhpString>,
    custom_metadata: PhpArray,
}

/// `GuzzleHttp\Psr7\Stream`.
pub struct Stream {
    state: Mutex<State>,
}

/// `Stream is detached`.
fn detached() -> Thrown {
    exception::runtime("Stream is detached")
}

impl Stream {
    /// `GuzzleHttp\Psr7\Stream`.
    pub const CLASS: &'static str = "GuzzleHttp\\Psr7\\Stream";

    /// `new Stream($stream, $options)` as a PSR-7 handle: see
    /// [`create`](Self::create).
    #[expect(
        clippy::new_ret_no_self,
        reason = "a stream is used as a PSR-7 handle (psr_http_message::Stream)"
    )]
    pub fn new(stream: &Value, options: &PhpArray) -> Result<PsrStream, Thrown> {
        Ok(Self::create(stream, options)?)
    }

    /// `new Stream($stream, $options)`: `$stream` must be a resource;
    /// the options are `size` (a non-negative int or null) and
    /// `metadata` (an array).
    #[expect(
        clippy::disallowed_types,
        reason = "a PSR-7 stream is a shared handle (psr_http_message::Stream)"
    )]
    pub fn create(stream: &Value, options: &PhpArray) -> Result<Arc<Self>, Thrown> {
        let Value::Resource(resource) = stream else {
            return Err(exception::invalid_argument("Stream must be a resource"));
        };
        let size = integers::assert_optional_non_negative_size(
            options.get(&Key::from("size")).unwrap_or(&Value::Null),
            "Stream size",
        )?;
        let custom_metadata = match options.get(&Key::from("metadata")) {
            Some(Value::Array(metadata)) => metadata.clone(),
            _ => PhpArray::new(),
        };
        let meta = stream::stream_get_meta_data(resource)?;
        let seekable = matches!(meta.get(&Key::from("seekable")), Some(Value::Bool(true)));
        let mode = match meta.get(&Key::from("mode")) {
            Some(Value::String(mode)) => mode.as_bytes().to_vec(),
            _ => Vec::new(),
        };
        let uri = match meta.get(&Key::from("uri")) {
            Some(Value::String(uri)) => Some(uri.clone()),
            _ => None,
        };
        Ok(Arc::new(Self {
            state: Mutex::new(State {
                stream: Some(resource.clone()),
                size,
                seekable,
                access: Access::of_mode(&mode),
                uri,
                custom_metadata,
            }),
        }))
    }

    /// The resource, or "Stream is detached".
    fn resource(&self) -> Result<Resource, Thrown> {
        lock(&self.state).stream.clone().ok_or_else(detached)
    }

    /// The resource, when the stream is attached and readable.
    fn readable_resource(&self) -> Result<Resource, Thrown> {
        let state = lock(&self.state);
        let resource = state.stream.clone().ok_or_else(detached)?;
        let readable = state.access.readable();
        drop(state);
        if !readable {
            return Err(exception::runtime("Cannot read from non-readable stream"));
        }
        Ok(resource)
    }

    /// `eof()`, which throws "Stream is detached" once the stream is
    /// detached (the PSR trait's [`eof`](StreamInterface::eof) gives true
    /// then).
    pub fn try_eof(&self) -> Result<bool, Thrown> {
        stream::feof(&self.resource()?)
    }

    /// `__toString()`, with the exception it can throw (the PSR trait's
    /// [`to_php_string`](StreamInterface::to_php_string) gives an empty
    /// string then).
    pub fn try_to_string(&self) -> Result<PhpString, Thrown> {
        if self.is_seekable() {
            self.seek(0, Whence::Set)?;
        }
        self.get_contents()
    }
}

impl Drop for Stream {
    /// `__destruct()`: closes the resource.
    fn drop(&mut self) {
        let _ = self.close();
    }
}

/// `fstat($stream)['size']`, `None` when `fstat()` fails.
fn fstat_size(resource: &Resource) -> Result<Option<i64>, Thrown> {
    match stream::fstat(resource) {
        Ok(stats) => Ok(stats.and_then(|stats| match stats.get(&Key::from("size")) {
            Some(&Value::Int(size)) => Some(size),
            _ => None,
        })),
        // php-value's answer where it has no fstat().
        Err(e) if e.class == "LogicException" && e.message.as_bytes().starts_with(b"fstat(): ") => {
            Ok(error_handler::collect(|| end_offset(resource)).0)
        }
        Err(e) => Err(e),
    }
}

/// The end offset of the stream; the position and end-of-file state are
/// kept.
fn end_offset(resource: &Resource) -> Option<i64> {
    let position = stream::ftell(resource).ok()??;
    let eof = stream::feof(resource).ok()?;
    if stream::fseek(resource, 0, 2).ok()? != 0 {
        return None;
    }
    let size = stream::ftell(resource).ok()?;
    stream::fseek(resource, position, 0).ok()?;
    if eof {
        // A read at the end sets the end-of-file flag again.
        let _ = stream::fread(resource, 1);
        let _ = stream::take_warnings();
    }
    size
}

/// What `read()` and `write()` make of an exception of `fread()` or
/// `fwrite()`: an `\Exception` is the previous one of a
/// `RuntimeException`, or of a `TimeoutException` when the stream timed
/// out; a `TimeoutException` and an `\Error` pass.
fn failure(e: Thrown, message: &str, timed_out: impl FnOnce() -> bool) -> Thrown {
    if exception::instance_of(&e, TIMEOUT_EXCEPTION) || !exception::is_exception(&e) {
        return e;
    }
    if timed_out() {
        return exception::with_previous(TIMEOUT_EXCEPTION, format!("{message}: timed out"), e);
    }
    exception::with_previous("RuntimeException", message, e)
}

impl NonSerializableStreamTrait for Stream {
    const CLASS: &'static str = Self::CLASS;
}

impl StreamInterface for Stream {
    /// `__toString()`: the whole stream from the start (from the current
    /// position when it cannot seek). PHP lets an exception out of
    /// `__toString()`; the PSR trait returns a string, so a failure gives
    /// what was read: nothing.
    fn to_php_string(&self) -> PhpString {
        self.try_to_string().unwrap_or_default()
    }

    fn close(&self) -> Result<(), Thrown> {
        let resource = lock(&self.state).stream.clone();
        if let Some(resource) = resource {
            if resource.is_open() {
                stream::fclose(&resource)?;
            }
            self.detach();
        }
        Ok(())
    }

    fn detach(&self) -> Option<Resource> {
        let mut state = lock(&self.state);
        let result = state.stream.take();
        if result.is_some() {
            state.size = None;
            state.uri = None;
            state.access = Access::None;
            state.seekable = false;
        }
        drop(state);
        result
    }

    /// A copy holds the same resource.
    fn detach_clone(&self) -> Result<Option<Resource>, Thrown> {
        Ok(lock(&self.state).stream.clone())
    }

    fn get_size(&self) -> Result<Option<i64>, Thrown> {
        let mut state = lock(&self.state);
        if state.size.is_some() {
            return Ok(state.size);
        }
        let Some(resource) = state.stream.clone() else {
            return Ok(None);
        };
        let Some(size) = fstat_size(&resource)? else {
            return Ok(None);
        };
        state.size = integers::assert_engine_integer(&Value::Int(size), "Stream size")?;
        Ok(state.size)
    }

    fn tell(&self) -> Result<i64, Thrown> {
        let resource = self.resource()?;
        let position = stream::ftell(&resource)?
            .ok_or_else(|| exception::runtime("Unable to determine stream position"))?;
        integers::assert_engine_integer(&Value::Int(position), "Stream position")?
            .ok_or_else(|| exception::runtime("Unable to determine stream position"))
    }

    fn eof(&self) -> bool {
        // PHP throws "Stream is detached"; the PSR trait returns a bool, and
        // a detached stream has nothing left to read.
        self.resource()
            .ok()
            .is_none_or(|resource| stream::feof(&resource).unwrap_or(true))
    }

    fn is_seekable(&self) -> bool {
        lock(&self.state).seekable
    }

    fn seek(&self, offset: i64, whence: Whence) -> Result<(), Thrown> {
        let (resource, seekable) = {
            let state = lock(&self.state);
            (state.stream.clone().ok_or_else(detached)?, state.seekable)
        };
        if !seekable {
            return Err(exception::runtime("Stream is not seekable"));
        }
        if stream::fseek(&resource, offset, whence.as_int())? == -1 {
            return Err(exception::runtime(format!(
                "Unable to seek to stream position {offset} with whence {}",
                whence.as_int()
            )));
        }
        Ok(())
    }

    fn is_writable(&self) -> bool {
        lock(&self.state).access.writable()
    }

    fn write(&self, string: &[u8]) -> Result<i64, Thrown> {
        let resource = {
            let mut state = lock(&self.state);
            let resource = state.stream.clone().ok_or_else(detached)?;
            if !state.access.writable() {
                return Err(exception::runtime("Cannot write to a non-writable stream"));
            }
            if string.is_empty() {
                return Ok(0);
            }
            // The size is unknown after a write.
            state.size = None;
            resource
        };
        let timed_out = || stream_timeout::is_resource_write_timed_out(&resource);
        let result = stream::fwrite(&resource, string);
        let _ = stream::take_warnings();
        match result.map_err(|e| failure(e, "Unable to write to stream", timed_out))? {
            None | Some(0) if timed_out() => Err(exception::new(
                TIMEOUT_EXCEPTION,
                "Unable to write to stream: timed out",
            )),
            None => Err(exception::runtime("Unable to write to stream")),
            Some(written) => Ok(written),
        }
    }

    fn is_readable(&self) -> bool {
        lock(&self.state).access.readable()
    }

    fn read(&self, length: i64) -> Result<PhpString, Thrown> {
        let resource = self.readable_resource()?;
        if length < 0 {
            return Err(exception::runtime("Length parameter cannot be negative"));
        }
        if length == 0 {
            return Ok(PhpString::default());
        }
        let timed_out = || stream_timeout::is_resource_read_timed_out(&resource);
        let string = stream::fread(&resource, length);
        let _ = stream::take_warnings();
        match string.map_err(|e| failure(e, "Unable to read from stream", timed_out))? {
            None if timed_out() => Err(exception::new(
                TIMEOUT_EXCEPTION,
                "Unable to read from stream: timed out",
            )),
            None => Err(exception::runtime("Unable to read from stream")),
            Some(string) if string.as_bytes().is_empty() && timed_out() => Err(exception::new(
                TIMEOUT_EXCEPTION,
                "Unable to read from stream: timed out",
            )),
            Some(string) => Ok(string),
        }
    }

    fn get_contents(&self) -> Result<PhpString, Thrown> {
        let resource = self.readable_resource()?;
        utils::try_get_contents(&resource)
    }

    fn get_metadata(&self, key: Option<&[u8]>) -> Value {
        let (resource, custom) = {
            let state = lock(&self.state);
            (state.stream.clone(), state.custom_metadata.clone())
        };
        let Some(resource) = resource else {
            return key.map_or_else(|| Value::Array(PhpArray::new()), |_| Value::Null);
        };
        let meta = stream::stream_get_meta_data(&resource).unwrap_or_default();
        let Some(key) = key else {
            // `$this->customMetadata + stream_get_meta_data($this->stream)`.
            let mut all = custom;
            for (k, v) in meta.iter() {
                if !all.contains_key(k) {
                    all.insert(k.clone(), v.clone());
                }
            }
            return Value::Array(all);
        };
        let key = Key::from(PhpString::from(key));
        // `isset($this->customMetadata[$key])`: set and not null.
        if let Some(value) = custom.get(&key).filter(|v| !matches!(v, Value::Null)) {
            return value.clone();
        }
        meta.get(&key).cloned().unwrap_or(Value::Null)
    }
}
