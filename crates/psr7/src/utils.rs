//! Port of Utils.php: stream, message and URI helpers.
//!
//! `hash()` computes the algorithms of php-value's `hash_init()`; one of
//! PHP's others is an `Error`, and an unknown name PHP's `ValueError`.
//!
//! `modifyRequest()` takes its changes as [`ModifyRequestChanges`], the
//! PHP array of changes: a value is a PHP value, a URI or a body source.
//!
//! Upstream: guzzlehttp/psr7 src/Utils.php

use std::{fmt, vec};

use php2rs_compatibility_tools::hash::{Hasher, Output};
use php2rs_compatibility_tools::value::error_handler::{E_ALL, E_DEPRECATED, E_USER_DEPRECATED};
use php2rs_compatibility_tools::value::iteration::{Generator, PhpIterator};
use php2rs_compatibility_tools::value::object::Closure;
use php2rs_compatibility_tools::value::stream::{self, Resource, StreamError};
use php2rs_compatibility_tools::value::{
    Key, Object, PhpArray, PhpObject, PhpString, Thrown, Value,
};
use psr_http_message::{
    HeaderValue, RequestInterface, Stream as PsrStream, StreamInterface, Uri as PsrUri, Whence,
};
use symfony_deprecation_contracts::trigger_deprecation;

use crate::diagnostic_value::escape;
use crate::error_scope::ErrorScope;
use crate::exception::{self, TIMEOUT_EXCEPTION};
use crate::pump_stream::{PumpSource, PumpStream};
use crate::stream::Stream;
use crate::uri::{self, Uri};
use crate::uri_redactor::{self, redact_user_info_in_filename};
use crate::{integers, stream_timeout};

/// `Utils::asciiToLower($string)`: ASCII letters only, whatever the
/// locale.
pub fn ascii_to_lower(string: &[u8]) -> Vec<u8> {
    string.to_ascii_lowercase()
}

/// `Utils::asciiToUpper($string)`.
pub fn ascii_to_upper(string: &[u8]) -> Vec<u8> {
    string.to_ascii_uppercase()
}

/// `Utils::asciiUcFirst($string)`: the first byte in upper case when it is
/// an ASCII letter.
pub fn ascii_uc_first(string: &[u8]) -> Vec<u8> {
    let mut result = string.to_vec();
    if let Some(first) = result.first_mut() {
        first.make_ascii_uppercase();
    }
    result
}

/// `Utils::caselessContains($haystack, $needle)`: ASCII letters compare
/// case-insensitively.
pub fn caseless_contains(haystack: &[u8], needle: &[u8]) -> bool {
    let (haystack, needle) = (ascii_to_lower(haystack), ascii_to_lower(needle));
    needle.is_empty()
        || haystack
            .windows(needle.len())
            .any(|w| w == needle.as_slice())
}

/// `Utils::caselessEquals($left, $right)`.
pub const fn caseless_equals(left: &[u8], right: &[u8]) -> bool {
    left.eq_ignore_ascii_case(right)
}

/// A key as PHP's `(string) $key`.
fn key_bytes(key: &Key) -> Vec<u8> {
    key.bytes().into_owned()
}

/// `Utils::caselessRemove($keys, $data)`: `data` without the entries
/// whose key is one of `keys`, compared case-insensitively as strings.
pub fn caseless_remove(keys: &PhpArray, data: &PhpArray) -> PhpArray {
    let keys: Vec<Vec<u8>> = keys
        .values()
        .map(|key| ascii_to_lower(&key.to_php_string().unwrap_or_default()))
        .collect();
    let mut result = PhpArray::new();
    for (k, v) in data.iter() {
        if !keys.contains(&ascii_to_lower(&key_bytes(k))) {
            result.insert(k.clone(), v.clone());
        }
    }
    result
}

/// A byte count as a PHP int.
fn int(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// `Utils::copyToStream($source, $dest, $maxLen)`: copies up to `max_len`
/// bytes (-1: to the end) and gives how many were copied. The destination
/// must accept every write: a write of 0 bytes throws.
pub fn copy_to_stream(
    source: &dyn StreamInterface,
    dest: &dyn StreamInterface,
    max_len: i64,
) -> Result<i64, Thrown> {
    const BUFFER_SIZE: i64 = 8192;
    const TIMEOUT: &str = "Unable to read from stream: timed out";
    let mut copied = 0;
    if max_len == -1 {
        while !source.eof() {
            let buf = stream_timeout::read(source, BUFFER_SIZE, TIMEOUT)?;
            if buf.as_bytes().is_empty() {
                break;
            }
            write_all(dest, buf.as_bytes())?;
            copied = integers::add(copied, int(buf.len()))?;
        }
    } else {
        let mut remaining = max_len;
        while remaining > 0 && !source.eof() {
            let buf = stream_timeout::read(source, BUFFER_SIZE.min(remaining), TIMEOUT)?;
            let len = int(buf.len());
            if len == 0 {
                break;
            }
            remaining -= len;
            write_all(dest, buf.as_bytes())?;
            copied = integers::add(copied, len)?;
        }
    }
    Ok(copied)
}

/// `writeAll($dest, $buf)`: writes until every byte is written.
fn write_all(dest: &dyn StreamInterface, buf: &[u8]) -> Result<(), Thrown> {
    let mut written = 0;
    while written < buf.len() {
        let result = match dest.write(&buf[written..]) {
            Ok(result) => result,
            Err(e) if exception::instance_of(&e, TIMEOUT_EXCEPTION) => return Err(e),
            Err(e) if exception::instance_of(&e, "RuntimeException") => {
                if stream_timeout::is_write_timed_out(dest) {
                    return stream_timeout::throw_if_write_timed_out(dest, Some(e));
                }
                return Err(e);
            }
            Err(e) => return Err(e),
        };
        if result <= 0 {
            stream_timeout::throw_if_write_timed_out(dest, None)?;
            return Err(exception::runtime("Unable to write to stream"));
        }
        written += usize::try_from(result).unwrap_or(usize::MAX);
    }
    Ok(())
}

/// `Utils::copyToString($stream, $maxLen)`: reads to the end, or at most
/// `max_len` bytes (-1: no limit).
pub fn copy_to_string(stream: &dyn StreamInterface, max_len: i64) -> Result<PhpString, Thrown> {
    const TIMEOUT: &str = "Unable to read from stream: timed out";
    let mut buffer = Vec::new();
    if max_len == -1 {
        while !stream.eof() {
            let buf = stream_timeout::read(stream, 1_048_576, TIMEOUT)?;
            if buf.as_bytes().is_empty() {
                break;
            }
            buffer.extend_from_slice(buf.as_bytes());
        }
        return Ok(PhpString::from(buffer));
    }
    let mut len = 0;
    while !stream.eof() && len < max_len {
        let buf = stream_timeout::read(stream, max_len - len, TIMEOUT)?;
        if buf.as_bytes().is_empty() {
            break;
        }
        buffer.extend_from_slice(buf.as_bytes());
        len = i64::try_from(buffer.len()).unwrap_or(i64::MAX);
    }
    Ok(PhpString::from(buffer))
}

/// What `Utils::streamFor()` makes a stream of.
pub enum StreamSource {
    /// A PHP value: a string, a resource or null makes a stream; any
    /// other value is refused, as upstream refuses it.
    Value(Value),
    /// A `StreamInterface`, returned as it is.
    Stream(PsrStream),
    /// An `\Iterator`: a [`PumpStream`] over the values it yields.
    Iterator(Box<dyn Iterator<Item = Result<Value, Thrown>> + Send>),
    /// A callable: a [`PumpStream`] with it as the source.
    Callable(PumpSource),
}

impl From<Value> for StreamSource {
    fn from(value: Value) -> Self {
        Self::Value(value)
    }
}

impl From<&str> for StreamSource {
    fn from(value: &str) -> Self {
        Self::Value(Value::from(value))
    }
}

impl From<&[u8]> for StreamSource {
    fn from(value: &[u8]) -> Self {
        Self::Value(Value::String(PhpString::from(value)))
    }
}

impl From<PhpString> for StreamSource {
    fn from(value: PhpString) -> Self {
        Self::Value(Value::String(value))
    }
}

impl From<Resource> for StreamSource {
    fn from(value: Resource) -> Self {
        Self::Value(Value::Resource(value))
    }
}

impl From<PsrStream> for StreamSource {
    fn from(value: PsrStream) -> Self {
        Self::Stream(value)
    }
}

/// A PSR-7 stream as a PHP object value, for the PHP arrays that hold
/// streams (`MultipartStream`'s elements).
pub struct StreamObject {
    stream: PsrStream,
}

impl fmt::Debug for StreamObject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("StreamObject")
    }
}

impl PhpObject for StreamObject {
    fn class(&self) -> &str {
        STREAM_INTERFACE
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }

    fn instance_of(&self, class: &str) -> bool {
        class == STREAM_INTERFACE
    }

    /// `__toString()`. A php-value object cannot throw here: one whose
    /// stream throws has no string, so the conversion is refused rather
    /// than empty. [`call_method`](PhpObject::call_method) gives the
    /// exception.
    fn to_php_string(&self) -> Option<PhpString> {
        self.stream.to_php_string().ok()
    }

    /// Every stream of this package throws (`NonSerializableStreamTrait`).
    fn serialize_exception(&self) -> Option<Thrown> {
        Some(exception::new(
            "LogicException",
            format!("{STREAM_INTERFACE} should never be serialized"),
        ))
    }

    /// Without reading the stream.
    fn is_stringable(&self) -> bool {
        true
    }

    /// `__toString()`, with what it throws.
    fn call_method(&self, name: &str, _arguments: &[Value]) -> Option<Result<Value, Thrown>> {
        name.eq_ignore_ascii_case("__toString")
            .then(|| self.stream.to_php_string().map(Value::String))
    }
}

/// `Psr\Http\Message\StreamInterface`.
const STREAM_INTERFACE: &str = "Psr\\Http\\Message\\StreamInterface";

/// A stream as a PHP object value.
pub fn stream_to_value(stream: PsrStream) -> Value {
    Value::new_object(StreamObject { stream })
}

/// The stream a PHP value holds (`$value instanceof StreamInterface`).
pub fn stream_from_value(value: &Value) -> Option<PsrStream> {
    let Value::Object(object) = value else {
        return None;
    };
    object
        .downcast_ref::<StreamObject>()
        .map(|o| o.stream.clone())
}

/// A callable object as a `PumpStream` source: `$callable($length)`
/// returns a string, or `false` or `null` at the end.
fn callable_source(callable: Object) -> PumpSource {
    Box::new(move |length| {
        let arguments = [Value::Int(length)];
        let result = callable.downcast_ref::<Closure>().map_or_else(
            || {
                let result = callable.call_method("__invoke", &arguments);
                result.unwrap_or_else(|| Err(exception::new("Error", "Value not callable")))
            },
            |closure| closure.call(&arguments),
        );
        match result? {
            Value::Null | Value::Bool(false) => Ok(None),
            Value::String(data) => Ok(Some(data)),
            // PumpStream (strict_types) passes the value to
            // BufferStream::write().
            other => Err(exception::new(
                "TypeError",
                format!(
                    "GuzzleHttp\\Psr7\\BufferStream::write(): Argument #1 ($string) must be of type string, {} given",
                    other.value_name()
                ),
            )),
        }
    })
}

/// `is_callable($object)`: a closure or an object with `__invoke()`.
fn is_callable(object: &Object) -> bool {
    let is_invoke = |name: &String| name.eq_ignore_ascii_case("__invoke");
    object.downcast_ref::<Closure>().is_some() || object.methods().iter().any(is_invoke)
}

/// The values of an `\Iterator` object from its position on, as upstream
/// steps through it: `valid()`, `current()`, `next()`, without `rewind()`.
struct IteratorValues {
    object: Object,
    /// The values of a class that gives them all at once.
    values: Option<vec::IntoIter<(Value, Value)>>,
}

impl IteratorValues {
    fn new(object: Object) -> Result<Self, Thrown> {
        let values = if object.iterator().is_some() {
            None
        } else {
            let values = object.traverse().transpose()?;
            Some(values.unwrap_or_default().into_iter())
        };
        Ok(Self { object, values })
    }

    /// One step of the `\Iterator`, whose object keeps the position.
    fn step(&self) -> Result<Option<Value>, Thrown> {
        // `foreach` refuses a closed generator, whose `valid()` is false.
        let generator = self.object.downcast_ref::<Generator>();
        let mut iterator: Box<dyn PhpIterator> = match generator {
            Some(generator) => Box::new(generator.clone()),
            None => match self.object.iterator().transpose()? {
                Some(iterator) => iterator,
                None => return Ok(None),
            },
        };
        if !iterator.valid()? {
            return Ok(None);
        }
        let current = iterator.current()?;
        iterator.next()?;
        Ok(Some(current))
    }
}

impl Iterator for IteratorValues {
    type Item = Result<Value, Thrown>;

    fn next(&mut self) -> Option<Self::Item> {
        if let Some(values) = &mut self.values {
            return values.next().map(|(_, value)| Ok(value));
        }
        self.step().transpose()
    }
}

/// `Utils::streamFor($resource, $options)`: a stream for a string, a
/// resource, a stream, an iterator, a callable or null.
///
/// A PHP object value is a stream when it holds one
/// ([`stream_to_value`]), an iterator when it is an `\Iterator`, and a
/// callable when it is a `\Closure` or has `__invoke()`.
pub fn stream_for(resource: StreamSource, options: &PhpArray) -> Result<PsrStream, Thrown> {
    if let StreamSource::Value(Value::Object(object)) = &resource {
        if let Some(stream) = object.downcast_ref::<StreamObject>() {
            return Ok(stream.stream.clone());
        }
        if object.instance_of("Iterator") {
            let values = Box::new(IteratorValues::new(object.clone())?);
            return stream_for(StreamSource::Iterator(values), options);
        }
        if !object.is_stringable() && is_callable(object) {
            return PumpStream::new(callable_source(object.clone()), options);
        }
    }
    match resource {
        StreamSource::Value(Value::String(string)) => {
            let stream = try_fopen(b"php://temp", b"r+")?;
            if !string.as_bytes().is_empty() {
                stream::fwrite(&stream, string.as_bytes())?;
                stream::fseek(&stream, 0, 0)?;
            }
            Stream::new(&Value::Resource(stream), options)
        }
        StreamSource::Value(value @ (Value::Bool(_) | Value::Int(_) | Value::Float(_))) => {
            Err(exception::invalid_argument(format!(
                "Cannot create a stream from {}; pass a string, resource, StreamInterface, Stringable, Iterator, callable, or null.",
                value.debug_type()
            )))
        }
        StreamSource::Value(value @ Value::Resource(_)) => Stream::new(&value, options),
        StreamSource::Value(Value::Null) => {
            Stream::new(&Value::Resource(try_fopen(b"php://temp", b"r+")?), options)
        }
        StreamSource::Value(value) => {
            // A Stringable object becomes a string stream.
            if let (Value::Object(_), Some(string)) = (&value, value.to_php_string_or_stringable())
            {
                return stream_for(StreamSource::Value(Value::String(string)), options);
            }
            Err(exception::invalid_argument(format!(
                "Invalid resource type: {}",
                value.debug_type()
            )))
        }
        StreamSource::Stream(stream) => Ok(stream),
        StreamSource::Iterator(mut iterator) => PumpStream::new(
            Box::new(move |_length| {
                for result in iterator.by_ref() {
                    let data = iterator_chunk(&result?)?;
                    if !data.as_bytes().is_empty() {
                        return Ok(Some(data));
                    }
                }
                Ok(None)
            }),
            options,
        ),
        StreamSource::Callable(source) => PumpStream::new(source, options),
    }
}

/// `(string) $result` of a value an iterator body yields.
fn iterator_chunk(result: &Value) -> Result<PhpString, Thrown> {
    if let Value::Float(f) = result
        && !f.is_finite()
    {
        return Err(exception::new(
            "UnexpectedValueException",
            "Iterator must not yield non-finite float values",
        ));
    }
    match result {
        Value::Null | Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::String(_) => {
            Ok(result.to_php_string().unwrap_or_default())
        }
        Value::Object(_) => result.to_php_string_or_stringable().ok_or_else(|| {
            exception::new(
                "UnexpectedValueException",
                "Iterator must yield scalar, null, or stringable values",
            )
        }),
        _ => Err(exception::new(
            "UnexpectedValueException",
            "Iterator must yield scalar, null, or stringable values",
        )),
    }
}

/// `new ErrorScope(\E_ALL & ~\E_DEPRECATED & ~\E_USER_DEPRECATED, false)`:
/// deprecations and silenced errors are no failures.
fn failures() -> ErrorScope {
    ErrorScope::new(E_ALL & !E_DEPRECATED & !E_USER_DEPRECATED, false)
}

/// `Utils::tryFopen($filename, $mode)`: `fopen()`, with a failure or a
/// warning as a `RuntimeException`, whose message hides the user info of
/// the filename.
pub fn try_fopen(filename: &[u8], mode: &[u8]) -> Result<Resource, Thrown> {
    let failed = |reason: &[u8]| {
        exception::concat(&[
            b"Unable to open ",
            escape(&redact_user_info_in_filename(filename, filename)).as_bytes(),
            b" using mode ",
            escape(mode).as_bytes(),
            b": ",
            reason,
        ])
    };
    let scope = failures();
    let opened = scope.run(|| stream::fopen_with_context(filename, mode, None))?;
    // The errors are the scope's; php-value also lists them.
    let _ = stream::take_warnings();
    let handle = opened.map_err(|error| match error {
        StreamError::Unsupported(unsupported) => {
            exception::runtime(failed(unsupported.0.as_bytes()))
        }
        StreamError::Thrown(e) => {
            let error = redact_user_info_in_filename(e.message.as_bytes(), filename);
            exception::with_previous("RuntimeException", failed(&error), e)
        }
    })?;
    if let Some(error) = scope.get_error() {
        return Err(exception::runtime(failed(
            escape(&redact_user_info_in_filename(error.as_bytes(), filename)).as_bytes(),
        )));
    }
    handle.ok_or_else(|| exception::runtime(failed(b"fopen() failed")))
}

/// `Utils::tryGetContents($stream)`: `stream_get_contents()`, with a
/// failure, a timeout or a warning as an exception.
pub fn try_get_contents(stream: &Resource) -> Result<PhpString, Thrown> {
    const TIMED_OUT: &str = "Unable to read stream contents: timed out";
    let scope = failures();
    let result = scope.run(|| {
        let timed_out = || stream_timeout::is_resource_read_timed_out(stream);
        match stream::stream_get_contents(stream, None, -1) {
            Ok(_) if timed_out() => Err(exception::new(TIMEOUT_EXCEPTION, TIMED_OUT)),
            Ok(Some(contents)) => Ok(contents),
            Ok(None) => Err(exception::runtime("Unable to read stream contents")),
            Err(e) if exception::instance_of(&e, TIMEOUT_EXCEPTION) => Err(e),
            Err(e) if timed_out() => Err(exception::with_previous(TIMEOUT_EXCEPTION, TIMED_OUT, e)),
            Err(e) => Err(exception::with_previous(
                "RuntimeException",
                exception::concat(&[b"Unable to read stream contents: ", e.message.as_bytes()]),
                e,
            )),
        }
    })?;
    // The errors are the scope's; php-value also lists them.
    let _ = stream::take_warnings();
    let contents = result?;
    scope.get_error().map_or(Ok(contents), |error| {
        Err(exception::runtime(format!(
            "Unable to read stream contents: {}",
            escape(error.as_bytes())
        )))
    })
}

/// `Utils::hash($stream, $algo, $rawOutput)`: the hash of the whole
/// stream, in lower-case hex or raw; the position is put back.
pub fn hash(
    stream: &dyn StreamInterface,
    algo: &[u8],
    raw_output: bool,
) -> Result<PhpString, Thrown> {
    let pos = stream.tell()?;
    if pos > 0 {
        stream.rewind()?;
    }
    let mut ctx = Hasher::new(algo)?;
    while !stream.eof() {
        let buf = stream_timeout::read(
            stream,
            1_048_576,
            "Unable to calculate stream hash: timed out",
        )?;
        if buf.as_bytes().is_empty() {
            break;
        }
        ctx.update(buf.as_bytes());
    }
    let digest = ctx.finalize(if raw_output {
        Output::Binary
    } else {
        Output::Hex
    });
    stream.seek(pos, Whence::Set)?;
    Ok(digest)
}

/// `Utils::readLine($stream, $maxLength)`: reads up to a line feed (kept),
/// or `max_length - 1` bytes, or the end.
pub fn read_line(
    stream: &dyn StreamInterface,
    max_length: Option<i64>,
) -> Result<PhpString, Thrown> {
    let mut buffer = Vec::new();
    let mut size: i64 = 0;
    while !stream.eof() {
        let byte = stream_timeout::read(stream, 1, "Unable to read line from stream: timed out")?;
        if byte.as_bytes().is_empty() {
            return Ok(PhpString::from(buffer));
        }
        buffer.extend_from_slice(byte.as_bytes());
        size += 1;
        // Stop at a line feed or at the maximum length - 1.
        if byte.as_bytes() == b"\n" || max_length.is_some_and(|max| size == max - 1) {
            break;
        }
    }
    Ok(PhpString::from(buffer))
}

/// `Utils::redactUserInfo($uri)`, deprecated: see
/// [`uri_redactor::redact_user_info`].
pub fn redact_user_info(uri: &PsrUri) -> Result<PsrUri, Thrown> {
    deprecate("redactUserInfo");
    uri_redactor::redact_user_info(uri)
}

/// `Utils::redactUserInfoInString($subject, $uri)`, deprecated: see
/// [`uri_redactor::redact_user_info_in_string`].
pub fn redact_user_info_in_string(subject: &[u8], uri: &[u8]) -> Vec<u8> {
    deprecate("redactUserInfoInString");
    uri_redactor::redact_user_info_in_string(subject, uri)
}

/// `Utils::redactUriForMessage($uri)`, deprecated: see
/// [`uri_redactor::redact_uri_for_message`].
pub fn redact_uri_for_message(uri: &PsrUri) -> String {
    deprecate("redactUriForMessage");
    uri_redactor::redact_uri_for_message(uri)
}

/// `Utils::redactUriStringForMessage($uri)`, deprecated: see
/// [`uri_redactor::redact_uri_string_for_message`].
pub fn redact_uri_string_for_message(uri: &[u8]) -> String {
    deprecate("redactUriStringForMessage");
    uri_redactor::redact_uri_string_for_message(uri)
}

/// The deprecation of a `Utils::redact*()` method, which moved to
/// `UriRedactor`.
fn deprecate(method: &str) {
    trigger_deprecation(
        b"guzzlehttp/psr7",
        b"3.4",
        format!(
            "GuzzleHttp\\Psr7\\Utils::{method}() is deprecated and will be removed in 4.0. Use GuzzleHttp\\Psr7\\UriRedactor::{method}() instead."
        )
        .as_bytes(),
    );
}

/// What `Utils::uriFor()` takes: a URI, or a value (a string is parsed,
/// anything else is refused).
pub enum UriForArg {
    /// A `UriInterface`, returned as it is.
    Uri(PsrUri),
    /// Any other PHP value.
    Value(Value),
}

impl From<PsrUri> for UriForArg {
    fn from(uri: PsrUri) -> Self {
        Self::Uri(uri)
    }
}

impl From<Value> for UriForArg {
    fn from(value: Value) -> Self {
        Self::Value(value)
    }
}

impl From<&str> for UriForArg {
    fn from(value: &str) -> Self {
        Self::Value(Value::from(value))
    }
}

/// `Utils::uriFor($uri)`: a URI for a string or a URI.
pub fn uri_for(uri: impl Into<UriForArg>) -> Result<PsrUri, Thrown> {
    match uri.into() {
        UriForArg::Uri(uri) => Ok(uri),
        UriForArg::Value(Value::String(uri)) => Uri::new(uri.as_bytes()),
        UriForArg::Value(_) => Err(exception::invalid_argument(
            "URI must be a string or UriInterface",
        )),
    }
}

/// A value of the changes of `Utils::modifyRequest()`.
pub enum Change {
    /// A PHP value: a string, an array of headers, `null`, ...
    Value(Value),
    /// A `UriInterface`.
    Uri(PsrUri),
    /// A body that is no PHP value: a stream, a callable or an iterator.
    Body(StreamSource),
}

impl Change {
    /// `get_debug_type($value)`.
    fn debug_type(&self) -> String {
        match self {
            Self::Value(value) | Self::Body(StreamSource::Value(value)) => value.debug_type(),
            Self::Uri(uri) => uri::class_of(uri)
                .unwrap_or("Psr\\Http\\Message\\UriInterface")
                .to_owned(),
            Self::Body(StreamSource::Stream(_)) => "Psr\\Http\\Message\\StreamInterface".to_owned(),
            Self::Body(StreamSource::Iterator(_)) => "Iterator".to_owned(),
            Self::Body(StreamSource::Callable(_)) => "Closure".to_owned(),
        }
    }

    /// The PHP value, when the change is one.
    const fn value(&self) -> Option<&Value> {
        match self {
            Self::Value(value) => Some(value),
            _ => None,
        }
    }

    /// `isset($change)`: not `null`.
    const fn is_set(&self) -> bool {
        !matches!(self, Self::Value(Value::Null))
    }
}

impl From<Value> for Change {
    fn from(value: Value) -> Self {
        Self::Value(value)
    }
}

impl From<&str> for Change {
    fn from(value: &str) -> Self {
        Self::Value(Value::from(value))
    }
}

impl From<PhpArray> for Change {
    fn from(value: PhpArray) -> Self {
        Self::Value(Value::Array(value))
    }
}

impl From<PsrUri> for Change {
    fn from(uri: PsrUri) -> Self {
        Self::Uri(uri)
    }
}

impl From<PsrStream> for Change {
    fn from(stream: PsrStream) -> Self {
        Self::Body(StreamSource::Stream(stream))
    }
}

impl From<StreamSource> for Change {
    fn from(source: StreamSource) -> Self {
        Self::Body(source)
    }
}

/// The `$changes` array of `Utils::modifyRequest()`: `method`,
/// `set_headers`, `remove_headers`, `body`, `uri`, `query` and `version`;
/// other keys are ignored.
#[derive(Default)]
pub struct ModifyRequestChanges {
    entries: Vec<(String, Change)>,
}

impl ModifyRequestChanges {
    /// `[]`.
    pub fn new() -> Self {
        Self::default()
    }

    /// `$changes[$key] = $value`.
    #[must_use]
    pub fn with(mut self, key: &str, value: impl Into<Change>) -> Self {
        let value = value.into();
        match self.entries.iter_mut().find(|(k, _)| k == key) {
            Some(entry) => entry.1 = value,
            None => self.entries.push((key.to_owned(), value)),
        }
        self
    }

    /// `$changes[$key]`, when the key exists.
    fn get(&self, key: &str) -> Option<&Change> {
        self.entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    /// `isset($changes[$key])`.
    fn isset(&self, key: &str) -> Option<&Change> {
        self.get(key).filter(|change| change.is_set())
    }

    /// `$changes[$key]` as a string, when it is one.
    fn string(&self, key: &str) -> Option<&[u8]> {
        match self.get(key)?.value()? {
            Value::String(s) => Some(s.as_bytes()),
            _ => None,
        }
    }

    /// `$changes[$key]` as an array, when it is one.
    fn array(&self, key: &str) -> Option<&PhpArray> {
        match self.get(key)?.value()? {
            Value::Array(a) => Some(a),
            _ => None,
        }
    }

    fn take(&mut self, key: &str) -> Option<Change> {
        let at = self.entries.iter().position(|(k, _)| k == key)?;
        Some(self.entries.remove(at).1)
    }
}

/// `Utils::modifyRequest() change "{key}" must be {expected}; {type}
/// provided.`
fn invalid_change(key: &[u8], expected: &str, debug_type: &str) -> Thrown {
    exception::invalid_argument(format!(
        "Utils::modifyRequest() change \"{}\" must be {expected}; {debug_type} provided.",
        escape(key)
    ))
}

/// `assertValidModifyRequestChanges($changes)`.
fn assert_valid_modify_request_changes(changes: &ModifyRequestChanges) -> Result<(), Thrown> {
    for key in ["method", "query", "version"] {
        if let Some(change) = changes.get(key)
            && !matches!(change.value(), Some(Value::String(_)))
        {
            return Err(invalid_change(
                key.as_bytes(),
                "string",
                &change.debug_type(),
            ));
        }
    }
    if let Some(change) = changes.get("uri")
        && !matches!(change, Change::Uri(_))
    {
        return Err(invalid_change(b"uri", "UriInterface", &change.debug_type()));
    }
    if let Some(change) = changes.get("body")
        && !change.is_set()
    {
        return Err(invalid_change(
            b"body",
            "resource|string|StreamInterface|callable|\\Iterator|\\Stringable",
            &change.debug_type(),
        ));
    }
    if let Some(change) = changes.get("set_headers") {
        let Some(Value::Array(set_headers)) = change.value() else {
            return Err(invalid_change(
                b"set_headers",
                "array<array-key, string|non-empty-array<array-key, string>>",
                &change.debug_type(),
            ));
        };
        for (header, value) in set_headers.iter() {
            let mut path = b"set_headers.".to_vec();
            path.extend_from_slice(&key_bytes(header));
            match value {
                Value::Array(items) if items.is_empty() => {
                    return Err(invalid_change(
                        &path,
                        "string|non-empty-array<array-key, string>",
                        &value.debug_type(),
                    ));
                }
                Value::Array(items) => {
                    for (index, item) in items.iter() {
                        if !matches!(item, Value::String(_)) {
                            let mut item_path = path.clone();
                            item_path.push(b'.');
                            item_path.extend_from_slice(&key_bytes(index));
                            return Err(invalid_change(&item_path, "string", &item.debug_type()));
                        }
                    }
                }
                Value::String(_) => {}
                _ => {
                    return Err(invalid_change(
                        &path,
                        "string|non-empty-array<array-key, string>",
                        &value.debug_type(),
                    ));
                }
            }
        }
    }
    let Some(change) = changes.get("remove_headers") else {
        return Ok(());
    };
    let Some(Value::Array(remove_headers)) = change.value() else {
        return Err(invalid_change(
            b"remove_headers",
            "array<array-key, string|int>",
            &change.debug_type(),
        ));
    };
    for (index, header) in remove_headers.iter() {
        if !matches!(header, Value::String(_) | Value::Int(_)) {
            let mut path = b"remove_headers.".to_vec();
            path.extend_from_slice(&key_bytes(index));
            return Err(invalid_change(&path, "string|int", &header.debug_type()));
        }
    }
    Ok(())
}

/// The headers of a message as a PHP array: name => list of values.
fn headers_array(request: &impl RequestInterface) -> PhpArray {
    let mut headers = PhpArray::new();
    for (name, values) in request.get_headers() {
        headers.insert(
            name,
            Value::Array(PhpArray::list(values.into_iter().map(Value::String))),
        );
    }
    headers
}

/// `$a + $b`: `a`, then the entries of `b` whose key `a` lacks.
fn union(a: &PhpArray, b: &PhpArray) -> PhpArray {
    let mut result = a.clone();
    result.union(b);
    result
}

/// A header value of the changes: a string or a list of strings.
fn header_value(value: &Value) -> HeaderValue {
    match value {
        Value::Array(items) => HeaderValue::Many(
            items
                .values()
                .map(|v| v.to_php_string().unwrap_or_default())
                .collect(),
        ),
        other => HeaderValue::One(other.to_php_string().unwrap_or_default()),
    }
}

/// `Uri::assertValidHost($host)`, and the non-ASCII host deprecation when
/// the URI is not a `Uri` (which raised it already).
fn check_host(uri: &PsrUri, host: &[u8]) -> Result<(), Thrown> {
    uri::assert_valid_host(host)?;
    if !uri::is_guzzle_uri(uri) {
        uri::deprecate_non_ascii_host(host);
    }
    Ok(())
}

/// `Utils::modifyRequest($request, $changes)`: a copy of the request with
/// the changes applied, of the same type.
///
/// A URI with a host sets the
/// `Host` header (with the port unless it is the scheme's standard one),
/// and cannot be combined with a `Host` entry in `set_headers`.
#[expect(
    clippy::too_many_lines,
    reason = "the steps of the PHP method, in order"
)]
pub fn modify_request<R>(request: &R, mut changes: ModifyRequestChanges) -> Result<R, Thrown>
where
    R: RequestInterface + Clone,
{
    if changes.entries.is_empty() {
        return Ok(request.clone());
    }
    assert_valid_modify_request_changes(&changes)?;
    let mut headers = headers_array(request);
    let mut set_headers = changes.array("set_headers").cloned();
    let mut uri = request.get_uri();
    if let Some(Change::Uri(new_uri)) = changes.isset("uri") {
        uri = new_uri.clone();
        let host = uri.get_host();
        if !host.as_bytes().is_empty() {
            check_host(&uri, host.as_bytes())?;
            if let Some(set_headers) = &set_headers
                && set_headers
                    .keys()
                    .any(|header| ascii_to_lower(&key_bytes(header)) == b"host")
            {
                return Err(exception::invalid_argument(
                    "Cannot modify request with both a URI containing a host and an explicit Host header.",
                ));
            }
            let mut host_header = host.as_bytes().to_vec();
            if let Some(port) = uri.get_port() {
                let standard_port = match uri.get_scheme().as_bytes() {
                    b"http" => Some(80),
                    b"https" => Some(443),
                    _ => None,
                };
                if standard_port != Some(port) {
                    host_header.extend_from_slice(format!(":{port}").as_bytes());
                }
            }
            set_headers
                .get_or_insert_with(PhpArray::new)
                .insert("Host", Value::String(PhpString::from(host_header)));
        }
    }
    if let Some(remove_headers) = changes.array("remove_headers")
        && !remove_headers.is_empty()
    {
        headers = caseless_remove(remove_headers, &headers);
    }
    if let Some(set_headers) = set_headers.as_ref().filter(|h| !h.is_empty()) {
        let names = PhpArray::list(set_headers.keys().map(Key::to_value));
        headers = union(set_headers, &caseless_remove(&names, &headers));
    }
    if let Some(query) = changes.string("query") {
        uri = uri.with_query(query)?;
    }
    let has_host = headers
        .keys()
        .any(|header| ascii_to_lower(&key_bytes(header)) == b"host");
    // As Request::__construct(), add a Host header when there is none.
    let uri_host = uri.get_host();
    if !has_host && !uri_host.as_bytes().is_empty() {
        let mut host = uri_host.as_bytes().to_vec();
        check_host(&uri, &host)?;
        if let Some(port) = uri.get_port() {
            host.extend_from_slice(format!(":{port}").as_bytes());
        }
        let mut host_header = PhpArray::new();
        host_header.insert(
            "Host",
            Value::Array(PhpArray::list([Value::String(PhpString::from(host))])),
        );
        headers = union(&host_header, &headers);
    }
    let mut new = request.clone();
    if let Some(method) = changes.string("method") {
        new = new.with_method(method)?;
    }
    if changes.isset("uri").is_some() || changes.isset("query").is_some() {
        new = new.with_uri(uri, true)?;
    }
    if !Value::Array(headers.clone()).identical(&Value::Array(headers_array(&new))) {
        for (header, _) in new.get_headers() {
            new = new.without_header(header.as_bytes());
        }
        let mut added_headers: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
        for (header, value) in headers.iter() {
            let header = key_bytes(header);
            let normalized = ascii_to_lower(&header);
            if let Some((_, added)) = added_headers.iter().find(|(n, _)| *n == normalized) {
                new = new.with_added_header(added, header_value(value))?;
            } else {
                new = new.with_header(&header, header_value(value))?;
                added_headers.push((normalized, header));
            }
        }
    }
    if changes.isset("body").is_some()
        && let Some(body) = changes.take("body")
    {
        let source = match body {
            Change::Value(value) => StreamSource::Value(value),
            // A Uri is Stringable.
            Change::Uri(uri) => StreamSource::Value(Value::String(uri.to_php_string())),
            Change::Body(source) => source,
        };
        new = new.with_body(stream_for(source, &PhpArray::new())?)?;
    }
    if let Some(version) = changes.string("version") {
        new = new.with_protocol_version(version)?;
    }
    Ok(new)
}
