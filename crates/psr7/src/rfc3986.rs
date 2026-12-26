//! Port of Rfc3986.php: URI grammar checks of RFC 3986 and the RFC 5952
//! canonical form of IPv6 addresses.
//!
//! The regular expressions upstream uses are byte classes and run as
//! byte checks here.
//!
//! Upstream: guzzlehttp/psr7 src/Rfc3986.php

use std::iter;

use php2rs_compatibility_tools::value::{Thrown, net};

use crate::exception;

/// `Rfc3986::CHAR_SUB_DELIMS` as bytes.
pub const SUB_DELIMS: &[u8] = b"!$&'()*+,;=";

/// Whether `byte` is an RFC 3986 unreserved character
/// (`Rfc3986::CHAR_UNRESERVED`).
pub const fn is_unreserved(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.' | b'~')
}

/// Whether `byte` is a sub-delimiter (`Rfc3986::CHAR_SUB_DELIMS`).
pub fn is_sub_delim(byte: u8) -> bool {
    SUB_DELIMS.contains(&byte)
}

/// Whether `bytes` starts with two hex digits (`Rfc3986::HEX_OCTET`).
pub const fn starts_with_hex_octet(bytes: &[u8]) -> bool {
    bytes.len() >= 2 && bytes[0].is_ascii_hexdigit() && bytes[1].is_ascii_hexdigit()
}

/// `Rfc3986::isValidScheme($scheme)`.
pub fn is_valid_scheme(scheme: &[u8]) -> bool {
    match scheme.split_first() {
        None => true,
        Some((first, rest)) => {
            first.is_ascii_alphabetic()
                && rest
                    .iter()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'-'))
        }
    }
}

/// `Rfc3986::isValidHost($host)`.
pub fn is_valid_host(host: &[u8]) -> bool {
    if host.is_empty() {
        return true;
    }
    if host
        .iter()
        .any(|&b| b <= 0x20 || matches!(b, 0x7f | b'/' | b'?' | b'#' | b'@' | b'\\'))
    {
        return false;
    }
    if host.contains(&b'[') || host.contains(&b']') {
        return is_valid_ip_literal_host(host);
    }
    if host.contains(&b':') {
        return false;
    }
    !host.contains(&b'%') || has_valid_host_percent_encoding(host)
}

/// `Rfc3986::isValidPort($port)`: decimal digits of a value from 0 to
/// 65535, leading zeros allowed.
pub fn is_valid_port(port: &[u8]) -> bool {
    if port.is_empty() || !port.iter().all(u8::is_ascii_digit) {
        return false;
    }
    let normalized = trim_leading_zeros(port);
    if normalized.is_empty() {
        return true;
    }
    normalized.len() <= 5 && parse_digits(normalized) <= 0xffff
}

/// `ltrim($digits, '0')`.
pub fn trim_leading_zeros(digits: &[u8]) -> &[u8] {
    let zeros = digits.iter().take_while(|&&b| b == b'0').count();
    &digits[zeros..]
}

/// `(int) $digits` of at most a few ASCII digits.
pub fn parse_digits(digits: &[u8]) -> i64 {
    digits.iter().fold(0_i64, |n, &b| {
        n.saturating_mul(10).saturating_add(i64::from(b - b'0'))
    })
}

/// `Rfc3986::canonicalizeIpv6($address)`.
pub fn canonicalize_ipv6(address: &[u8]) -> Result<String, Thrown> {
    try_canonicalize_ipv6(address)
        .ok_or_else(|| exception::invalid_argument("Invalid IPv6 address"))
}

/// `Rfc3986::tryCanonicalizeIpv6($address)`: the RFC 5952 text form of
/// an IPv6 address, or `None` when it is no IPv6 address.
///
/// The form is lowercase, with the longest zero run elided and embedded
/// IPv4 for IPv4-mapped and IPv4-compatible addresses.
pub fn try_canonicalize_ipv6(address: &[u8]) -> Option<String> {
    if !net::validate_ip(address, false, true) {
        return None;
    }
    let words = parse_ipv6_words(address)?;

    // Find the longest run of two or more zero fields; ties keep the
    // leftmost run per RFC 5952 section 4.2.3.
    let mut best_start = 0;
    let mut best_len = 0;
    let mut start = None;
    for (i, &word) in words.iter().enumerate() {
        if word != 0 {
            start = None;
            continue;
        }
        let run_start = *start.get_or_insert(i);
        if i - run_start + 1 > best_len {
            best_start = run_start;
            best_len = i - run_start + 1;
        }
    }
    if best_len < 2 {
        best_len = 0;
    }

    // RFC 5952 section 5: embedded IPv4 notation for IPv4-mapped
    // (::ffff:0:0/96) and IPv4-compatible (::/96) addresses.
    let mixed = best_start == 0 && (best_len == 6 || (best_len == 5 && words[5] == 0xffff));
    let n = if mixed { 6 } else { 8 };
    let mut groups: Vec<String> = words[..n].iter().map(|w| format!("{w:x}")).collect();
    if mixed {
        groups.push(format!(
            "{}.{}.{}.{}",
            words[6] >> 8,
            words[6] & 0xff,
            words[7] >> 8,
            words[7] & 0xff
        ));
    }
    if best_len == 0 {
        return Some(groups.join(":"));
    }
    let head = groups.get(..best_start).unwrap_or_default().join(":");
    let tail = groups
        .get(best_start + best_len..)
        .unwrap_or_default()
        .join(":");
    Some(format!("{head}::{tail}"))
}

/// Mirror of the raw reg-name policy for percent-encoded octets: a
/// malformed sequence or an octet that decodes to a byte the raw grammar
/// rejects (C0 controls, SP, DEL, the delimiters `/ ? # @ \ [ ]`, the
/// port colon and `%` itself) makes the host invalid.
fn has_valid_host_percent_encoding(host: &[u8]) -> bool {
    host.iter().enumerate().all(|(i, &b)| {
        if b != b'%' {
            return true;
        }
        let rest = &host[i + 1..];
        if !starts_with_hex_octet(rest) {
            return false;
        }
        let octet = hex_value(rest[0]) * 16 + hex_value(rest[1]);
        !(octet <= 0x20
            || matches!(
                octet,
                0x23 | 0x25 | 0x2f | 0x3a | 0x3f | 0x40 | 0x5b | 0x5c | 0x5d | 0x7f
            ))
    })
}

const fn hex_value(digit: u8) -> u8 {
    match digit {
        b'0'..=b'9' => digit - b'0',
        b'a'..=b'f' => digit - b'a' + 10,
        b'A'..=b'F' => digit - b'A' + 10,
        _ => 0,
    }
}

/// A bracketed IPv6 or `IPvFuture` literal. RFC 6874 zone identifiers are
/// not supported.
fn is_valid_ip_literal_host(host: &[u8]) -> bool {
    let Some(address) = host.strip_prefix(b"[").and_then(|h| h.strip_suffix(b"]")) else {
        return false;
    };
    if net::validate_ip(address, false, true) {
        return true;
    }
    // `/^v[0-9a-f]+\.[unreserved sub-delims :]+$/iD`
    let Some(rest) = address
        .strip_prefix(b"v")
        .or_else(|| address.strip_prefix(b"V"))
    else {
        return false;
    };
    let hex = rest.iter().take_while(|b| b.is_ascii_hexdigit()).count();
    if hex == 0 || rest.get(hex) != Some(&b'.') {
        return false;
    }
    let tail = &rest[hex + 1..];
    !tail.is_empty()
        && tail
            .iter()
            .all(|&b| is_unreserved(b) || is_sub_delim(b) || b == b':')
}

/// The eight 16-bit fields of an IPv6 address, or `None`.
fn parse_ipv6_words(address: &[u8]) -> Option<Vec<u32>> {
    let mut address = address.to_vec();
    // A dotted-decimal tail is only valid as the final 32 bits, after the
    // final colon: rewrite it into two hexadecimal fields.
    if let Some(dot) = address.iter().position(|&b| b == b'.') {
        let colon = address.iter().rposition(|&b| b == b':')?;
        if colon > dot {
            return None;
        }
        let octets: Vec<&[u8]> = address[colon + 1..].split(|&b| b == b'.').collect();
        if octets.len() != 4 {
            return None;
        }
        let mut bytes = Vec::with_capacity(4);
        for octet in octets {
            if octet.is_empty() || octet.len() > 3 || !octet.iter().all(u8::is_ascii_digit) {
                return None;
            }
            if octet[0] == b'0' && octet != b"0" {
                return None;
            }
            let byte = u32::try_from(parse_digits(octet)).ok()?;
            if byte > 255 {
                return None;
            }
            bytes.push(byte);
        }
        let mut rewritten = address[..=colon].to_vec();
        rewritten.extend_from_slice(format!("{:x}", (bytes[0] << 8) | bytes[1]).as_bytes());
        rewritten.push(b':');
        rewritten.extend_from_slice(format!("{:x}", (bytes[2] << 8) | bytes[3]).as_bytes());
        address = rewritten;
    }

    let halves = split_on(&address, b"::");
    if halves.len() > 2 {
        return None;
    }
    let head = parse_hex_fields(halves[0])?;
    if halves.len() == 1 {
        return (head.len() == 8).then_some(head);
    }
    let tail = parse_hex_fields(halves[1])?;
    // The "::" must elide at least one zero field.
    let elided = 8_usize.checked_sub(head.len() + tail.len())?;
    if elided < 1 {
        return None;
    }
    let mut words = head;
    words.extend(iter::repeat_n(0, elided));
    words.extend(tail);
    Some(words)
}

/// `explode($separator, $bytes)`.
pub fn split_on<'a>(bytes: &'a [u8], separator: &[u8]) -> Vec<&'a [u8]> {
    let mut parts = Vec::new();
    let mut rest = bytes;
    while let Some(i) = find(rest, separator) {
        parts.push(&rest[..i]);
        rest = &rest[i + separator.len()..];
    }
    parts.push(rest);
    parts
}

/// `strpos($haystack, $needle)`.
pub fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn parse_hex_fields(fields: &[u8]) -> Option<Vec<u32>> {
    if fields.is_empty() {
        return Some(Vec::new());
    }
    fields
        .split(|&b| b == b':')
        .map(|field| {
            if field.is_empty() || field.len() > 4 || !field.iter().all(u8::is_ascii_hexdigit) {
                return None;
            }
            Some(
                field
                    .iter()
                    .fold(0, |n, &b| n * 16 + u32::from(hex_value(b))),
            )
        })
        .collect()
}
