//! Port of Request.php: a PSR-7 HTTP request.
//!
//! Upstream: guzzlehttp/psr7 src/Request.php

use std::sync;

use php_value::{PhpArray, PhpString, Thrown, Value};
use psr_http_message::{
    HeaderValue, Headers, MessageInterface, RequestInterface, Stream as PsrStream, Uri as PsrUri,
};

use crate::message_trait::{self, MessageState, header_value_to_value};
use crate::response::is_empty_body;
use crate::uri::{self, Uri};
use crate::utils::{self, StreamSource};
use crate::{exception, rfc9110, rfc9112};

/// The `$uri` of `new Request()`: a URI, or a string to parse.
pub enum UriArg {
    /// A `UriInterface`.
    Uri(PsrUri),
    /// A string, for `new Uri($uri)`.
    String(PhpString),
}

impl From<PsrUri> for UriArg {
    fn from(uri: PsrUri) -> Self {
        Self::Uri(uri)
    }
}

impl From<&str> for UriArg {
    fn from(uri: &str) -> Self {
        Self::String(PhpString::from(uri))
    }
}

impl From<&[u8]> for UriArg {
    fn from(uri: &[u8]) -> Self {
        Self::String(PhpString::from(uri))
    }
}

impl From<PhpString> for UriArg {
    fn from(uri: PhpString) -> Self {
        Self::String(uri)
    }
}

/// `GuzzleHttp\Psr7\Request`.
#[derive(Clone)]
pub struct Request {
    message: MessageState,
    method: PhpString,
    target: Option<PhpString>,
    uri: PsrUri,
}

impl Request {
    /// `GuzzleHttp\Psr7\Request`.
    pub const CLASS: &'static str = "GuzzleHttp\\Psr7\\Request";

    /// `new Request($method, $uri, $headers, $body, $version)`. A `body`
    /// of `None` or `''` leaves the body empty.
    pub fn new(
        method: &[u8],
        uri: impl Into<UriArg>,
        headers: &PhpArray,
        body: Option<StreamSource>,
        version: &[u8],
    ) -> Result<Self, Thrown> {
        assert_method(method)?;
        message_trait::assert_protocol_version(version)?;
        let uri = match uri.into() {
            UriArg::Uri(uri) => uri,
            UriArg::String(uri) => Uri::new(uri.as_bytes())?,
        };
        request_target_from_uri(&uri)?;
        let mut message = MessageState::default();
        message.set_headers(headers)?;
        message.set_protocol(version);
        let mut request = Self {
            message,
            method: PhpString::from(method),
            target: None,
            uri,
        };
        if !request.message.has_header(b"host") {
            request.update_host_from_uri()?;
        }
        if let Some(body) = body.filter(|b| !is_empty_body(b)) {
            request
                .message
                .set_body(utils::stream_for(body, &PhpArray::new())?);
        }
        Ok(request)
    }

    /// `withProtocolVersion($version)`, with the check that can throw.
    pub fn try_with_protocol_version(&self, version: &[u8]) -> Result<Self, Thrown> {
        Ok(self
            .message
            .with_protocol_version(version)?
            .map_or_else(|| self.clone(), |message| self.with_message(message)))
    }

    /// `withRequestTarget($requestTarget)`, with the check that can throw.
    pub fn try_with_request_target(&self, request_target: &[u8]) -> Result<Self, Thrown> {
        assert_request_target(request_target)?;
        Ok(Self {
            target: Some(PhpString::from(request_target)),
            ..self.clone()
        })
    }

    /// `withUri($uri, $preserveHost)`, with the checks that can throw.
    #[expect(
        clippy::disallowed_types,
        reason = "URI identity is Arc identity (psr_http_message::Uri)"
    )]
    pub fn try_with_uri(&self, uri: PsrUri, preserve_host: bool) -> Result<Self, Thrown> {
        let same_uri = sync::Arc::ptr_eq(&uri, &self.uri);
        if !same_uri && self.target.is_none() {
            request_target_from_uri(&uri)?;
        }
        let current_host = self.message.header_line(b"Host");
        let host = if !preserve_host || current_host.as_bytes().is_empty() {
            host_from_uri(&uri)?
        } else {
            None
        };
        if same_uri && host.as_ref().is_none_or(|h| *h == current_host.as_bytes()) {
            return Ok(self.clone());
        }
        let mut new = self.clone();
        new.uri = uri;
        if let Some(host) = host {
            new.message.set_host_header(&host);
        }
        Ok(new)
    }

    /// `withHeader($name, $value)` with any PHP value: a string or an
    /// array of strings, else the `InvalidArgumentException` upstream
    /// throws.
    pub fn with_header_value(&self, name: &[u8], value: &Value) -> Result<Self, Thrown> {
        Ok(self.with_message(self.message.with_header(name, value)?))
    }

    /// `withAddedHeader($name, $value)` with any PHP value, as
    /// [`with_header_value`](Self::with_header_value).
    pub fn with_added_header_value(&self, name: &[u8], value: &Value) -> Result<Self, Thrown> {
        Ok(self.with_message(self.message.with_added_header(name, value)?))
    }

    fn with_message(&self, message: MessageState) -> Self {
        Self {
            message,
            ..self.clone()
        }
    }

    /// `updateHostFromUri()`.
    fn update_host_from_uri(&mut self) -> Result<(), Thrown> {
        if let Some(host) = host_from_uri(&self.uri)? {
            self.message.set_host_header(&host);
        }
        Ok(())
    }
}

/// `getHostFromUri($uri)`: the Host header value for `uri`, `None`
/// without a host.
fn host_from_uri(uri: &PsrUri) -> Result<Option<Vec<u8>>, Thrown> {
    let host = uri.get_host();
    if host.as_bytes().is_empty() {
        return Ok(None);
    }
    uri::assert_valid_host(host.as_bytes())?;
    // A Uri has already raised the deprecation for its own host.
    if !uri::is_guzzle_uri(uri) {
        uri::deprecate_non_ascii_host(host.as_bytes());
    }
    let mut host = host.as_bytes().to_vec();
    if let Some(port) = uri.get_port() {
        host.extend_from_slice(format!(":{port}").as_bytes());
    }
    message_trait::assert_value(b"Host", &host)?;
    Ok(Some(host))
}

/// `assertMethod($method)`.
fn assert_method(method: &[u8]) -> Result<(), Thrown> {
    if rfc9110::is_token(method) {
        return Ok(());
    }
    Err(exception::invalid_argument(
        "Method must be a valid HTTP token.",
    ))
}

/// `getRequestTargetFromUri($uri)`.
fn request_target_from_uri(uri: &PsrUri) -> Result<PhpString, Thrown> {
    let path = uri.get_path();
    let mut target = normalize_path_for_origin_form(path.as_bytes());
    if target.is_empty() {
        target = b"/".to_vec();
    }
    let query = uri.get_query();
    // `$uri->getQuery() != ''`: a loose comparison, so "0" is a query too.
    if !query.as_bytes().is_empty() {
        target.push(b'?');
        target.extend_from_slice(query.as_bytes());
    }
    assert_request_target(&target)?;
    Ok(PhpString::from(target))
}

/// `assertRequestTarget($requestTarget)`.
fn assert_request_target(request_target: &[u8]) -> Result<(), Thrown> {
    if rfc9112::is_valid_request_target(request_target) {
        return Ok(());
    }
    Err(exception::invalid_argument(
        "Invalid request target provided; cannot be empty or contain whitespace or control characters",
    ))
}

/// `normalizePathForOriginForm($path)`: one leading slash.
fn normalize_path_for_origin_form(path: &[u8]) -> Vec<u8> {
    if path.starts_with(b"//") {
        let rest = path
            .iter()
            .position(|&b| b != b'/')
            .map_or(&[][..], |i| &path[i..]);
        let mut normalized = b"/".to_vec();
        normalized.extend_from_slice(rest);
        return normalized;
    }
    path.to_vec()
}

impl MessageInterface for Request {
    fn get_protocol_version(&self) -> PhpString {
        self.message.protocol_version()
    }

    /// An invalid version, which upstream throws for, leaves the request
    /// as it is; [`Request::try_with_protocol_version`] reports it.
    fn with_protocol_version(&self, version: &[u8]) -> Self {
        self.try_with_protocol_version(version)
            .unwrap_or_else(|_| self.clone())
    }

    fn get_headers(&self) -> Headers {
        self.message.headers()
    }

    fn has_header(&self, name: &[u8]) -> bool {
        self.message.has_header(name)
    }

    fn get_header(&self, name: &[u8]) -> Vec<PhpString> {
        self.message.header(name)
    }

    fn get_header_line(&self, name: &[u8]) -> PhpString {
        self.message.header_line(name)
    }

    fn with_header(&self, name: &[u8], value: HeaderValue) -> Result<Self, Thrown> {
        let message = self
            .message
            .with_header(name, &header_value_to_value(value))?;
        Ok(self.with_message(message))
    }

    fn with_added_header(&self, name: &[u8], value: HeaderValue) -> Result<Self, Thrown> {
        let message = self
            .message
            .with_added_header(name, &header_value_to_value(value))?;
        Ok(self.with_message(message))
    }

    fn without_header(&self, name: &[u8]) -> Self {
        self.message
            .without_header(name)
            .map_or_else(|| self.clone(), |message| self.with_message(message))
    }

    fn get_body(&self) -> PsrStream {
        self.message.body()
    }

    fn with_body(&self, body: PsrStream) -> Result<Self, Thrown> {
        if self.message.is_same_body(&body) {
            return Ok(self.clone());
        }
        Ok(self.with_message(self.message.with_body(body)))
    }
}

impl RequestInterface for Request {
    fn get_request_target(&self) -> PhpString {
        self.target.clone().unwrap_or_else(|| {
            // The URI's target was checked when it was set.
            request_target_from_uri(&self.uri).unwrap_or_else(|_| PhpString::from("/"))
        })
    }

    /// An invalid target, which upstream throws for, leaves the request
    /// as it is; [`Request::try_with_request_target`] reports it.
    fn with_request_target(&self, request_target: &[u8]) -> Self {
        self.try_with_request_target(request_target)
            .unwrap_or_else(|_| self.clone())
    }

    fn get_method(&self) -> PhpString {
        self.method.clone()
    }

    fn with_method(&self, method: &[u8]) -> Result<Self, Thrown> {
        assert_method(method)?;
        Ok(Self {
            method: PhpString::from(method),
            ..self.clone()
        })
    }

    fn get_uri(&self) -> PsrUri {
        self.uri.clone()
    }

    /// A URI whose request target or host is invalid, which upstream
    /// throws for, leaves the request as it is; [`Request::try_with_uri`]
    /// reports it.
    fn with_uri(&self, uri: PsrUri, preserve_host: bool) -> Self {
        self.try_with_uri(uri, preserve_host)
            .unwrap_or_else(|_| self.clone())
    }
}
