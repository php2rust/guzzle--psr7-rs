//! Port of MessageParser.php: parsing HTTP/1 request and response
//! messages (`@internal` upstream; [`crate::message`] is the public API).
//!
//! The start line and header patterns are upstream's PCRE patterns, run
//! with php2rust-regex. `createUri()` runs `new Uri()` in an `ErrorScope`
//! that silences `E_USER_DEPRECATED`: here a deprecation handler that drops
//! them for the call.
//!
//! Upstream: guzzlehttp/psr7 src/MessageParser.php

use std::str;
use std::sync::LazyLock;

use php2rs_compatibility_tools::regex::{Groups, Pcre, PcreError};
use php2rs_compatibility_tools::value::{Key, PhpArray, PhpString, Thrown, Value};
use psr_http_message::{RequestInterface, Uri as PsrUri};
use symfony_deprecation_contracts::{Deprecation, with_handler};

use crate::request::Request;
use crate::response::Response;
use crate::uri::Uri;
use crate::utils::{self, StreamSource};
use crate::{diagnostic_value, exception, rfc9112};

/// `Rfc9110::TOKEN_PATTERN`.
const TOKEN_PATTERN: &str = r"[!#$%&'*+.^_`|~0-9A-Za-z-]+";
/// `Rfc9110::FIELD_VALUE_PATTERN`.
const FIELD_VALUE_PATTERN: &str = r"[\x09\x20-\x7E\x80-\xFF]*";
/// `Rfc9112::PROTOCOL_VERSION_PATTERN`.
const PROTOCOL_VERSION_PATTERN: &str = r"\d+(?:\.\d+)?";
/// `Rfc9112::REQUEST_TARGET_PATTERN`.
const REQUEST_TARGET_PATTERN: &str = r"[^\x00-\x20\x7F]+";
/// `Rfc9112::HEADER_REGEX`.
const HEADER_REGEX: &str = "(^([^()<>@,;:\\\\\"/[\\]?={}\\x01-\\x20\\x7F]++):[ \\t]*+((?:[ \\t]*+[\\x21-\\x7E\\x80-\\xFF]++)*+)[ \\t]*+\\r?\\n)m";
/// `Rfc9112::HEADER_FOLD_REGEX`.
const HEADER_FOLD_REGEX: &str = "(\\r?\\n[ \\t]++)";

type Compiled = LazyLock<Result<Pcre, PcreError>>;

static MESSAGE_SPLIT: Compiled = LazyLock::new(|| Pcre::new(b"/\r?\n\r?\n/"));
static LINE_SPLIT: Compiled = LazyLock::new(|| Pcre::new(b"/\r?\n/"));
static VERSION: Compiled = LazyLock::new(|| {
    Pcre::new(
        format!(
            r"/(?:^HTTP\/|^{TOKEN_PATTERN} {REQUEST_TARGET_PATTERN} HTTP\/)({PROTOCOL_VERSION_PATTERN})/i"
        )
        .as_bytes(),
    )
});
static HEADER: Compiled = LazyLock::new(|| Pcre::new(HEADER_REGEX.as_bytes()));
static HEADER_FOLD: Compiled = LazyLock::new(|| Pcre::new(HEADER_FOLD_REGEX.as_bytes()));
static REQUEST_LINE: Compiled = LazyLock::new(|| {
    Pcre::new(
        format!(
            r"/^(?P<method>{TOKEN_PATTERN}) (?P<target>{REQUEST_TARGET_PATTERN}) HTTP\/(?P<version>{PROTOCOL_VERSION_PATTERN})$/D"
        )
        .as_bytes(),
    )
});
static STATUS_LINE: Compiled = LazyLock::new(|| {
    Pcre::new(
        format!(
            r"/^HTTP\/(?P<version>{PROTOCOL_VERSION_PATTERN}) (?P<status>[1-5][0-9]{{2}})(?: (?P<reason>{FIELD_VALUE_PATTERN}))?$/D"
        )
        .as_bytes(),
    )
});

/// A message as [`parse_message`] splits it.
#[derive(Debug, Clone)]
pub struct ParsedMessage {
    /// `start-line`.
    pub start_line: PhpString,
    /// `headers`: each name as given, with its values (a list).
    pub headers: PhpArray,
    /// `body`.
    pub body: PhpString,
}

/// A compiled pattern, or the `RuntimeException` upstream throws when
/// `preg_*()` fails.
fn pattern<'a>(compiled: &'a Compiled, what: &str) -> Result<&'a Pcre, Thrown> {
    compiled
        .as_ref()
        .map_err(|e| exception::runtime(format!("{what}: {e}")))
}

/// The groups of the first match at or after `offset`, or the
/// `RuntimeException` of a failed `preg_*()` call.
fn captures(
    compiled: &Compiled,
    subject: &[u8],
    offset: usize,
    what: &str,
) -> Result<Option<Groups>, Thrown> {
    pattern(compiled, what)?
        .captures_from(subject, offset)
        .map_err(|e| exception::runtime(format!("{what}: {e}")))
}

/// Group `i` of a match.
fn group<'a>(subject: &'a [u8], groups: &Groups, i: usize) -> Option<&'a [u8]> {
    groups
        .get(i)
        .copied()
        .flatten()
        .map(|(start, end)| &subject[start..end])
}

/// The two parts of a subject split at a match.
type Halves<'a> = (&'a [u8], &'a [u8]);

/// `preg_split($pattern, $subject, 2)`.
fn split2<'a>(
    compiled: &Compiled,
    subject: &'a [u8],
    what: &str,
) -> Result<Option<Halves<'a>>, Thrown> {
    Ok(captures(compiled, subject, 0, what)?
        .and_then(|groups| groups.first().copied().flatten())
        .map(|(start, end)| (&subject[..start], &subject[end..])))
}

/// `MessageParser::parseMessage($message)`: the start line, headers and
/// body of an HTTP message.
pub fn parse_message(message: &[u8]) -> Result<ParsedMessage, Thrown> {
    if message.is_empty() || message == b"0" {
        return Err(exception::invalid_argument("Invalid message"));
    }
    let start = message
        .iter()
        .position(|b| !matches!(b, b'\r' | b'\n'))
        .unwrap_or(message.len());
    let message = &message[start..];
    let Some((raw_headers, body)) =
        split2(&MESSAGE_SPLIT, message, "Unable to split HTTP message")?
    else {
        return Err(exception::invalid_argument(
            "Invalid message: Missing header delimiter",
        ));
    };
    // Put back the delimiter split off.
    let mut raw_headers = raw_headers.to_vec();
    raw_headers.extend_from_slice(b"\r\n");
    let Some((start_line, rest)) = split2(
        &LINE_SPLIT,
        &raw_headers,
        "Unable to split HTTP message headers",
    )?
    else {
        return Err(exception::invalid_argument(
            "Invalid message: Missing status line",
        ));
    };
    let start_line = start_line.to_vec();
    let mut raw_headers = rest.to_vec();

    let version = captures(&VERSION, &start_line, 0, "Unable to parse HTTP start line")?;
    if version.is_some_and(|groups| group(&start_line, &groups, 1) == Some(b"1.0")) {
        // Header folding is deprecated for HTTP/1.1, but allowed in HTTP/1.0.
        raw_headers = pattern(&HEADER_FOLD, "Unable to unfold HTTP headers")?
            .replace(&raw_headers, b" ")
            .map_err(|e| exception::runtime(format!("Unable to unfold HTTP headers: {e}")))?;
    }

    let mut lines = Vec::new();
    let mut offset = 0;
    while offset <= raw_headers.len() {
        let Some(groups) = captures(
            &HEADER,
            &raw_headers,
            offset,
            "Unable to parse HTTP headers",
        )?
        else {
            break;
        };
        let Some((_, end)) = groups.first().copied().flatten() else {
            break;
        };
        let name = group(&raw_headers, &groups, 1).unwrap_or_default().to_vec();
        let value = group(&raw_headers, &groups, 2).unwrap_or_default().to_vec();
        lines.push((name, value));
        offset = end.max(offset + 1);
    }

    // If these are not the same, one line did not match: an invalid header.
    // `substr_count($rawHeaders, "\n")`: one less than the pieces between them.
    let newlines = raw_headers.split(|&b| b == b'\n').count() - 1;
    if lines.len() != newlines {
        let folded = captures(
            &HEADER_FOLD,
            &raw_headers,
            0,
            "Unable to inspect HTTP header folding",
        )?;
        if folded.is_some() {
            return Err(exception::invalid_argument(
                "Invalid header syntax: Obsolete line folding",
            ));
        }
        return Err(exception::invalid_argument("Invalid header syntax"));
    }

    let mut headers = PhpArray::new();
    for (name, value) in lines {
        let key = Key::from(PhpString::from(name));
        let value = Value::String(PhpString::from(value));
        match headers.get_mut(&key) {
            Some(Value::Array(values)) => {
                let _ = values.push(value);
            }
            _ => headers.insert(key, Value::Array(PhpArray::list([value]))),
        }
    }

    Ok(ParsedMessage {
        start_line: PhpString::from(start_line),
        headers,
        body: PhpString::from(body),
    })
}

/// `MessageParser::parseRequestUri($path, $headers)`: the URI of a
/// request from its origin-form target and `Host` header.
pub fn parse_request_uri(path: &[u8], headers: &PhpArray) -> Result<PhpString, Thrown> {
    let Some(host) = host_from_headers(headers)? else {
        // Without a host no full URI can be built: leading slashes are
        // collapsed so the target cannot be read as a network-path
        // reference with its own authority.
        return Ok(PhpString::from(normalize_path_for_origin_form(path)));
    };
    let (authority_host, port) = parse_host_header_authority(&host)?;
    let mut uri = scheme_for(port).to_vec();
    uri.extend_from_slice(b"://");
    uri.extend_from_slice(&compose_authority(&authority_host, port));
    uri.push(b'/');
    let start = path.iter().position(|&b| b != b'/').unwrap_or(path.len());
    uri.extend_from_slice(&path[start..]);
    Ok(PhpString::from(uri))
}

/// `https` for port 443, else `http`.
const fn scheme_for(port: Option<i64>) -> &'static [u8] {
    match port {
        Some(443) => b"https",
        _ => b"http",
    }
}

/// `MessageParser::normalizePathForOriginForm($path)`.
fn normalize_path_for_origin_form(path: &[u8]) -> Vec<u8> {
    if path.starts_with(b"//") {
        let start = path.iter().position(|&b| b != b'/').unwrap_or(path.len());
        let mut normalized = b"/".to_vec();
        normalized.extend_from_slice(&path[start..]);
        return normalized;
    }
    path.to_vec()
}

/// `MessageParser::parseHostHeaderAuthority($authority)`.
fn parse_host_header_authority(authority: &[u8]) -> Result<(Vec<u8>, Option<i64>), Thrown> {
    rfc9112::parse_host_header(authority)
        .ok_or_else(|| exception::invalid_argument("Invalid request string"))
}

/// `MessageParser::composeAuthority($host, $port)`.
fn compose_authority(host: &[u8], port: Option<i64>) -> Vec<u8> {
    let mut authority = host.to_vec();
    if let Some(port) = port {
        authority.extend_from_slice(format!(":{port}").as_bytes());
    }
    authority
}

/// `MessageParser::getHostFromHeaders($headers)`: the single `Host`
/// value, checked.
fn host_from_headers(headers: &PhpArray) -> Result<Option<Vec<u8>>, Thrown> {
    let Some(host) = single_host_header(headers)? else {
        return Ok(None);
    };
    parse_host_header_authority(&host)?;
    Ok(Some(host))
}

/// `MessageParser::getSingleHostHeader($headers)`.
fn single_host_header(headers: &PhpArray) -> Result<Option<Vec<u8>>, Thrown> {
    let invalid = || exception::invalid_argument("Invalid request string");
    let mut host = None;
    for (name, values) in headers.iter() {
        if utils::ascii_to_lower(&name.bytes()) != b"host" {
            continue;
        }
        let Value::Array(values) = values else {
            return Err(invalid());
        };
        if host.is_some() || values.len() != 1 {
            return Err(invalid());
        }
        host = values.values().next().cloned();
    }
    match host {
        None => Ok(None),
        Some(Value::String(host)) => Ok(Some(host.as_bytes().to_vec())),
        Some(_) => Err(invalid()),
    }
}

/// `MessageParser::parseRequestAuthorityUri($headers)`.
fn parse_request_authority_uri(headers: &PhpArray) -> Result<Vec<u8>, Thrown> {
    let Some(host) = host_from_headers(headers)? else {
        return Ok(Vec::new());
    };
    let (authority_host, port) = parse_host_header_authority(&host)?;
    let mut uri = scheme_for(port).to_vec();
    uri.extend_from_slice(b"://");
    uri.extend_from_slice(&compose_authority(&authority_host, port));
    Ok(uri)
}

/// `MessageParser::parseRequest($message)`: a request from an HTTP
/// request message. The target must be in origin, absolute (without
/// userinfo), authority (`CONNECT`) or asterisk (`OPTIONS`) form.
pub fn parse_request(message: &[u8]) -> Result<Request, Thrown> {
    let data = parse_message(message)?;
    let line = data.start_line.as_bytes();
    let Some(groups) = captures(&REQUEST_LINE, line, 0, "Unable to parse request start line")?
    else {
        return Err(exception::invalid_argument("Invalid request string"));
    };
    let method = group(line, &groups, 1).unwrap_or_default();
    let target = group(line, &groups, 2).unwrap_or_default();
    let version = group(line, &groups, 3).unwrap_or_default();
    host_from_headers(&data.headers)?;
    let body = || Some(StreamSource::from(data.body.clone()));

    if target.starts_with(b"/") {
        let uri = create_uri(parse_request_uri(target, &data.headers)?.as_bytes())?;
        return Request::new(method, uri, &data.headers, body(), version);
    }
    if let Some(uri) = parse_absolute_form_request_target(target)? {
        return Request::new(method, uri, &data.headers, body(), version)?
            .with_request_target(target);
    }
    if rfc9112::is_asterisk_form_request_target(method, target) {
        let uri = create_uri(&parse_request_authority_uri(&data.headers)?)?;
        return Request::new(method, uri, &data.headers, body(), version)?
            .with_request_target(target);
    }
    if let Some(uri) = parse_connect_authority_form_request_target(method, target)? {
        return Request::new(method, uri, &data.headers, body(), version)?
            .with_request_target(target);
    }
    Err(exception::invalid_argument("Invalid request string"))
}

/// `Ok(None)` for an `InvalidArgumentException` (upstream's `catch`).
fn none_on_invalid_argument<T>(result: Result<T, Thrown>) -> Result<Option<T>, Thrown> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(e) if exception::instance_of(&e, "InvalidArgumentException") => Ok(None),
        Err(e) => Err(e),
    }
}

/// `MessageParser::parseAbsoluteFormRequestTarget($target)`.
fn parse_absolute_form_request_target(target: &[u8]) -> Result<Option<PsrUri>, Thrown> {
    if !rfc9112::is_absolute_form_request_target(target) {
        return Ok(None);
    }
    let after = target
        .windows(2)
        .position(|w| w == b"//")
        .map_or(&[][..], |i| &target[i + 2..]);
    let authority_len = after
        .iter()
        .position(|b| matches!(b, b'/' | b'?' | b'#'))
        .unwrap_or(after.len());
    // RFC 9110 deprecates userinfo in message target URIs: it can obscure
    // the authority.
    if after[..authority_len].contains(&b'@') {
        return Ok(None);
    }
    let Some(uri) = none_on_invalid_argument(create_uri(target))? else {
        return Ok(None);
    };
    let host = uri.get_host();
    if host.as_bytes().is_empty() {
        return Ok(None);
    }
    let authority = compose_authority(host.as_bytes(), uri.get_port());
    if none_on_invalid_argument(parse_host_header_authority(&authority))?.is_none() {
        return Ok(None);
    }
    Ok(Some(uri))
}

/// `MessageParser::parseConnectAuthorityFormRequestTarget($method,
/// $target)`.
fn parse_connect_authority_form_request_target(
    method: &[u8],
    target: &[u8],
) -> Result<Option<PsrUri>, Thrown> {
    if !rfc9112::is_connect_authority_form_request_target(method, target) {
        return Ok(None);
    }
    let Some((host, Some(port))) = rfc9112::parse_host_header(target) else {
        return Ok(None);
    };
    let mut uri = b"//".to_vec();
    uri.extend_from_slice(&compose_authority(&host, Some(port)));
    none_on_invalid_argument(create_uri(&uri))
}

/// `MessageParser::createUri($uri)`: `new Uri($uri)` without the
/// deprecations a peer could otherwise raise.
pub fn create_uri(uri: &[u8]) -> Result<PsrUri, Thrown> {
    with_handler(|_: &Deprecation| {}, || Uri::new(uri))
}

/// `MessageParser::parseResponse($message)`: a response from an HTTP
/// response message.
pub fn parse_response(message: &[u8]) -> Result<Response, Thrown> {
    let data = parse_message(message)?;
    let line = data.start_line.as_bytes();
    let Some(groups) = captures(&STATUS_LINE, line, 0, "Unable to parse response start line")?
    else {
        return Err(exception::invalid_argument(format!(
            "Invalid response string: {}",
            diagnostic_value::escape(line)
        )));
    };
    let version = group(line, &groups, 1).unwrap_or_default();
    let status = group(line, &groups, 2)
        .and_then(|s| str::from_utf8(s).ok())
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or_default();
    let reason = group(line, &groups, 3);
    Response::new(
        status,
        &data.headers,
        Some(StreamSource::from(data.body.clone())),
        version,
        reason,
    )
}
