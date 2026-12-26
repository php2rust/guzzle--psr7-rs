//! Port of tests/MessageTest.php.
//!
//! The `FnStream::decorate()` streams and `ReadSeekOnlyStream` are test
//! doubles here ([`Decorated`], [`ReadSeekOnlyStream`]); the anonymous `Uri`
//! subclasses that override `getHost()` are [`HostOverride`].
//!
//! Upstream: guzzlehttp/psr7 tests/MessageTest.php

use std::sync::Arc;

use php2rs_compatibility_tools::value::stream::Resource;
use php2rs_compatibility_tools::value::{Key, PhpArray, PhpString, Thrown, Value};
use php2rs_guzzle_psr7::fn_stream::{FnMethods, FnStream};
use php2rs_guzzle_psr7::message::{self, AnyMessage};
use php2rs_guzzle_psr7::stream::Stream;
use php2rs_guzzle_psr7::utils::{self, StreamSource};
use php2rs_guzzle_psr7::{Request, Response, Uri, exception};
use psr_http_message::{
    MessageInterface, RequestInterface, ResponseInterface, Stream as PsrStream, StreamInterface,
    Uri as PsrUri, UriInterface, Whence,
};
use symfony_deprecation_contracts::collect;

use crate::response_test::{header_array, list, t};
use crate::support::{assert_thrown, provider};

const CLASS: &str = "MessageTest";

fn stream_for(content: &[u8]) -> PsrStream {
    utils::stream_for(StreamSource::from(content), &PhpArray::new()).unwrap()
}

fn get(uri: &str) -> Request {
    Request::new(b"GET", uri, &PhpArray::new(), None, b"1.1").unwrap()
}

fn response_with_body(body: StreamSource) -> Response {
    Response::new(200, &PhpArray::new(), Some(body), b"1.1", None).unwrap()
}

fn response(body: &[u8]) -> Response {
    response_with_body(StreamSource::from(body))
}

fn to_string(message: AnyMessage<'_>) -> String {
    t(&message::to_string(message).unwrap())
}

fn parse_request(message: &str) -> Request {
    message::parse_request(message.as_bytes()).unwrap()
}

fn parse_response(message: &[u8]) -> Response {
    message::parse_response(message).unwrap()
}

fn uri_of(request: &Request) -> String {
    t(&request.get_uri().to_php_string())
}

fn body_of(message: &dyn MessageInterface) -> String {
    t(&message.get_body().to_php_string().unwrap())
}

fn summary(message: &dyn MessageInterface, truncate_at: Option<i64>) -> Option<String> {
    message::body_summary(message, truncate_at)
        .unwrap()
        .map(|s| t(&s))
}

/// The call threw an `InvalidArgumentException`.
fn is_invalid_argument<T>(result: &Result<T, Thrown>) -> bool {
    result
        .as_ref()
        .is_err_and(|e| exception::instance_of(e, "InvalidArgumentException"))
}

/// `FnStream::decorate($stream, $methods)`: the stream with `rewind()` or
/// `tell()` throwing, or `getSize()` returning `null`.
#[derive(Default)]
struct Decorated {
    inner: Option<PsrStream>,
    rewind_throws: Option<&'static str>,
    tell_throws: Option<&'static str>,
    size_is_null: bool,
}

impl Decorated {
    fn inner(&self) -> &PsrStream {
        self.inner.as_ref().unwrap()
    }
}

impl StreamInterface for Decorated {
    fn to_php_string(&self) -> Result<PhpString, Thrown> {
        self.inner().to_php_string()
    }
    fn close(&self) -> Result<(), Thrown> {
        self.inner().close()
    }
    fn detach(&self) -> Option<Resource> {
        self.inner().detach()
    }
    fn get_size(&self) -> Result<Option<i64>, Thrown> {
        if self.size_is_null {
            return Ok(None);
        }
        self.inner().get_size()
    }
    fn tell(&self) -> Result<i64, Thrown> {
        if let Some(message) = self.tell_throws {
            return Err(exception::runtime(message));
        }
        self.inner().tell()
    }
    fn eof(&self) -> bool {
        self.inner().eof()
    }
    fn is_seekable(&self) -> bool {
        self.inner().is_seekable()
    }
    fn seek(&self, offset: i64, whence: Whence) -> Result<(), Thrown> {
        self.inner().seek(offset, whence)
    }
    fn rewind(&self) -> Result<(), Thrown> {
        if let Some(message) = self.rewind_throws {
            return Err(exception::runtime(message));
        }
        self.inner().rewind()
    }
    fn is_writable(&self) -> bool {
        self.inner().is_writable()
    }
    fn write(&self, string: &[u8]) -> Result<i64, Thrown> {
        self.inner().write(string)
    }
    fn is_readable(&self) -> bool {
        self.inner().is_readable()
    }
    fn read(&self, length: i64) -> Result<PhpString, Thrown> {
        self.inner().read(length)
    }
    fn get_contents(&self) -> Result<PhpString, Thrown> {
        self.inner().get_contents()
    }
    fn get_metadata(&self, key: Option<&[u8]>) -> Value {
        self.inner().get_metadata(key)
    }
}

/// tests/ReadSeekOnlyStream.php: a `php://memory` stream that says it is
/// seekable and not readable.
struct ReadSeekOnlyStream(PsrStream);

impl ReadSeekOnlyStream {
    fn create() -> PsrStream {
        let resource = utils::try_fopen(b"php://memory", b"wb").unwrap();
        let stream = Stream::new(&Value::Resource(resource), &PhpArray::new()).unwrap();
        Arc::new(Self(stream))
    }
}

impl StreamInterface for ReadSeekOnlyStream {
    fn to_php_string(&self) -> Result<PhpString, Thrown> {
        self.0.to_php_string()
    }
    fn close(&self) -> Result<(), Thrown> {
        self.0.close()
    }
    fn detach(&self) -> Option<Resource> {
        self.0.detach()
    }
    fn get_size(&self) -> Result<Option<i64>, Thrown> {
        self.0.get_size()
    }
    fn tell(&self) -> Result<i64, Thrown> {
        self.0.tell()
    }
    fn eof(&self) -> bool {
        self.0.eof()
    }
    fn is_seekable(&self) -> bool {
        true
    }
    fn seek(&self, offset: i64, whence: Whence) -> Result<(), Thrown> {
        self.0.seek(offset, whence)
    }
    fn is_writable(&self) -> bool {
        self.0.is_writable()
    }
    fn write(&self, string: &[u8]) -> Result<i64, Thrown> {
        self.0.write(string)
    }
    fn is_readable(&self) -> bool {
        false
    }
    fn read(&self, length: i64) -> Result<PhpString, Thrown> {
        self.0.read(length)
    }
    fn get_contents(&self) -> Result<PhpString, Thrown> {
        self.0.get_contents()
    }
    fn get_metadata(&self, key: Option<&[u8]>) -> Value {
        self.0.get_metadata(key)
    }
}

/// `new class('http://safe.example/') extends Uri { public function
/// getHost(): string { ... } }`.
struct HostOverride {
    inner: PsrUri,
    host: &'static str,
}

impl UriInterface for HostOverride {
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
        PhpString::from(self.host)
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
        self.inner.to_php_string()
    }
}

/// A request whose URI reports `host`, without a `Host` header.
fn request_with_host_override(host: &'static str) -> Request {
    let uri: PsrUri = Arc::new(HostOverride {
        inner: Uri::new(b"http://safe.example/").unwrap(),
        host,
    });
    Request::new(
        b"GET",
        "http://safe.example/",
        &header_array(&[("Host", Value::from("safe.example"))]),
        None,
        b"1.1",
    )
    .unwrap()
    .with_uri(uri, true)
    .unwrap()
    .without_header(b"Host")
}

#[test]
fn test_converts_requests_to_strings() {
    let request = Request::new(
        b"PUT",
        "http://foo.com/hi?123",
        &header_array(&[("Baz", Value::from("bar")), ("Qux", Value::from("ipsum"))]),
        Some(StreamSource::from("hello")),
        b"1.0",
    )
    .unwrap();
    assert_eq!(
        "PUT /hi?123 HTTP/1.0\r\nHost: foo.com\r\nBaz: bar\r\nQux: ipsum\r\n\r\nhello",
        to_string((&request).into())
    );
}

#[test]
fn test_converts_request_without_host_header_to_string_with_uri_port() {
    let request = get("http://foo.com:8124/hi").without_header(b"Host");
    assert_eq!(
        "GET /hi HTTP/1.1\r\nHost: foo.com:8124\r\n\r\n",
        to_string((&request).into())
    );
}

#[test]
fn test_converts_request_without_host_header_to_string_with_ipv6_uri_port() {
    let request = get("http://[::1]:8124/").without_header(b"Host");
    assert_eq!(
        "GET / HTTP/1.1\r\nHost: [::1]:8124\r\n\r\n",
        to_string((&request).into())
    );
}

#[test]
fn test_converts_request_without_host_header_to_string_without_uri_user_info() {
    let request = get("http://user:pass@foo.com:8124/hi").without_header(b"Host");
    assert_eq!(
        "GET /hi HTTP/1.1\r\nHost: foo.com:8124\r\n\r\n",
        to_string((&request).into())
    );
}

#[test]
fn test_converts_request_with_host_header_to_string_without_overwriting_host() {
    let request = Request::new(
        b"GET",
        "http://foo.com:8124/hi",
        &header_array(&[("Host", Value::from("custom.example"))]),
        None,
        b"1.1",
    )
    .unwrap();
    assert_eq!(
        "GET /hi HTTP/1.1\r\nHost: custom.example\r\n\r\n",
        to_string((&request).into())
    );
}

#[test]
fn test_to_string_rejects_crlf_host_synthesized_from_uri() {
    let request = request_with_host_override("a\r\nX-Injected: yes");
    assert_thrown(
        message::to_string((&request).into()),
        "InvalidArgumentException",
        "Invalid host",
    );
}

#[test]
fn test_to_string_rejects_delimiter_host_synthesized_from_uri() {
    let request = request_with_host_override("ex%2Fample.com");
    assert_thrown(
        message::to_string((&request).into()),
        "InvalidArgumentException",
        "Invalid host",
    );
}

#[test]
fn test_converts_responses_to_strings() {
    let response = Response::new(
        200,
        &header_array(&[("Baz", Value::from("bar")), ("Qux", Value::from("ipsum"))]),
        Some(StreamSource::from("hello")),
        b"1.0",
        Some(b"FOO"),
    )
    .unwrap();
    assert_eq!(
        "HTTP/1.0 200 FOO\r\nBaz: bar\r\nQux: ipsum\r\n\r\nhello",
        to_string((&response).into())
    );
}

#[test]
fn test_correctly_renders_set_cookie_headers_to_string() {
    let response = Response::new(
        200,
        &header_array(&[("Set-Cookie", list(&["bar", "baz", "qux"]))]),
        Some(StreamSource::from("hello")),
        b"1.0",
        Some(b"FOO"),
    )
    .unwrap();
    assert_eq!(
        "HTTP/1.0 200 FOO\r\nSet-Cookie: bar\r\nSet-Cookie: baz\r\nSet-Cookie: qux\r\n\r\nhello",
        to_string((&response).into())
    );
}

#[test]
fn test_rewinds_body() {
    let body = stream_for(b"abc");
    let res = response_with_body(StreamSource::Stream(Arc::clone(&body)));
    message::rewind_body(&res).unwrap();
    assert_eq!(0, body.tell().unwrap());
    body.rewind().unwrap();
    message::rewind_body(&res).unwrap();
    assert_eq!(0, body.tell().unwrap());
}

#[test]
fn test_throws_when_body_cannot_be_rewound() {
    let body = stream_for(b"abc");
    body.read(1).unwrap();
    let body: PsrStream = Arc::new(Decorated {
        inner: Some(body),
        rewind_throws: Some("a"),
        ..Decorated::default()
    });
    let res = response_with_body(StreamSource::Stream(body));
    assert_thrown(message::rewind_body(&res), "RuntimeException", "");
}

#[test]
fn test_parse_message_preserves_raw_message_shape() {
    let parsed = message::parse_message(
        b"\r\nGET /raw HTTP/1.1\nX-Thing: one\nx-thing: two\nEmpty:\n\nbody\n\nrest",
    )
    .unwrap();
    assert_eq!("GET /raw HTTP/1.1", t(&parsed.start_line));
    let expected = header_array(&[
        ("X-Thing", list(&["one"])),
        ("x-thing", list(&["two"])),
        ("Empty", list(&[""])),
    ]);
    assert!(Value::Array(expected).identical(&Value::Array(parsed.headers)));
    assert_eq!("body\n\nrest", t(&parsed.body));
}

#[test]
fn test_parses_request_messages() {
    let request = parse_request(
        "GET /abc HTTP/1.0\r\nHost: foo.com\r\nFoo: Bar\r\nBaz: Bam\r\nBaz: Qux\r\n\r\nTest",
    );
    assert_eq!("GET", t(&request.get_method()));
    assert_eq!("/abc", t(&request.get_request_target()));
    assert_eq!("1.0", t(&request.get_protocol_version()));
    assert_eq!("foo.com", t(&request.get_header_line(b"Host")));
    assert_eq!("Bar", t(&request.get_header_line(b"Foo")));
    assert_eq!("Bam, Qux", t(&request.get_header_line(b"Baz")));
    assert_eq!("Test", body_of(&request));
    assert_eq!("http://foo.com/abc", uri_of(&request));
}

#[test]
fn test_parses_request_messages_with_https_scheme() {
    let request = parse_request("PUT /abc?baz=bar HTTP/1.1\r\nHost: foo.com:443\r\n\r\n");
    assert_eq!("PUT", t(&request.get_method()));
    assert_eq!("/abc?baz=bar", t(&request.get_request_target()));
    assert_eq!("1.1", t(&request.get_protocol_version()));
    assert_eq!("foo.com:443", t(&request.get_header_line(b"Host")));
    assert_eq!("", body_of(&request));
    assert_eq!("https://foo.com/abc?baz=bar", uri_of(&request));
}

#[test]
fn test_parses_request_messages_with_uri_when_host_is_not_first() {
    let request = parse_request("PUT / HTTP/1.1\r\nFoo: Bar\r\nHost: foo.com\r\n\r\n");
    assert_eq!("PUT", t(&request.get_method()));
    assert_eq!("/", t(&request.get_request_target()));
    assert_eq!("http://foo.com/", uri_of(&request));
}

/// `parseRequest()` rejects each `Host` header of
/// `invalidHostHeaderProvider` after `start_line`.
fn assert_invalid_hosts_rejected(start_line: &str) {
    for case in provider(CLASS, "invalidHostHeaderProvider") {
        let mut message = format!("{start_line}\r\nHost: ").into_bytes();
        message.extend_from_slice(&case.bytes(0));
        message.extend_from_slice(b"\r\n\r\n");
        assert!(
            is_invalid_argument(&message::parse_request(&message)),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_parse_request_rejects_invalid_host_header() {
    assert_invalid_hosts_rejected("GET / HTTP/1.1");
}

#[test]
fn test_parse_request_rejects_duplicate_host_headers() {
    for case in provider(CLASS, "duplicateHostHeaderProvider") {
        assert!(
            is_invalid_argument(&message::parse_request(&case.bytes(0))),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_parse_request_uri_rejects_multiple_host_values() {
    let headers = header_array(&[("Host", list(&["one.example", "two.example"]))]);
    assert_thrown(
        message::parse_request_uri(b"/", &headers),
        "InvalidArgumentException",
        "",
    );
}

#[test]
fn test_parse_request_uri_collapses_hostless_multi_slash_path() {
    assert_eq!(
        "/evil.example/x",
        t(&message::parse_request_uri(b"//evil.example/x", &PhpArray::new()).unwrap())
    );
}

#[test]
fn test_parse_options_asterisk_rejects_invalid_host_header() {
    assert_invalid_hosts_rejected("OPTIONS * HTTP/1.1");
}

#[test]
fn test_parse_request_accepts_valid_host_header() {
    for case in provider(CLASS, "validHostHeaderProvider") {
        let host = String::from_utf8(case.bytes(0)).unwrap();
        let request = parse_request(&format!("GET / HTTP/1.1\r\nHost: {host}\r\n\r\n"));
        assert_eq!(host, t(&request.get_header_line(b"Host")), "{}", case.name);
        assert_eq!(
            case.bytes(1),
            request.get_uri().to_php_string().as_bytes(),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_parse_request_does_not_trigger_the_host_deprecation() {
    for case in provider(CLASS, "nonAsciiHostMessageProvider") {
        let (request, deprecations) = collect(|| {
            let request = message::parse_request(&case.bytes(0)).unwrap();
            let _ = request
                .with_uri(request.get_uri().with_path(b"/other").unwrap(), false)
                .unwrap();
            request
        });
        assert_eq!(
            case.bytes(1),
            request.get_uri().get_host().as_bytes(),
            "{}",
            case.name
        );
        assert!(deprecations.is_empty(), "{}", case.name);
    }
}

#[test]
fn test_parse_request_accepts_missing_host_header() {
    let request = parse_request("GET /abc HTTP/1.1\r\nFoo: bar\r\n\r\n");
    assert_eq!("/abc", uri_of(&request));
}

#[test]
fn test_parse_request_treats_hostless_multi_slash_target_as_path() {
    for case in provider(CLASS, "hostlessMultiSlashTargetProvider") {
        let target = String::from_utf8(case.bytes(0)).unwrap();
        let expected = String::from_utf8(case.bytes(1)).unwrap();
        let request = parse_request(&format!("GET {target} HTTP/1.1\r\nFoo: bar\r\n\r\n"));
        assert_eq!(expected, uri_of(&request), "{}", case.name);
        assert_eq!("", t(&request.get_uri().get_host()), "{}", case.name);
        assert!(!request.has_header(b"Host"), "{}", case.name);
        assert_eq!(expected, t(&request.get_request_target()), "{}", case.name);
    }
}

#[test]
fn test_parse_request_collapses_multi_slash_target_with_host_header() {
    let request = parse_request("GET //evil.example/x HTTP/1.1\r\nHost: good.example\r\n\r\n");
    assert_eq!("http://good.example/evil.example/x", uri_of(&request));
    assert_eq!("good.example", t(&request.get_header_line(b"Host")));
    assert_eq!("/evil.example/x", t(&request.get_request_target()));
}

#[test]
fn test_parses_request_messages_with_full_uri() {
    let request = parse_request(
        "GET https://www.google.com:443/search?q=foobar HTTP/1.1\r\nHost: www.google.com\r\n\r\n",
    );
    assert_eq!("GET", t(&request.get_method()));
    assert_eq!(
        "https://www.google.com:443/search?q=foobar",
        t(&request.get_request_target())
    );
    assert_eq!("1.1", t(&request.get_protocol_version()));
    assert_eq!("www.google.com", t(&request.get_header_line(b"Host")));
    assert_eq!("", body_of(&request));
    assert_eq!("https://www.google.com/search?q=foobar", uri_of(&request));
}

#[test]
fn test_parse_absolute_form_rejects_invalid_host_header() {
    assert_invalid_hosts_rejected("GET https://good.example/admin HTTP/1.1");
}

#[test]
fn test_parse_absolute_form_allows_valid_host_different_from_target_authority() {
    let request =
        parse_request("GET https://up.example/admin HTTP/1.1\r\nHost: good.example\r\n\r\n");
    assert_eq!("https://up.example/admin", t(&request.get_request_target()));
    assert_eq!("good.example", t(&request.get_header_line(b"Host")));
    assert_eq!("https://up.example/admin", uri_of(&request));
}

#[test]
fn test_parse_absolute_form_allows_missing_host_header() {
    let request = parse_request("GET https://up.example/admin HTTP/1.1\r\n\r\n");
    assert_eq!("https://up.example/admin", t(&request.get_request_target()));
    assert_eq!("up.example", t(&request.get_header_line(b"Host")));
    assert_eq!("https://up.example/admin", uri_of(&request));
}

#[test]
fn test_parse_absolute_form_preserves_multi_slash_path() {
    let request = parse_request("GET https://up.example//admin HTTP/1.1\r\n\r\n");
    assert_eq!(
        "https://up.example//admin",
        t(&request.get_request_target())
    );
    assert_eq!("up.example", t(&request.get_uri().get_host()));
    assert_eq!("https://up.example//admin", uri_of(&request));
}

#[test]
fn test_parse_request_accepts_absolute_form_target() {
    for case in provider(CLASS, "validAbsoluteFormTargetProvider") {
        let target = String::from_utf8(case.bytes(0)).unwrap();
        let request = parse_request(&format!("GET {target} HTTP/1.1\r\n\r\n"));
        assert_eq!(target, t(&request.get_request_target()), "{}", case.name);
        assert_eq!(
            case.bytes(1),
            request.get_header_line(b"Host").as_bytes(),
            "{}",
            case.name
        );
        assert_eq!(
            case.bytes(2),
            request.get_uri().to_php_string().as_bytes(),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_parses_options_asterisk_form_request_target() {
    let request = parse_request("OPTIONS * HTTP/1.1\r\nHost: foo.com\r\n\r\n");
    assert_eq!("OPTIONS", t(&request.get_method()));
    assert_eq!("*", t(&request.get_request_target()));
    assert_eq!("1.1", t(&request.get_protocol_version()));
    assert_eq!("foo.com", t(&request.get_header_line(b"Host")));
    assert_eq!("", body_of(&request));
    assert_eq!("http://foo.com", uri_of(&request));
}

#[test]
fn test_parses_options_asterisk_form_request_target_with_leading_zero_https_port() {
    let request = parse_request("OPTIONS * HTTP/1.1\r\nHost: foo.com:000443\r\n\r\n");
    assert_eq!("*", t(&request.get_request_target()));
    assert_eq!("foo.com:000443", t(&request.get_header_line(b"Host")));
    assert_eq!("https://foo.com", uri_of(&request));
}

#[test]
fn test_parses_options_asterisk_form_request_target_with_ipv6_https_port() {
    let request = parse_request("OPTIONS * HTTP/1.1\r\nHost: [::1]:443\r\n\r\n");
    assert_eq!("*", t(&request.get_request_target()));
    assert_eq!("[::1]:443", t(&request.get_header_line(b"Host")));
    assert_eq!("https://[::1]", uri_of(&request));
}

#[test]
fn test_parses_options_asterisk_form_request_target_with_ipv6_leading_zero_https_port() {
    let request = parse_request("OPTIONS * HTTP/1.1\r\nHost: [::1]:000443\r\n\r\n");
    assert_eq!("*", t(&request.get_request_target()));
    assert_eq!("[::1]:000443", t(&request.get_header_line(b"Host")));
    assert_eq!("https://[::1]", uri_of(&request));
}

#[test]
fn test_parses_options_asterisk_form_request_target_with_non_canonical_ipv6_host() {
    let request = parse_request("OPTIONS * HTTP/1.1\r\nHost: [0:0::1]:443\r\n\r\n");
    assert_eq!("*", t(&request.get_request_target()));
    assert_eq!("[0:0::1]:443", t(&request.get_header_line(b"Host")));
    assert_eq!("https://[::1]", uri_of(&request));
}

#[test]
fn test_parses_options_asterisk_form_request_target_without_host() {
    let request = parse_request("OPTIONS * HTTP/1.1\r\n\r\n");
    assert_eq!("OPTIONS", t(&request.get_method()));
    assert_eq!("*", t(&request.get_request_target()));
    assert_eq!("", t(&request.get_header_line(b"Host")));
    assert_eq!("", uri_of(&request));
}

#[test]
fn test_parses_connect_authority_form_request_target() {
    let request = parse_request("CONNECT up.example:443 HTTP/1.1\r\nHost: up.example:443\r\n\r\n");
    assert_eq!("CONNECT", t(&request.get_method()));
    assert_eq!("up.example:443", t(&request.get_request_target()));
    assert_eq!("1.1", t(&request.get_protocol_version()));
    assert_eq!("up.example:443", t(&request.get_header_line(b"Host")));
    assert_eq!("", body_of(&request));
    assert_eq!("//up.example:443", uri_of(&request));
}

#[test]
fn test_parses_connect_authority_form_request_target_with_ipv6() {
    let request = parse_request("CONNECT [::1]:443 HTTP/1.1\r\nHost: [::1]:443\r\n\r\n");
    assert_eq!("CONNECT", t(&request.get_method()));
    assert_eq!("[::1]:443", t(&request.get_request_target()));
    assert_eq!("[::1]:443", t(&request.get_header_line(b"Host")));
    assert_eq!("//[::1]:443", uri_of(&request));
}

#[test]
fn test_parses_connect_authority_form_request_target_with_leading_zero_port() {
    let request =
        parse_request("CONNECT up.example:000443 HTTP/1.1\r\nHost: up.example:000443\r\n\r\n");
    assert_eq!("CONNECT", t(&request.get_method()));
    assert_eq!("up.example:000443", t(&request.get_request_target()));
    assert_eq!("up.example:000443", t(&request.get_header_line(b"Host")));
    assert_eq!("//up.example:443", uri_of(&request));
}

#[test]
fn test_parses_connect_authority_form_request_target_with_ipv6_leading_zero_port() {
    let request = parse_request("CONNECT [::1]:000443 HTTP/1.1\r\nHost: [::1]:000443\r\n\r\n");
    assert_eq!("CONNECT", t(&request.get_method()));
    assert_eq!("[::1]:000443", t(&request.get_request_target()));
    assert_eq!("[::1]:000443", t(&request.get_header_line(b"Host")));
    assert_eq!("//[::1]:443", uri_of(&request));
}

#[test]
fn test_parse_connect_rejects_invalid_host_header() {
    assert_invalid_hosts_rejected("CONNECT up.example:443 HTTP/1.1");
}

#[test]
fn test_parse_connect_allows_valid_host_different_from_target_authority() {
    let request = parse_request("CONNECT up.example:443 HTTP/1.1\r\nHost: good.example\r\n\r\n");
    assert_eq!("CONNECT", t(&request.get_method()));
    assert_eq!("up.example:443", t(&request.get_request_target()));
    assert_eq!("good.example", t(&request.get_header_line(b"Host")));
    assert_eq!("//up.example:443", uri_of(&request));
}

#[test]
fn test_parse_connect_allows_missing_host_header() {
    let request = parse_request("CONNECT up.example:443 HTTP/1.1\r\n\r\n");
    assert_eq!("CONNECT", t(&request.get_method()));
    assert_eq!("up.example:443", t(&request.get_request_target()));
    assert_eq!("up.example:443", t(&request.get_header_line(b"Host")));
    assert_eq!("//up.example:443", uri_of(&request));
}

#[test]
fn test_parses_request_messages_with_custom_method() {
    let request = parse_request("GET_DATA / HTTP/1.1\r\nFoo: Bar\r\nHost: foo.com\r\n\r\n");
    assert_eq!("GET_DATA", t(&request.get_method()));
}

#[test]
fn test_parses_request_messages_with_numeric_header() {
    let request = parse_request(
        "GET /abc HTTP/1.0\r\nHost: foo.com\r\nFoo: Bar\r\nBaz: Bam\r\nBaz: Qux\r\n123: 456\r\n\r\nTest",
    );
    assert_eq!("GET", t(&request.get_method()));
    assert_eq!("/abc", t(&request.get_request_target()));
    assert_eq!("1.0", t(&request.get_protocol_version()));
    assert_eq!("foo.com", t(&request.get_header_line(b"Host")));
    assert_eq!("Bar", t(&request.get_header_line(b"Foo")));
    assert_eq!("Bam, Qux", t(&request.get_header_line(b"Baz")));
    assert_eq!("456", t(&request.get_header_line(b"123")));
    assert_eq!("Test", body_of(&request));
    assert_eq!("http://foo.com/abc", uri_of(&request));
}

#[test]
fn test_parses_request_messages_with_folded_headers_on_http10() {
    let request = parse_request("PUT / HTTP/1.0\r\nFoo: Bar\r\n Bam\r\n\r\n");
    assert_eq!("PUT", t(&request.get_method()));
    assert_eq!("/", t(&request.get_request_target()));
    assert_eq!("Bar Bam", t(&request.get_header_line(b"Foo")));
}

#[test]
fn test_parses_request_messages_with_folded_headers_and_token_method_on_http10() {
    for case in provider(CLASS, "foldedTokenMethodProvider") {
        let method = String::from_utf8(case.bytes(0)).unwrap();
        let request = parse_request(&format!("{method} / HTTP/1.0\r\nFoo: Bar\r\n Bam\r\n\r\n"));
        assert_eq!(method, t(&request.get_method()), "{}", case.name);
        assert_eq!(
            "Bar Bam",
            t(&request.get_header_line(b"Foo")),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_parse_message_rejects_folded_headers_when_target_has_control_bytes() {
    assert_thrown(
        message::parse_message(b"GET /a\x7Fb HTTP/1.0\r\nFoo: Bar\r\n Bam\r\n\r\n"),
        "InvalidArgumentException",
        "Invalid header syntax: Obsolete line folding",
    );
}

#[test]
fn test_parse_message_unfolds_folded_headers_with_lowercase_http10_start_line() {
    let parsed = message::parse_message(b"get / http/1.0\r\nFoo: Bar\r\n Bam\r\n\r\n").unwrap();
    assert_eq!("get / http/1.0", t(&parsed.start_line));
    let foo = parsed.headers.get(&Key::from("Foo")).cloned().unwrap();
    assert!(list(&["Bar Bam"]).identical(&foo));
}

#[test]
fn test_request_parsing_fails_with_folded_headers_on_http11() {
    assert_thrown(
        message::parse_request(b"GET_DATA / HTTP/1.1\r\nFoo: Bar\r\n Biz: Bam\r\n\r\n"),
        "InvalidArgumentException",
        "Invalid header syntax: Obsolete line folding",
    );
}

#[test]
fn test_parses_request_messages_when_header_delimiter_is_only_a_line_feed() {
    let request = parse_request("PUT / HTTP/1.0\nFoo: Bar\nBaz: Bam\n\n");
    assert_eq!("PUT", t(&request.get_method()));
    assert_eq!("/", t(&request.get_request_target()));
    assert_eq!("Bar", t(&request.get_header_line(b"Foo")));
    assert_eq!("Bam", t(&request.get_header_line(b"Baz")));
}

#[test]
fn test_validates_request_messages() {
    assert_thrown(
        message::parse_request(b"HTTP/1.1 200 OK\r\n\r\n"),
        "InvalidArgumentException",
        "",
    );
}

#[test]
fn test_parse_request_rejects_invalid_start_line() {
    for case in provider(CLASS, "invalidRequestStartLineProvider") {
        let mut message = case.bytes(0);
        message.extend_from_slice(b"\r\nHost: foo.com\r\n\r\n");
        assert!(
            is_invalid_argument(&message::parse_request(&message)),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_parses_response_messages() {
    let response =
        parse_response(b"HTTP/1.0 200 OK\r\nFoo: Bar\r\nBaz: Bam\r\nBaz: Qux\r\n\r\nTest");
    assert_eq!(200, response.get_status_code());
    assert_eq!("OK", t(&response.get_reason_phrase()));
    assert_eq!("1.0", t(&response.get_protocol_version()));
    assert_eq!("Bar", t(&response.get_header_line(b"Foo")));
    assert_eq!("Bam, Qux", t(&response.get_header_line(b"Baz")));
    assert_eq!("Test", body_of(&response));
}

#[test]
fn test_parses_response_without_reason() {
    let response = parse_response(b"HTTP/1.0 200\r\nFoo: Bar\r\nBaz: Bam\r\nBaz: Qux\r\n\r\nTest");
    assert_eq!(200, response.get_status_code());
    assert_eq!("OK", t(&response.get_reason_phrase()));
    assert_eq!("1.0", t(&response.get_protocol_version()));
    assert_eq!("Bar", t(&response.get_header_line(b"Foo")));
    assert_eq!("Bam, Qux", t(&response.get_header_line(b"Baz")));
    assert_eq!("Test", body_of(&response));
}

#[test]
fn test_parses_response_with_leading_delimiter() {
    let response = parse_response(b"\r\nHTTP/1.0 200\r\nFoo: Bar\r\n\r\nTest");
    assert_eq!(200, response.get_status_code());
    assert_eq!("OK", t(&response.get_reason_phrase()));
    assert_eq!("1.0", t(&response.get_protocol_version()));
    assert_eq!("Bar", t(&response.get_header_line(b"Foo")));
    assert_eq!("Test", body_of(&response));
}

#[test]
fn test_parses_response_with_folded_headers_on_http10() {
    let response = parse_response(b"HTTP/1.0 200\r\nFoo: Bar\r\n Bam\r\n\r\nTest");
    assert_eq!(200, response.get_status_code());
    assert_eq!("OK", t(&response.get_reason_phrase()));
    assert_eq!("1.0", t(&response.get_protocol_version()));
    assert_eq!("Bar Bam", t(&response.get_header_line(b"Foo")));
    assert_eq!("Test", body_of(&response));
}

#[test]
fn test_response_parsing_fails_with_folded_headers_on_http11() {
    assert_thrown(
        message::parse_response(b"HTTP/1.1 200\r\nFoo: Bar\r\n Biz: Bam\r\nBaz: Qux\r\n\r\nTest"),
        "InvalidArgumentException",
        "Invalid header syntax: Obsolete line folding",
    );
}

#[test]
fn test_parses_response_when_header_delimiter_is_only_a_line_feed() {
    let response = parse_response(b"HTTP/1.0 200\nFoo: Bar\nBaz: Bam\n\nTest\n\nOtherTest");
    assert_eq!(200, response.get_status_code());
    assert_eq!("OK", t(&response.get_reason_phrase()));
    assert_eq!("1.0", t(&response.get_protocol_version()));
    assert_eq!("Bar", t(&response.get_header_line(b"Foo")));
    assert_eq!("Bam", t(&response.get_header_line(b"Baz")));
    assert_eq!("Test\n\nOtherTest", body_of(&response));
}

#[test]
fn test_response_parsing_fails_without_header_delimiter() {
    assert_thrown(
        message::parse_response(b"HTTP/1.0 200\r\nFoo: Bar\r\n Baz: Bam\r\nBaz: Qux\r\n"),
        "InvalidArgumentException",
        "Invalid message: Missing header delimiter",
    );
}

#[test]
fn test_validates_response_messages() {
    assert_thrown(
        message::parse_response(b"GET / HTTP/1.1\r\n\r\n"),
        "InvalidArgumentException",
        "",
    );
}

#[test]
fn test_parses_response_with_allowed_custom_reason_phrase_characters() {
    let response = parse_response(b"HTTP/1.1 200 OK\tFine\x80\r\n\r\n");
    assert_eq!(b"OK\tFine\x80", response.get_reason_phrase().as_bytes());
}

#[test]
fn test_parses_boundary_response_status_codes() {
    let informational_response = parse_response(b"HTTP/1.1 100 Continue\r\n\r\n");
    let custom_server_error_response = parse_response(b"HTTP/1.1 599 Custom\r\n\r\n");
    assert_eq!(100, informational_response.get_status_code());
    assert_eq!(599, custom_server_error_response.get_status_code());
}

#[test]
fn test_parse_response_rejects_invalid_start_line() {
    for case in provider(CLASS, "invalidResponseStartLineProvider") {
        let mut message = case.bytes(0);
        message.extend_from_slice(b"\r\n\r\n");
        assert!(
            is_invalid_argument(&message::parse_response(&message)),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_parse_response_escapes_controls_in_invalid_start_line_diagnostic() {
    assert_thrown(
        message::parse_response(b"HTTP/1.1 200 OK\0\r\n\r\n"),
        "InvalidArgumentException",
        "Invalid response string: HTTP/1.1 200 OK\\x00",
    );
}

const LOREM: &str = "Lorem ipsum dolor sit amet, consectetur adipiscing elit.";

#[test]
fn test_message_body_summary_with_small_body() {
    let message = response(LOREM.as_bytes());
    assert_eq!(Some(LOREM.to_owned()), summary(&message, None));
}

#[test]
fn test_message_body_summary_with_large_body() {
    let message = response(LOREM.as_bytes());
    assert_eq!(
        Some("Lorem ipsu (truncated...)".to_owned()),
        summary(&message, Some(10))
    );
}

#[test]
fn test_message_body_summary_accepts_null_truncation_length() {
    let message = response(&[b'a'; 121]);
    assert_eq!(summary(&message, Some(120)), summary(&message, None));
}

#[test]
fn test_message_body_summary_with_special_utf8_characters() {
    let message = response("’é€௵ဪ‱".as_bytes());
    assert_eq!(Some("’é€௵ဪ‱".to_owned()), summary(&message, None));
}

#[test]
fn test_message_body_summary_with_special_utf8_characters_and_large_body() {
    let message = response("🤦🏾‍♀️".as_bytes());
    // The first Unicode codepoint of the body has four bytes.
    assert_eq!(
        Some(" (truncated...)".to_owned()),
        summary(&message, Some(3))
    );
}

const CHINESE: &str = "必填性规则校验失败，此字段为必填项";
const CHINESE_SUMMARY: &str = "必填性规则校验失 (truncated...)";

#[test]
fn test_message_body_summary_trims_incomplete_utf8_character() {
    let message = response(CHINESE.as_bytes());
    assert_eq!(
        Some(CHINESE_SUMMARY.to_owned()),
        summary(&message, Some(24))
    );
    assert_eq!(
        Some(CHINESE_SUMMARY.to_owned()),
        summary(&message, Some(25))
    );
    assert_eq!(
        Some(CHINESE_SUMMARY.to_owned()),
        summary(&message, Some(26))
    );
}

#[test]
fn test_message_body_summary_trims_incomplete_utf8_character_for_issue588_payload() {
    let message = response(
        r#"{"code":"PARAM_ERROR","detail":{"location":"body","value":""},"message":"输入源“/body/sub_mchid”映射到字段“子商户号/二级商户号”必填性规则校验失败，此字段为必填项"}"#
            .as_bytes(),
    );
    assert_eq!(
        Some(
            r#"{"code":"PARAM_ERROR","detail":{"location":"body","value":""},"message":"输入源“/body/sub_mchid”映射到字段 (truncated...)"#
        ),
        summary(&message, Some(120)).as_deref()
    );
}

/// `FnStream::decorate(Utils::streamFor($content), ['getSize' => fn () =>
/// null])` as a response body.
fn unknown_size(content: &[u8]) -> Response {
    response_with_body(StreamSource::Stream(Arc::new(Decorated {
        inner: Some(stream_for(content)),
        size_is_null: true,
        ..Decorated::default()
    })))
}

#[test]
fn test_message_body_summary_with_large_body_of_unknown_size() {
    let message = unknown_size(CHINESE.as_bytes());
    assert_eq!(
        Some(CHINESE_SUMMARY.to_owned()),
        summary(&message, Some(25))
    );
}

#[test]
fn test_message_body_summary_with_small_body_of_unknown_size() {
    let message = unknown_size(b"Lorem ipsu");
    assert_eq!(Some("Lorem ipsu"), summary(&message, Some(10)).as_deref());
}

#[test]
fn test_message_body_summary_rejects_binary_body() {
    let message = response(b"abc\0def");
    assert_eq!(None, summary(&message, None));
}

#[test]
fn test_message_body_summary_rejects_invalid_utf8_body() {
    assert_eq!(None, summary(&response(b"abc\xFFdef"), Some(4)));
    assert_eq!(None, summary(&response(b"abc\xE2xy"), Some(4)));
}

#[test]
fn test_message_body_summary_with_empty_body() {
    let message = response(b"");
    assert_eq!(None, summary(&message, None));
}

#[test]
fn test_message_body_summary_not_initially_rewound() {
    let message = response(LOREM.as_bytes());
    message.get_body().read(10).unwrap();
    assert_eq!(
        Some("Lorem ipsu (truncated...)".to_owned()),
        summary(&message, Some(10))
    );
    assert_eq!(10, message.get_body().tell().unwrap());
}

#[test]
fn test_message_body_summary_restores_original_position() {
    let body = stream_for(b"abcdef");
    body.seek(3, Whence::Set).unwrap();
    let message = response_with_body(StreamSource::Stream(Arc::clone(&body)));
    assert_eq!(Some("abcdef"), summary(&message, None).as_deref());
    assert_eq!(3, body.tell().unwrap());
}

#[test]
fn test_message_body_summary_restores_original_position_after_utf8_lookahead() {
    let body = stream_for(CHINESE.as_bytes());
    body.seek(6, Whence::Set).unwrap();
    let message = response_with_body(StreamSource::Stream(Arc::clone(&body)));
    assert_eq!(
        Some(CHINESE_SUMMARY.to_owned()),
        summary(&message, Some(25))
    );
    assert_eq!(6, body.tell().unwrap());
}

#[test]
fn test_message_body_summary_restores_original_position_when_returning_null() {
    let body = stream_for(b"abc\0def");
    body.seek(3, Whence::Set).unwrap();
    let message = response_with_body(StreamSource::Stream(Arc::clone(&body)));
    assert_eq!(None, summary(&message, None));
    assert_eq!(3, body.tell().unwrap());

    let body = stream_for(b"abc\xFFdef");
    body.seek(2, Whence::Set).unwrap();
    let message = response_with_body(StreamSource::Stream(Arc::clone(&body)));
    assert_eq!(None, summary(&message, Some(4)));
    assert_eq!(2, body.tell().unwrap());
}

#[test]
fn test_message_body_summary_throws_when_original_position_cannot_be_determined() {
    let body: PsrStream = Arc::new(Decorated {
        inner: Some(stream_for(b"abc")),
        tell_throws: Some("tell failed"),
        ..Decorated::default()
    });
    let message = response_with_body(StreamSource::Stream(body));
    assert_thrown(
        message::body_summary(&message, None),
        "RuntimeException",
        "tell failed",
    );
}

#[test]
fn test_message_body_summary_propagates_overflow() {
    let body = FnStream::new(
        FnMethods::new()
            .is_seekable(|| Ok(true))
            .is_readable(|| Ok(true))
            .get_size(|| Err(exception::new("OverflowException", "size overflow"))),
    );
    let message = response_with_body(StreamSource::Stream(body));

    assert_thrown(
        message::body_summary(&message, None),
        "OverflowException",
        "size overflow",
    );
}

#[test]
fn test_get_response_body_summary_of_non_readable_stream() {
    let message = Response::new(
        500,
        &PhpArray::new(),
        Some(StreamSource::Stream(ReadSeekOnlyStream::create())),
        b"1.1",
        None,
    )
    .unwrap();
    assert_eq!(None, summary(&message, None));
}
