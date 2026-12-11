//! Port of Rfc9112.php: HTTP/1.1 message syntax (RFC 9112) checks.
//!
//! Upstream: guzzlehttp/psr7 src/Rfc9112.php

use crate::{rfc3986, rfc9110};

/// `Rfc9112::isValidProtocolVersion($version)`: `\d+(?:\.\d+)?`.
pub fn is_valid_protocol_version(version: &[u8]) -> bool {
    let digits = |s: &[u8]| !s.is_empty() && s.iter().all(u8::is_ascii_digit);
    version.iter().position(|&b| b == b'.').map_or_else(
        || digits(version),
        |dot| digits(&version[..dot]) && digits(&version[dot + 1..]),
    )
}

/// `Rfc9112::isValidRequestTarget($target)`: no controls, SP or DEL.
pub fn is_valid_request_target(target: &[u8]) -> bool {
    !target.is_empty() && target.iter().all(|&b| b > 0x20 && b != 0x7f)
}

/// `Rfc9112::isValidReasonPhrase($reasonPhrase)`.
pub fn is_valid_reason_phrase(reason_phrase: &[u8]) -> bool {
    rfc9110::is_field_value(reason_phrase)
}

/// `Rfc9112::parseHostHeader($authority)`: the host and port of a Host
/// header value, or `None` when it is invalid.
pub fn parse_host_header(authority: &[u8]) -> Option<(Vec<u8>, Option<i64>)> {
    if authority.is_empty() {
        return None;
    }
    let mut host = authority;
    let mut port = None;
    if authority.starts_with(b"[") {
        let closing = authority.iter().position(|&b| b == b']')?;
        host = &authority[..=closing];
        let remainder = &authority[closing + 1..];
        if !remainder.is_empty() {
            port = Some(parse_port(remainder.strip_prefix(b":")?)?);
        }
    } else if let Some(colon) = authority.iter().position(|&b| b == b':') {
        host = &authority[..colon];
        port = Some(parse_port(&authority[colon + 1..])?);
    }
    if host.is_empty() || !rfc3986::is_valid_host(host) {
        return None;
    }
    Some((host.to_vec(), port))
}

/// `Rfc9112::isAbsoluteFormRequestTarget($target)`: a scheme then `://`.
pub fn is_absolute_form_request_target(target: &[u8]) -> bool {
    let Some((first, rest)) = target.split_first() else {
        return false;
    };
    if !first.is_ascii_alphabetic() {
        return false;
    }
    let scheme = rest
        .iter()
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-'))
        .count();
    rest[scheme..].starts_with(b"://")
}

/// `Rfc9112::isAsteriskFormRequestTarget($method, $target)`.
pub fn is_asterisk_form_request_target(method: &[u8], target: &[u8]) -> bool {
    method == b"OPTIONS" && target == b"*"
}

/// `Rfc9112::isConnectAuthorityFormRequestTarget($method, $target)`.
pub fn is_connect_authority_form_request_target(method: &[u8], target: &[u8]) -> bool {
    method == b"CONNECT" && !target.iter().any(|b| matches!(b, b'/' | b'?' | b'#'))
}

/// `Rfc9112::parsePort($port)`: a valid port other than 0, or `None`.
pub fn parse_port(port: &[u8]) -> Option<i64> {
    if !rfc3986::is_valid_port(port) {
        return None;
    }
    let parsed = rfc3986::parse_digits(rfc3986::trim_leading_zeros(port));
    (parsed != 0).then_some(parsed)
}
