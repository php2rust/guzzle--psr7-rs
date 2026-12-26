//! Port of tests/RequestTest.php.
//!
//! A `Request` is a Rust value: "the same instance" (`assertSame($r,
//! $r->with...())`) is a request with the same state, the same URI and
//! the same body stream. `createMock(UriInterface::class)` is
//! [`MockUri`], which gives the configured parts and the default values
//! of a PHPUnit mock for the rest. `FnStream::decorate()` is
//! [`ToStringSpy`].
//!
//! Upstream: guzzlehttp/psr7 tests/RequestTest.php

use std::sync::{Arc, Mutex};

use php2rs_compatibility_tools::value as php_value;
use php2rs_compatibility_tools::value::{PhpArray, PhpString, Thrown, Value};
use php2rs_guzzle_psr7::utils::{self, StreamSource};
use php2rs_guzzle_psr7::{Request, Uri, exception};
use psr_http_message::{
    MessageInterface, RequestInterface, Stream as PsrStream, Uri as PsrUri, UriInterface,
};

use crate::response_test::{ToStringSpy, expected, header_array, headers_of, list, t};
use crate::support::{assert_thrown, message, provider};

const CLASS: &str = "RequestTest";
const INVALID_ARGUMENT: &str = "InvalidArgumentException";

fn request(method: &str, uri: &str) -> Request {
    Request::new(method.as_bytes(), uri, &PhpArray::new(), None, b"1.1").unwrap()
}

fn request_with(uri: &str, headers: &PhpArray) -> Result<Request, Thrown> {
    Request::new(b"GET", uri, headers, None, b"1.1")
}

fn host(value: &str) -> PhpArray {
    header_array(&[("Host", Value::from(value))])
}

fn uri(s: &str) -> PsrUri {
    Uri::new(s.as_bytes()).unwrap()
}

/// `assertSame($r1, $r2)` for a value type: the same method, target,
/// URI, headers and body.
fn is_same(r1: &Request, r2: &Request) -> bool {
    r1.get_method() == r2.get_method()
        && r1.get_request_target() == r2.get_request_target()
        && Arc::ptr_eq(&r1.get_uri(), &r2.get_uri())
        && headers_of(r1) == headers_of(r2)
        && r1.get_protocol_version() == r2.get_protocol_version()
        && Arc::ptr_eq(&r1.get_body(), &r2.get_body())
}

/// `$this->createMock(UriInterface::class)` with `getPath`, `getQuery`,
/// `getHost` and `getPort` configured; it counts the calls to `getHost`
/// and `getPort` for `expects(self::never())`.
#[derive(Default)]
struct MockUri {
    path: &'static [u8],
    query: &'static [u8],
    host: &'static [u8],
    port: Option<i64>,
    host_or_port_calls: Mutex<usize>,
}

impl MockUri {
    fn new(
        path: &'static [u8],
        query: &'static [u8],
        host: &'static [u8],
        port: Option<i64>,
    ) -> Arc<Self> {
        Arc::new(Self {
            path,
            query,
            host,
            port,
            host_or_port_calls: Mutex::new(0),
        })
    }

    fn host_or_port_calls(&self) -> usize {
        *self.host_or_port_calls.lock().unwrap()
    }

    /// A method a mock does not configure gives a mock of its return
    /// type.
    fn other() -> PsrUri {
        Arc::new(Self::default())
    }
}

impl UriInterface for MockUri {
    fn get_scheme(&self) -> PhpString {
        PhpString::default()
    }
    fn get_authority(&self) -> PhpString {
        PhpString::default()
    }
    fn get_user_info(&self) -> PhpString {
        PhpString::default()
    }
    fn get_host(&self) -> PhpString {
        *self.host_or_port_calls.lock().unwrap() += 1;
        PhpString::from(self.host)
    }
    fn get_port(&self) -> Option<i64> {
        *self.host_or_port_calls.lock().unwrap() += 1;
        self.port
    }
    fn get_path(&self) -> PhpString {
        PhpString::from(self.path)
    }
    fn get_query(&self) -> PhpString {
        PhpString::from(self.query)
    }
    fn get_fragment(&self) -> PhpString {
        PhpString::default()
    }
    fn with_scheme(&self, _: &[u8]) -> Result<PsrUri, Thrown> {
        Ok(Self::other())
    }
    fn with_user_info(&self, _: &[u8], _: Option<&[u8]>) -> Result<PsrUri, Thrown> {
        Ok(Self::other())
    }
    fn with_host(&self, _: &[u8]) -> Result<PsrUri, Thrown> {
        Ok(Self::other())
    }
    fn with_port(&self, _: Option<i64>) -> Result<PsrUri, Thrown> {
        Ok(Self::other())
    }
    fn with_path(&self, _: &[u8]) -> Result<PsrUri, Thrown> {
        Ok(Self::other())
    }
    fn with_query(&self, _: &[u8]) -> Result<PsrUri, Thrown> {
        Ok(Self::other())
    }
    fn with_fragment(&self, _: &[u8]) -> PsrUri {
        Self::other()
    }
    fn to_php_string(&self) -> PhpString {
        PhpString::default()
    }
}

#[test]
fn test_request_uri_may_be_string() {
    let r = request("GET", "/");
    assert_eq!("/", t(&r.get_uri().to_php_string()));
}

#[test]
fn test_request_uri_may_be_uri() {
    let uri = uri("/");
    let r = Request::new(b"GET", Arc::clone(&uri), &PhpArray::new(), None, b"1.1").unwrap();
    assert!(Arc::ptr_eq(&uri, &r.get_uri()));
}

#[test]
fn test_validate_request_uri() {
    assert_thrown(
        Request::new(b"GET", "///", &PhpArray::new(), None, b"1.1"),
        INVALID_ARGUMENT,
        "",
    );
}

fn with_body(body: Option<&str>) -> Request {
    Request::new(
        b"GET",
        "/",
        &PhpArray::new(),
        body.map(StreamSource::from),
        b"1.1",
    )
    .unwrap()
}

#[test]
fn test_can_construct_with_body() {
    let r = with_body(Some("baz"));
    assert_eq!("baz", t(&r.get_body().to_php_string().unwrap()));
}

#[test]
fn test_null_body() {
    let r = with_body(None);
    assert_eq!("", t(&r.get_body().to_php_string().unwrap()));
}

#[test]
fn test_falsey_body() {
    let r = with_body(Some("0"));
    assert_eq!("0", t(&r.get_body().to_php_string().unwrap()));
}

#[test]
fn test_constructor_does_not_read_stream_body() {
    let stream_is_read = Arc::new(Mutex::new(false));
    let body: PsrStream = Arc::new(ToStringSpy {
        inner: utils::stream_for(StreamSource::from(""), &PhpArray::new()).unwrap(),
        read: Arc::clone(&stream_is_read),
    });
    let r = Request::new(
        b"GET",
        "/",
        &PhpArray::new(),
        Some(StreamSource::Stream(Arc::clone(&body))),
        b"1.1",
    )
    .unwrap();
    assert!(!*stream_is_read.lock().unwrap());
    assert!(Arc::ptr_eq(&body, &r.get_body()));
}

#[test]
fn test_preserves_method_case() {
    let r = request("get", "/");
    assert_eq!("get", t(&r.get_method()));
}

#[test]
fn test_with_method_preserves_method_case() {
    let r = request("GET", "/");
    assert_eq!("put", t(&r.with_method(b"put").unwrap().get_method()));
}

#[test]
fn test_accepts_valid_custom_method_tokens() {
    for case in provider(CLASS, "validCustomMethodProvider") {
        let method = case.bytes(0);
        let request = Request::new(&method, "/", &PhpArray::new(), None, b"1.1").unwrap();
        assert_eq!(method, request.get_method().as_bytes(), "{}", case.name);
    }
}

#[test]
fn test_with_method_accepts_valid_custom_method_tokens() {
    for case in provider(CLASS, "validCustomMethodProvider") {
        let method = case.bytes(0);
        let request = request("GET", "/");
        let method_of = request.with_method(&method).unwrap().get_method();
        assert_eq!(method, method_of.as_bytes(), "{}", case.name);
    }
}

#[test]
fn test_constructor_rejects_invalid_method() {
    for case in provider(CLASS, "invalidMethodProvider") {
        let method = case.bytes(0);
        let result = Request::new(&method, "/", &PhpArray::new(), None, b"1.1");
        assert_thrown(result, INVALID_ARGUMENT, "");
    }
}

#[test]
fn test_with_method_rejects_invalid_method() {
    for case in provider(CLASS, "invalidMethodProvider") {
        let request = request("GET", "/");
        assert_thrown(request.with_method(&case.bytes(0)), INVALID_ARGUMENT, "");
    }
}

#[test]
fn test_constructor_rejects_invalid_protocol_version() {
    for case in provider(CLASS, "protocolVersionWithLineSeparatorsProvider") {
        let version = case.bytes(0);
        let result = Request::new(b"GET", "/", &PhpArray::new(), None, &version);
        assert_thrown(result, INVALID_ARGUMENT, "");
    }
}

#[test]
fn test_with_protocol_version_rejects_invalid_protocol_version() {
    for case in provider(CLASS, "protocolVersionWithLineSeparatorsProvider") {
        let request = request("GET", "/");
        let result = request.with_protocol_version(&case.bytes(0));
        assert_thrown(result, INVALID_ARGUMENT, "");
    }
}

#[test]
fn test_with_uri() {
    let r1 = request("GET", "/");
    let u1 = r1.get_uri();
    let u2 = uri("http://www.example.com");
    let r2 = r1.with_uri(Arc::clone(&u2), false).unwrap();
    assert!(!is_same(&r1, &r2));
    assert!(Arc::ptr_eq(&u2, &r2.get_uri()));
    assert!(Arc::ptr_eq(&u1, &r1.get_uri()));
}

#[test]
fn test_same_instance_when_same_uri() {
    let r1 = request("GET", "http://foo.com");
    let r2 = r1.with_uri(r1.get_uri(), false).unwrap();
    assert!(is_same(&r1, &r2));
}

#[test]
fn test_same_instance_when_same_uri_and_host_with_port_is_already_synchronized() {
    let request = request("GET", "http://foo.com:8124/bar");
    let updated = request.with_uri(request.get_uri(), false).unwrap();
    assert!(is_same(&request, &updated));
    assert_eq!("foo.com:8124", t(&updated.get_header_line(b"Host")));
}

#[test]
fn test_with_uri_same_instance_adds_missing_host_header() {
    let request = request("GET", "http://foo.com:8124/bar").without_header(b"Host");
    let updated = request.with_uri(request.get_uri(), false).unwrap();
    assert!(!is_same(&request, &updated));
    assert!(!request.has_header(b"Host"));
    assert_eq!("foo.com:8124", t(&updated.get_header_line(b"Host")));
}

#[test]
fn test_with_uri_same_instance_preserve_host_adds_missing_host_header() {
    let request = request("GET", "http://foo.com:8124/bar").without_header(b"Host");
    let updated = request.with_uri(request.get_uri(), true).unwrap();
    assert!(!is_same(&request, &updated));
    assert_eq!("foo.com:8124", t(&updated.get_header_line(b"Host")));
}

#[test]
fn test_with_uri_same_instance_overrides_stale_host_when_not_preserving_host() {
    let request = request_with("http://foo.com:8124/bar", &host("wrong.example")).unwrap();
    let updated = request.with_uri(request.get_uri(), false).unwrap();
    assert!(!is_same(&request, &updated));
    assert_eq!("wrong.example", t(&request.get_header_line(b"Host")));
    assert_eq!("foo.com:8124", t(&updated.get_header_line(b"Host")));
}

#[test]
fn test_with_uri_same_instance_preserve_host_updates_empty_host_header() {
    let request = request_with("http://foo.com:8124/bar", &host("")).unwrap();
    let updated = request.with_uri(request.get_uri(), true).unwrap();
    assert!(!is_same(&request, &updated));
    assert_eq!("", t(&request.get_header_line(b"Host")));
    assert_eq!("foo.com:8124", t(&updated.get_header_line(b"Host")));
}

#[test]
fn test_with_uri_same_instance_preserve_host_keeps_non_empty_host() {
    let request = request_with("http://foo.com:8124/bar", &host("custom.example")).unwrap();
    let updated = request.with_uri(request.get_uri(), true).unwrap();
    assert!(is_same(&request, &updated));
    assert_eq!("custom.example", t(&updated.get_header_line(b"Host")));
}

#[test]
fn test_with_uri_preserve_host_updates_empty_host_header_for_different_uri() {
    let request = request_with("http://foo.com/bar", &host("")).unwrap();
    let updated = request
        .with_uri(uri("http://bar.com:8125/baz"), true)
        .unwrap();
    assert!(!is_same(&request, &updated));
    assert_eq!("bar.com:8125", t(&updated.get_header_line(b"Host")));
    assert_eq!(
        "http://bar.com:8125/baz",
        t(&updated.get_uri().to_php_string())
    );
}

#[test]
fn test_with_uri_preserve_host_does_not_read_uri_host_when_host_is_non_empty() {
    let mock = MockUri::new(b"/new", b"", b"", None);
    let request = request_with("http://foo.com", &host("custom.example")).unwrap();
    let uri: PsrUri = Arc::clone(&mock) as PsrUri;
    let updated = request.with_uri(Arc::clone(&uri), true).unwrap();
    assert_eq!(0, mock.host_or_port_calls());
    assert!(!is_same(&request, &updated));
    assert!(Arc::ptr_eq(&uri, &updated.get_uri()));
    assert_eq!("custom.example", t(&updated.get_header_line(b"Host")));
}

#[test]
fn test_with_uri_same_instance_rejects_invalid_uri_host_when_host_synchronization_is_required() {
    let uri: PsrUri = MockUri::new(b"/", b"", b"foo\nbar", None);
    let request = Request::new(b"GET", uri, &host("custom.example"), None, b"1.1").unwrap();
    assert_thrown(
        request.with_uri(request.get_uri(), false),
        INVALID_ARGUMENT,
        "",
    );
}

#[test]
fn test_with_request_target() {
    let r1 = request("GET", "/");
    let r2 = r1.with_request_target(b"*").unwrap();
    assert_eq!("*", t(&r2.get_request_target()));
    assert_eq!("/", t(&r1.get_request_target()));
}

#[test]
fn test_request_target_does_not_allow_spaces() {
    let r1 = request("GET", "/");
    assert_thrown(r1.with_request_target(b"/foo bar"), INVALID_ARGUMENT, "");
}

#[test]
fn test_request_target_does_not_allow_empty_string() {
    let r1 = request("GET", "/");
    assert_thrown(r1.with_request_target(b""), INVALID_ARGUMENT, "");
}

#[test]
fn test_request_target_does_not_allow_control_characters() {
    for case in provider(CLASS, "invalidRequestTargetProvider") {
        let r1 = request("GET", "/");
        assert_thrown(r1.with_request_target(&case.bytes(0)), INVALID_ARGUMENT, "");
    }
}

fn new_with_mock(uri: PsrUri) -> Result<Request, Thrown> {
    Request::new(b"GET", uri, &PhpArray::new(), None, b"1.1")
}

#[test]
fn test_constructor_rejects_invalid_request_target_from_uri_path() {
    let uri: PsrUri = MockUri::new(b"/foo\r\nbar", b"", b"", None);
    assert_thrown(new_with_mock(uri), INVALID_ARGUMENT, "");
}

#[test]
fn test_constructor_rejects_invalid_request_target_from_uri_query() {
    let uri: PsrUri = MockUri::new(b"/foo", b"x=1\0", b"", None);
    assert_thrown(new_with_mock(uri), INVALID_ARGUMENT, "");
}

#[test]
fn test_with_uri_rejects_invalid_derived_request_target() {
    let request = request("GET", "/");
    let uri: PsrUri = MockUri::new(b"/foo\x7Fbar", b"", b"", None);
    assert_thrown(request.with_uri(uri, false), INVALID_ARGUMENT, "");
}

#[test]
fn test_request_target_defaults_to_slash() {
    let r1 = request("GET", "");
    assert_eq!("/", t(&r1.get_request_target()));
    let r2 = request("GET", "*");
    assert_eq!("*", t(&r2.get_request_target()));
    let r3 = request("GET", "http://foo.com/bar baz/");
    assert_eq!("/bar%20baz/", t(&r3.get_request_target()));
}

#[test]
fn test_builds_request_target() {
    let r1 = request("GET", "http://foo.com/baz?bar=bam");
    assert_eq!("/baz?bar=bam", t(&r1.get_request_target()));
}

#[test]
fn test_builds_request_target_with_falsey_query() {
    let r1 = request("GET", "http://foo.com/baz?0");
    assert_eq!("/baz?0", t(&r1.get_request_target()));
}

#[test]
fn test_request_target_normalizes_multiple_leading_slashes_for_guzzle_uri() {
    let request = request("GET", "http://example.org//valid///path?x=1");
    assert_eq!("/valid///path?x=1", t(&request.get_request_target()));
}

#[test]
fn test_request_target_normalizes_multiple_leading_slashes_for_arbitrary_uri() {
    let uri: PsrUri = MockUri::new(b"//valid///path", b"x=1", b"", None);
    let request = new_with_mock(uri).unwrap();
    assert_eq!("/valid///path?x=1", t(&request.get_request_target()));
}

#[test]
fn test_request_target_preserves_internal_repeated_slashes() {
    let request = request("GET", "http://example.org/valid///path?x=1");
    assert_eq!("/valid///path?x=1", t(&request.get_request_target()));
}

#[test]
fn test_host_is_added_first() {
    let headers = header_array(&[("Foo", Value::from("Bar"))]);
    let r = request_with("http://foo.com/baz?bar=bam", &headers).unwrap();
    assert_eq!(
        expected(&[("Host", &["foo.com"]), ("Foo", &["Bar"])]),
        headers_of(&r)
    );
}

#[test]
fn test_header_value_with_whitespace() {
    let agent = "Linux f0f489981e90 5.10.104-linuxkit 1 SMP Wed Mar 9 19:05:23 UTC 2022 x86_64";
    let headers = header_array(&[("User-Agent", Value::from(agent))]);
    let r = request_with("https://example.com/", &headers).unwrap();
    assert_eq!(
        expected(&[("Host", &["example.com"]), ("User-Agent", &[agent])]),
        headers_of(&r)
    );
}

#[test]
fn test_empty_list_header_value_is_rejected() {
    let headers = header_array(&[("Foo", list(&[]))]);
    assert_thrown(
        request_with("https://example.com/", &headers),
        INVALID_ARGUMENT,
        "Header value must be a non-empty array or string.",
    );
}

#[test]
fn test_can_get_header_as_csv() {
    let headers = header_array(&[("Foo", list(&["a", "b", "c"]))]);
    let r = request_with("http://foo.com/baz?bar=bam", &headers).unwrap();
    assert_eq!("a, b, c", t(&r.get_header_line(b"Foo")));
    assert_eq!("", t(&r.get_header_line(b"Bar")));
}

fn with_header_named(name: &[u8]) -> Result<Request, Thrown> {
    let mut headers = PhpArray::new();
    headers.insert(
        php_value::Key::from(PhpString::from(name)),
        Value::from("value"),
    );
    request_with("http://foo.com/baz?bar=bam", &headers)
}

#[test]
fn test_contains_not_allowed_chars_on_header_field() {
    for case in provider(CLASS, "provideHeadersContainingNotAllowedChars") {
        let header = case.bytes(0);
        let Err(thrown) = with_header_named(&header) else {
            panic!("{}: no exception thrown", case.name);
        };
        let wanted = format!("Invalid header name: {}", String::from_utf8_lossy(&header));
        assert!(message(&thrown).contains(&wanted), "{}", case.name);
    }
}

#[test]
fn test_contains_allowed_chars_on_header_field() {
    for case in provider(CLASS, "provideHeadersContainsAllowedChar") {
        let header = case.bytes(0);
        let r = with_header_named(&header).unwrap();
        let has_key = r
            .get_headers()
            .iter()
            .any(|(name, _)| name.as_bytes() == header.as_slice());
        assert!(has_key, "{}", case.name);
    }
}

#[test]
fn test_host_is_not_overwritten_when_preserving_host() {
    let r = request_with("http://foo.com/baz?bar=bam", &host("a.com")).unwrap();
    assert_eq!(expected(&[("Host", &["a.com"])]), headers_of(&r));
    let r2 = r.with_uri(uri("http://www.foo.com/bar"), true).unwrap();
    assert_eq!("a.com", t(&r2.get_header_line(b"Host")));
}

#[test]
fn test_with_uri_sets_host_if_not_set() {
    let r = request("GET", "http://foo.com/baz?bar=bam").without_header(b"Host");
    assert_eq!(expected(&[]), headers_of(&r));
    let r2 = r.with_uri(uri("http://www.baz.com/bar"), true).unwrap();
    assert_eq!("www.baz.com", t(&r2.get_header_line(b"Host")));
}

#[test]
fn test_overrides_host_with_uri() {
    let r = request("GET", "http://foo.com/baz?bar=bam");
    assert_eq!(expected(&[("Host", &["foo.com"])]), headers_of(&r));
    let r2 = r.with_uri(uri("http://www.baz.com/bar"), false).unwrap();
    assert_eq!("www.baz.com", t(&r2.get_header_line(b"Host")));
}

#[test]
fn test_aggregates_headers() {
    let headers = header_array(&[
        ("ZOO", Value::from("zoobar")),
        ("zoo", list(&["foobar", "zoobar"])),
    ]);
    let r = request_with("", &headers).unwrap();
    assert_eq!(
        expected(&[("ZOO", &["zoobar", "foobar", "zoobar"])]),
        headers_of(&r)
    );
    assert_eq!("zoobar, foobar, zoobar", t(&r.get_header_line(b"zoo")));
}

#[test]
fn test_adds_port_to_header() {
    let r = request("GET", "http://foo.com:8124/bar");
    assert_eq!("foo.com:8124", t(&r.get_header_line(b"host")));
}

#[test]
fn test_adds_port_to_header_and_replace_previous_port() {
    let r = request("GET", "http://foo.com:8124/bar");
    let r = r.with_uri(uri("http://foo.com:8125/bar"), false).unwrap();
    assert_eq!("foo.com:8125", t(&r.get_header_line(b"host")));
}

#[test]
fn test_adds_canonical_ipv6_host_and_port_to_header() {
    let r = request("GET", "http://[0:0::1]:8080/bar");
    assert_eq!("[::1]:8080", t(&r.get_header_line(b"host")));
}

#[test]
fn test_generated_host_header_rejects_invalid_uri_host_from_custom_uri() {
    let uri: PsrUri = MockUri::new(b"", b"", b"foo\nbar", None);
    assert_thrown(new_with_mock(uri), INVALID_ARGUMENT, "");
}

#[test]
fn test_generated_host_header_validates_assembled_host_with_port() {
    let uri: PsrUri = MockUri::new(b"", b"", b"example.com", Some(8080));
    let request = new_with_mock(uri).unwrap();
    assert_eq!("example.com:8080", t(&request.get_header_line(b"Host")));
}

#[test]
fn test_contains_not_allowed_chars_on_header_value() {
    for case in provider(CLASS, "provideHeaderValuesContainingNotAllowedChars") {
        let value = case.bytes(0);
        let reason = if value.iter().any(|b| *b == b'\r' || *b == b'\n') {
            "must not contain CR or LF characters"
        } else {
            "contains an invalid control character"
        };
        let headers = header_array(&[("testing", Value::from(PhpString::from(value.as_slice())))]);
        let Err(thrown) = request_with("http://foo.com/baz?bar=bam", &headers) else {
            panic!("{}: Expected an invalid header value exception.", case.name);
        };
        assert!(
            exception::instance_of(&thrown, INVALID_ARGUMENT),
            "{}",
            case.name
        );
        assert_eq!(
            format!("Header \"testing\" {reason}."),
            message(&thrown),
            "{}",
            case.name
        );
    }
}
