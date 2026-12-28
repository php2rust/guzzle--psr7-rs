//! Port of UriRedactor.php: hides the user info (credentials) of a URI
//! in messages.
//!
//! Upstream: guzzlehttp/psr7 src/UriRedactor.php

use php2rs_compatibility_tools::value::{Thrown, url};
use psr_http_message::Uri as PsrUri;

use crate::diagnostic_value;
use crate::rfc3986::find;

/// `UriRedactor::redactUserInfo($uri)`: the URI with its user info
/// replaced by `***`.
pub fn redact_user_info(uri: &PsrUri) -> Result<PsrUri, Thrown> {
    if uri.get_user_info().as_bytes().is_empty() {
        Ok(uri.clone())
    } else {
        uri.with_user_info(b"***", None)
    }
}

/// `UriRedactor::redactQueryValues($uri, $keys)`: the URI with the value of
/// each query pair whose key is one of `keys` replaced by `***`.
///
/// Both keys are percent-decoded before they are compared, and a `+` is not
/// read as a space. A key without `=` is left as it is.
pub fn redact_query_values(uri: &PsrUri, keys: &[&[u8]]) -> Result<PsrUri, Thrown> {
    let query = uri.get_query();
    let query = query.as_bytes();
    let decoded_keys: Vec<Vec<u8>> = keys.iter().map(|k| url::rawurldecode(k)).collect();
    let redacted = query
        .split(|&b| b == b'&')
        .map(|pair| match pair.iter().position(|&b| b == b'=') {
            Some(end) if decoded_keys.contains(&url::rawurldecode(&pair[..end])) => {
                [&pair[..=end], b"***"].concat()
            }
            _ => pair.to_vec(),
        })
        .collect::<Vec<_>>()
        .join(&b'&');
    if redacted == query {
        Ok(uri.clone())
    } else {
        uri.with_query(&redacted)
    }
}

/// `UriRedactor::redactFragment($uri)`: the URI with its whole fragment
/// replaced by `***`.
pub fn redact_fragment(uri: &PsrUri) -> PsrUri {
    if uri.get_fragment().as_bytes().is_empty() {
        uri.clone()
    } else {
        uri.with_fragment(b"***")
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

/// `UriRedactor::redactUserInfoInFilename($subject, $filename)`: `$subject`
/// with the user info of a stream filename replaced by `***`.
///
/// It is replaced wherever it appears, including as PHP prints the filename
/// in its own messages, where it is masked only up to the first `@`.
///
/// A filename carries user info when it starts with a scheme of two or more
/// characters, `://`, and a non-empty authority. Any other filename leaves
/// the subject unchanged. This errs on the side of masking: a relative path
/// that follows a scheme and `://` is read as an authority, a filename that
/// does not parse is redacted from its scheme to its last `@`, and the user
/// info is replaced everywhere in the subject, not only in the authority. A
/// URL nested in the filename of another wrapper, such as a `php://filter`
/// resource, is not redacted.
pub fn redact_user_info_in_filename(subject: &[u8], filename: &[u8]) -> Vec<u8> {
    if !has_scheme_and_authority(filename) {
        return subject.to_vec();
    }
    let Some(needle) = needle(filename) else {
        return subject.to_vec();
    };
    let at = find(&needle, b"@").unwrap_or(0);
    // PHP writes up to three dots over the user info before its first "@".
    let mut masked = vec![b'.'; at.min(3)];
    masked.extend_from_slice(&needle[at..]);
    replace_all(&replace_all(subject, &needle, b"***@"), &masked, b"***@")
}

/// `preg_match('%\A[A-Za-z0-9+.-]{2,}://[^/?#]%', $filename) !== 0`. PHP
/// reads a one-letter scheme as a Windows drive letter.
fn has_scheme_and_authority(filename: &[u8]) -> bool {
    let scheme = filename
        .iter()
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-'))
        .count();
    scheme >= 2
        && filename[scheme..]
            .strip_prefix(b"://")
            .is_some_and(|rest| authority_end(rest) > 0)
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
    let redacted = redact_user_info(uri).and_then(|uri| uri.with_query(b""));
    redacted.map_or_else(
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
