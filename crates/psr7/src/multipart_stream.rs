//! Port of MultipartStream.php: a read-only stream of the bytes of a
//! `multipart/form-data` body.
//!
//! The elements are the PHP array upstream takes: a list of arrays with
//! `name`, `contents` and the optional `filename` and `headers`. A stream
//! in it is [`utils::stream_to_value`] and a callable a php-value
//! `Closure`, which `Utils::streamFor()` takes as upstream does.
//!
//! Upstream: guzzlehttp/psr7 src/MultipartStream.php

#![expect(
    clippy::disallowed_types,
    reason = "a PSR-7 stream is a shared handle (psr_http_message::Stream)"
)]

use std::collections::HashMap;
use std::ptr;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

use php2rs_compatibility_tools::value::stream::Resource;
use php2rs_compatibility_tools::value::url::bin2hex;
use php2rs_compatibility_tools::value::{Key, PhpArray, PhpString, Thrown, Value, path};
use psr_http_message::{Stream as PsrStream, StreamInterface, Whence};

use crate::append_stream::AppendStream;
use crate::diagnostic_value::escape;
use crate::non_serializable_stream_trait::NonSerializableStreamTrait;
use crate::stream_decorator_trait::StreamDecoratorTrait;
use crate::utils::{self, StreamSource};
use crate::{exception, mime_type, rfc9110};

/// `MultipartStream::BOUNDARY_CHARS`: the characters of an RFC 2046
/// boundary.
const BOUNDARY_CHARS: &[u8] =
    b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ'()+_,-./:=? ";

/// The boundaries of the live [`MultipartStream`] values by address, for
/// `$stream instanceof MultipartStream` on a stream trait object.
static BOUNDARIES: LazyLock<Mutex<HashMap<usize, PhpString>>> = LazyLock::new(Mutex::default);

#[expect(
    clippy::disallowed_methods,
    reason = "the map holds plain values: a panic elsewhere cannot leave it half-updated"
)]
fn boundaries() -> MutexGuard<'static, HashMap<usize, PhpString>> {
    BOUNDARIES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `$stream->getBoundary()` when `$stream instanceof MultipartStream`;
/// `None` for other implementations.
pub fn boundary_of(stream: &PsrStream) -> Option<PhpString> {
    let address = Arc::as_ptr(stream).cast::<()>() as usize;
    boundaries().get(&address).cloned()
}

/// `GuzzleHttp\Psr7\MultipartStream`.
pub struct MultipartStream {
    boundary: PhpString,
    stream: PsrStream,
}

impl Drop for MultipartStream {
    fn drop(&mut self) {
        let address = ptr::from_ref::<Self>(self).cast::<()>() as usize;
        boundaries().remove(&address);
    }
}

impl MultipartStream {
    /// `GuzzleHttp\Psr7\MultipartStream`.
    pub const CLASS: &'static str = "GuzzleHttp\\Psr7\\MultipartStream";

    /// `new MultipartStream($elements, $boundary)`: without a boundary,
    /// one of 40 random hex digits.
    pub fn new(elements: &PhpArray, boundary: Option<&[u8]>) -> Result<Arc<Self>, Thrown> {
        if let Some(boundary) = boundary {
            validate_boundary(boundary)?;
        }
        let boundary = match boundary {
            Some(boundary) => PhpString::from(boundary),
            None => PhpString::from(bin2hex(&random_bytes::<20>()?)),
        };
        let stream = Builder {
            boundary: boundary.as_bytes(),
            stream: AppendStream::new([])?,
        }
        .create_stream(elements)?;
        let stream = Arc::new(Self { boundary, stream });
        let address = Arc::as_ptr(&stream).cast::<()>() as usize;
        boundaries().insert(address, stream.boundary.clone());
        Ok(stream)
    }

    /// `getBoundary()`.
    pub fn get_boundary(&self) -> &[u8] {
        self.boundary.as_bytes()
    }
}

/// `random_bytes($length)`.
fn random_bytes<const N: usize>() -> Result<[u8; N], Thrown> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| {
        exception::new(
            "Random\\RandomException",
            "Failed to retrieve randomness from the operating system",
        )
    })?;
    Ok(bytes)
}

/// The part of the constructor that builds the stream.
struct Builder<'a> {
    boundary: &'a [u8],
    stream: Arc<AppendStream>,
}

impl Builder<'_> {
    /// `createStream($elements)`: the parts, then the closing boundary.
    fn create_stream(self, elements: &PhpArray) -> Result<PsrStream, Thrown> {
        for element in elements.values() {
            let Value::Array(element) = element else {
                return Err(exception::new(
                    "UnexpectedValueException",
                    "An array is expected",
                ));
            };
            self.add_element(element)?;
        }
        let mut closing = b"--".to_vec();
        closing.extend_from_slice(self.boundary);
        closing.extend_from_slice(b"--\r\n");
        self.add_bytes(&closing)?;
        Ok(self.stream)
    }

    /// `$stream->addStream(Utils::streamFor($bytes))`.
    fn add_bytes(&self, bytes: &[u8]) -> Result<(), Thrown> {
        self.stream
            .add_stream(utils::stream_for(bytes.into(), &PhpArray::new())?)
    }

    /// `addElement($stream, $element)`.
    fn add_element(&self, element: &PhpArray) -> Result<(), Thrown> {
        for key in ["contents", "name"] {
            if !element.contains_key(&Key::from(key)) {
                return Err(exception::invalid_argument(format!(
                    "A '{key}' key is required"
                )));
            }
        }
        let name = match element.get(&Key::from("name")) {
            Some(Value::String(name)) => name.clone(),
            Some(Value::Int(name)) => PhpString::from(name.to_string()),
            _ => {
                return Err(exception::invalid_argument(
                    "The 'name' key must be a string or integer",
                ));
            }
        };
        let contents = element.get(&Key::from("contents")).unwrap_or(&Value::Null);
        if let Value::Array(contents) = contents {
            if element.contains_key(&Key::from("filename"))
                || element.contains_key(&Key::from("headers"))
            {
                return Err(exception::invalid_argument(
                    "The 'filename' and 'headers' options cannot be used when 'contents' is an array",
                ));
            }
            return self.add_nested_elements(contents, name.as_bytes());
        }
        let contents = match contents {
            Value::Float(f) if !f.is_finite() => {
                return Err(exception::invalid_argument(
                    "Cannot create a stream from a non-finite float.",
                ));
            }
            // Non-string scalars are sent as their string form.
            Value::Bool(_) | Value::Int(_) | Value::Float(_) => {
                Value::String(contents.to_php_string().unwrap_or_default())
            }
            other => other.clone(),
        };
        let contents = utils::stream_for(StreamSource::Value(contents), &PhpArray::new())?;
        let mut filename = element.get(&Key::from("filename")).cloned();
        // `empty($element['filename'])`.
        if !filename.as_ref().is_some_and(Value::is_truthy)
            && let Value::String(uri) = contents.get_metadata(Some(b"uri".as_slice()))
            && truthy(&uri)
            && !uri.as_bytes().starts_with(b"php://")
            && !uri.as_bytes().starts_with(b"data://")
        {
            filename = Some(Value::String(uri));
        }
        // createElement(string $name, StreamInterface $stream, ?string
        // $filename, array $headers), under strict_types.
        let filename = match filename {
            None | Some(Value::Null) => None,
            Some(Value::String(filename)) => Some(filename),
            Some(other) => return Err(argument_type_error(3, "filename", "?string", &other)),
        };
        let headers = match element.get(&Key::from("headers")) {
            None | Some(Value::Null) => PhpArray::new(),
            Some(Value::Array(headers)) => headers.clone(),
            Some(other) => return Err(argument_type_error(4, "headers", "array", other)),
        };
        let headers = create_element(name.as_bytes(), filename.as_ref(), &headers)?;
        self.add_bytes(&self.get_headers(&headers)?)?;
        self.stream.add_stream(contents)?;
        self.add_bytes(b"\r\n")
    }

    /// `addNestedElements($stream, $contents, $root)`: each leaf as a
    /// field named `root[key]...`.
    fn add_nested_elements(&self, contents: &PhpArray, root: &[u8]) -> Result<(), Thrown> {
        for (key, value) in contents {
            let mut field_name = root.to_vec();
            field_name.push(b'[');
            field_name.extend_from_slice(&key.bytes());
            field_name.push(b']');
            if let Value::Array(value) = value {
                self.add_nested_elements(value, &field_name)?;
            } else {
                let mut element = PhpArray::new();
                element.insert("name", Value::String(PhpString::from(field_name)));
                element.insert("contents", value.clone());
                self.add_element(&element)?;
            }
        }
        Ok(())
    }

    /// `getHeaders($headers)`: the boundary line and the header lines of a
    /// part.
    fn get_headers(&self, headers: &[(Vec<u8>, PhpString)]) -> Result<Vec<u8>, Thrown> {
        let mut lines = Vec::new();
        for (key, value) in headers {
            validate_part_header_name(key)?;
            validate_part_header_value(key, value.as_bytes())?;
            lines.extend_from_slice(key);
            lines.extend_from_slice(b": ");
            lines.extend_from_slice(value.as_bytes());
            lines.extend_from_slice(b"\r\n");
        }
        let mut result = b"--".to_vec();
        result.extend_from_slice(self.boundary);
        result.extend_from_slice(b"\r\n");
        // rtrim($str, "\r\n").
        let end = lines
            .iter()
            .rposition(|b| !matches!(b, b'\r' | b'\n'))
            .map_or(0, |i| i + 1);
        result.extend_from_slice(&lines[..end]);
        result.extend_from_slice(b"\r\n\r\n");
        Ok(result)
    }
}

/// The `TypeError` of a `createElement()` argument of the wrong type.
fn argument_type_error(position: u8, name: &str, expected: &str, value: &Value) -> Thrown {
    exception::new(
        "TypeError",
        format!(
            "GuzzleHttp\\Psr7\\MultipartStream::createElement(): Argument #{position} (${name}) must be of type {expected}, {} given",
            value.value_name()
        ),
    )
}

/// `createElement($name, $stream, $filename, $headers)`: the part's
/// headers, with a default `Content-Disposition` and, for a file, a
/// default `Content-Type`.
fn create_element(
    name: &[u8],
    filename: Option<&PhpString>,
    headers: &PhpArray,
) -> Result<Vec<(Vec<u8>, PhpString)>, Thrown> {
    let mut headers = normalize_part_headers(headers)?;
    // `$filename === '0' || $filename`: any name but ''.
    let filename = filename
        .map(PhpString::as_bytes)
        .filter(|filename| !filename.is_empty());
    if !get_header(&headers, b"content-disposition").is_some_and(truthy) {
        let escaped_name = escape_content_disposition_parameter(name);
        let mut disposition = b"form-data; name=\"".to_vec();
        disposition.extend_from_slice(&escaped_name);
        disposition.push(b'"');
        if let Some(filename) = filename {
            disposition.extend_from_slice(b"; filename=\"");
            disposition.extend_from_slice(&escape_content_disposition_parameter(path::basename(
                filename,
            )));
            disposition.push(b'"');
        }
        set(&mut headers, b"Content-Disposition", disposition.into());
    }
    if !get_header(&headers, b"content-type").is_some_and(truthy)
        && let Some(filename) = filename
    {
        let mime = mime_type::from_filename(filename).unwrap_or(b"application/octet-stream");
        set(&mut headers, b"Content-Type", mime.into());
    }
    Ok(headers)
}

/// A header value as a PHP condition: not `''` or `'0'`.
fn truthy(value: &PhpString) -> bool {
    !matches!(value.as_bytes(), b"" | b"0")
}

/// `$headers[$name] = $value`: replaces the value of the same key, else
/// appends.
fn set(headers: &mut Vec<(Vec<u8>, PhpString)>, name: &[u8], value: PhpString) {
    match headers.iter_mut().find(|(key, _)| key == name) {
        Some(header) => header.1 = value,
        None => headers.push((name.to_vec(), value)),
    }
}

/// `getHeader($headers, $key)`: the value of the first header with that
/// name, compared without regard to ASCII case.
fn get_header<'a>(headers: &'a [(Vec<u8>, PhpString)], key: &[u8]) -> Option<&'a PhpString> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v)
}

/// `validateBoundary($boundary)`: 1 to 70 boundary characters, not
/// ending with a space.
fn validate_boundary(boundary: &[u8]) -> Result<(), Thrown> {
    if boundary.is_empty()
        || boundary.len() > 70
        || boundary.ends_with(b" ")
        || !boundary.iter().all(|b| BOUNDARY_CHARS.contains(b))
    {
        return Err(exception::invalid_argument("Invalid multipart boundary."));
    }
    Ok(())
}

/// `normalizePartHeaders($headers)`: the headers, each name a token and
/// each value a string that is a valid field value.
fn normalize_part_headers(headers: &PhpArray) -> Result<Vec<(Vec<u8>, PhpString)>, Thrown> {
    let mut normalized = Vec::with_capacity(headers.len());
    for (key, value) in headers {
        let key = key.bytes().into_owned();
        validate_part_header_name(&key)?;
        let Value::String(value) = value else {
            return Err(exception::invalid_argument(
                "Multipart part header value must be a string.",
            ));
        };
        validate_part_header_value(&key, value.as_bytes())?;
        normalized.push((key, value.clone()));
    }
    Ok(normalized)
}

/// `validatePartHeaderName($name)`.
fn validate_part_header_name(name: &[u8]) -> Result<(), Thrown> {
    if !rfc9110::is_token(name) {
        return Err(exception::invalid_argument(format!(
            "Invalid multipart part header name: {}",
            escape(name)
        )));
    }
    Ok(())
}

/// `validatePartHeaderValue($name, $value)`.
fn validate_part_header_value(name: &[u8], value: &[u8]) -> Result<(), Thrown> {
    if !rfc9110::is_field_value(value) {
        let reason = if value.iter().any(|b| matches!(b, b'\r' | b'\n')) {
            "must not contain CR or LF characters"
        } else {
            "contains an invalid control character"
        };
        return Err(exception::invalid_argument(format!(
            "Multipart part header \"{}\" {reason}.",
            escape(name)
        )));
    }
    Ok(())
}

/// `escapeContentDispositionParameter($value)`: CR, LF and `"`
/// percent-encoded, as browsers encode them.
fn escape_content_disposition_parameter(value: &[u8]) -> Vec<u8> {
    let mut escaped = Vec::with_capacity(value.len());
    for &byte in value {
        match byte {
            b'\r' => escaped.extend_from_slice(b"%0D"),
            b'\n' => escaped.extend_from_slice(b"%0A"),
            b'"' => escaped.extend_from_slice(b"%22"),
            _ => escaped.push(byte),
        }
    }
    escaped
}

impl StreamDecoratorTrait for MultipartStream {
    fn stream(&self) -> Result<PsrStream, Thrown> {
        Ok(self.stream.clone())
    }
}

impl NonSerializableStreamTrait for MultipartStream {
    const CLASS: &'static str = Self::CLASS;
}

impl StreamInterface for MultipartStream {
    fn to_php_string(&self) -> Result<PhpString, Thrown> {
        self.decorated_to_string()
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
        false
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
