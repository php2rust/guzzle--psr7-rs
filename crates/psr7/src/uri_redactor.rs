//! Port of UriRedactor.php: hides the user info (credentials) of a URI
//! in messages.
//!
//! Upstream: guzzlehttp/psr7 src/UriRedactor.php

use php_value::url;
use psr_http_message::Uri as PsrUri;

use crate::diagnostic_value;
use crate::rfc3986::find;

/// `UriRedactor::redactUserInfo($uri)`: the URI with its user info
/// replaced by `***`.
pub fn redact_user_info(uri: &PsrUri) -> PsrUri {
    if uri.get_user_info().as_bytes().is_empty() {
        uri.clone()
    } else {
        uri.with_user_info(b"***", None)
    }
}

/// `UriRedactor::redactUserInfoInString($subject, $uri)`: `$subject`
/// with the user info of `$uri` replaced by `***`.
pub fn redact_user_info_in_string(subject: &[u8], uri: &[u8]) -> Vec<u8> {
    needle(uri).map_or_else(
        || subject.to_vec(),
        |needle| replace_all(subject, &needle, b"***@"),
    )
}

/// `str_replace($search, $replace, $subject)`.
fn replace_all(subject: &[u8], search: &[u8], replace: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(subject.len());
    let mut rest = subject;
    while let Some(i) = find(rest, search) {
        out.extend_from_slice(&rest[..i]);
        out.extend_from_slice(replace);
        rest = &rest[i + search.len()..];
    }
    out.extend_from_slice(rest);
    out
}

/// `strcspn($s, '/?#')`.
fn authority_end(s: &[u8]) -> usize {
    s.iter()
        .position(|b| matches!(b, b'/' | b'?' | b'#'))
        .unwrap_or(s.len())
}

/// The user info with its `@` as it appears in `uri`, or `None`.
fn needle(uri: &[u8]) -> Option<Vec<u8>> {
    if !uri.contains(&b'@') {
        return None;
    }
    let mut scheme_position = find(uri, b"://");
    // A scheme cannot contain '/', '?', or '#'.
    if scheme_position.is_some_and(|p| authority_end(uri) < p) {
        scheme_position = None;
    }
    let remainder = if let Some(p) = scheme_position {
        &uri[p + 3..]
    } else if uri.starts_with(b"//") {
        &uri[2..]
    } else if authority_end(uri) == 0 {
        return None;
    } else {
        uri
    };
    let parsed = if scheme_position.is_none() {
        let mut with_scheme = b"http://".to_vec();
        with_scheme.extend_from_slice(remainder);
        url::parse_url(&with_scheme)
    } else {
        url::parse_url(uri)
    };
    let at_position = if parsed.is_none() {
        // Raw '/', '?', or '#' separators may sit inside the credentials
        // of a URI that defeats parse_url(), so the redaction cannot stop
        // at the apparent authority.
        remainder.iter().rposition(|&b| b == b'@')
    } else {
        remainder[..authority_end(remainder)]
            .iter()
            .rposition(|&b| b == b'@')
    };
    // An '@' only past the authority, or an empty userinfo, carries no
    // credentials to redact.
    match at_position {
        None | Some(0) => None,
        Some(at) => Some(remainder[..=at].to_vec()),
    }
}

/// `UriRedactor::redactUriForMessage($uri)`: the URI without its user
/// info, query and fragment, escaped for an exception message.
pub fn redact_uri_for_message(uri: &PsrUri) -> String {
    let raw = uri.to_php_string();
    let redacted = redact_user_info(uri);
    redacted.with_query(b"").map_or_else(
        |_| redact_uri_string_for_message(raw.as_bytes()),
        |uri| diagnostic_value::escape(uri.with_fragment(b"").to_php_string().as_bytes()),
    )
}

/// `UriRedactor::redactUriStringForMessage($uri)`: the URI string without
/// its user info, query and fragment, escaped for an exception message.
pub fn redact_uri_string_for_message(uri: &[u8]) -> String {
    let needle = needle(uri);
    let uri = match needle {
        Some(needle) if needle.iter().any(|b| matches!(b, b'?' | b'#')) => {
            // The last '@' may sit in the query or fragment.
            let at = find(uri, &needle).unwrap_or(0);
            let mut redacted = uri[..at].to_vec();
            redacted.extend_from_slice(b"***@");
            redacted
        }
        _ => redact_user_info_in_string(uri, uri),
    };
    let end = uri
        .iter()
        .position(|b| matches!(b, b'?' | b'#'))
        .unwrap_or(uri.len());
    diagnostic_value::escape(&uri[..end])
}
