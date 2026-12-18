//! Port of UriComparator.php: whether a modified URI is cross-origin with
//! respect to the original one.
//!
//! Upstream: guzzlehttp/psr7 src/UriComparator.php

use psr_http_message::UriInterface;

use crate::{rfc3986, utils};

/// `UriComparator::isCrossOrigin($original, $modified)`.
///
/// Whether the scheme, the host (without regard to ASCII case, IPv6
/// literals canonicalized) or the effective port differ. A missing port is 80 for `http` and `ws`,
/// 443 for `https` and `wss`.
pub fn is_cross_origin(original: &dyn UriInterface, modified: &dyn UriInterface) -> bool {
    // `Utils::caselessEquals()`.
    if utils::ascii_to_lower(&normalize_host(original))
        != utils::ascii_to_lower(&normalize_host(modified))
    {
        return true;
    }
    if original.get_scheme() != modified.get_scheme() {
        return true;
    }
    compute_port(original) != compute_port(modified)
}

/// `UriComparator::normalizeHost($uri)`: a bracketed IPv6 address in its
/// RFC 5952 form; any other host as it is.
fn normalize_host(uri: &dyn UriInterface) -> Vec<u8> {
    let host = uri.get_host();
    let host = host.as_bytes();
    let Some(inner) = host.strip_prefix(b"[").and_then(|h| h.strip_suffix(b"]")) else {
        return host.to_vec();
    };
    rfc3986::try_canonicalize_ipv6(inner).map_or_else(
        || host.to_vec(),
        |canonical| format!("[{canonical}]").into_bytes(),
    )
}

/// `UriComparator::computePort($uri)`.
fn compute_port(uri: &dyn UriInterface) -> Option<i64> {
    if let Some(port) = uri.get_port() {
        return Some(port);
    }
    match uri.get_scheme().as_bytes() {
        b"http" | b"ws" => Some(80),
        b"https" | b"wss" => Some(443),
        _ => None,
    }
}
