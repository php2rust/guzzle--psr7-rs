//! Port of InflateStream.php: a decorator that inflates zlib (RFC 1950)
//! or gzip (RFC 1952) data.
//!
//! Upstream reads the stream through a `StreamWrapper` resource with PHP's
//! `zlib.inflate` read filter, as a `Stream`. php-value has no stream
//! filters, so [`Inflated`] is that `Stream`: it reads
//! the source in 8192-byte chunks, as PHP reads a user stream, and passes
//! them through zlib (flate2 over zlib-rs) as the filter does, with the
//! window detection of `window => 15 + 32` (the first two bytes tell gzip
//! from zlib). The position, end-of-file, seek, size and write behavior
//! of the PHP stream are kept: a seek moves the source, and the size is
//! the source's size. PHP's notice for corrupt data is not raised; the
//! read fails as it does in PHP.
//!
//! `detach()` gives the resource as a php-value custom stream over the
//! same state ([`InflatedResource`]).
//!
//! Upstream: guzzlehttp/psr7 src/InflateStream.php

#![expect(
    clippy::disallowed_types,
    reason = "a PSR-7 stream is a shared handle (psr_http_message::Stream)"
)]

use std::mem;
use std::sync::{Arc, Mutex, MutexGuard};

use flate2::{Decompress, FlushDecompress, Status};
use php_value::stream::{CustomStream, Resource};
use php_value::{Key, PhpArray, PhpString, Thrown, Value};
use psr_http_message::{Stream as PsrStream, StreamInterface, Whence};

use crate::exception::{self, TIMEOUT_EXCEPTION};
use crate::lock::lock;
use crate::no_seek_stream::NoSeekStream;
use crate::non_serializable_stream_trait::NonSerializableStreamTrait;
use crate::read_failure_capturing_stream::ReadFailureCapturingStream;
use crate::stream_decorator_trait::StreamDecoratorTrait;
use crate::stream_wrapper::{StreamWrapper, stat_of};
use crate::{integers, stream_timeout};

/// The chunk size PHP reads a stream with.
const CHUNK: usize = 8192;
/// The input and output buffer sizes of PHP's zlib filter.
const FILTER_BUFFER: usize = 0x8000;

/// A byte count as a PHP int.
fn int(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// The state of PHP's `zlib.inflate` filter.
#[derive(Default)]
struct Filter {
    /// The inflater, once the first two bytes chose zlib or gzip.
    inflater: Option<Decompress>,
    /// The first byte, while the second is awaited.
    head: Vec<u8>,
    /// The stream ended: further input is ignored.
    finished: bool,
}

/// The filter failed: PHP's `PSFS_ERR_FATAL`.
struct Fatal;

/// Why a fill of the read buffer failed.
enum FillError {
    /// The filter failed, or the wrapper's `stream_read()` gave false.
    Failed,
    /// The wrapper's `stream_read()` threw.
    Thrown(Thrown),
}

impl Filter {
    /// Filters one bucket; `close` is PHP's `PSFS_FLAG_FLUSH_CLOSE`.
    fn filter(&mut self, bucket: &[u8], close: bool, out: &mut Vec<u8>) -> Result<(), Fatal> {
        if self.inflater.is_none() && !self.finished {
            // `15 + 32`: gzip when the data starts with its magic bytes;
            // zlib waits for two bytes to tell.
            self.head.extend_from_slice(bucket);
            if self.head.len() < 2 {
                return Ok(());
            }
            self.inflater = Some(if self.head.starts_with(&[0x1f, 0x8b]) {
                Decompress::new_gzip(15)
            } else {
                Decompress::new(true)
            });
            let head = mem::take(&mut self.head);
            self.filter_input(&head, close, out)?;
        } else {
            self.filter_input(bucket, close, out)?;
        }
        self.flush_close(close, out);
        Ok(())
    }

    /// Feeds the input in pieces of the filter's buffer size.
    fn filter_input(&mut self, input: &[u8], close: bool, out: &mut Vec<u8>) -> Result<(), Fatal> {
        let Some(inflater) = self.inflater.as_mut() else {
            return Ok(());
        };
        let flush = if close {
            FlushDecompress::Finish
        } else {
            FlushDecompress::Sync
        };
        let mut bin = 0;
        let mut buffer = vec![0; FILTER_BUFFER];
        while bin < input.len() && !self.finished {
            let desired = (input.len() - bin).min(FILTER_BUFFER);
            let (before_in, before_out) = (inflater.total_in(), inflater.total_out());
            let status = inflater.decompress(&input[bin..bin + desired], &mut buffer, flush);
            let consumed = usize::try_from(inflater.total_in() - before_in).unwrap_or(desired);
            let produced = usize::try_from(inflater.total_out() - before_out).unwrap_or(0);
            match status {
                Ok(Status::StreamEnd) => self.finished = true,
                Ok(Status::Ok | Status::BufError) => {}
                Err(_) => return Err(Fatal),
            }
            bin += consumed;
            out.extend_from_slice(&buffer[..produced]);
            if consumed == 0 && produced == 0 && !self.finished {
                // zlib consumes some input or gives output while it can.
                break;
            }
        }
        Ok(())
    }

    /// "Spit it out": on close, what the inflater still holds.
    fn flush_close(&mut self, close: bool, out: &mut Vec<u8>) {
        if self.finished || !close {
            return;
        }
        let Some(inflater) = self.inflater.as_mut() else {
            return;
        };
        let mut buffer = vec![0; FILTER_BUFFER];
        loop {
            let before_out = inflater.total_out();
            let status = inflater.decompress(&[], &mut buffer, FlushDecompress::Finish);
            let produced = usize::try_from(inflater.total_out() - before_out).unwrap_or(0);
            out.extend_from_slice(&buffer[..produced]);
            if !matches!(status, Ok(Status::Ok)) || produced == 0 {
                break;
            }
        }
    }
}

#[derive(Default)]
struct InflatedState {
    /// The stream read, while the resource is attached and open.
    source: Option<Arc<ReadFailureCapturingStream>>,
    /// PHP's read buffer: decoded bytes not yet read.
    buffer: Vec<u8>,
    /// PHP's `stream->position`.
    position: i64,
    /// PHP's `stream->eof`.
    eof: bool,
    filter: Filter,
    /// The size `getSize()` found (the source's).
    size: Option<i64>,
}

/// The PHP `Stream` over a `StreamWrapper` resource of the source with the
/// `zlib.inflate` filter.
struct Inflated {
    writable: bool,
    state: Mutex<InflatedState>,
}

/// `Stream is detached`.
fn detached() -> Thrown {
    exception::runtime("Stream is detached")
}

type Attached<'a> = (
    MutexGuard<'a, InflatedState>,
    Arc<ReadFailureCapturingStream>,
);

impl Inflated {
    #[expect(
        clippy::disallowed_types,
        reason = "a PSR-7 stream is a shared handle (psr_http_message::Stream)"
    )]
    fn new(source: Arc<ReadFailureCapturingStream>) -> Result<Arc<Self>, Thrown> {
        // StreamWrapper::getResource(): the mode of the source.
        let writable = source.is_writable();
        if !source.is_readable() && !writable {
            return Err(exception::invalid_argument(
                "The stream must be readable, writable, or both.",
            ));
        }
        Ok(Arc::new(Self {
            writable,
            state: Mutex::new(InflatedState {
                source: Some(source),
                ..InflatedState::default()
            }),
        }))
    }

    /// The state and the source, or "Stream is detached".
    fn attached(&self) -> Result<Attached<'_>, Thrown> {
        let state = lock(&self.state);
        let source = state.source.clone().ok_or_else(detached)?;
        Ok((state, source))
    }

    fn is_attached(&self) -> bool {
        lock(&self.state).source.is_some()
    }

    /// PHP's `php_stream_fill_read_buffer()`: reads chunks of the source
    /// through the filter until `size` bytes are buffered, the source
    /// gives nothing or it ends.
    fn fill(
        state: &mut InflatedState,
        source: &ReadFailureCapturingStream,
        size: usize,
    ) -> Result<(), FillError> {
        while !state.eof && state.buffer.len() < size {
            // The wrapper's stream_read() gives false on a
            // RuntimeException.
            let chunk = source.read(int(CHUNK)).map_err(|e| {
                if exception::instance_of(&e, "RuntimeException") {
                    FillError::Failed
                } else {
                    FillError::Thrown(e)
                }
            })?;
            let mut chunk = chunk.as_bytes();
            if chunk.len() > CHUNK {
                // PHP warns and keeps what it asked for.
                chunk = &chunk[..CHUNK];
            }
            if source.eof() {
                state.eof = true;
            }
            if !chunk.is_empty() || state.eof {
                let mut out = Vec::new();
                let result = state.filter.filter(chunk, state.eof, &mut out);
                state.buffer.extend_from_slice(&out);
                if result.is_err() {
                    state.eof = true;
                    return Err(FillError::Failed);
                }
            }
            if chunk.is_empty() {
                break;
            }
        }
        Ok(())
    }
}

/// The size that the wrapper's `stream_stat()` gives: the source's,
/// unknown on a `RuntimeException`.
fn stat_size(source: &PsrStream) -> Result<Option<i64>, Thrown> {
    match source.get_size() {
        Err(e) if exception::instance_of(&e, "RuntimeException") => Ok(None),
        size => size,
    }
}

impl StreamInterface for Inflated {
    fn to_php_string(&self) -> PhpString {
        if self.is_seekable() && self.seek(0, Whence::Set).is_err() {
            return PhpString::default();
        }
        self.get_contents().unwrap_or_default()
    }

    /// `fclose()`: the wrapper has no `stream_close()`, so the source
    /// stays open.
    fn close(&self) -> Result<(), Thrown> {
        lock(&self.state).source = None;
        Ok(())
    }

    /// The resource of the PHP stream, with what it has buffered.
    fn detach(&self) -> Option<Resource> {
        let state = mem::take(&mut *lock(&self.state));
        state.source.is_some().then(|| {
            Resource::custom(InflatedResource(Self {
                writable: self.writable,
                state: Mutex::new(state),
            }))
        })
    }

    /// `fstat()`: the wrapper's `stream_stat()` gives the source's size.
    fn get_size(&self) -> Result<Option<i64>, Thrown> {
        let Ok((mut state, source)) = self.attached() else {
            return Ok(None);
        };
        if state.size.is_none() {
            state.size = stat_size(&source)?;
        }
        Ok(state.size)
    }

    fn tell(&self) -> Result<i64, Thrown> {
        Ok(self.attached()?.0.position)
    }

    /// `feof()`: no buffered bytes, and a read saw the end.
    fn eof(&self) -> bool {
        let Ok((state, _)) = self.attached() else {
            return true;
        };
        state.buffer.is_empty() && state.eof
    }

    fn is_seekable(&self) -> bool {
        self.is_attached()
    }

    /// `fseek()`: within the buffer when the target is in it; otherwise
    /// the source is sought and the buffer dropped (the filter keeps its
    /// state, as in PHP).
    fn seek(&self, offset: i64, whence: Whence) -> Result<(), Thrown> {
        let (mut state, source) = self.attached()?;
        let buffered = int(state.buffer.len());
        let skip = match whence {
            Whence::Cur if offset > 0 && offset <= buffered => Some(offset),
            Whence::Set if offset > state.position && offset <= state.position + buffered => {
                Some(offset - state.position)
            }
            _ => None,
        };
        if let Some(skip) = skip {
            let skip_bytes = usize::try_from(skip)
                .unwrap_or(usize::MAX)
                .min(state.buffer.len());
            state.buffer.drain(..skip_bytes);
            state.position += skip;
            state.eof = false;
            return Ok(());
        }
        let (target, whence_set) = match whence {
            Whence::Cur => (
                integers::add_signed(state.position, offset).unwrap_or(-1),
                Whence::Set,
            ),
            _ => (offset, whence),
        };
        let result = source.seek(target, whence_set).and_then(|()| source.tell());
        state.buffer.clear();
        let Ok(position) = result else {
            return Err(exception::runtime(format!(
                "Unable to seek to stream position {offset} with whence {}",
                whence.as_int()
            )));
        };
        state.position = position;
        state.eof = false;
        Ok(())
    }

    fn is_writable(&self) -> bool {
        self.writable && self.is_attached()
    }

    /// `fwrite()` through the wrapper's `stream_write()`: unread buffered
    /// bytes are dropped and the source sought to the position first.
    fn write(&self, string: &[u8]) -> Result<i64, Thrown> {
        let (mut state, source) = self.attached()?;
        if !self.writable {
            return Err(exception::runtime("Cannot write to a non-writable stream"));
        }
        if string.is_empty() {
            return Ok(0);
        }
        state.size = None;
        if !state.buffer.is_empty() {
            state.buffer.clear();
            if source.seek(state.position, Whence::Set).is_ok()
                && let Ok(position) = source.tell()
            {
                state.position = position;
            }
        }
        match source.write(string) {
            Ok(written) if written > 0 => {
                state.position += written;
                Ok(written)
            }
            Ok(_) => Ok(0),
            Err(e) if exception::instance_of(&e, "RuntimeException") => {
                Err(exception::runtime("Unable to write to stream"))
            }
            Err(e) => Err(e),
        }
    }

    fn is_readable(&self) -> bool {
        self.is_attached()
    }

    /// `fread()`: the buffered bytes, then one fill of the buffer; a
    /// filter failure with nothing read is "Unable to read from stream".
    fn read(&self, length: i64) -> Result<PhpString, Thrown> {
        let (mut state, source) = self.attached()?;
        if length < 0 {
            return Err(exception::runtime("Length parameter cannot be negative"));
        }
        let length = usize::try_from(length).unwrap_or(usize::MAX);
        let mut data = Vec::new();
        let take = |state: &mut InflatedState, data: &mut Vec<u8>, n: usize| {
            let n = n.min(state.buffer.len());
            data.extend(state.buffer.drain(..n));
        };
        take(&mut state, &mut data, length);
        if data.len() < length {
            let want = length - data.len();
            match Self::fill(&mut state, &source, want) {
                Err(FillError::Thrown(e)) => return Err(e),
                Err(FillError::Failed) if data.is_empty() => {
                    return Err(exception::runtime("Unable to read from stream"));
                }
                Err(FillError::Failed) | Ok(()) => {}
            }
            take(&mut state, &mut data, want);
        }
        state.position += int(data.len());
        drop(state);
        Ok(PhpString::from(data))
    }

    fn get_contents(&self) -> Result<PhpString, Thrown> {
        drop(self.attached()?);
        let mut contents = Vec::new();
        while !self.eof() {
            let chunk = self.read(int(CHUNK))?;
            if chunk.as_bytes().is_empty() {
                break;
            }
            contents.extend_from_slice(chunk.as_bytes());
        }
        Ok(PhpString::from(contents))
    }

    /// `stream_get_meta_data()` of the user-space stream.
    fn get_metadata(&self, key: Option<&[u8]>) -> Value {
        let Ok((state, source)) = self.attached() else {
            return key.map_or_else(|| Value::Array(PhpArray::new()), |_| Value::Null);
        };
        let mut meta = PhpArray::new();
        meta.insert("timed_out", Value::Bool(false));
        meta.insert("blocked", Value::Bool(true));
        meta.insert("eof", Value::Bool(state.eof));
        meta.insert("wrapper_data", StreamWrapper::value(source));
        meta.insert("wrapper_type", Value::from("user-space"));
        meta.insert("stream_type", Value::from("user-space"));
        meta.insert("mode", Value::from(if self.writable { "r+" } else { "r" }));
        meta.insert("unread_bytes", Value::Int(int(state.buffer.len())));
        meta.insert("seekable", Value::Bool(true));
        meta.insert("uri", Value::from("guzzle://stream"));
        drop(state);
        match key {
            None => Value::Array(meta),
            Some(key) => meta
                .get(&Key::from(PhpString::from(key)))
                .cloned()
                .unwrap_or(Value::Null),
        }
    }
}

/// The resource of the PHP stream, once `detach()` gave it away.
struct InflatedResource(Inflated);

/// PHP's `false` for a `RuntimeException`, which `Inflated` makes of a
/// failed stream function.
fn or_false<T>(result: Result<T, Thrown>) -> Result<Option<T>, Thrown> {
    match result {
        Err(e) if exception::instance_of(&e, "RuntimeException") => Ok(None),
        result => result.map(Some),
    }
}

impl CustomStream for InflatedResource {
    fn read(&mut self, length: usize) -> Result<Option<Vec<u8>>, Thrown> {
        let data = or_false(self.0.read(int(length)))?;
        Ok(data.map(|data| data.as_bytes().to_vec()))
    }

    fn write(&mut self, data: &[u8]) -> Result<Option<i64>, Thrown> {
        or_false(self.0.write(data))
    }

    fn eof(&mut self) -> Result<bool, Thrown> {
        Ok(self.0.eof())
    }

    fn tell(&mut self) -> Option<i64> {
        self.0.tell().ok()
    }

    fn seek(&mut self, offset: i64, whence: i64) -> Result<i64, Thrown> {
        let Some(whence) = Whence::from_int(whence) else {
            return Ok(-1);
        };
        Ok(or_false(self.0.seek(offset, whence))?.map_or(-1, |()| 0))
    }

    /// `stream_get_contents()`: a failed read ends it.
    fn contents(&mut self, length: Option<usize>) -> Result<Option<Vec<u8>>, Thrown> {
        let length = length.unwrap_or(usize::MAX);
        let mut contents = Vec::new();
        while contents.len() < length && !self.0.eof() {
            let want = (length - contents.len()).min(CHUNK);
            match self.read(want)? {
                Some(data) if !data.is_empty() => contents.extend(data),
                _ => break,
            }
        }
        Ok(Some(contents))
    }

    fn meta_data(&mut self) -> PhpArray {
        match self.0.get_metadata(None) {
            Value::Array(meta) => meta,
            _ => PhpArray::new(),
        }
    }

    fn flush(&mut self) -> Result<bool, Thrown> {
        Ok(true)
    }

    fn stat(&mut self) -> Result<Option<PhpArray>, Thrown> {
        let mode: &[u8] = if self.0.writable { b"r+" } else { b"r" };
        let size = lock(&self.0.state)
            .source
            .as_ref()
            .map_or(Ok(None), stat_size)?;
        Ok(size.map(|size| stat_of(mode, size)))
    }
}

struct State {
    stream: PsrStream,
    source: Option<PsrStream>,
    capturing_source: Option<Arc<ReadFailureCapturingStream>>,
}

/// `GuzzleHttp\Psr7\InflateStream`.
pub struct InflateStream {
    state: Mutex<State>,
}

impl InflateStream {
    /// `GuzzleHttp\Psr7\InflateStream`.
    pub const CLASS: &'static str = "GuzzleHttp\\Psr7\\InflateStream";

    /// `new InflateStream($stream)`: the inflated stream can seek when
    /// the source can.
    #[expect(
        clippy::disallowed_types,
        reason = "a PSR-7 stream is a shared handle (psr_http_message::Stream)"
    )]
    pub fn new(stream: PsrStream) -> Result<Arc<Self>, Thrown> {
        let capturing_source = ReadFailureCapturingStream::new(stream.clone());
        let inflated: PsrStream = Inflated::new(capturing_source.clone())?;
        let inflated: PsrStream = if stream.is_seekable() {
            inflated
        } else {
            NoSeekStream::new(inflated)
        };
        Ok(Arc::new(Self {
            state: Mutex::new(State {
                stream: inflated,
                source: Some(stream),
                capturing_source: Some(capturing_source),
            }),
        }))
    }

    fn inner(&self) -> PsrStream {
        lock(&self.state).stream.clone()
    }

    /// `__toString()`, with what it throws.
    pub fn try_to_string(&self) -> Result<PhpString, Thrown> {
        self.decorated_to_string()
    }
}

impl StreamDecoratorTrait for InflateStream {
    fn stream(&self) -> Result<PsrStream, Thrown> {
        Ok(self.inner())
    }
}

impl NonSerializableStreamTrait for InflateStream {
    const CLASS: &'static str = Self::CLASS;
}

impl StreamInterface for InflateStream {
    fn to_php_string(&self) -> PhpString {
        self.try_to_string().unwrap_or_default()
    }

    /// Closes the inflated stream and the source, the latter also when the
    /// former throws, whose exception goes first.
    fn close(&self) -> Result<(), Thrown> {
        let (stream, source) = {
            let mut state = lock(&self.state);
            state.capturing_source = None;
            (state.stream.clone(), state.source.take())
        };
        let inflated = stream.close();
        let source = source.map_or(Ok(()), |source| source.close());
        inflated.and(source)
    }

    /// Detaches the inflated stream, leaving the source as it is.
    fn detach(&self) -> Option<Resource> {
        let stream = {
            let mut state = lock(&self.state);
            state.source = None;
            if let Some(capturing_source) = state.capturing_source.take() {
                capturing_source.stop_capturing();
            }
            state.stream.clone()
        };
        stream.detach()
    }

    /// A copy shares the inflated stream, which is detached, and the
    /// capturing source, which stops capturing.
    fn detach_clone(&self) -> Result<Option<Resource>, Thrown> {
        let (stream, capturing_source) = {
            let state = lock(&self.state);
            (state.stream.clone(), state.capturing_source.clone())
        };
        if let Some(capturing_source) = capturing_source {
            capturing_source.stop_capturing();
        }
        Ok(stream.detach())
    }

    fn get_size(&self) -> Result<Option<i64>, Thrown> {
        self.decorated_get_size()
    }

    fn tell(&self) -> Result<i64, Thrown> {
        self.decorated_tell()
    }

    /// The end, unless a source failure is still to be reported.
    fn eof(&self) -> bool {
        let capturing_source = lock(&self.state).capturing_source.clone();
        capturing_source.is_none_or(|c| !c.has_read_failure()) && self.inner().eof()
    }

    fn is_seekable(&self) -> bool {
        self.decorated_is_seekable()
    }

    /// Seeks the inflated stream; a seek to the start starts inflating
    /// again.
    fn seek(&self, offset: i64, whence: Whence) -> Result<(), Thrown> {
        self.inner().seek(offset, whence)?;
        if offset == 0 && whence == Whence::Set {
            let capturing_source = lock(&self.state).capturing_source.clone();
            if let Some(capturing_source) = capturing_source {
                capturing_source.take_read_failure();
                let inflated: PsrStream = Inflated::new(capturing_source)?;
                lock(&self.state).stream = inflated;
            }
        }
        Ok(())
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

    /// Reads inflated bytes. A source failure after decoded bytes is
    /// reported by the next read; a timed-out source gives a
    /// `TimeoutException`.
    fn read(&self, length: i64) -> Result<PhpString, Thrown> {
        let (stream, source, capturing_source) = {
            let state = lock(&self.state);
            (
                state.stream.clone(),
                state.source.clone(),
                state.capturing_source.clone(),
            )
        };
        let (Some(source), Some(capturing_source)) = (source, capturing_source) else {
            return stream.read(length);
        };
        if length <= 0 {
            return stream.read(length);
        }
        let mut failure = capturing_source.take_read_failure();
        if failure.is_none() {
            let data = match stream.read(length) {
                Ok(data) => data,
                Err(e) if exception::instance_of(&e, TIMEOUT_EXCEPTION) => return Err(e),
                Err(e) if exception::instance_of(&e, "RuntimeException") => {
                    if stream_timeout::is_read_timed_out(&*source) {
                        return Err(exception::with_previous(
                            TIMEOUT_EXCEPTION,
                            "Unable to read from stream: timed out",
                            e,
                        ));
                    }
                    return Err(e);
                }
                Err(e) => return Err(e),
            };
            if !data.as_bytes().is_empty() {
                return Ok(data);
            }
            failure = capturing_source.take_read_failure();
        }
        let timed_out = failure
            .as_ref()
            .is_some_and(|f| exception::instance_of(f, TIMEOUT_EXCEPTION));
        if timed_out || stream_timeout::is_read_timed_out(&*source) {
            let message = "Unable to read from stream: timed out";
            return Err(failure.map_or_else(
                || exception::new(TIMEOUT_EXCEPTION, message),
                |f| exception::with_previous(TIMEOUT_EXCEPTION, message, f),
            ));
        }
        if let Some(failure) = failure {
            return Err(exception::with_previous(
                "RuntimeException",
                "Unable to read from stream",
                failure,
            ));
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
