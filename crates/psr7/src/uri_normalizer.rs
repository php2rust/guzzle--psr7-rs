//! Port of UriNormalizer.php: normalizing and comparing URIs (RFC 3986
//! section 6).
//!
//! The percent-encoding patterns (`/(?:%[A-Fa-f0-9]{2})++/`, the
//! unreserved octets of `DECODE_UNRESERVED_CHARACTERS` and the malformed
//! `/%(?![A-Fa-f0-9]{2})/`) match single triplets, so they are scanned by
//! hand here. `sort()` of the query pairs is PHP 8's stable sort with its
//! string comparison (numeric strings as numbers, others byte-wise).
//!
//! Upstream: guzzlehttp/psr7 src/UriNormalizer.php

use std::cmp::Ordering;

use php2rs_compatibility_tools::value::numeric::{self, Number};
use php2rs_compatibility_tools::value::{Thrown, url};
use psr_http_message::Uri as PsrUri;

use crate::{rfc3986, uri, uri_resolver, utils};

/// `UriNormalizer::CAPITALIZE_PERCENT_ENCODING`.
pub const CAPITALIZE_PERCENT_ENCODING: i64 = 1;
/// `UriNormalizer::DECODE_UNRESERVED_CHARACTERS`.
pub const DECODE_UNRESERVED_CHARACTERS: i64 = 2;
/// `UriNormalizer::CONVERT_EMPTY_PATH`.
pub const CONVERT_EMPTY_PATH: i64 = 4;
/// `UriNormalizer::REMOVE_DEFAULT_HOST`.
pub const REMOVE_DEFAULT_HOST: i64 = 8;
/// `UriNormalizer::REMOVE_DEFAULT_PORT`.
pub const REMOVE_DEFAULT_PORT: i64 = 16;
/// `UriNormalizer::REMOVE_DOT_SEGMENTS`.
pub const REMOVE_DOT_SEGMENTS: i64 = 32;
/// `UriNormalizer::REMOVE_DUPLICATE_SLASHES`.
pub const REMOVE_DUPLICATE_SLASHES: i64 = 64;
/// `UriNormalizer::SORT_QUERY_PARAMETERS`.
pub const SORT_QUERY_PARAMETERS: i64 = 128;
/// `UriNormalizer::CANONICALIZE_IPV6_HOST`.
pub const CANONICALIZE_IPV6_HOST: i64 = 256;
/// `UriNormalizer::PRESERVING_NORMALIZATIONS`: the normalizations that
/// keep the URI's meaning, the default of [`normalize`].
pub const PRESERVING_NORMALIZATIONS: i64 = CAPITALIZE_PERCENT_ENCODING
    | DECODE_UNRESERVED_CHARACTERS
    | CONVERT_EMPTY_PATH
    | REMOVE_DEFAULT_HOST
    | REMOVE_DEFAULT_PORT
    | REMOVE_DOT_SEGMENTS
    | CANONICALIZE_IPV6_HOST;

/// What a percent-encoding normalization does to a valid triplet.
#[derive(Clone, Copy)]
enum Triplet {
    /// Upper case hex digits.
    Capitalize,
    /// The unreserved character it encodes, else the triplet.
    Decode,
    /// As `Decode`, the character in lower case (hosts).
    DecodeLowercase,
}

/// `UriNormalizer::normalize($uri, $flags)`: the URI with the
/// normalizations of `flags` (a bitmask of the constants) applied.
pub fn normalize(uri: &PsrUri, flags: i64) -> Result<PsrUri, Thrown> {
    let mut uri = uri.clone();
    if flags & CAPITALIZE_PERCENT_ENCODING != 0 {
        uri = normalize_percent_encoding(&uri, Triplet::Capitalize, Triplet::Capitalize)?;
    }
    if flags & DECODE_UNRESERVED_CHARACTERS != 0 {
        uri = normalize_percent_encoding(&uri, Triplet::Decode, Triplet::DecodeLowercase)?;
    }
    if flags & CONVERT_EMPTY_PATH != 0
        && uri.get_path().as_bytes().is_empty()
        && matches!(uri.get_scheme().as_bytes(), b"http" | b"https")
    {
        uri = uri.with_path(b"/")?;
    }
    if flags & REMOVE_DEFAULT_HOST != 0
        && uri.get_scheme().as_bytes() == b"file"
        && uri.get_host().as_bytes() == b"localhost"
    {
        if uri.get_user_info().as_bytes().is_empty() && uri.get_port().is_none() {
            let path = uri::raw_path(&uri);
            if path.starts_with(b"//") {
                // "/." keeps a "//" path unambiguous once the authority is gone.
                let mut guarded = b"/.".to_vec();
                guarded.extend_from_slice(&path);
                uri = uri.with_path(&guarded)?;
            }
        }
        uri = uri.with_host(b"")?;
    }
    if flags & REMOVE_DEFAULT_PORT != 0 && uri.get_port().is_some() && uri::is_default_port(&*uri) {
        uri = uri.with_port(None)?;
    }
    let remove_dot_segments =
        flags & REMOVE_DOT_SEGMENTS != 0 && !uri::is_relative_path_reference(&*uri);
    if remove_dot_segments || flags & REMOVE_DUPLICATE_SLASHES != 0 {
        let mut path = uri::raw_path(&uri);
        if remove_dot_segments {
            path = uri_resolver::remove_dot_segments(&path);
        }
        if flags & REMOVE_DUPLICATE_SLASHES != 0 {
            path = collapse_slashes(&path);
        }
        let guarded = uri_resolver::guarded_path(&uri, &path);
        uri = uri.with_path(&guarded)?;
    }
    if flags & SORT_QUERY_PARAMETERS != 0 && !uri.get_query().as_bytes().is_empty() {
        let query = uri.get_query();
        let mut pairs: Vec<&[u8]> = query.as_bytes().split(|&b| b == b'&').collect();
        pairs.sort_by(|a, b| compare_strings(a, b));
        uri = uri.with_query(&pairs.join(&b'&'))?;
    }
    if flags & CANONICALIZE_IPV6_HOST != 0 {
        uri = canonicalize_ipv6_host(&uri)?;
    }
    Ok(uri)
}

/// `UriNormalizer::isEquivalent($uri1, $uri2, $normalizations)`: whether
/// the two URIs are the same once both are normalized.
pub fn is_equivalent(uri1: &PsrUri, uri2: &PsrUri, normalizations: i64) -> Result<bool, Thrown> {
    Ok(normalize(uri1, normalizations)?.to_php_string()
        == normalize(uri2, normalizations)?.to_php_string())
}

/// `capitalizePercentEncoding()` and `decodeUnreservedCharacters()`: the
/// userinfo and host (when the implementation keeps the normalized form),
/// then the path, query and fragment.
fn normalize_percent_encoding(
    uri: &PsrUri,
    op: Triplet,
    host_op: Triplet,
) -> Result<PsrUri, Thrown> {
    let uri = with_normalized_user_info(uri, op)?;
    let uri = with_normalized_host(&uri, host_op)?;
    let path = normalize_component(&uri::raw_path(&uri), op);
    let uri = with_guarded_path(&uri, &path)?;
    let query = normalize_component(uri.get_query().as_bytes(), op);
    let uri = uri.with_query(&query)?;
    let fragment = normalize_component(uri.get_fragment().as_bytes(), op);
    Ok(uri.with_fragment(&fragment))
}

/// `UriNormalizer::withGuardedPath($uri, $path)`: writes the path only
/// when it changed.
fn with_guarded_path(uri: &PsrUri, path: &[u8]) -> Result<PsrUri, Thrown> {
    if path == uri::raw_path(uri) {
        return Ok(uri.clone());
    }
    uri.with_path(&uri_resolver::guarded_path(uri, path))
}

/// `UriNormalizer::withNormalizedUserInfo($uri, ...)`.
fn with_normalized_user_info(uri: &PsrUri, op: Triplet) -> Result<PsrUri, Thrown> {
    let user_info = uri.get_user_info();
    let user_info = user_info.as_bytes();
    if !user_info.contains(&b'%') {
        return Ok(uri.clone());
    }
    let normalized = normalize_component(user_info, op);
    if normalized == user_info {
        return Ok(uri.clone());
    }
    // Normalization cannot create a colon, so the first one still splits
    // the user from the password.
    let (user, password) = normalized
        .iter()
        .position(|&b| b == b':')
        .map_or((normalized.as_slice(), None), |colon| {
            (&normalized[..colon], Some(&normalized[colon + 1..]))
        });
    // withUserInfo('') removes the userinfo: an empty user cannot be
    // expressed, so the userinfo stays as it is.
    if user.is_empty() {
        return Ok(uri.clone());
    }
    let candidate = uri.with_user_info(user, password)?;
    if candidate.get_user_info().as_bytes() != normalized.as_slice() {
        return Ok(uri.clone());
    }
    Ok(candidate)
}

/// `UriNormalizer::withNormalizedHost($uri, ...)`: bracketed IP-literal
/// hosts are skipped.
fn with_normalized_host(uri: &PsrUri, op: Triplet) -> Result<PsrUri, Thrown> {
    let host = uri.get_host();
    let host = host.as_bytes();
    if host.starts_with(b"[") || !host.contains(&b'%') {
        return Ok(uri.clone());
    }
    let normalized = normalize_component(host, op);
    if normalized == host {
        return Ok(uri.clone());
    }
    let candidate = uri.with_host(&normalized)?;
    if candidate.get_host().as_bytes() != normalized.as_slice() {
        return Ok(uri.clone());
    }
    Ok(candidate)
}

/// Whether `byte` is an ASCII hex digit.
const fn is_hex(byte: u8) -> bool {
    byte.is_ascii_hexdigit()
}

/// `UriNormalizer::normalizePercentEncodingInComponent()`: a component
/// with malformed percent syntax (`%` not followed by two hex digits) is
/// returned unchanged.
fn normalize_component(component: &[u8], op: Triplet) -> Vec<u8> {
    let malformed = component.iter().enumerate().any(|(i, &b)| {
        b == b'%'
            && !(component.get(i + 1).is_some_and(|&h| is_hex(h))
                && component.get(i + 2).is_some_and(|&h| is_hex(h)))
    });
    if malformed {
        return component.to_vec();
    }
    let mut out = Vec::with_capacity(component.len());
    let mut i = 0;
    while i < component.len() {
        let byte = component[i];
        if byte != b'%' {
            out.push(byte);
            i += 1;
            continue;
        }
        let triplet = &component[i..i + 3];
        match op {
            Triplet::Capitalize => out.extend_from_slice(&utils::ascii_to_upper(triplet)),
            Triplet::Decode | Triplet::DecodeLowercase => {
                let decoded = url::rawurldecode(triplet);
                match decoded.as_slice() {
                    [c] if rfc3986::is_unreserved(*c) => {
                        out.push(if matches!(op, Triplet::DecodeLowercase) {
                            c.to_ascii_lowercase()
                        } else {
                            *c
                        });
                    }
                    _ => out.extend_from_slice(triplet),
                }
            }
        }
        i += 3;
    }
    out
}

/// `preg_replace('#//++#', '/', $path)`.
fn collapse_slashes(path: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(path.len());
    for &byte in path {
        if byte == b'/' && out.last() == Some(&b'/') {
            continue;
        }
        out.push(byte);
    }
    out
}

/// PHP 8's `$a <=> $b` for two strings: as numbers when both are
/// numeric, else byte-wise.
fn compare_strings(a: &[u8], b: &[u8]) -> Ordering {
    match (numeric::numeric_value(a), numeric::numeric_value(b)) {
        (Some(x), Some(y)) => {
            let (x, y) = (as_float(x), as_float(y));
            x.partial_cmp(&y).unwrap_or(Ordering::Equal)
        }
        _ => a.cmp(b),
    }
}

/// A PHP number as a float, for comparing an int with a float.
#[expect(
    clippy::cast_precision_loss,
    reason = "PHP compares an int with a float as floats"
)]
const fn as_float(number: Number) -> f64 {
    match number {
        Number::Int(i) => i as f64,
        Number::Float(f) => f,
    }
}

/// `UriNormalizer::canonicalizeIpv6Host($uri)`: the RFC 5952 form of an
/// IPv6 host, kept only when the implementation keeps that spelling.
fn canonicalize_ipv6_host(uri: &PsrUri) -> Result<PsrUri, Thrown> {
    let host = uri.get_host();
    let host = host.as_bytes();
    if !host.starts_with(b"[") || !host.ends_with(b"]") || host.len() < 2 {
        return Ok(uri.clone());
    }
    let Some(canonical) = rfc3986::try_canonicalize_ipv6(&host[1..host.len() - 1]) else {
        return Ok(uri.clone());
    };
    let canonical = format!("[{canonical}]").into_bytes();
    if canonical == host {
        return Ok(uri.clone());
    }
    let candidate = uri.with_host(&canonical)?;
    if candidate.get_host().as_bytes() != canonical.as_slice() {
        return Ok(uri.clone());
    }
    Ok(candidate)
}
