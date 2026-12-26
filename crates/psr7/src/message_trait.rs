//! Port of MessageTrait.php: the headers, protocol version and body that
//! [`Request`](crate::request::Request) and
//! [`Response`](crate::response::Response) share.
//!
//! The body is created on first use (`getBody()`), as upstream does; a
//! clone made before that gets its own body, one made after shares it.
//!
//! Upstream: guzzlehttp/psr7 src/MessageTrait.php

use std::sync::{Arc, OnceLock};

use php2rs_compatibility_tools::value::{PhpArray, PhpString, Thrown, Value};
use psr_http_message::{HeaderValue, Headers, Stream as PsrStream};

use crate::buffer_stream::BufferStream;
use crate::diagnostic_value::escape;
use crate::utils::{self, StreamSource};
use crate::{exception, rfc9110, rfc9112};

/// The state `MessageTrait` adds to a message.
pub struct MessageState {
    /// `$headers`: each name as given, with its values, in order.
    headers: Headers,
    /// `$headerNames`: the lowercase name of each header, with its name
    /// in `headers`.
    header_names: Vec<(Vec<u8>, PhpString)>,
    protocol: PhpString,
    stream: OnceLock<PsrStream>,
}

/// A copy shares the body with the original. A message that was not given
/// a body gets its empty body first, so that a copy (the `$this` that
/// `with*()` gives back when nothing changes) has the same stream.
impl Clone for MessageState {
    fn clone(&self) -> Self {
        let stream = OnceLock::new();
        let _ = stream.set(self.body());
        Self {
            headers: self.headers.clone(),
            header_names: self.header_names.clone(),
            protocol: self.protocol.clone(),
            stream,
        }
    }
}

impl Default for MessageState {
    fn default() -> Self {
        Self {
            headers: Vec::new(),
            header_names: Vec::new(),
            protocol: PhpString::from("1.1"),
            stream: OnceLock::new(),
        }
    }
}

/// A header value as the PHP value `withHeader()` gets.
pub fn header_value_to_value(value: HeaderValue) -> Value {
    match value {
        HeaderValue::One(value) => Value::String(value),
        HeaderValue::Many(values) => {
            Value::Array(PhpArray::list(values.into_iter().map(Value::String)))
        }
    }
}

impl MessageState {
    /// `getProtocolVersion()`.
    pub fn protocol_version(&self) -> PhpString {
        self.protocol.clone()
    }

    /// Sets the protocol version, unchecked (the constructors check it
    /// first).
    pub fn set_protocol(&mut self, version: &[u8]) {
        self.protocol = PhpString::from(version);
    }

    /// `withProtocolVersion($version)`: `None` when the version is the
    /// same (upstream returns `$this`).
    pub fn with_protocol_version(&self, version: &[u8]) -> Result<Option<Self>, Thrown> {
        assert_protocol_version(version)?;
        if self.protocol.as_bytes() == version {
            return Ok(None);
        }
        let mut new = self.clone();
        new.protocol = PhpString::from(version);
        Ok(Some(new))
    }

    /// `getHeaders()`.
    pub fn headers(&self) -> Headers {
        self.headers.clone()
    }

    fn name_of(&self, normalized: &[u8]) -> Option<&PhpString> {
        self.header_names
            .iter()
            .find(|(n, _)| n == normalized)
            .map(|(_, name)| name)
    }

    fn values_of(&self, name: &PhpString) -> Option<&Vec<PhpString>> {
        self.headers.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    /// `hasHeader($name)`.
    pub fn has_header(&self, name: &[u8]) -> bool {
        self.name_of(&utils::ascii_to_lower(name)).is_some()
    }

    /// `getHeader($name)`.
    pub fn header(&self, name: &[u8]) -> Vec<PhpString> {
        self.name_of(&utils::ascii_to_lower(name))
            .and_then(|name| self.values_of(name))
            .cloned()
            .unwrap_or_default()
    }

    /// `getHeaderLine($name)`.
    pub fn header_line(&self, name: &[u8]) -> PhpString {
        let values = self.header(name);
        let values: Vec<&[u8]> = values.iter().map(PhpString::as_bytes).collect();
        PhpString::from(values.join(&b", "[..]))
    }

    /// `withHeader($name, $value)`.
    pub fn with_header(&self, name: &[u8], value: &Value) -> Result<Self, Thrown> {
        assert_header(name)?;
        let value = normalize_header_value(name, value)?;
        let normalized = utils::ascii_to_lower(name);
        let mut new = self.clone();
        if let Some(old) = new.name_of(&normalized).cloned() {
            new.headers.retain(|(n, _)| *n != old);
        }
        new.set_name(normalized, PhpString::from(name));
        let name = PhpString::from(name);
        new.headers.retain(|(n, _)| *n != name);
        new.headers.push((name, value));
        Ok(new)
    }

    fn set_name(&mut self, normalized: Vec<u8>, name: PhpString) {
        if let Some(entry) = self.header_names.iter_mut().find(|(n, _)| *n == normalized) {
            entry.1 = name;
        } else {
            self.header_names.push((normalized, name));
        }
    }

    /// `withAddedHeader($name, $value)`.
    pub fn with_added_header(&self, name: &[u8], value: &Value) -> Result<Self, Thrown> {
        assert_header(name)?;
        let value = normalize_header_value(name, value)?;
        let mut new = self.clone();
        new.add_header(name, value);
        Ok(new)
    }

    /// Adds the values to the header of that name, or adds the header.
    fn add_header(&mut self, name: &[u8], value: Vec<PhpString>) {
        let normalized = utils::ascii_to_lower(name);
        if let Some(existing) = self.name_of(&normalized).cloned() {
            if let Some((_, values)) = self.headers.iter_mut().find(|(n, _)| *n == existing) {
                values.extend(value);
            }
        } else {
            let name = PhpString::from(name);
            self.header_names.push((normalized, name.clone()));
            self.headers.retain(|(n, _)| *n != name);
            self.headers.push((name, value));
        }
    }

    /// `withoutHeader($name)`: `None` when there is no such header
    /// (upstream returns `$this`).
    pub fn without_header(&self, name: &[u8]) -> Option<Self> {
        let normalized = utils::ascii_to_lower(name);
        let name = self.name_of(&normalized)?.clone();
        let mut new = self.clone();
        new.headers.retain(|(n, _)| *n != name);
        new.header_names.retain(|(n, _)| *n != normalized);
        Some(new)
    }

    /// `getBody()`: the body, an empty stream until one is set.
    #[expect(
        clippy::disallowed_types,
        reason = "a PSR-7 stream is a shared handle (psr_http_message::Stream)"
    )]
    pub fn body(&self) -> PsrStream {
        self.stream
            .get_or_init(|| {
                // `Utils::streamFor('')` opens `php://temp`, which does not
                // fail; an empty buffer stands in if it ever does.
                utils::stream_for(StreamSource::from(""), &PhpArray::new())
                    .unwrap_or_else(|_| Arc::new(BufferStream::with_default_hwm()))
            })
            .clone()
    }

    /// Whether `body` is the body already set (`$body === $this->stream`).
    #[expect(
        clippy::disallowed_types,
        reason = "stream identity is Arc identity (psr_http_message::Stream)"
    )]
    pub fn is_same_body(&self, body: &PsrStream) -> bool {
        self.stream.get().is_some_and(|s| Arc::ptr_eq(s, body))
    }

    /// `withBody($body)` once [`is_same_body`](Self::is_same_body) is
    /// false.
    #[must_use]
    pub fn with_body(&self, body: PsrStream) -> Self {
        let mut new = self.clone();
        new.stream = OnceLock::new();
        let _ = new.stream.set(body);
        new
    }

    /// Sets the body (the constructors' `$body`).
    pub fn set_body(&mut self, body: PsrStream) {
        self.stream = OnceLock::new();
        let _ = self.stream.set(body);
    }

    /// `setHeaders($headers)`: the constructors' `$headers`.
    pub fn set_headers(&mut self, headers: &PhpArray) -> Result<(), Thrown> {
        self.headers.clear();
        self.header_names.clear();
        for (key, value) in headers.iter() {
            // Numeric array keys are converted to int by PHP.
            let header = Value::from(key.clone()).to_php_string().unwrap_or_default();
            assert_header(header.as_bytes())?;
            let value = normalize_header_value(header.as_bytes(), value)?;
            self.add_header(header.as_bytes(), value);
        }
        Ok(())
    }

    /// The header name stored for `normalized` (a lowercase name).
    pub fn header_name(&self, normalized: &[u8]) -> Option<PhpString> {
        self.name_of(normalized).cloned()
    }

    /// `setHostHeader($host)` of `Request`: the Host header, first.
    pub fn set_host_header(&mut self, host: &[u8]) {
        let header = self.name_of(b"host").cloned().unwrap_or_else(|| {
            let header = PhpString::from("Host");
            self.header_names.push((b"host".to_vec(), header.clone()));
            header
        });
        // `[$header => [$host]] + $this->headers`.
        self.headers.retain(|(n, _)| *n != header);
        self.headers
            .insert(0, (header, vec![PhpString::from(host)]));
    }
}

/// `normalizeHeaderValue($header, $value)`.
fn normalize_header_value(header: &[u8], value: &Value) -> Result<Vec<PhpString>, Thrown> {
    match value {
        Value::Array(values) if values.is_empty() => Err(exception::invalid_argument(
            "Header value must be a non-empty array or string.",
        )),
        Value::Array(values) => values
            .values()
            .map(|v| trim_and_validate_header_value(header, v))
            .collect(),
        other => Ok(vec![trim_and_validate_header_value(header, other)?]),
    }
}

/// One value of `trimAndValidateHeaderValues()`.
fn trim_and_validate_header_value(header: &[u8], value: &Value) -> Result<PhpString, Thrown> {
    let Value::String(value) = value else {
        return Err(exception::invalid_argument(format!(
            "Header value must be a string or array of strings but {} provided.",
            value.debug_type()
        )));
    };
    let bytes = value.as_bytes();
    let start = bytes
        .iter()
        .position(|b| !matches!(b, b' ' | b'\t'))
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|b| !matches!(b, b' ' | b'\t'))
        .map_or(start, |i| i + 1);
    let trimmed = &bytes[start..end.max(start)];
    assert_value(header, trimmed)?;
    Ok(PhpString::from(trimmed))
}

/// `assertHeader($header)`.
fn assert_header(header: &[u8]) -> Result<(), Thrown> {
    if rfc9110::is_token(header) {
        return Ok(());
    }
    Err(exception::invalid_argument(format!(
        "Invalid header name: {}",
        escape(header)
    )))
}

/// `assertProtocolVersion($version)`.
pub fn assert_protocol_version(version: &[u8]) -> Result<(), Thrown> {
    if rfc9112::is_valid_protocol_version(version) {
        return Ok(());
    }
    Err(exception::invalid_argument(
        "Protocol version must be a valid HTTP version number.",
    ))
}

/// `assertValue($header, $value)`.
pub fn assert_value(header: &[u8], value: &[u8]) -> Result<(), Thrown> {
    if rfc9110::is_field_value(value) {
        return Ok(());
    }
    let reason = if value.iter().any(|b| matches!(b, b'\r' | b'\n')) {
        "must not contain CR or LF characters"
    } else {
        "contains an invalid control character"
    };
    Err(exception::invalid_argument(format!(
        "Header \"{}\" {reason}.",
        escape(header)
    )))
}
