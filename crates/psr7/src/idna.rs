//! Port of Idna.php: internationalized host names to ASCII.
//!
//! `idn_to_ascii()` is php2rust-intl's, which answers as PHP 8.4.27 with
//! ICU 72.1 does.
//!
//! Upstream: guzzlehttp/psr7 src/Idna.php

use std::borrow::Cow;

use php2rs_compatibility_tools::intl::idn::{
    IDNA_CHECK_BIDI, IDNA_CHECK_CONTEXTJ, IDNA_ERROR_BIDI, IDNA_ERROR_CONTEXTJ,
    IDNA_ERROR_DISALLOWED, IDNA_ERROR_DOMAIN_NAME_TOO_LONG, IDNA_ERROR_EMPTY_LABEL,
    IDNA_ERROR_HYPHEN_3_4, IDNA_ERROR_INVALID_ACE_LABEL, IDNA_ERROR_LABEL_HAS_DOT,
    IDNA_ERROR_LABEL_TOO_LONG, IDNA_ERROR_LEADING_COMBINING_MARK, IDNA_ERROR_LEADING_HYPHEN,
    IDNA_ERROR_PUNYCODE, IDNA_ERROR_TRAILING_HYPHEN, IDNA_NONTRANSITIONAL_TO_ASCII,
    IDNA_USE_STD3_RULES, INTL_IDNA_VARIANT_UTS46, idn_to_ascii,
};
use php2rs_compatibility_tools::value::{Thrown, Value};
use symfony_deprecation_contracts::trigger_deprecation;

use crate::uri::{self, Uri, UriRef};
use crate::{diagnostic_value, exception, rfc3986, uri_parser};

/// The `$options` of [`to_ascii`] when it is given none.
const DEFAULT_OPTIONS: i64 =
    IDNA_NONTRANSITIONAL_TO_ASCII | IDNA_USE_STD3_RULES | IDNA_CHECK_BIDI | IDNA_CHECK_CONTEXTJ;

/// ICU can take quadratic time, and no valid name needs more characters.
const MAX_CHARACTERS: usize = 1024;

/// PHP's `IDNA_ERROR_*` constants, in the order of
/// `get_defined_constants()`.
const ERRORS: [(i64, &str); 13] = [
    (IDNA_ERROR_EMPTY_LABEL, "IDNA_ERROR_EMPTY_LABEL"),
    (IDNA_ERROR_LABEL_TOO_LONG, "IDNA_ERROR_LABEL_TOO_LONG"),
    (
        IDNA_ERROR_DOMAIN_NAME_TOO_LONG,
        "IDNA_ERROR_DOMAIN_NAME_TOO_LONG",
    ),
    (IDNA_ERROR_LEADING_HYPHEN, "IDNA_ERROR_LEADING_HYPHEN"),
    (IDNA_ERROR_TRAILING_HYPHEN, "IDNA_ERROR_TRAILING_HYPHEN"),
    (IDNA_ERROR_HYPHEN_3_4, "IDNA_ERROR_HYPHEN_3_4"),
    (
        IDNA_ERROR_LEADING_COMBINING_MARK,
        "IDNA_ERROR_LEADING_COMBINING_MARK",
    ),
    (IDNA_ERROR_DISALLOWED, "IDNA_ERROR_DISALLOWED"),
    (IDNA_ERROR_PUNYCODE, "IDNA_ERROR_PUNYCODE"),
    (IDNA_ERROR_LABEL_HAS_DOT, "IDNA_ERROR_LABEL_HAS_DOT"),
    (IDNA_ERROR_INVALID_ACE_LABEL, "IDNA_ERROR_INVALID_ACE_LABEL"),
    (IDNA_ERROR_BIDI, "IDNA_ERROR_BIDI"),
    (IDNA_ERROR_CONTEXTJ, "IDNA_ERROR_CONTEXTJ"),
];

/// `Idna::toAscii($host, $options)`: the ASCII form of a URI host.
///
/// A host with no non-ASCII data, raw or percent-encoded, is returned
/// unchanged. `options` (`IDNA_*` of php2rust-intl) replaces the default:
/// non-transitional, with the STD3 ASCII rules and the bidi and joiner
/// checks.
///
/// Conversion maps characters, so fullwidth digits can become an IPv4
/// address: apply a destination policy to the returned host, not to the
/// input.
///
/// # Errors
///
/// `InvalidArgumentException` if the host cannot be converted to a plain
/// ASCII host or decodes to more than 1024 characters.
pub fn to_ascii(host: &[u8], options: Option<i64>) -> Result<Vec<u8>, Thrown> {
    if !has_non_ascii_data(host) {
        return Ok(host.to_vec());
    }
    let decoded = decode_non_ascii(host);
    let is_convertible =
        str::from_utf8(&decoded).is_ok_and(|host| host.chars().count() <= MAX_CHARACTERS);
    let (ascii, errors) = if is_convertible {
        let options = options.unwrap_or(DEFAULT_OPTIONS);
        let conversion = idn_to_ascii(&decoded, options, INTL_IDNA_VARIANT_UTS46)?;
        let errors = conversion.info().map_or(0, |info| info.errors);
        (conversion.into_domain(), errors)
    } else {
        (None, 0)
    };
    ascii
        .map(String::into_bytes)
        .filter(|ascii| is_plain_ascii_host(ascii))
        .ok_or_else(|| {
            let errors = describe_errors(errors);
            let errors = if errors.is_empty() {
                errors
            } else {
                format!(" ({errors})")
            };
            let host = diagnostic_value::escape(host);
            exception::invalid_argument(format!("Unable to convert host to ASCII: {host}{errors}"))
        })
}

/// `Idna::uriFor($uri, $options)`: a URI whose internationalized host is
/// converted with [`to_ascii`].
///
/// # Errors
///
/// `MalformedUriException` if the URI cannot be parsed or its host cannot
/// be converted.
pub fn uri_for(uri: &[u8], options: Option<i64>) -> Result<UriRef, Thrown> {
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
    let ascii = to_ascii(host.as_bytes(), options).map_err(|e| {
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
    (0..value.len()).any(|at| value[at] >= 0x80 || encoded_non_ascii(&value[at..]).is_some())
}

/// The byte that a `%80` to `%FF` at the start of `value` encodes.
fn encoded_non_ascii(value: &[u8]) -> Option<u8> {
    let digit = |at: usize| char::from(*value.get(at)?).to_digit(16);
    let byte = u8::try_from(digit(1)? * 16 + digit(2)?).ok()?;
    (value[0] == b'%' && byte >= 0x80).then_some(byte)
}

/// `host` with its percent-encoded bytes 0x80-0xFF decoded, and no others.
fn decode_non_ascii(host: &[u8]) -> Cow<'_, [u8]> {
    if !host.contains(&b'%') {
        return Cow::Borrowed(host);
    }
    let mut decoded = Vec::with_capacity(host.len());
    let mut rest = host;
    while let Some((&first, after)) = rest.split_first() {
        if let Some(byte) = encoded_non_ascii(rest) {
            decoded.push(byte);
            rest = &rest[3..];
        } else {
            decoded.push(first);
            rest = after;
        }
    }
    Cow::Owned(decoded)
}

/// `Idna::isPlainAsciiHost($host)`.
fn is_plain_ascii_host(host: &[u8]) -> bool {
    !host.is_empty()
        && host
            .iter()
            .all(|b| b.is_ascii_graphic() && !b"%[]".contains(b))
        && rfc3986::is_valid_host(host)
}

/// `Idna::describeErrors($errors)`.
fn describe_errors(errors: i64) -> String {
    let names: Vec<_> = ERRORS
        .iter()
        .filter(|(flag, _)| errors & flag != 0)
        .map(|&(_, name)| name)
        .collect();
    names.join(", ")
}
