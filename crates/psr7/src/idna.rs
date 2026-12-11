//! Port of Idna.php: internationalized host names to ASCII.
//!
//! Upstream converts with ext-intl's `idn_to_ascii()`. The oracle PHP
//! (the `php:8.4.27-cli-bookworm` image) has no ext-intl, so this port
//! behaves as upstream does without it: a host with non-ASCII data throws
//! the `RuntimeException` upstream throws when intl is missing.
//!
//! Upstream: guzzlehttp/psr7 src/Idna.php

use php_value::{Thrown, Value};
use symfony_deprecation_contracts::trigger_deprecation;

use crate::uri::{self, Uri, UriRef};
use crate::{exception, uri_parser};

/// `Idna::toAscii($host)`: the host itself when it is ASCII; else
/// ext-intl's conversion, which is not available.
pub fn to_ascii(host: &[u8]) -> Result<Vec<u8>, Thrown> {
    if !has_non_ascii_data(host) {
        return Ok(host.to_vec());
    }
    Err(exception::runtime(
        "Converting an internationalized host requires the intl extension",
    ))
}

/// `Idna::uriFor($uri)`: a URI whose internationalized host is converted
/// to ASCII.
pub fn uri_for(uri: &[u8]) -> Result<UriRef, Thrown> {
    if !has_non_ascii_data(uri) {
        return Uri::new(uri);
    }
    let Some(mut parts) = uri_parser::parse(uri) else {
        return Uri::new(uri);
    };
    let host = match parts.get(&"host".into()) {
        Some(Value::String(host)) if has_non_ascii_data(host.as_bytes()) => host.clone(),
        _ => return Uri::new(uri),
    };
    let ascii = to_ascii(host.as_bytes()).map_err(|e| {
        if exception::instance_of(&e, "InvalidArgumentException") {
            exception::malformed_uri_from(e)
        } else {
            e
        }
    })?;
    parts.insert("host", Value::String(ascii.into()));
    if !parts.contains_key(&"scheme".into()) && !uri.starts_with(b"//") {
        trigger_deprecation(b"guzzlehttp/psr7", b"3.6", uri::HOST_PORT_DEPRECATION);
    }
    Uri::from_parts(&parts)
}

/// Raw bytes 0x80-0xFF or a percent-encoded one.
pub fn has_non_ascii_data(value: &[u8]) -> bool {
    value.iter().enumerate().any(|(i, &b)| {
        b >= 0x80
            || (b == b'%'
                && value
                    .get(i + 1)
                    .is_some_and(|d| matches!(d, b'8' | b'9' | b'A'..=b'F' | b'a'..=b'f'))
                && value.get(i + 2).is_some_and(u8::is_ascii_hexdigit))
    })
}
