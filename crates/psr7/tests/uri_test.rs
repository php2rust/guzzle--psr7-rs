//! Port of tests/UriTest.php.
//!
//! PHP subclasses of `Uri` are [`Uri::subclass`] instances; a subclass
//! that overrides `__toString()` is [`ToStringOverride`].
//!
//! Upstream: guzzlehttp/psr7 tests/UriTest.php

use std::sync::Arc;

use php2rs_compatibility_tools::value::url::parse_url;
use php2rs_compatibility_tools::value::{Key, PhpArray, PhpString, Thrown, Value, json};
use php2rs_guzzle_psr7::{Uri, UriRef, exception, uri};
use psr_http_message::{Uri as PsrUri, UriInterface};
use symfony_deprecation_contracts::collect;

use crate::support::{assert_thrown, message, provider};

const CLASS: &str = "UriTest";
const MALFORMED: &str = exception::MALFORMED_URI_EXCEPTION;
const INVALID_ARGUMENT: &str = "InvalidArgumentException";

/// `new Uri($uri)`.
fn new_uri(uri: &[u8]) -> UriRef {
    Uri::new(uri).unwrap()
}

/// `new Uri()`.
fn empty() -> UriRef {
    new_uri(b"")
}

/// A string as text, for assertions.
fn t(s: &PhpString) -> String {
    String::from_utf8_lossy(s.as_bytes()).into_owned()
}

/// `(string) $uri`.
fn s(uri: &PsrUri) -> String {
    t(&uri.to_php_string())
}

/// `Uri::fromParts(['k' => 'v', ...])` with string parts.
fn parts(entries: &[(&str, &[u8])]) -> PhpArray {
    let mut array = PhpArray::new();
    for (key, value) in entries {
        array.insert(Key::from(*key), Value::String(PhpString::from(*value)));
    }
    array
}

/// `['scheme' => 'http', 'host' => 'example.com', 'port' => $port]`.
fn port_parts(port: Value) -> PhpArray {
    let mut array = parts(&[("scheme", b"http"), ("host", b"example.com")]);
    array.insert(Key::from("port"), port);
    array
}

/// Asserts every getter of `uri`.
#[track_caller]
#[expect(clippy::too_many_arguments, reason = "one argument per getter")]
fn assert_components(
    uri: &PsrUri,
    scheme: &str,
    authority: &str,
    user_info: &str,
    host: &str,
    port: Option<i64>,
    path: &str,
    query: &str,
    fragment: &str,
) {
    assert_eq!(scheme, t(&uri.get_scheme()));
    assert_eq!(authority, t(&uri.get_authority()));
    assert_eq!(user_info, t(&uri.get_user_info()));
    assert_eq!(host, t(&uri.get_host()));
    assert_eq!(port, uri.get_port());
    assert_eq!(path, t(&uri.get_path()));
    assert_eq!(query, t(&uri.get_query()));
    assert_eq!(fragment, t(&uri.get_fragment()));
}

#[test]
fn test_parses_provided_uri() {
    let uri = new_uri(b"https://user:pass@example.com:8080/path/123?q=abc#test");
    assert_components(
        &uri,
        "https",
        "user:pass@example.com:8080",
        "user:pass",
        "example.com",
        Some(8080),
        "/path/123",
        "q=abc",
        "test",
    );
    assert_eq!(
        "https://user:pass@example.com:8080/path/123?q=abc#test",
        s(&uri)
    );
}

#[test]
fn test_can_transform_and_retrieve_parts_individually() {
    let uri = empty()
        .with_scheme(b"https")
        .unwrap()
        .with_user_info(b"user", Some(b"pass"))
        .unwrap()
        .with_host(b"example.com")
        .unwrap()
        .with_port(Some(8080))
        .unwrap()
        .with_path(b"/path/123")
        .unwrap()
        .with_query(b"q=abc")
        .unwrap()
        .with_fragment(b"test");
    assert_components(
        &uri,
        "https",
        "user:pass@example.com:8080",
        "user:pass",
        "example.com",
        Some(8080),
        "/path/123",
        "q=abc",
        "test",
    );
    assert_eq!(
        "https://user:pass@example.com:8080/path/123?q=abc#test",
        s(&uri)
    );
}

#[test]
fn test_valid_uris_stay_valid() {
    for case in provider(CLASS, "getValidUris") {
        let input = case.bytes(0);
        assert_eq!(
            input,
            new_uri(&input).to_php_string().as_bytes(),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_from_parts() {
    for case in provider(CLASS, "getValidUris") {
        let input = case.bytes(0);
        let parsed = parse_url(&input).unwrap().to_array();
        let uri = Uri::from_parts(&parsed).unwrap();
        assert_eq!(input, uri.to_php_string().as_bytes(), "{}", case.name);
    }
}

#[test]
fn test_constructor_preserves_hostless_http_like_uris_without_final_state_validation() {
    for case in provider(CLASS, "getHostlessHttpLikeConstructorUris") {
        let input = case.bytes(0);
        let uri = new_uri(&input);
        assert_eq!(case.bytes(1), uri.get_scheme().as_bytes(), "{}", case.name);
        assert_eq!(b"", uri.get_host().as_bytes(), "{}", case.name);
        assert_eq!(b"", uri.get_authority().as_bytes(), "{}", case.name);
        assert_eq!(case.bytes(2), uri.get_path().as_bytes(), "{}", case.name);
        assert_eq!(case.bytes(3), uri.get_query().as_bytes(), "{}", case.name);
        assert_eq!(input, uri.to_php_string().as_bytes(), "{}", case.name);
    }
}

#[test]
fn test_from_parts_applies_final_state_validation_to_hostless_http_uris() {
    let uri = Uri::from_parts(&parts(&[("scheme", b"http")])).unwrap();
    assert_eq!("http", t(&uri.get_scheme()));
    assert_eq!("localhost", t(&uri.get_host()));
    assert_eq!("localhost", t(&uri.get_authority()));
    assert_eq!("http://localhost", s(&uri));

    let uri = Uri::from_parts(&parts(&[("scheme", b"https"), ("query", b"q")])).unwrap();
    assert_eq!("https", t(&uri.get_scheme()));
    assert_eq!("localhost", t(&uri.get_host()));
    assert_eq!("localhost", t(&uri.get_authority()));
    assert_eq!("q", t(&uri.get_query()));
    assert_eq!("https://localhost?q", s(&uri));
}

#[test]
fn test_invalid_uris_throw_exception() {
    for case in provider(CLASS, "getInvalidUris") {
        let error = Uri::new(&case.bytes(0)).err();
        assert!(
            error.is_some_and(|e| exception::instance_of(&e, MALFORMED)),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_path_no_scheme_reference_with_malformed_utf8_byte_is_percent_encoded() {
    assert_eq!("relative/%C3", s(&new_uri(b"relative/\xC3")));
}

#[test]
fn test_rejects_ipv6_uri_with_trailing_newline() {
    assert_thrown(
        Uri::new(b"http://[::1]\n"),
        MALFORMED,
        "Unable to parse URI: http://[::1]\\x0A",
    );
}

#[test]
fn test_malformed_uri_diagnostic_omits_sensitive_components() {
    assert_thrown(
        Uri::new(b"https://user:pass@example.com:bad/path?token=secret#private"),
        MALFORMED,
        "Unable to parse URI: https://***@example.com:bad/path",
    );
}

#[test]
fn test_rejects_ipv6_uri_with_invalid_suffix() {
    assert_thrown(Uri::new(b"http://[::1]x"), MALFORMED, "");
}

#[test]
fn test_encodes_newline_after_ipv6_literal_path_separator() {
    assert_eq!("http://[::1]/x%0A", s(&new_uri(b"http://[::1]/x\n")));
}

#[test]
fn test_parses_path_no_scheme_reference_with_colon_in_later_segment() {
    for case in provider(CLASS, "getPathNoSchemeReferencesWithColonInLaterSegment") {
        let input = case.bytes(0);
        let optional = |i: usize| {
            if case.args.len() > i {
                case.bytes_or_null(i)
            } else {
                None
            }
        };
        let uri = new_uri(&input);
        assert_eq!(b"", uri.get_scheme().as_bytes(), "{}", case.name);
        assert_eq!(b"", uri.get_authority().as_bytes(), "{}", case.name);
        assert_eq!(b"", uri.get_host().as_bytes(), "{}", case.name);
        assert_eq!(None, uri.get_port(), "{}", case.name);
        assert_eq!(case.bytes(1), uri.get_path().as_bytes(), "{}", case.name);
        assert_eq!(
            optional(2).unwrap_or_default(),
            uri.get_query().as_bytes(),
            "{}",
            case.name
        );
        assert_eq!(
            optional(3).unwrap_or_default(),
            uri.get_fragment().as_bytes(),
            "{}",
            case.name
        );
        assert_eq!(
            optional(4).unwrap_or(input),
            uri.to_php_string().as_bytes(),
            "{}",
            case.name
        );
        assert!(uri::is_relative_path_reference(&*uri), "{}", case.name);
    }
}

#[test]
fn test_parses_non_path_no_scheme_references_with_colon() {
    for case in provider(CLASS, "getNonPathNoSchemeReferencesWithColon") {
        let input = case.bytes(0);
        let uri = new_uri(&input);
        assert_eq!(case.bytes(1), uri.get_scheme().as_bytes(), "{}", case.name);
        assert_eq!(
            case.bytes(2),
            uri.get_authority().as_bytes(),
            "{}",
            case.name
        );
        assert_eq!(case.bytes(3), uri.get_host().as_bytes(), "{}", case.name);
        assert_eq!(case.int_or_null(4), uri.get_port(), "{}", case.name);
        assert_eq!(case.bytes(5), uri.get_path().as_bytes(), "{}", case.name);
        assert_eq!(case.bytes(6), uri.get_query().as_bytes(), "{}", case.name);
        assert_eq!(
            case.bytes(7),
            uri.get_fragment().as_bytes(),
            "{}",
            case.name
        );
        let expected = if case.args.len() > 8 {
            case.bytes_or_null(8)
        } else {
            None
        };
        assert_eq!(
            expected.unwrap_or(input),
            uri.to_php_string().as_bytes(),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_port_must_be_valid() {
    assert_thrown(
        empty().with_port(Some(100_000)),
        INVALID_ARGUMENT,
        "Invalid port: 100000. Must be between 0 and 65535",
    );
}

#[test]
fn test_with_port_cannot_be_negative() {
    assert_thrown(
        empty().with_port(Some(-1)),
        INVALID_ARGUMENT,
        "Invalid port: -1. Must be between 0 and 65535",
    );
}

#[test]
fn test_from_parts_accepts_decimal_digit_string_port() {
    let uri = Uri::from_parts(&port_parts(Value::from("8080"))).unwrap();
    assert_eq!(Some(8080), uri.get_port());
}

#[test]
fn test_from_parts_accepts_zero_string_port() {
    for case in provider(CLASS, "zeroStringPortProvider") {
        let uri = Uri::from_parts(&port_parts(case.args[0].clone())).unwrap();
        assert_eq!(Some(0), uri.get_port(), "{}", case.name);
    }
}

#[test]
fn test_zero_port_appears_in_authority_and_string() {
    let uri = Uri::from_parts(&port_parts(Value::from("0"))).unwrap();
    assert_eq!(Some(0), uri.get_port());
    assert_eq!("example.com:0", t(&uri.get_authority()));
    assert_eq!("http://example.com:0", s(&uri));
}

#[test]
fn test_leading_zero_default_port_is_normalized_away() {
    let uri = Uri::from_parts(&port_parts(Value::from("0080"))).unwrap();
    assert_eq!(None, uri.get_port());
    assert_eq!("example.com", t(&uri.get_authority()));
}

#[test]
fn test_from_parts_rejects_invalid_port_before_casting() {
    for case in provider(CLASS, "invalidFromPartsPorts") {
        let error = Uri::from_parts(&port_parts(case.args[0].clone()))
            .err()
            .unwrap();
        assert!(exception::instance_of(&error, MALFORMED), "{}", case.name);
        assert!(
            message(&error).contains("Invalid port"),
            "{}: {}",
            case.name,
            message(&error)
        );
    }
}

#[test]
fn test_parse_uri_port_cannot_be_negative() {
    assert_thrown(
        Uri::new(b"//example.com:-1"),
        INVALID_ARGUMENT,
        "Unable to parse URI",
    );
}

#[test]
fn test_scheme_may_be_valid() {
    for case in provider(CLASS, "getValidSchemes") {
        let uri = empty().with_scheme(&case.bytes(0)).unwrap();
        assert_eq!(case.bytes(1), uri.get_scheme().as_bytes(), "{}", case.name);
    }
}

#[test]
fn test_scheme_must_be_valid() {
    for case in provider(CLASS, "getInvalidSchemes") {
        let error = empty().with_scheme(&case.bytes(0)).err();
        assert!(
            error.is_some_and(|e| exception::instance_of(&e, INVALID_ARGUMENT)),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_from_parts_rejects_scheme_with_control_character() {
    assert_thrown(
        Uri::from_parts(&parts(&[("scheme", b"ht\ntp"), ("host", b"example.com")])),
        MALFORMED,
        "",
    );
}

#[test]
fn test_invalid_scheme_diagnostic_escapes_control_bytes() {
    assert_thrown(
        empty().with_scheme(b"ht\ntp"),
        INVALID_ARGUMENT,
        "Invalid scheme: ht\\x0Atp",
    );
}

#[test]
fn test_host_must_reject_control_characters() {
    for case in provider(CLASS, "getInvalidHostsWithControlCharacters") {
        let error = empty().with_host(&case.bytes(0)).err();
        assert!(
            error.is_some_and(|e| exception::instance_of(&e, INVALID_ARGUMENT)),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_invalid_host_diagnostic_escapes_control_bytes() {
    assert_thrown(
        empty().with_host(b"example.com\r\nX-Injected: yes"),
        INVALID_ARGUMENT,
        "Invalid host: example.com\\x0D\\x0Ax-injected: yes",
    );
}

#[test]
fn test_invalid_string_port_diagnostic_escapes_control_bytes() {
    assert_thrown(
        Uri::from_parts(&parts(&[("port", b"80\n")])),
        MALFORMED,
        "Invalid port: 80\\x0A. Must be between 0 and 65535",
    );
}

#[test]
fn test_parse_uri_rejects_host_with_control_character() {
    assert_thrown(
        Uri::new(b"http://example.com\r\nX-Injected:%20yes/"),
        MALFORMED,
        "",
    );
}

#[test]
fn test_from_parts_rejects_host_with_control_character() {
    assert_thrown(
        Uri::from_parts(&parts(&[
            ("scheme", b"http"),
            ("host", b"example.com\r\nX-Injected: yes"),
            ("path", b"/x"),
        ])),
        MALFORMED,
        "",
    );
}

#[test]
fn test_host_may_be_valid() {
    for case in provider(CLASS, "getValidHosts") {
        let uri = empty().with_host(&case.bytes(0)).unwrap();
        assert_eq!(case.bytes(1), uri.get_host().as_bytes(), "{}", case.name);
    }
}

#[test]
fn test_ipv4_host_spelling_is_preserved() {
    for case in provider(CLASS, "getIpv4HostSpellings") {
        let host = case.bytes(0);
        let uri = empty().with_host(&host).unwrap();
        assert_eq!(host, uri.get_host().as_bytes(), "{}", case.name);
        assert_eq!(host, uri.get_authority().as_bytes(), "{}", case.name);
        assert_eq!(
            [b"//", &host[..]].concat(),
            uri.to_php_string().as_bytes(),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_parsed_ipv4_host_spelling_is_preserved() {
    for case in provider(CLASS, "getIpv4HostSpellings") {
        let host = case.bytes(0);
        let input = [b"http://", &host[..], b"/path"].concat();
        let uri = new_uri(&input);
        assert_eq!(host, uri.get_host().as_bytes(), "{}", case.name);
        assert_eq!(host, uri.get_authority().as_bytes(), "{}", case.name);
        assert_eq!(input, uri.to_php_string().as_bytes(), "{}", case.name);
    }
}

#[test]
fn test_host_must_be_valid() {
    for case in provider(CLASS, "getInvalidHosts") {
        let error = empty().with_host(&case.bytes(0)).err();
        assert!(
            error.is_some_and(|e| exception::instance_of(&e, INVALID_ARGUMENT)),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_from_parts_rejects_invalid_host() {
    for case in provider(CLASS, "getInvalidHostParts") {
        let host = case.bytes(0);
        let error = Uri::from_parts(&parts(&[("scheme", b"http"), ("host", &host)])).err();
        assert!(
            error.is_some_and(|e| exception::instance_of(&e, MALFORMED)),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_can_parse_falsey_uri_parts_except_scheme() {
    let uri = new_uri(b"x://0:0@0/0?0#0");
    assert_components(&uri, "x", "0:0@0", "0:0", "0", None, "/0", "0", "0");
    assert_eq!("x://0:0@0/0?0#0", s(&uri));
}

#[test]
fn test_can_construct_falsey_uri_parts_except_scheme() {
    let uri = empty()
        .with_scheme(b"x")
        .unwrap()
        .with_user_info(b"0", Some(b"0"))
        .unwrap()
        .with_host(b"0")
        .unwrap()
        .with_path(b"/0")
        .unwrap()
        .with_query(b"0")
        .unwrap()
        .with_fragment(b"0");
    assert_components(&uri, "x", "0:0@0", "0:0", "0", None, "/0", "0", "0");
    assert_eq!("x://0:0@0/0?0#0", s(&uri));
}

/// A `UriInterface` mock: the getters return the given values; the
/// withers and `__toString()` are not used by the tests.
struct MockUri {
    scheme: Vec<u8>,
    port: Option<i64>,
}

impl UriInterface for MockUri {
    fn get_scheme(&self) -> PhpString {
        PhpString::from(self.scheme.clone())
    }
    fn get_authority(&self) -> PhpString {
        PhpString::default()
    }
    fn get_user_info(&self) -> PhpString {
        PhpString::default()
    }
    fn get_host(&self) -> PhpString {
        PhpString::default()
    }
    fn get_port(&self) -> Option<i64> {
        self.port
    }
    fn get_path(&self) -> PhpString {
        PhpString::default()
    }
    fn get_query(&self) -> PhpString {
        PhpString::default()
    }
    fn get_fragment(&self) -> PhpString {
        PhpString::default()
    }
    fn with_scheme(&self, _: &[u8]) -> Result<PsrUri, Thrown> {
        Err(exception::runtime("not mocked"))
    }
    fn with_user_info(&self, _: &[u8], _: Option<&[u8]>) -> Result<PsrUri, Thrown> {
        Ok(empty())
    }
    fn with_host(&self, _: &[u8]) -> Result<PsrUri, Thrown> {
        Err(exception::runtime("not mocked"))
    }
    fn with_port(&self, _: Option<i64>) -> Result<PsrUri, Thrown> {
        Err(exception::runtime("not mocked"))
    }
    fn with_path(&self, _: &[u8]) -> Result<PsrUri, Thrown> {
        Err(exception::runtime("not mocked"))
    }
    fn with_query(&self, _: &[u8]) -> Result<PsrUri, Thrown> {
        Err(exception::runtime("not mocked"))
    }
    fn with_fragment(&self, _: &[u8]) -> PsrUri {
        empty()
    }
    fn to_php_string(&self) -> PhpString {
        PhpString::default()
    }
}

#[test]
fn test_is_default_port() {
    for case in provider(CLASS, "getPortTestCases") {
        let mock = MockUri {
            scheme: case.bytes(0),
            port: case.int_or_null(1),
        };
        assert_eq!(
            case.boolean(2),
            uri::is_default_port(&mock),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_is_absolute() {
    assert!(uri::is_absolute(&*new_uri(b"http://example.org")));
    assert!(!uri::is_absolute(&*new_uri(b"//example.org")));
    assert!(!uri::is_absolute(&*new_uri(b"/abs-path")));
    assert!(!uri::is_absolute(&*new_uri(b"rel-path")));
}

#[test]
fn test_is_network_path_reference() {
    assert!(!uri::is_network_path_reference(&*new_uri(
        b"http://example.org"
    )));
    assert!(uri::is_network_path_reference(&*new_uri(b"//example.org")));
    assert!(!uri::is_network_path_reference(&*new_uri(b"/abs-path")));
    assert!(!uri::is_network_path_reference(&*new_uri(b"rel-path")));
}

#[test]
fn test_is_absolute_path_reference() {
    assert!(!uri::is_absolute_path_reference(&*new_uri(
        b"http://example.org"
    )));
    assert!(!uri::is_absolute_path_reference(&*new_uri(
        b"//example.org"
    )));
    assert!(uri::is_absolute_path_reference(&*new_uri(b"/abs-path")));
    assert!(uri::is_absolute_path_reference(&*new_uri(b"/")));
    assert!(!uri::is_absolute_path_reference(&*new_uri(b"rel-path")));
}

#[test]
fn test_is_relative_path_reference() {
    assert!(!uri::is_relative_path_reference(&*new_uri(
        b"http://example.org"
    )));
    assert!(!uri::is_relative_path_reference(&*new_uri(
        b"//example.org"
    )));
    assert!(!uri::is_relative_path_reference(&*new_uri(b"/abs-path")));
    assert!(uri::is_relative_path_reference(&*new_uri(b"rel-path")));
    assert!(uri::is_relative_path_reference(&*new_uri(b"")));
}

/// `Uri::isSameDocumentReference(new Uri($uri), $base)`.
fn same_document(uri: &str, base: Option<&UriRef>) -> bool {
    uri::is_same_document_reference(&new_uri(uri.as_bytes()), base).unwrap()
}

#[test]
fn test_is_same_document_reference() {
    assert!(!same_document("http://example.org", None));
    assert!(!same_document("//example.org", None));
    assert!(!same_document("/abs-path", None));
    assert!(!same_document("rel-path", None));
    assert!(!same_document("?query", None));
    assert!(same_document("", None));
    assert!(same_document("#fragment", None));

    let base_uri = new_uri(b"http://example.org/path?foo=bar");
    let base = Some(&base_uri);
    assert!(same_document("#fragment", base));
    assert!(same_document("?foo=bar#fragment", base));
    assert!(same_document("/path?foo=bar#fragment", base));
    assert!(same_document("path?foo=bar#fragment", base));
    assert!(same_document("//example.org/path?foo=bar#fragment", base));
    assert!(same_document(
        "http://example.org/path?foo=bar#fragment",
        base
    ));

    assert!(!same_document("https://example.org/path?foo=bar", base));
    assert!(!same_document("http://example.com/path?foo=bar", base));
    assert!(!same_document("http://example.org/", base));
    assert!(!same_document("http://example.org", base));

    assert!(!same_document(
        "urn:/path",
        Some(&new_uri(b"urn://example.com/path"))
    ));

    let multi_slash_base_uri = new_uri(b"http://example.org//path?foo=bar");
    let multi = Some(&multi_slash_base_uri);
    assert!(same_document("#fragment", multi));
    assert!(same_document(
        "http://example.org//path?foo=bar#fragment",
        multi
    ));
    assert!(!same_document("http://example.org/path?foo=bar", multi));
    assert!(!same_document("http://example.org//path?foo=bar", base));

    let rootless_base_uri = new_uri(b"http://example.org?foo=bar")
        .with_path(b"path")
        .unwrap();
    assert!(same_document(
        "http://example.org/path?foo=bar",
        Some(&rootless_base_uri)
    ));
}

/// `new class($uri) extends Uri { public function __toString(): string
/// { return $string; } }`: the URI with another string form.
struct ToStringOverride {
    inner: UriRef,
    string: &'static str,
}

impl UriInterface for ToStringOverride {
    fn get_scheme(&self) -> PhpString {
        self.inner.get_scheme()
    }
    fn get_authority(&self) -> PhpString {
        self.inner.get_authority()
    }
    fn get_user_info(&self) -> PhpString {
        self.inner.get_user_info()
    }
    fn get_host(&self) -> PhpString {
        self.inner.get_host()
    }
    fn get_port(&self) -> Option<i64> {
        self.inner.get_port()
    }
    fn get_path(&self) -> PhpString {
        self.inner.get_path()
    }
    fn get_query(&self) -> PhpString {
        self.inner.get_query()
    }
    fn get_fragment(&self) -> PhpString {
        self.inner.get_fragment()
    }
    fn with_scheme(&self, scheme: &[u8]) -> Result<PsrUri, Thrown> {
        self.inner.with_scheme(scheme)
    }
    fn with_user_info(&self, user: &[u8], password: Option<&[u8]>) -> Result<PsrUri, Thrown> {
        self.inner.with_user_info(user, password)
    }
    fn with_host(&self, host: &[u8]) -> Result<PsrUri, Thrown> {
        self.inner.with_host(host)
    }
    fn with_port(&self, port: Option<i64>) -> Result<PsrUri, Thrown> {
        self.inner.with_port(port)
    }
    fn with_path(&self, path: &[u8]) -> Result<PsrUri, Thrown> {
        self.inner.with_path(path)
    }
    fn with_query(&self, query: &[u8]) -> Result<PsrUri, Thrown> {
        self.inner.with_query(query)
    }
    fn with_fragment(&self, fragment: &[u8]) -> PsrUri {
        self.inner.with_fragment(fragment)
    }
    fn to_php_string(&self) -> PhpString {
        PhpString::from(self.string)
    }
}

fn raw_path(uri: &PsrUri) -> String {
    String::from_utf8_lossy(&uri::raw_path(uri)).into_owned()
}

#[test]
fn test_raw_path_is_derived_from_uri_string_form() {
    assert_eq!(
        "//stored/path",
        raw_path(&new_uri(b"http://example.org//stored/path"))
    );

    let extended_uri: PsrUri = Arc::new(ToStringOverride {
        inner: Uri::subclass("Uri@anonymous", b"http://example.org/stored/path").unwrap(),
        string: "http://example.org//custom/form",
    });
    assert_eq!("//custom/form", raw_path(&extended_uri));

    // The split must not validate unrelated components: this host is
    // accepted by the withers but rejected by the parser.
    let plain_subclass_uri = Uri::subclass("Uri@anonymous", b"")
        .unwrap()
        .with_scheme(b"http")
        .unwrap()
        .with_host(b"[v1.fe80::a+en1]")
        .unwrap()
        .with_path(b"/")
        .unwrap();
    assert_eq!("/", raw_path(&plain_subclass_uri));

    // A rootless path gains a leading slash in the string form when an
    // authority is present.
    let rootless_uri = empty()
        .with_host(b"example.com")
        .unwrap()
        .with_path(b"foo")
        .unwrap();
    assert_eq!("//example.com/foo", s(&rootless_uri));
    assert_eq!("/foo", raw_path(&rootless_uri));
    assert_eq!(
        raw_path(&new_uri(b"//example.com/foo")),
        raw_path(&rootless_uri)
    );
}

#[test]
fn test_raw_path_keeps_colon_in_first_segment_of_scheme_less_extended_instances() {
    let extended_uri = Uri::subclass("Uri@anonymous", b"git@example.com:user/repo").unwrap();
    assert_eq!("", t(&extended_uri.get_scheme()));
    // The RFC 3986 Appendix B expression alone would read
    // "git@example.com" as the scheme.
    assert_eq!("git@example.com:user/repo", raw_path(&extended_uri));
    assert_eq!(
        raw_path(&new_uri(b"git@example.com:user/repo")),
        raw_path(&extended_uri)
    );
}

/// `Uri::withQueryValue($uri, $key, $value)`.
fn with_query_value(uri: &PsrUri, key: &str, value: Option<&str>) -> PsrUri {
    uri::with_query_value(uri, key.as_bytes(), value.map(str::as_bytes)).unwrap()
}

/// `Uri::withoutQueryValue($uri, $key)`.
fn without_query_value(uri: &PsrUri, key: &str) -> PsrUri {
    uri::without_query_value(uri, key.as_bytes()).unwrap()
}

/// `['k' => 'v' | null, ...]`.
fn key_values(entries: &[(&str, Option<&str>)]) -> PhpArray {
    let mut array = PhpArray::new();
    for (key, value) in entries {
        array.insert(Key::from(*key), value.map_or(Value::Null, Value::from));
    }
    array
}

#[test]
fn test_add_and_remove_query_values() {
    let uri = empty();
    let uri = with_query_value(&uri, "a", Some("b"));
    let uri = with_query_value(&uri, "c", Some("d"));
    let uri = with_query_value(&uri, "e", None);
    assert_eq!("a=b&c=d&e", t(&uri.get_query()));

    let uri = without_query_value(&uri, "c");
    assert_eq!("a=b&e", t(&uri.get_query()));
    let uri = without_query_value(&uri, "e");
    assert_eq!("a=b", t(&uri.get_query()));
    let uri = without_query_value(&uri, "a");
    assert_eq!("", t(&uri.get_query()));
}

#[test]
fn test_with_query_values() {
    let uri = uri::with_query_values(
        &empty(),
        &key_values(&[("key1", Some("value1")), ("key2", Some("value2"))]),
    )
    .unwrap();
    assert_eq!("key1=value1&key2=value2", t(&uri.get_query()));
}

#[test]
fn test_with_query_values_accepts_null() {
    let uri = uri::with_query_values(
        &empty(),
        &key_values(&[("key1", Some("value1")), ("key2", None)]),
    )
    .unwrap();
    assert_eq!("key1=value1&key2", t(&uri.get_query()));
}

#[test]
fn test_with_query_values_rejects_non_string_value() {
    for case in provider(CLASS, "nonStringQueryValueProvider") {
        let mut array = PhpArray::new();
        array.insert(Key::from("key"), case.args[0].clone());
        let error = uri::with_query_values(&empty(), &array).err().unwrap();
        assert!(
            exception::instance_of(&error, INVALID_ARGUMENT),
            "{}",
            case.name
        );
        assert!(
            message(&error).contains("Query string values must be a string or null"),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_with_query_values_replaces_same_keys() {
    let uri = uri::with_query_values(
        &empty(),
        &key_values(&[("key1", Some("value1")), ("key2", Some("value2"))]),
    )
    .unwrap();
    let uri = uri::with_query_values(&uri, &key_values(&[("key2", Some("newvalue"))])).unwrap();
    assert_eq!("key1=value1&key2=newvalue", t(&uri.get_query()));
}

#[test]
fn test_with_query_value_replaces_same_keys() {
    let uri = empty();
    let uri = with_query_value(&uri, "a", Some("b"));
    let uri = with_query_value(&uri, "c", Some("d"));
    let uri = with_query_value(&uri, "a", Some("e"));
    assert_eq!("c=d&a=e", t(&uri.get_query()));
}

#[test]
fn test_without_query_value_removes_all_same_keys() {
    let uri = empty().with_query(b"a=b&c=d&a=e").unwrap();
    let uri = without_query_value(&uri, "a");
    assert_eq!("c=d", t(&uri.get_query()));
}

#[test]
fn test_remove_non_existing_query_value() {
    let uri = with_query_value(&empty(), "a", Some("b"));
    let uri = without_query_value(&uri, "c");
    assert_eq!("a=b", t(&uri.get_query()));
}

#[test]
fn test_with_query_value_handles_encoding() {
    let uri = with_query_value(&empty(), "E=mc^2", Some("ein&stein"));
    assert_eq!(
        "E%3Dmc%5E2=ein%26stein",
        t(&uri.get_query()),
        "Decoded key/value get encoded"
    );

    let uri = with_query_value(&empty(), "E%3Dmc%5e2", Some("ein%26stein"));
    assert_eq!(
        "E%3Dmc%5e2=ein%26stein",
        t(&uri.get_query()),
        "Encoded key/value do not get double-encoded"
    );
}

#[test]
fn test_with_query_value_encodes_plus_sign() {
    let uri = with_query_value(&empty(), "a+b", Some("c+d"));
    assert_eq!(
        "a%2Bb=c%2Bd",
        t(&uri.get_query()),
        "Plus signs in key and value get encoded to %2B"
    );

    let uri = with_query_value(&empty(), "query", Some("a+b c"));
    assert_eq!(
        "query=a%2Bb%20c",
        t(&uri.get_query()),
        "Plus sign is encoded distinctly from space"
    );
}

#[test]
fn test_without_query_value_handles_encoding() {
    // The case of the percent-encoding does not matter.
    let uri = empty().with_query(b"E%3dmc%5E2=einstein&foo=bar").unwrap();
    let uri = without_query_value(&uri, "E=mc^2");
    assert_eq!(
        "foo=bar",
        t(&uri.get_query()),
        "Handles key in decoded form"
    );

    let uri = empty().with_query(b"E%3dmc%5E2=einstein&foo=bar").unwrap();
    let uri = without_query_value(&uri, "E%3Dmc%5e2");
    assert_eq!(
        "foo=bar",
        t(&uri.get_query()),
        "Handles key in encoded form"
    );
}

#[test]
fn test_scheme_is_normalized_to_lowercase() {
    let uri = new_uri(b"HTTP://example.com");
    assert_eq!("http", t(&uri.get_scheme()));
    assert_eq!("http://example.com", s(&uri));

    let uri = new_uri(b"//example.com").with_scheme(b"HTTP").unwrap();
    assert_eq!("http", t(&uri.get_scheme()));
    assert_eq!("http://example.com", s(&uri));
}

#[test]
fn test_host_is_normalized_to_lowercase() {
    let uri = new_uri(b"//eXaMpLe.CoM");
    assert_eq!("example.com", t(&uri.get_host()));
    assert_eq!("//example.com", s(&uri));

    let uri = empty().with_host(b"eXaMpLe.CoM").unwrap();
    assert_eq!("example.com", t(&uri.get_host()));
    assert_eq!("//example.com", s(&uri));
}

#[test]
fn test_host_percent_encoding_is_normalized_to_uppercase_hex() {
    let uri = new_uri(b"http://a%c3%a9b/");
    assert_eq!("a%C3%A9b", t(&uri.get_host()));
    assert_eq!("http://a%C3%A9b/", s(&uri));

    let uri = empty().with_host(b"A%c3%a9B").unwrap();
    assert_eq!("a%C3%A9b", t(&uri.get_host()));
}

#[test]
fn test_parse_rejects_hosts_with_invalid_percent_encoding() {
    for case in provider(CLASS, "getHostsWithInvalidPercentEncoding") {
        let input = [b"http://", &case.bytes(0)[..], b"/"].concat();
        let error = Uri::new(&input).err();
        assert!(
            error.is_some_and(|e| exception::instance_of(&e, MALFORMED)),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_with_host_rejects_invalid_percent_encoding() {
    for case in provider(CLASS, "getHostsWithInvalidPercentEncoding") {
        let error = empty().with_host(&case.bytes(0)).err();
        assert!(
            error.is_some_and(|e| exception::instance_of(&e, INVALID_ARGUMENT)),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_percent_encoded_non_delimiter_octets_in_host_stay_accepted() {
    assert_eq!(
        "ex%61mple%FFcom",
        t(&new_uri(b"http://ex%61mple%FFcom/").get_host())
    );
}

#[test]
fn test_common_non_dns_hosts_stay_valid() {
    let uri = empty().with_host(b"foo_bar").unwrap();
    assert_eq!("foo_bar", t(&uri.get_host()));
    assert_eq!("//foo_bar", s(&uri));

    let uri = empty().with_host(b"localhost").unwrap();
    assert_eq!("localhost", t(&uri.get_host()));
    assert_eq!("//localhost", s(&uri));

    let uri = new_uri(b"http://[v1.fe80]/");
    assert_eq!("[v1.fe80]", t(&uri.get_host()));
    assert_eq!("http://[v1.fe80]/", s(&uri));
}

#[test]
fn test_parse_and_with_host_accept_same_bracketed_hosts() {
    for case in provider(CLASS, "getBracketedHostsForParseWithHostParity") {
        let host = case.bytes(0);
        let expected = case.bytes(1);
        let parsed = new_uri(&[b"http://", &host[..], b"/"].concat());
        let with_host = empty().with_host(&host).unwrap();
        assert_eq!(expected, parsed.get_host().as_bytes(), "{}", case.name);
        assert_eq!(expected, with_host.get_host().as_bytes(), "{}", case.name);
        assert_eq!(
            [b"http://", &expected[..], b"/"].concat(),
            parsed.to_php_string().as_bytes(),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_parse_accepts_bracketed_ip_literals_with_userinfo_and_network_path() {
    let uri = new_uri(b"http://user@[::1]/");
    assert_eq!("[::1]", t(&uri.get_host()));
    assert_eq!("user", t(&uri.get_user_info()));

    assert_eq!("[::1]", t(&new_uri(b"//[::1]/").get_host()));
    assert_eq!("[::1]", t(&new_uri(b"//[::1]").get_host()));

    let uri = new_uri(b"http://user:pw@[::1]:8080/admin");
    assert_eq!("[::1]", t(&uri.get_host()));
    assert_eq!("user:pw", t(&uri.get_user_info()));
    assert_eq!(Some(8080), uri.get_port());
}

#[test]
fn test_parse_encodes_userinfo_before_bracketed_ip_literal() {
    for case in provider(CLASS, "getBracketedIpLiteralUserinfoEncodingCases") {
        let uri = new_uri(&case.bytes(0));
        assert_eq!(
            case.bytes(1),
            uri.get_user_info().as_bytes(),
            "{}",
            case.name
        );
        assert_eq!(
            case.bytes(2),
            uri.to_php_string().as_bytes(),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_parse_rejects_invalid_utf8_userinfo_before_bracketed_ip_literal() {
    assert_thrown(Uri::new(b"http://us\xFFer@[::1]/"), MALFORMED, "");
}

#[test]
fn test_parse_rejects_del_in_bracketed_ip_literal_host() {
    assert_thrown(Uri::new(b"http://[v1.a\x7Fb]/"), MALFORMED, "");
}

#[test]
fn test_parse_rejects_unsupported_ipv6_zone_identifier_host() {
    assert_thrown(Uri::new(b"http://[fe80::1%25eth0]/"), MALFORMED, "");
}

/// Runs a provider whose URIs `new Uri()` rejects as malformed.
fn assert_all_malformed(provider_name: &str) {
    for case in provider(CLASS, provider_name) {
        let error = Uri::new(&case.bytes(0)).err();
        assert!(
            error.is_some_and(|e| exception::instance_of(&e, MALFORMED)),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_parse_rejects_percent_encoding_in_bracketed_host() {
    assert_all_malformed("getBracketedHostsWithPercentEncoding");
}

#[test]
fn test_parse_rejects_invalid_bracketed_ip_literal_suffix() {
    assert_all_malformed("getInvalidBracketedIpLiteralSuffixes");
}

#[test]
fn test_parse_preserves_host_for_valid_bracketed_ip_literal_suffix() {
    for case in provider(CLASS, "getValidBracketedIpLiteralSuffixes") {
        assert_eq!(
            "[::1]",
            t(&new_uri(&case.bytes(0)).get_host()),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_parse_rejects_bracketed_hosts_with_delimiters() {
    assert_all_malformed("getBracketedHostsWithDelimiters");
}

#[test]
fn test_parse_rejects_invalid_bracketed_hosts_with_intact_host_message() {
    for case in provider(CLASS, "getInvalidDelimiterFreeBracketedHosts") {
        assert_thrown(Uri::new(&case.bytes(0)), MALFORMED, "[gggg::1]");
    }
}

#[test]
fn test_with_host_rejects_invalid_bracketed_host_with_plain_invalid_argument_exception() {
    let error = empty().with_host(b"[gggg::1]").err().unwrap();
    assert!(exception::instance_of(&error, INVALID_ARGUMENT));
    assert!(!exception::instance_of(&error, MALFORMED));
    assert!(message(&error).contains("[gggg::1]"));
}

#[test]
fn test_plus_bearing_ipv_future_remains_parse_with_host_divergence() {
    assert_thrown(Uri::new(b"http://[v1.fe80::a+en1]/"), MALFORMED, "");
}

#[test]
fn test_with_host_accepts_plus_bearing_ipv_future() {
    let uri = empty().with_host(b"[v1.fe80::a+en1]").unwrap();
    assert_eq!("[v1.fe80::a+en1]", t(&uri.get_host()));
}

#[test]
fn test_port_is_null_if_standard_port_for_scheme() {
    // HTTPS standard port
    let uri = new_uri(b"https://example.com:443");
    assert_eq!(None, uri.get_port());
    assert_eq!("example.com", t(&uri.get_authority()));

    let uri = new_uri(b"https://example.com")
        .with_port(Some(443))
        .unwrap();
    assert_eq!(None, uri.get_port());
    assert_eq!("example.com", t(&uri.get_authority()));

    // HTTP standard port
    let uri = new_uri(b"http://example.com:80");
    assert_eq!(None, uri.get_port());
    assert_eq!("example.com", t(&uri.get_authority()));

    let uri = new_uri(b"http://example.com").with_port(Some(80)).unwrap();
    assert_eq!(None, uri.get_port());
    assert_eq!("example.com", t(&uri.get_authority()));
}

#[test]
fn test_port_is_null_if_standard_port_for_web_socket_scheme() {
    // WSS standard port
    let uri = new_uri(b"wss://example.com:443/chat");
    assert_eq!(None, uri.get_port());
    assert_eq!("example.com", t(&uri.get_authority()));
    assert_eq!("wss://example.com/chat", s(&uri));

    let uri = new_uri(b"wss://example.com").with_port(Some(443)).unwrap();
    assert_eq!(None, uri.get_port());
    assert_eq!("example.com", t(&uri.get_authority()));

    // WS standard port
    let uri = new_uri(b"ws://example.com:80/chat");
    assert_eq!(None, uri.get_port());
    assert_eq!("example.com", t(&uri.get_authority()));
    assert_eq!("ws://example.com/chat", s(&uri));

    let uri = new_uri(b"ws://example.com").with_port(Some(80)).unwrap();
    assert_eq!(None, uri.get_port());
    assert_eq!("example.com", t(&uri.get_authority()));
}

#[test]
fn test_port_is_returned_if_scheme_unknown() {
    let uri = new_uri(b"//example.com").with_port(Some(80)).unwrap();
    assert_eq!(Some(80), uri.get_port());
    assert_eq!("example.com:80", t(&uri.get_authority()));
}

#[test]
fn test_standard_port_is_null_if_scheme_changes() {
    let uri = new_uri(b"http://example.com:443");
    assert_eq!("http", t(&uri.get_scheme()));
    assert_eq!(Some(443), uri.get_port());

    let uri = uri.with_scheme(b"https").unwrap();
    assert_eq!(None, uri.get_port());
}

#[test]
fn test_port_can_be_removed() {
    let uri = new_uri(b"http://example.com:8080").with_port(None).unwrap();
    assert_eq!(None, uri.get_port());
    assert_eq!("http://example.com", s(&uri));
}

/// In RFC 8986 the host is optional and the authority can only consist
/// of the user info and port.
#[test]
fn test_authority_with_user_info_or_port_but_without_host() {
    let uri = empty().with_user_info(b"user", Some(b"pass")).unwrap();
    assert_eq!("user:pass", t(&uri.get_user_info()));
    assert_eq!("user:pass@", t(&uri.get_authority()));

    let uri = uri.with_port(Some(8080)).unwrap();
    assert_eq!(Some(8080), uri.get_port());
    assert_eq!("user:pass@:8080", t(&uri.get_authority()));
    assert_eq!("//user:pass@:8080", s(&uri));

    let uri = uri.with_user_info(b"", None).unwrap();
    assert_eq!(":8080", t(&uri.get_authority()));
}

#[test]
fn test_host_in_http_uri_defaults_to_localhost() {
    let uri = empty().with_scheme(b"http").unwrap();
    assert_eq!("localhost", t(&uri.get_host()));
    assert_eq!("localhost", t(&uri.get_authority()));
    assert_eq!("http://localhost", s(&uri));
}

#[test]
fn test_host_in_https_uri_defaults_to_localhost() {
    let uri = empty().with_scheme(b"https").unwrap();
    assert_eq!("localhost", t(&uri.get_host()));
    assert_eq!("localhost", t(&uri.get_authority()));
    assert_eq!("https://localhost", s(&uri));
}

#[test]
fn test_file_scheme_with_empty_host_reconstruction() {
    let uri = new_uri(b"file:///tmp/filename.ext");
    assert_eq!("", t(&uri.get_host()));
    assert_eq!("", t(&uri.get_authority()));
    assert_eq!("file:///tmp/filename.ext", s(&uri));
}

/// `(string) new Uri($uri)`.
fn round(uri: &str) -> String {
    s(&new_uri(uri.as_bytes()))
}

#[test]
fn test_file_uri_without_authority_keeps_rootless_path() {
    let uri = new_uri(b"file:foo/bar");
    assert_eq!("foo/bar", t(&uri.get_path()));
    assert_eq!("file:foo/bar", s(&uri));
    assert_eq!("file:foo/bar", round(&s(&uri)));
    assert_eq!("file:///foo", round("file:/foo"));
    assert_eq!("file:////tmp", round("file:////tmp"));
}

#[test]
fn test_file_uri_without_authority_and_path_serializes_without_separator() {
    let uri = new_uri(b"file:");
    assert_eq!("", t(&uri.get_path()));
    assert_eq!("file:", s(&uri));
    assert_eq!("file:", round(&s(&uri)));
    assert_eq!(
        "file:",
        s(&Uri::from_parts(&parts(&[("scheme", b"file")])).unwrap())
    );
    assert_eq!("file:", s(&new_uri(b"file:///x").with_path(b"").unwrap()));
}

#[test]
fn test_file_uri_without_authority_and_path_keeps_query_and_fragment() {
    assert_eq!("file:?q", round("file:?q"));
    assert_eq!("file:?q", round(&round("file:?q")));
    assert_eq!("file:#f", round("file:#f"));
    assert_eq!("file:#f", round(&round("file:#f")));
    assert_eq!("file:?q#f", round("file:?q#f"));
    assert_eq!("file:?q#f", round(&round("file:?q#f")));
}

#[test]
fn test_compose_components() {
    for case in provider(CLASS, "composeComponentsProvider") {
        let scheme = case.bytes_or_null(0);
        let authority = case.bytes_or_null(1);
        let query = case.bytes_or_null(3);
        let fragment = case.bytes_or_null(4);
        let composed = uri::compose_components(
            scheme.as_deref(),
            authority.as_deref(),
            &case.bytes(2),
            query.as_deref(),
            fragment.as_deref(),
        );
        assert_eq!(case.bytes(5), composed.as_bytes(), "{}", case.name);
    }
}

#[test]
fn test_uri_components_get_encoded_properly() {
    for case in provider(CLASS, "uriComponentsEncodingProvider") {
        let uri = new_uri(&case.bytes(0));
        assert_eq!(case.bytes(1), uri.get_path().as_bytes(), "{}", case.name);
        assert_eq!(case.bytes(2), uri.get_query().as_bytes(), "{}", case.name);
        assert_eq!(
            case.bytes(3),
            uri.get_fragment().as_bytes(),
            "{}",
            case.name
        );
        assert_eq!(
            case.bytes(4),
            uri.to_php_string().as_bytes(),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_with_path_encodes_properly() {
    let uri = empty().with_path("/baz?#€/b%61r".as_bytes()).unwrap();
    // Query and fragment delimiters and multibyte chars are encoded.
    assert_eq!("/baz%3F%23%E2%82%AC/b%61r", t(&uri.get_path()));
    assert_eq!("/baz%3F%23%E2%82%AC/b%61r", s(&uri));
}

#[test]
fn test_with_query_encodes_properly() {
    let uri = empty().with_query("?=#&€=/&b%61r".as_bytes()).unwrap();
    // A query starting with a "?" is valid and must not be removed.
    assert_eq!("?=%23&%E2%82%AC=/&b%61r", t(&uri.get_query()));
    assert_eq!("??=%23&%E2%82%AC=/&b%61r", s(&uri));
}

#[test]
fn test_with_fragment_encodes_properly() {
    let uri = empty().with_fragment("#€?/b%61r".as_bytes());
    // A fragment starting with a "#" is valid and must not be removed.
    assert_eq!("%23%E2%82%AC?/b%61r", t(&uri.get_fragment()));
    assert_eq!("#%23%E2%82%AC?/b%61r", s(&uri));
}

#[test]
fn test_allows_for_relative_uri() {
    let uri = empty().with_path(b"foo").unwrap();
    assert_eq!("foo", t(&uri.get_path()));
    assert_eq!("foo", s(&uri));
}

#[test]
fn test_relative_path_and_authority() {
    let uri = empty()
        .with_host(b"example.com")
        .unwrap()
        .with_path(b"foo")
        .unwrap();
    assert_eq!("foo", t(&uri.get_path()));
    assert_eq!("//example.com/foo", s(&uri));
}

#[test]
fn test_path_starting_with_two_slashes_and_no_authority_is_invalid() {
    // URI "//foo" would be read as a network reference.
    assert_thrown(
        empty().with_path(b"//foo"),
        INVALID_ARGUMENT,
        "The path of a URI without an authority must not start with two slashes \"//\"",
    );
}

#[test]
fn test_path_starting_with_two_slashes() {
    let uri = new_uri(b"http://example.org//path-not-host.com");
    assert_eq!("/path-not-host.com", t(&uri.get_path()));
    assert_eq!("http://example.org//path-not-host.com", s(&uri));

    let uri = uri.with_scheme(b"").unwrap();
    // This is still valid.
    assert_eq!("//example.org//path-not-host.com", s(&uri));
    // Now it becomes invalid.
    assert_thrown(uri.with_host(b""), INVALID_ARGUMENT, "");
}

#[test]
fn test_get_path_normalizes_multiple_leading_slashes() {
    assert_eq!(
        "/valid///path",
        t(&new_uri(b"http://example.org//valid///path").get_path())
    );
}

#[test]
fn test_string_representation_preserves_multiple_leading_slashes() {
    assert_eq!(
        "http://example.org//valid///path",
        round("http://example.org//valid///path")
    );
}

#[test]
fn test_get_path_preserves_internal_multiple_slashes() {
    let uri = new_uri(b"http://example.org/valid///path");
    assert_eq!("/valid///path", t(&uri.get_path()));
    assert_eq!("http://example.org/valid///path", s(&uri));
}

#[test]
fn test_relative_uri_with_path_beginng_with_colon_segment_is_invalid() {
    assert_thrown(
        empty().with_path(b"mailto:foo"),
        INVALID_ARGUMENT,
        "A relative URI must not have a path beginning with a segment containing a colon",
    );
}

#[test]
fn test_relative_uri_with_path_having_colon_segment() {
    let uri = new_uri(b"urn:/mailto:foo").with_scheme(b"").unwrap();
    assert_eq!("/mailto:foo", t(&uri.get_path()));

    assert_thrown(
        new_uri(b"urn:mailto:foo").with_scheme(b""),
        INVALID_ARGUMENT,
        "",
    );
}

#[test]
fn test_default_return_values_of_getters() {
    assert_components(&empty(), "", "", "", "", None, "", "", "");
}

#[test]
fn test_immutability() {
    let uri = empty();
    let not_same = |other: PsrUri| assert!(!Arc::ptr_eq(&uri, &other));
    not_same(uri.with_scheme(b"https").unwrap());
    not_same(uri.with_user_info(b"user", Some(b"pass")).unwrap());
    not_same(uri.with_host(b"example.com").unwrap());
    not_same(uri.with_port(Some(8080)).unwrap());
    not_same(uri.with_path(b"/path/123").unwrap());
    not_same(uri.with_query(b"q=abc").unwrap());
    not_same(uri.with_fragment(b"test"));
}

/// `$a == $b` for two `Uri` instances: the same class and components.
fn loose_equal(a: &PsrUri, b: &PsrUri) -> bool {
    uri::class_of(a) == uri::class_of(b)
        && a.get_scheme() == b.get_scheme()
        && a.get_user_info() == b.get_user_info()
        && a.get_host() == b.get_host()
        && a.get_port() == b.get_port()
        && a.get_path() == b.get_path()
        && a.get_query() == b.get_query()
        && a.get_fragment() == b.get_fragment()
}

#[test]
fn test_to_string_does_not_affect_loose_comparison() {
    let uri1 = new_uri(b"http://test.com");
    let uri2 = new_uri(b"http://test.com");
    assert!(loose_equal(&uri1, &uri2));
    assert_eq!("http://test.com", s(&uri2));
    assert!(loose_equal(&uri1, &uri2));
}

#[test]
fn test_extending_classes_instantiates() {
    // The non-standard port runs the private methods, which must work for
    // a subclass.
    let uri = Uri::subclass("GuzzleHttp\\Tests\\Psr7\\ExtendedUriTest", b"http://h:9/").unwrap();
    assert_eq!(
        Some("GuzzleHttp\\Tests\\Psr7\\ExtendedUriTest"),
        uri::class_of(&uri)
    );
}

#[test]
fn test_special_chars_of_user_info() {
    // The `userInfo` must always be URL-encoded.
    let uri = empty()
        .with_user_info(b"foo@bar.com", Some(b"pass#word"))
        .unwrap();
    assert_eq!("foo%40bar.com:pass%23word", t(&uri.get_user_info()));

    // The `userInfo` can already be URL-encoded: it is not encoded twice.
    let uri = empty()
        .with_user_info(b"foo%40bar.com", Some(b"pass%23word"))
        .unwrap();
    assert_eq!("foo%40bar.com:pass%23word", t(&uri.get_user_info()));
}

#[test]
fn test_internationalized_domain_name() {
    let uri = new_uri("https://яндекс.рф".as_bytes());
    assert_eq!("яндекс.рф", t(&uri.get_host()));

    let uri = new_uri("https://яндекAс.рф".as_bytes());
    assert_eq!("яндекaс.рф", t(&uri.get_host()));
}

#[test]
fn test_host_without_non_ascii_data_is_not_deprecated() {
    for case in provider(CLASS, "getUrisWithoutNonAsciiHostData") {
        let input = case.bytes(0);
        let (_, deprecations) = collect(|| new_uri(&input));
        assert!(deprecations.is_empty(), "{}", case.name);
    }
}

#[test]
fn test_ipv6_host() {
    let uri = new_uri(b"https://[2a00:f48:1008::212:183:10]");
    assert_eq!("[2a00:f48:1008::212:183:10]", t(&uri.get_host()));

    let uri = new_uri(b"https://[2A00:F48:1008::212:183:10]");
    assert_eq!("[2a00:f48:1008::212:183:10]", t(&uri.get_host()));

    let uri = new_uri(b"http://[2a00:f48:1008::212:183:10]:56?foo=bar");
    assert_eq!("[2a00:f48:1008::212:183:10]", t(&uri.get_host()));
    assert_eq!(Some(56), uri.get_port());
    assert_eq!("foo=bar", t(&uri.get_query()));

    let uri = new_uri(b"https://[2a00:F48:1008::212:183:10]/path?foo=bar#frag");
    assert_eq!("[2a00:f48:1008::212:183:10]", t(&uri.get_host()));
    assert_eq!("/path", t(&uri.get_path()));
    assert_eq!("foo=bar", t(&uri.get_query()));
    assert_eq!("frag", t(&uri.get_fragment()));
}

#[test]
fn test_can_parse_ipv6_literals_with_embedded_ipv4() {
    for case in provider(CLASS, "getUrisWithIpv6EmbeddedIpv4Literals") {
        let parsed = new_uri(&case.bytes(0));
        assert_eq!(
            case.bytes(1),
            parsed.to_php_string().as_bytes(),
            "{}",
            case.name
        );
        assert_eq!(case.bytes(2), parsed.get_host().as_bytes(), "{}", case.name);
        assert_eq!(case.int_or_null(3), parsed.get_port(), "{}", case.name);
    }
}

#[test]
fn test_canonicalizes_ipv6_hosts() {
    for case in provider(CLASS, "getIpv6CanonicalizationTestCases") {
        let uri = new_uri(&case.bytes(0));
        assert_eq!(case.bytes(1), uri.get_host().as_bytes(), "{}", case.name);
        assert_eq!(
            case.bytes(2),
            uri.to_php_string().as_bytes(),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_canonicalizes_ipv6_hosts_from_all_construction_paths() {
    let uri = new_uri(b"http://[0:0::1]/");
    assert_eq!("[::1]", t(&uri.get_host()));
    assert_eq!("http://[::1]/", s(&uri));
    assert_eq!(s(&uri), round(&s(&uri)));

    let uri = empty().with_host(b"[0:0::1]").unwrap();
    assert_eq!("[::1]", t(&uri.get_host()));

    let uri = Uri::from_parts(&parts(&[("scheme", b"http"), ("host", b"[0:0::1]")])).unwrap();
    assert_eq!("[::1]", t(&uri.get_host()));
}

#[test]
fn test_parse_uri_rejects_malformed_ipv6_literals_with_embedded_ipv4() {
    assert_all_malformed("getMalformedIpv6LiteralsWithEmbeddedIpv4");
}

#[test]
fn test_json_serializable() {
    let uri = new_uri(b"https://example.com");
    let mut array = PhpArray::new();
    array.insert(
        Key::from("uri"),
        Value::String(uri::json_serialize(&uri).unwrap()),
    );
    let encoded = json::encode(&Value::Array(array), 0, 512).unwrap();
    assert_eq!(
        Some(r#"{"uri":"https:\/\/example.com"}"#.to_owned()),
        encoded.json
    );
}
