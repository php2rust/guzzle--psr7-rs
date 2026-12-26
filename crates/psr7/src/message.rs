//! Port of Message.php: converting messages to strings, summarizing and
//! rewinding bodies, and parsing messages ([`crate::message_parser`]).
//!
//! `toString()` tells requests and responses apart with `instanceof`;
//! here the caller says which one it has ([`AnyMessage`]).
//!
//! Upstream: guzzlehttp/psr7 src/Message.php

use std::str;
use std::sync::LazyLock;

use php2rs_compatibility_tools::regex::{Pcre, PcreError};
use php2rs_compatibility_tools::value::{PhpArray, PhpString, Thrown};
use psr_http_message::{
    MessageInterface, RequestInterface, ResponseInterface, StreamInterface, Uri as PsrUri, Whence,
};

pub use crate::message_parser::ParsedMessage;
use crate::request::Request;
use crate::response::Response;
use crate::{exception, message_parser, uri, utils};

/// `Message::DEFAULT_BODY_SUMMARY_TRUNCATE_AT`.
const DEFAULT_BODY_SUMMARY_TRUNCATE_AT: i64 = 120;

/// The characters `toString()` trims from a request line.
const TRIMMED: &[u8] = b" \n\r\t\0\x0B";

/// A message as `toString()` sees it: a request, a response, or another
/// `MessageInterface`, which it rejects.
#[derive(Clone, Copy)]
pub enum AnyMessage<'a> {
    /// A `RequestInterface`.
    Request(&'a dyn RequestInterface),
    /// A `ResponseInterface`.
    Response(&'a dyn ResponseInterface),
    /// Any other `MessageInterface`.
    Other(&'a dyn MessageInterface),
}

impl<'a> From<&'a Request> for AnyMessage<'a> {
    fn from(request: &'a Request) -> Self {
        Self::Request(request)
    }
}

impl<'a> From<&'a Response> for AnyMessage<'a> {
    fn from(response: &'a Response) -> Self {
        Self::Response(response)
    }
}

/// `Message::toString($message)`: the HTTP/1 form of a message. A
/// request without a `Host` header gets one from its URI.
pub fn to_string(message: AnyMessage<'_>) -> Result<PhpString, Thrown> {
    let (mut msg, message): (Vec<u8>, &dyn MessageInterface) = match message {
        AnyMessage::Request(request) => {
            let mut line = request.get_method().as_bytes().to_vec();
            line.push(b' ');
            line.extend_from_slice(request.get_request_target().as_bytes());
            let mut msg = trim(&line).to_vec();
            msg.extend_from_slice(b" HTTP/");
            msg.extend_from_slice(request.get_protocol_version().as_bytes());
            if !request.has_header(b"host") {
                msg.extend_from_slice(b"\r\nHost: ");
                msg.extend_from_slice(&host_header_from_uri(&request.get_uri())?);
            }
            (msg, request)
        }
        AnyMessage::Response(response) => {
            let mut msg = b"HTTP/".to_vec();
            msg.extend_from_slice(response.get_protocol_version().as_bytes());
            msg.extend_from_slice(format!(" {} ", response.get_status_code()).as_bytes());
            msg.extend_from_slice(response.get_reason_phrase().as_bytes());
            (msg, response)
        }
        AnyMessage::Other(_) => {
            return Err(exception::invalid_argument("Unknown message type"));
        }
    };
    for (name, values) in message.get_headers() {
        if utils::ascii_to_lower(name.as_bytes()) == b"set-cookie" {
            for value in values {
                push_header(&mut msg, name.as_bytes(), value.as_bytes());
            }
        } else {
            let values: Vec<&[u8]> = values.iter().map(PhpString::as_bytes).collect();
            push_header(&mut msg, name.as_bytes(), &values.join(&b", "[..]));
        }
    }
    msg.extend_from_slice(b"\r\n\r\n");
    msg.extend_from_slice(message.get_body().to_php_string()?.as_bytes());
    Ok(PhpString::from(msg))
}

/// `"\r\n{$name}: ".$value`.
fn push_header(msg: &mut Vec<u8>, name: &[u8], value: &[u8]) {
    msg.extend_from_slice(b"\r\n");
    msg.extend_from_slice(name);
    msg.extend_from_slice(b": ");
    msg.extend_from_slice(value);
}

/// `trim($s, " \n\r\t\0\x0B")`.
fn trim(s: &[u8]) -> &[u8] {
    let start = s
        .iter()
        .position(|b| !TRIMMED.contains(b))
        .unwrap_or(s.len());
    let end = s
        .iter()
        .rposition(|b| !TRIMMED.contains(b))
        .map_or(start, |i| i + 1);
    &s[start..end.max(start)]
}

/// `Message::hostHeaderFromUri($uri)`.
fn host_header_from_uri(uri: &PsrUri) -> Result<Vec<u8>, Thrown> {
    let host = uri.get_host();
    let host = host.as_bytes();
    if host.is_empty() {
        return Ok(Vec::new());
    }
    uri::assert_valid_host(host)?;
    // A Uri has already raised the deprecation for its own host.
    if !uri::is_guzzle_uri(uri) {
        uri::deprecate_non_ascii_host(host);
    }
    let mut host = host.to_vec();
    if let Some(port) = uri.get_port() {
        host.extend_from_slice(format!(":{port}").as_bytes());
    }
    Ok(host)
}

static VALID_UTF8: LazyLock<Result<Pcre, PcreError>> =
    LazyLock::new(|| Pcre::new(br"/[^\pL\pM\pN\pP\pS\pZ\n\r\t]/u"));

/// `Message::bodySummary($message, $truncateAt)`: the start of the body.
///
/// The start of a readable, seekable body (120 bytes for `None`), with
/// ` (truncated...)` when there is more; `None` when the body is empty or
/// not printable. The body is
/// read from its start and left at the position it had.
pub fn body_summary(
    message: &dyn MessageInterface,
    truncate_at: Option<i64>,
) -> Result<Option<PhpString>, Thrown> {
    let truncate_at = truncate_at.unwrap_or(DEFAULT_BODY_SUMMARY_TRUNCATE_AT);
    let body = message.get_body();
    if !body.is_seekable() || !body.is_readable() {
        return Ok(None);
    }
    let size = body.get_size()?;
    if size == Some(0) {
        return Ok(None);
    }
    let position = body.tell()?;
    let summary = read_summary(&*body, size, truncate_at);
    let restored = body.seek(position, Whence::Set);
    let summary = match (summary, restored) {
        (Ok(summary), Ok(())) => summary,
        (Err(e), Ok(())) | (Ok(_), Err(e)) => return Err(e),
        // An exception thrown in `finally` replaces the one in flight,
        // which becomes its previous exception.
        (Err(first), Err(e)) => return Err(e.append_previous(first)),
    };
    // Any printable character, Unicode included: letters, marks, numbers,
    // punctuation, symbols and separators.
    let printable = VALID_UTF8
        .as_ref()
        .is_ok_and(|pattern| matches!(pattern.is_match(&summary), Ok(false)));
    Ok(printable.then(|| PhpString::from(summary)))
}

/// The `try` block of `bodySummary()`: the summary, read from the start.
fn read_summary(
    body: &dyn StreamInterface,
    size: Option<i64>,
    truncate_at: i64,
) -> Result<Vec<u8>, Thrown> {
    body.rewind()?;
    let mut summary = body.read(truncate_at)?.as_bytes().to_vec();
    let lookahead = if size.is_none() {
        body.read(3)?.as_bytes().to_vec()
    } else {
        Vec::new()
    };
    if size.is_some_and(|size| size > truncate_at) || !lookahead.is_empty() {
        if str::from_utf8(&summary).is_err() {
            let lookahead = if lookahead.is_empty() {
                body.read(3)?.as_bytes().to_vec()
            } else {
                lookahead
            };
            summary = trim_trailing_incomplete_utf8_character(&summary, &lookahead).to_vec();
        }
        summary.extend_from_slice(b" (truncated...)");
    }
    Ok(summary)
}

/// `Message::trimTrailingIncompleteUtf8Character($summary, $lookahead)`:
/// drops a UTF-8 sequence cut short at the end, when the lookahead
/// completes it into a valid character.
fn trim_trailing_incomplete_utf8_character<'a>(summary: &'a [u8], lookahead: &[u8]) -> &'a [u8] {
    let length = summary.len();
    if length == 0 {
        return summary;
    }
    let Some(start) = summary.iter().rposition(|&b| !(0x80..=0xbf).contains(&b)) else {
        return summary;
    };
    let expected_length = match summary[start] {
        0xc2..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf4 => 4,
        _ => return summary,
    };
    let available_length = length - start;
    if available_length >= expected_length {
        return summary;
    }
    let mut sequence = summary[start..].to_vec();
    let needed = expected_length - available_length;
    sequence.extend_from_slice(&lookahead[..needed.min(lookahead.len())]);
    if sequence.len() != expected_length || str::from_utf8(&sequence).is_err() {
        return summary;
    }
    &summary[..start]
}

/// `Message::rewindBody($message)`: rewinds the body when `tell()` is not
/// 0.
pub fn rewind_body(message: &dyn MessageInterface) -> Result<(), Thrown> {
    let body = message.get_body();
    if body.tell()? != 0 {
        body.rewind()?;
    }
    Ok(())
}

/// `Message::parseMessage($message)`: the start line, headers and body of
/// an HTTP message.
pub fn parse_message(message: &[u8]) -> Result<ParsedMessage, Thrown> {
    message_parser::parse_message(message)
}

/// `Message::parseRequestUri($path, $headers)`: the URI of a request from
/// its start-line path and `Host` header (`https` for port 443).
pub fn parse_request_uri(path: &[u8], headers: &PhpArray) -> Result<PhpString, Thrown> {
    message_parser::parse_request_uri(path, headers)
}

/// `Message::parseRequest($message)`: a request from a request message.
pub fn parse_request(message: &[u8]) -> Result<Request, Thrown> {
    message_parser::parse_request(message)
}

/// `Message::parseResponse($message)`: a response from a response
/// message.
pub fn parse_response(message: &[u8]) -> Result<Response, Thrown> {
    message_parser::parse_response(message)
}
