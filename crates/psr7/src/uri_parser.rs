//! Port of UriParser.php: `parse_url()` made safe for URI references,
//! with multibyte and IP-literal handling.
//!
//! Upstream: guzzlehttp/psr7 src/UriParser.php

use std::str;

use php2rs_compatibility_tools::value::{PhpArray, PhpString, Value, url};

/// `UriParser::parse($url)`: the components of a URI reference as
/// `parse_url()` gives them, every one decoded (`urldecode()`), so the
/// port is a string too; `None` where upstream returns `false`.
pub fn parse(url: &[u8]) -> Option<PhpArray> {
    if is_path_no_scheme_reference(url) {
        return Some(parse_path_no_scheme_reference(url));
    }

    // Preserve bracketed IP-literals (IPv6 or IPvFuture) in scheme,
    // userinfo, and network-path authorities before encoding. Userinfo is
    // encoded separately so raw bytes cannot reach parse_url(), which
    // mutates control characters instead of failing.
    let mut prefix = Vec::new();
    let mut url = url;
    if let Some(literal) = match_ip_literal_prefix(url) {
        // After the bracketed host only an optional numeric port and/or a
        // path, query, or fragment may follow.
        if !is_valid_ip_literal_suffix(literal.suffix) {
            return None;
        }
        // RFC 3986 IP-literals contain no percent-encoding.
        if literal.host.contains(&b'%') {
            return None;
        }
        prefix.extend_from_slice(literal.start);
        if let Some(user_info) = literal.user_info {
            prefix.extend_from_slice(&encode(user_info)?);
            prefix.push(b'@');
        }
        prefix.extend_from_slice(literal.host);
        url = literal.suffix;
    } else {
        // A "+" in a scheme, unlike in a "host:port", must not be encoded.
        let scheme = scheme_prefix_len(url);
        if scheme > 0 {
            prefix.extend_from_slice(&url[..scheme]);
            url = &url[scheme..];
        }
    }

    let mut encoded_url = prefix.clone();
    encoded_url.extend_from_slice(&encode(url)?);

    // Without a scheme, parse_url() reads a port out of a path such as
    // "/x:80", so references that start with a slash borrow a scheme.
    let placeholder: &[u8] = if encoded_url.starts_with(b"/") {
        b"x:"
    } else {
        b""
    };
    let mut input = placeholder.to_vec();
    input.extend_from_slice(&encoded_url);
    let mut result = url::parse_url(&input)?;
    if !placeholder.is_empty() {
        result.scheme = None;
    }

    let decode = |v: &Option<Vec<u8>>| v.as_ref().map(|v| url::urldecode(v));
    let mut parts = PhpArray::new();
    let mut put = |key: &str, value: Option<Vec<u8>>| {
        if let Some(value) = value {
            parts.insert(key, Value::String(PhpString::from(value)));
        }
    };
    // A scheme that was not encoded must not be decoded.
    let scheme = result.scheme.as_ref().map(|scheme| {
        let mut with_colon = scheme.clone();
        with_colon.push(b':');
        if prefix.starts_with(&with_colon) {
            scheme.clone()
        } else {
            url::urldecode(scheme)
        }
    });
    put("scheme", scheme);
    put("host", decode(&result.host));
    put(
        "port",
        result
            .port
            .map(|port| url::urldecode(port.to_string().as_bytes())),
    );
    put("user", decode(&result.user));
    put("pass", decode(&result.pass));
    put("path", decode(&result.path));
    put("query", decode(&result.query));
    put("fragment", decode(&result.fragment));
    Some(parts)
}

/// `preg_replace_callback('%[^:/@?&=#]+%usD', urlencode(...), $s)`: runs
/// of bytes other than the URI delimiters are `urlencode()`d; `None` for
/// a value that is not valid UTF-8 (the `/u` modifier fails on it).
fn encode(s: &[u8]) -> Option<Vec<u8>> {
    str::from_utf8(s).ok()?;
    let mut out = Vec::with_capacity(s.len());
    let mut run = Vec::new();
    for &b in s {
        if matches!(b, b':' | b'/' | b'@' | b'?' | b'&' | b'=' | b'#') {
            out.extend_from_slice(&url::urlencode(&run));
            run.clear();
            out.push(b);
        } else {
            run.push(b);
        }
    }
    out.extend_from_slice(&url::urlencode(&run));
    Some(out)
}

/// The groups of
/// `\A((?:[0-9A-Za-z+.-]+:)?//)(?:([^/?#@]*)(@))?(\[[^\]\x00-\x20\x7F/?#@]+\])(.*)\z`.
struct IpLiteralPrefix<'a> {
    /// The scheme (if any) and `//`.
    start: &'a [u8],
    /// The user info, without the `@`.
    user_info: Option<&'a [u8]>,
    /// The bracketed host.
    host: &'a [u8],
    /// The rest.
    suffix: &'a [u8],
}

fn match_ip_literal_prefix(url: &[u8]) -> Option<IpLiteralPrefix<'_>> {
    let scheme = url
        .iter()
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-'))
        .count();
    let start_len = if scheme > 0 && url[scheme..].starts_with(b"://") {
        scheme + 3
    } else if url.starts_with(b"//") {
        2
    } else {
        return None;
    };
    let (start, rest) = url.split_at(start_len);

    // With user info first, then without, as the regex backtracks.
    let user_len = rest
        .iter()
        .take_while(|b| !matches!(b, b'/' | b'?' | b'#' | b'@'))
        .count();
    if rest.get(user_len) == Some(&b'@')
        && let Some((host, suffix)) = bracketed_host(&rest[user_len + 1..])
    {
        return Some(IpLiteralPrefix {
            start,
            user_info: Some(&rest[..user_len]),
            host,
            suffix,
        });
    }
    let (host, suffix) = bracketed_host(rest)?;
    Some(IpLiteralPrefix {
        start,
        user_info: None,
        host,
        suffix,
    })
}

/// `\[[^\]\x00-\x20\x7F/?#@]+\]` at the start of `s`.
fn bracketed_host(s: &[u8]) -> Option<(&[u8], &[u8])> {
    let inner = s.strip_prefix(b"[")?;
    let len = inner
        .iter()
        .take_while(|&&b| !(b <= 0x20 || matches!(b, b']' | 0x7f | b'/' | b'?' | b'#' | b'@')))
        .count();
    if len == 0 || inner.get(len) != Some(&b']') {
        return None;
    }
    Some(s.split_at(len + 2))
}

/// `\A(?::[0-9]*)?(?:[/?#].*)?\z` with the `s` modifier.
fn is_valid_ip_literal_suffix(suffix: &[u8]) -> bool {
    let mut rest = suffix;
    if let Some(after) = rest.strip_prefix(b":") {
        let digits = after.iter().take_while(|b| b.is_ascii_digit()).count();
        rest = &after[digits..];
    }
    rest.is_empty() || matches!(rest[0], b'/' | b'?' | b'#')
}

/// The length of `\A[A-Za-z][A-Za-z0-9+.-]*+:(?![0-9]{1,5}(?:/|\z))`, or
/// 0 when it does not match.
fn scheme_prefix_len(url: &[u8]) -> usize {
    if !url.first().is_some_and(u8::is_ascii_alphabetic) {
        return 0;
    }
    let len = 1 + url[1..]
        .iter()
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-'))
        .count();
    if url.get(len) != Some(&b':') {
        return 0;
    }
    let after = &url[len + 1..];
    let digits = after.iter().take_while(|b| b.is_ascii_digit()).count();
    if (1..=5).contains(&digits) && (digits == after.len() || after[digits] == b'/') {
        return 0;
    }
    len + 1
}

fn is_path_no_scheme_reference(url: &[u8]) -> bool {
    if url.is_empty() || matches!(url[0], b'/' | b'?' | b'#') {
        return false;
    }
    let first_segment_len = url
        .iter()
        .take_while(|b| !matches!(b, b'/' | b'?' | b'#'))
        .count();
    !url[..first_segment_len].contains(&b':')
}

fn parse_path_no_scheme_reference(url: &[u8]) -> PhpArray {
    let mut parts = PhpArray::new();
    let mut url = url;
    let mut fragment = None;
    if let Some(i) = url.iter().position(|&b| b == b'#') {
        fragment = Some(&url[i + 1..]);
        url = &url[..i];
    }
    let mut query = None;
    if let Some(i) = url.iter().position(|&b| b == b'?') {
        query = Some(&url[i + 1..]);
        url = &url[..i];
    }
    // Upstream sets fragment, query, then path.
    if let Some(fragment) = fragment {
        parts.insert("fragment", Value::String(PhpString::from(fragment)));
    }
    if let Some(query) = query {
        parts.insert("query", Value::String(PhpString::from(query)));
    }
    parts.insert("path", Value::String(PhpString::from(url)));
    parts
}
