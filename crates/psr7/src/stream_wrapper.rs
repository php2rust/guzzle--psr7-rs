//! Port of StreamWrapper.php: a PSR-7 stream as a PHP stream resource.
//!
//! The class is a php-value user stream wrapper
//! ([`UserWrapper`]), registered as `guzzle` on the thread that asks
//! for a resource; a resource works on every thread. A PSR trait method
//! that cannot throw (`eof()`) gives what upstream makes of its exception:
//! the end.
//!
//! `stream_cast()` detaches a clone of the stream. A PSR-7 stream handle
//! cannot be cloned, so the stream answers for its copy
//! ([`detach_clone`](psr_http_message::StreamInterface::detach_clone));
//! a stream of another crate that does not is a `LogicException`.
//!
//! Upstream: guzzlehttp/psr7 src/StreamWrapper.php

use std::fmt;
use std::sync::OnceLock;

use php2rs_compatibility_tools::value::error_handler::silence;
use php2rs_compatibility_tools::value::stream::{
    Resource, StreamError, fopen_with_context, stream_context_create, stream_context_get_options,
};
use php2rs_compatibility_tools::value::stream_wrapper::{
    Answer, StreamWrapper as UserWrapper, stream_get_wrappers, stream_wrapper_register,
};
use php2rs_compatibility_tools::value::{Key, PhpArray, PhpObject, Thrown, Value};
use psr_http_message::{Stream as PsrStream, Whence};

use crate::{exception, utils};

/// `GuzzleHttp\Psr7\StreamWrapper`: the instance PHP makes for a resource,
/// which `stream_get_meta_data()` gives as `wrapper_data`.
pub struct StreamWrapper {
    stream: PsrStream,
}

impl fmt::Debug for StreamWrapper {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("StreamWrapper")
    }
}

impl PhpObject for StreamWrapper {
    fn class(&self) -> &str {
        Self::CLASS
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }
}

impl StreamWrapper {
    /// `GuzzleHttp\Psr7\StreamWrapper`.
    pub const CLASS: &'static str = "GuzzleHttp\\Psr7\\StreamWrapper";

    /// `StreamWrapper::getResource($stream)`: a resource that reads and
    /// writes the stream. Closing it does not close the stream.
    pub fn get_resource(stream: PsrStream) -> Result<Resource, Thrown> {
        Self::register()?;
        let mode: &[u8] = match (stream.is_readable(), stream.is_writable()) {
            (true, true) => b"r+",
            (true, false) => b"r",
            (false, true) => b"w",
            (false, false) => {
                return Err(exception::invalid_argument(
                    "The stream must be readable, writable, or both.",
                ));
            }
        };
        let context = Self::create_stream_context(stream)?;
        let opened = silence(|| fopen_with_context(b"guzzle://stream", mode, Some(&context)));
        match opened {
            Ok(Some(resource)) => Ok(resource),
            Ok(None) | Err(StreamError::Unsupported(_)) => {
                Err(exception::runtime("Unable to create stream resource"))
            }
            Err(StreamError::Thrown(thrown)) => Err(thrown),
        }
    }

    /// `StreamWrapper::createStreamContext($stream)`: a context to open
    /// `guzzle://stream` with.
    pub fn create_stream_context(stream: PsrStream) -> Result<Resource, Thrown> {
        let mut guzzle = PhpArray::new();
        guzzle.insert("stream", utils::stream_to_value(stream));
        let mut options = PhpArray::new();
        options.insert("guzzle", Value::Array(guzzle));
        stream_context_create(&options)
    }

    /// `StreamWrapper::register()`: registers the wrapper on this thread
    /// if needed.
    pub fn register() -> Result<(), Thrown> {
        if !stream_get_wrappers().iter().any(|name| name == "guzzle") {
            stream_wrapper_register("guzzle", Self::CLASS, |context| {
                Box::new(Instance {
                    context,
                    opened: OnceLock::new(),
                })
            })?;
        }
        Ok(())
    }

    /// `$this->stream`.
    pub fn stream(&self) -> PsrStream {
        self.stream.clone()
    }

    /// The instance for `stream`, as a PHP value.
    pub(crate) fn value(stream: PsrStream) -> Value {
        Value::new_object(Self { stream })
    }
}

/// What `stream_open()` sets.
struct Opened {
    stream: PsrStream,
    mode: Vec<u8>,
    object: Value,
}

/// An instance as php-value drives it.
struct Instance {
    context: Option<Resource>,
    opened: OnceLock<Opened>,
}

impl Instance {
    /// `$this->stream`; PHP never calls a method before `stream_open()`.
    fn stream(&self) -> Result<&PsrStream, Thrown> {
        self.opened.get().map(|o| &o.stream).ok_or_else(|| {
            exception::new(
                "Error",
                "Typed property GuzzleHttp\\Psr7\\StreamWrapper::$stream must not be accessed before initialization",
            )
        })
    }
}

/// `try { ... } catch (\RuntimeException $e) { return $default; }`.
fn caught<T>(result: Result<T, Thrown>, default: T) -> Answer<T> {
    match result {
        Err(e) if exception::instance_of(&e, "RuntimeException") => Ok(default),
        result => Ok(result?),
    }
}

impl UserWrapper for Instance {
    /// Takes the stream from the option `stream` of the context.
    fn stream_open(&self, _path: &[u8], mode: &[u8]) -> Answer<bool> {
        let options = match &self.context {
            Some(context) => stream_context_get_options(context)?,
            None => PhpArray::new(),
        };
        let stream = match options.get(&Key::from("guzzle")) {
            Some(Value::Array(guzzle)) => guzzle
                .get(&Key::from("stream"))
                .and_then(utils::stream_from_value),
            _ => None,
        };
        // PHP opens an instance once.
        Ok(stream.is_some_and(|stream| {
            let opened = Opened {
                object: StreamWrapper::value(stream.clone()),
                mode: mode.to_vec(),
                stream,
            };
            self.opened.set(opened).is_ok()
        }))
    }

    fn stream_read(&self, count: usize) -> Answer<Option<Vec<u8>>> {
        let count = i64::try_from(count).unwrap_or(i64::MAX);
        let read = self.stream()?.read(count);
        caught(read.map(|data| Some(data.as_bytes().to_vec())), None)
    }

    /// `-1`, which PHP takes as a failure, is `None`.
    fn stream_write(&self, data: &[u8]) -> Answer<Option<usize>> {
        let written = self.stream()?.write(data);
        caught(written.map(|n| usize::try_from(n).ok()), None)
    }

    fn stream_flush(&self) -> Answer<bool> {
        Ok(true)
    }

    fn stream_tell(&self) -> Answer<Option<i64>> {
        let position = self.stream()?.tell();
        caught(position.map(Some), None)
    }

    fn stream_eof(&self) -> Answer<bool> {
        Ok(self.stream()?.eof())
    }

    fn stream_seek(&self, offset: i64, whence: i64) -> Answer<bool> {
        let stream = self.stream()?;
        let Some(whence) = Whence::from_int(whence) else {
            return Ok(false);
        };
        let sought = stream.seek(offset, whence);
        caught(sought.map(|()| true), false)
    }

    /// `$resource ?? false` of the clone's `detach()`.
    fn stream_cast(&self, _cast_as: i64) -> Answer<Option<Resource>> {
        caught(self.stream()?.detach_clone(), None)
    }

    fn stream_stat(&self) -> Answer<Option<PhpArray>> {
        let Some(size) = caught(self.stream()?.get_size(), None)? else {
            return Ok(None);
        };
        let mode = self.opened.get().map_or(0, |o| file_mode(&o.mode));
        let mut stat = PhpArray::new();
        stat.insert("mode", Value::Int(mode));
        stat.insert("size", Value::Int(size));
        Ok(Some(stat))
    }

    /// Zeros (php-value gives 0 for the names left out).
    fn url_stat(&self, _path: &[u8]) -> Answer<Option<PhpArray>> {
        Ok(Some(PhpArray::new()))
    }

    fn object(&self) -> Value {
        self.opened.get().map_or(Value::Null, |o| o.object.clone())
    }
}

/// `$modeMap[$mode] ?? 0`: the `mode` of `fstat()`.
const fn file_mode(mode: &[u8]) -> i64 {
    match mode {
        b"r" | b"rb" => 33060,
        b"r+" => 33206,
        b"w" | b"wb" => 33188,
        _ => 0,
    }
}

/// `fstat()` of a resource of this wrapper, by number and by name.
pub(crate) fn stat_of(mode: &[u8], size: i64) -> PhpArray {
    const NAMES: [&str; 13] = [
        "dev", "ino", "mode", "nlink", "uid", "gid", "rdev", "size", "atime", "mtime", "ctime",
        "blksize", "blocks",
    ];
    let value = |name: &str| match name {
        "mode" => Value::Int(file_mode(mode)),
        "size" => Value::Int(size),
        _ => Value::Int(0),
    };
    let mut stat = PhpArray::list(NAMES.map(value));
    for name in NAMES {
        stat.insert(name, value(name));
    }
    stat
}
