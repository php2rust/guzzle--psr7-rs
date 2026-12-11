//! Port of Response.php: a PSR-7 HTTP response.
//!
//! Upstream: guzzlehttp/psr7 src/Response.php

use php_value::{PhpArray, PhpString, Thrown, Value};
use psr_http_message::{
    HeaderValue, Headers, MessageInterface, ResponseInterface, Stream as PsrStream,
};

use crate::message_trait::{self, MessageState, header_value_to_value};
use crate::utils::{self, StreamSource};
use crate::{exception, rfc9112};

/// The reason phrases of the status codes upstream knows.
const PHRASES: [(i64, &str); 60] = [
    (100, "Continue"),
    (101, "Switching Protocols"),
    (102, "Processing"),
    (200, "OK"),
    (201, "Created"),
    (202, "Accepted"),
    (203, "Non-Authoritative Information"),
    (204, "No Content"),
    (205, "Reset Content"),
    (206, "Partial Content"),
    (207, "Multi-status"),
    (208, "Already Reported"),
    (300, "Multiple Choices"),
    (301, "Moved Permanently"),
    (302, "Found"),
    (303, "See Other"),
    (304, "Not Modified"),
    (305, "Use Proxy"),
    (306, "Switch Proxy"),
    (307, "Temporary Redirect"),
    (308, "Permanent Redirect"),
    (400, "Bad Request"),
    (401, "Unauthorized"),
    (402, "Payment Required"),
    (403, "Forbidden"),
    (404, "Not Found"),
    (405, "Method Not Allowed"),
    (406, "Not Acceptable"),
    (407, "Proxy Authentication Required"),
    (408, "Request Time-out"),
    (409, "Conflict"),
    (410, "Gone"),
    (411, "Length Required"),
    (412, "Precondition Failed"),
    (413, "Request Entity Too Large"),
    (414, "Request-URI Too Large"),
    (415, "Unsupported Media Type"),
    (416, "Requested range not satisfiable"),
    (417, "Expectation Failed"),
    (418, "I'm a teapot"),
    (422, "Unprocessable Entity"),
    (423, "Locked"),
    (424, "Failed Dependency"),
    (425, "Unordered Collection"),
    (426, "Upgrade Required"),
    (428, "Precondition Required"),
    (429, "Too Many Requests"),
    (431, "Request Header Fields Too Large"),
    (451, "Unavailable For Legal Reasons"),
    (500, "Internal Server Error"),
    (501, "Not Implemented"),
    (502, "Bad Gateway"),
    (503, "Service Unavailable"),
    (504, "Gateway Time-out"),
    (505, "HTTP Version not supported"),
    (506, "Variant Also Negotiates"),
    (507, "Insufficient Storage"),
    (508, "Loop Detected"),
    (510, "Not Extended"),
    (511, "Network Authentication Required"),
];

/// `self::PHRASES[$code]`.
fn phrase(code: i64) -> Option<&'static str> {
    PHRASES.iter().find(|(c, _)| *c == code).map(|(_, p)| *p)
}

/// `GuzzleHttp\Psr7\Response`.
#[derive(Clone)]
pub struct Response {
    message: MessageState,
    reason_phrase: PhpString,
    status_code: i64,
}

impl Response {
    /// `GuzzleHttp\Psr7\Response`.
    pub const CLASS: &'static str = "GuzzleHttp\\Psr7\\Response";

    /// `new Response($status, $headers, $body, $version, $reason)`. A
    /// `body` of `None` or `''` leaves the body empty.
    pub fn new(
        status: i64,
        headers: &PhpArray,
        body: Option<StreamSource>,
        version: &[u8],
        reason: Option<&[u8]>,
    ) -> Result<Self, Thrown> {
        assert_status_code_range(status)?;
        message_trait::assert_protocol_version(version)?;
        let mut message = MessageState::default();
        if let Some(body) = body.filter(|b| !is_empty_body(b)) {
            message.set_body(utils::stream_for(body, &PhpArray::new())?);
        }
        message.set_headers(headers)?;
        let reason_phrase = match (reason.unwrap_or_default(), phrase(status)) {
            (b"", Some(phrase)) => PhpString::from(phrase),
            (reason, _) => PhpString::from(reason),
        };
        assert_reason_phrase(reason_phrase.as_bytes())?;
        message.set_protocol(version);
        Ok(Self {
            message,
            reason_phrase,
            status_code: status,
        })
    }

    /// `new Response()`: 200, no headers, an empty body, HTTP/1.1.
    pub fn ok() -> Self {
        Self {
            message: MessageState::default(),
            reason_phrase: PhpString::from("OK"),
            status_code: 200,
        }
    }

    /// Sets the status code without the range check, as
    /// `(new \ReflectionProperty($response, 'statusCode'))->setValue()`
    /// does (symfony/http-client's `GuzzleHttpHandler` keeps codes of 600
    /// and more this way).
    pub const fn set_status_code_unchecked(&mut self, code: i64) {
        self.status_code = code;
    }

    /// `withProtocolVersion($version)`, with the check that can throw.
    pub fn try_with_protocol_version(&self, version: &[u8]) -> Result<Self, Thrown> {
        Ok(self
            .message
            .with_protocol_version(version)?
            .map_or_else(|| self.clone(), |message| self.with_message(message)))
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
}

/// `$body !== '' && $body !== null` is false.
pub fn is_empty_body(body: &StreamSource) -> bool {
    match body {
        StreamSource::Value(Value::Null) => true,
        StreamSource::Value(Value::String(s)) => s.as_bytes().is_empty(),
        _ => false,
    }
}

/// `assertStatusCodeRange($statusCode)`.
fn assert_status_code_range(status_code: i64) -> Result<(), Thrown> {
    if (100..600).contains(&status_code) {
        return Ok(());
    }
    Err(exception::invalid_argument(
        "Status code must be an integer value between 1xx and 5xx.",
    ))
}

/// `assertReasonPhrase($reasonPhrase)`.
fn assert_reason_phrase(reason_phrase: &[u8]) -> Result<(), Thrown> {
    if rfc9112::is_valid_reason_phrase(reason_phrase) {
        return Ok(());
    }
    Err(exception::invalid_argument(
        "Reason phrase must not contain invalid control characters.",
    ))
}

impl MessageInterface for Response {
    fn get_protocol_version(&self) -> PhpString {
        self.message.protocol_version()
    }

    /// An invalid version, which upstream throws for, leaves the response
    /// as it is; [`Response::try_with_protocol_version`] reports it.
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

impl ResponseInterface for Response {
    fn get_status_code(&self) -> i64 {
        self.status_code
    }

    fn with_status(&self, code: i64, reason_phrase: &[u8]) -> Result<Self, Thrown> {
        assert_status_code_range(code)?;
        let reason_phrase = match (reason_phrase, phrase(code)) {
            (b"", Some(phrase)) => PhpString::from(phrase),
            (reason, _) => PhpString::from(reason),
        };
        assert_reason_phrase(reason_phrase.as_bytes())?;
        Ok(Self {
            status_code: code,
            reason_phrase,
            ..self.clone()
        })
    }

    fn get_reason_phrase(&self) -> PhpString {
        self.reason_phrase.clone()
    }
}
