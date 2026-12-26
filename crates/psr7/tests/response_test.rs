//! Port of tests/ResponseTest.php.
//!
//! A `Response` is a Rust value: "the same instance" (`assertSame($r,
//! $r->with...())`) is a response with the same state and the same body
//! stream. `FnStream::decorate()` is a stream that records its string
//! conversion.
//!
//! Upstream: guzzlehttp/psr7 tests/ResponseTest.php

use std::sync::{Arc, Mutex};

use php2rs_compatibility_tools::value::stream::Resource;
use php2rs_compatibility_tools::value::{Key, PhpArray, PhpString, Thrown, Value};
use php2rs_guzzle_psr7::utils::{self, StreamSource};
use php2rs_guzzle_psr7::{Response, exception};
use psr_http_message::{
    HeaderValue, MessageInterface, ResponseInterface, Stream as PsrStream, StreamInterface, Whence,
};

use crate::support::{assert_thrown, message, provider};

const CLASS: &str = "ResponseTest";
const INVALID_ARGUMENT: &str = "InvalidArgumentException";

/// `[$name => $value, ...]`.
pub fn header_array(entries: &[(&str, Value)]) -> PhpArray {
    let mut array = PhpArray::new();
    for (name, value) in entries {
        array.insert(Key::from(*name), value.clone());
    }
    array
}

/// `['a', 'b']`.
pub fn list(values: &[&str]) -> Value {
    Value::Array(PhpArray::list(values.iter().map(|v| Value::from(*v))))
}

/// `getHeaders()` as text.
pub fn headers_of(message: &impl MessageInterface) -> Vec<(String, Vec<String>)> {
    message
        .get_headers()
        .into_iter()
        .map(|(name, values)| (t(&name), values.iter().map(t).collect()))
        .collect()
}

/// An expected `getHeaders()`.
pub fn expected(entries: &[(&str, &[&str])]) -> Vec<(String, Vec<String>)> {
    entries
        .iter()
        .map(|(name, values)| {
            (
                (*name).to_owned(),
                values.iter().map(|v| (*v).to_owned()).collect(),
            )
        })
        .collect()
}

pub fn t(s: &PhpString) -> String {
    String::from_utf8_lossy(s.as_bytes()).into_owned()
}

fn lines(values: &[PhpString]) -> Vec<String> {
    values.iter().map(t).collect()
}

fn response(status: i64, headers: &PhpArray) -> Response {
    Response::new(status, headers, None, b"1.1", None).unwrap()
}

fn with_body(body: &str) -> Response {
    Response::new(
        200,
        &PhpArray::new(),
        Some(StreamSource::from(body)),
        b"1.1",
        None,
    )
    .unwrap()
}

/// `assertSame($r, $r2)` for a value type: the same state and body.
fn assert_same_response(r: &Response, r2: &Response) {
    assert_eq!(r.get_status_code(), r2.get_status_code());
    assert_eq!(r.get_reason_phrase(), r2.get_reason_phrase());
    assert_eq!(r.get_protocol_version(), r2.get_protocol_version());
    assert_eq!(headers_of(r), headers_of(r2));
    assert!(Arc::ptr_eq(&r.get_body(), &r2.get_body()));
}

#[test]
fn test_default_constructor() {
    let r = Response::ok();
    assert_eq!(200, r.get_status_code());
    assert_eq!("1.1", t(&r.get_protocol_version()));
    assert_eq!("OK", t(&r.get_reason_phrase()));
    assert_eq!(expected(&[]), headers_of(&r));
    assert_eq!("", t(&r.get_body().to_php_string().unwrap()));
}

#[test]
fn test_can_construct_with_status_code() {
    let r = response(404, &PhpArray::new());
    assert_eq!(404, r.get_status_code());
    assert_eq!("Not Found", t(&r.get_reason_phrase()));
}

/// `FnStream::decorate($stream, ['__toString' => ...])`: records that
/// the stream was converted to a string.
pub struct ToStringSpy {
    pub inner: PsrStream,
    pub read: Arc<Mutex<bool>>,
}

impl StreamInterface for ToStringSpy {
    fn to_php_string(&self) -> Result<PhpString, Thrown> {
        *self.read.lock().unwrap() = true;
        Ok(PhpString::default())
    }
    fn close(&self) -> Result<(), Thrown> {
        self.inner.close()
    }
    fn detach(&self) -> Option<Resource> {
        self.inner.detach()
    }
    fn get_size(&self) -> Result<Option<i64>, Thrown> {
        self.inner.get_size()
    }
    fn tell(&self) -> Result<i64, Thrown> {
        self.inner.tell()
    }
    fn eof(&self) -> bool {
        self.inner.eof()
    }
    fn is_seekable(&self) -> bool {
        self.inner.is_seekable()
    }
    fn seek(&self, offset: i64, whence: Whence) -> Result<(), Thrown> {
        self.inner.seek(offset, whence)
    }
    fn is_writable(&self) -> bool {
        self.inner.is_writable()
    }
    fn write(&self, string: &[u8]) -> Result<i64, Thrown> {
        self.inner.write(string)
    }
    fn is_readable(&self) -> bool {
        self.inner.is_readable()
    }
    fn read(&self, length: i64) -> Result<PhpString, Thrown> {
        self.inner.read(length)
    }
    fn get_contents(&self) -> Result<PhpString, Thrown> {
        self.inner.get_contents()
    }
    fn get_metadata(&self, key: Option<&[u8]>) -> Value {
        self.inner.get_metadata(key)
    }
}

#[test]
fn test_constructor_does_not_read_stream_body() {
    let stream_is_read = Arc::new(Mutex::new(false));
    let body: PsrStream = Arc::new(ToStringSpy {
        inner: utils::stream_for(StreamSource::from(""), &PhpArray::new()).unwrap(),
        read: Arc::clone(&stream_is_read),
    });
    let r = Response::new(
        200,
        &PhpArray::new(),
        Some(StreamSource::Stream(Arc::clone(&body))),
        b"1.1",
        None,
    )
    .unwrap();
    assert!(!*stream_is_read.lock().unwrap());
    assert!(Arc::ptr_eq(&body, &r.get_body()));
}

#[test]
fn test_can_construct_with_headers() {
    let r = response(200, &header_array(&[("Foo", Value::from("Bar"))]));
    assert_eq!(expected(&[("Foo", &["Bar"])]), headers_of(&r));
    assert_eq!("Bar", t(&r.get_header_line(b"Foo")));
    assert_eq!(vec!["Bar"], lines(&r.get_header(b"Foo")));
}

#[test]
fn test_can_construct_with_headers_as_array() {
    let r = response(200, &header_array(&[("Foo", list(&["baz", "bar"]))]));
    assert_eq!(expected(&[("Foo", &["baz", "bar"])]), headers_of(&r));
    assert_eq!("baz, bar", t(&r.get_header_line(b"Foo")));
    assert_eq!(vec!["baz", "bar"], lines(&r.get_header(b"Foo")));
}

#[test]
fn test_can_construct_with_body() {
    assert_eq!(
        "baz",
        t(&with_body("baz").get_body().to_php_string().unwrap())
    );
}

#[test]
fn test_null_body() {
    let r = Response::new(
        200,
        &PhpArray::new(),
        Some(StreamSource::Value(Value::Null)),
        b"1.1",
        None,
    )
    .unwrap();
    assert_eq!("", t(&r.get_body().to_php_string().unwrap()));
}

#[test]
fn test_falsey_body() {
    assert_eq!("0", t(&with_body("0").get_body().to_php_string().unwrap()));
}

#[test]
fn test_can_construct_with_reason() {
    let reason = |reason: &[u8]| {
        Response::new(200, &PhpArray::new(), None, b"1.1", Some(reason))
            .unwrap()
            .get_reason_phrase()
    };
    assert_eq!("bar", t(&reason(b"bar")));
    assert_eq!("0", t(&reason(b"0")), "Falsey reason works");
    assert_eq!(b"OK\tFine\x80", reason(b"OK\tFine\x80").as_bytes());
}

#[test]
fn test_can_construct_with_protocol_version() {
    let r = Response::new(200, &PhpArray::new(), None, b"1000", None).unwrap();
    assert_eq!("1000", t(&r.get_protocol_version()));
}

#[test]
fn test_constructor_rejects_invalid_protocol_version() {
    for case in provider(CLASS, "invalidProtocolVersionProvider") {
        let version = case.bytes(0);
        let error = Response::new(200, &PhpArray::new(), None, &version, None).err();
        assert!(error.is_some(), "{}", case.name);
    }
}

#[test]
fn test_constructor_rejects_invalid_reason_phrase() {
    for case in provider(CLASS, "invalidReasonPhraseProvider") {
        let reason = case.bytes(0);
        let error = Response::new(200, &PhpArray::new(), None, b"1.1", Some(&reason)).err();
        assert!(error.is_some(), "{}", case.name);
    }
}

#[test]
fn test_with_status_code_and_no_reason() {
    let r = Response::ok().with_status(201, b"").unwrap();
    assert_eq!(201, r.get_status_code());
    assert_eq!("Created", t(&r.get_reason_phrase()));
}

#[test]
fn test_with_status_code_and_reason() {
    let r = Response::ok().with_status(201, b"Foo").unwrap();
    assert_eq!(201, r.get_status_code());
    assert_eq!("Foo", t(&r.get_reason_phrase()));

    let r = Response::ok().with_status(201, b"0").unwrap();
    assert_eq!(201, r.get_status_code());
    assert_eq!("0", t(&r.get_reason_phrase()), "Falsey reason works");

    let r = Response::ok().with_status(201, b"Fine\t\x80").unwrap();
    assert_eq!(201, r.get_status_code());
    assert_eq!(b"Fine\t\x80", r.get_reason_phrase().as_bytes());
}

#[test]
fn test_with_protocol_version() {
    let r = Response::ok().with_protocol_version(b"1000").unwrap();
    assert_eq!("1000", t(&r.get_protocol_version()));
}

#[test]
fn test_with_protocol_version_rejects_invalid_version() {
    for case in provider(CLASS, "invalidProtocolVersionProvider") {
        let error = Response::ok().with_protocol_version(&case.bytes(0)).err();
        assert!(error.is_some_and(|e| exception::instance_of(&e, INVALID_ARGUMENT)));
    }
}

#[test]
fn test_with_status_rejects_invalid_reason_phrase() {
    for case in provider(CLASS, "invalidReasonPhraseProvider") {
        let error = Response::ok().with_status(200, &case.bytes(0)).err();
        assert!(error.is_some_and(|e| exception::instance_of(&e, INVALID_ARGUMENT)));
    }
}

#[test]
fn test_same_instance_when_same_protocol() {
    let r = Response::ok();
    assert_same_response(&r, &r.with_protocol_version(b"1.1").unwrap());
}

#[test]
fn test_with_body() {
    let b = utils::stream_for(StreamSource::from("0"), &PhpArray::new()).unwrap();
    let r = Response::ok().with_body(b).unwrap();
    assert_eq!("0", t(&r.get_body().to_php_string().unwrap()));
}

#[test]
fn test_same_instance_when_same_body() {
    let r = Response::ok();
    let b = r.get_body();
    assert_same_response(&r, &r.with_body(b).unwrap());
}

#[test]
fn test_with_header() {
    let r = response(200, &header_array(&[("Foo", Value::from("Bar"))]));
    let r2 = r.with_header(b"baZ", HeaderValue::from("Bam")).unwrap();
    assert_eq!(expected(&[("Foo", &["Bar"])]), headers_of(&r));
    assert_eq!(
        expected(&[("Foo", &["Bar"]), ("baZ", &["Bam"])]),
        headers_of(&r2)
    );
    assert_eq!("Bam", t(&r2.get_header_line(b"baz")));
    assert_eq!(vec!["Bam"], lines(&r2.get_header(b"baz")));
}

#[test]
fn test_with_header_as_array() {
    let r = response(200, &header_array(&[("Foo", Value::from("Bar"))]));
    let r2 = r
        .with_header(b"baZ", HeaderValue::from(["Bam", "Bar"]))
        .unwrap();
    assert_eq!(expected(&[("Foo", &["Bar"])]), headers_of(&r));
    assert_eq!(
        expected(&[("Foo", &["Bar"]), ("baZ", &["Bam", "Bar"])]),
        headers_of(&r2)
    );
    assert_eq!("Bam, Bar", t(&r2.get_header_line(b"baz")));
    assert_eq!(vec!["Bam", "Bar"], lines(&r2.get_header(b"baz")));
}

#[test]
fn test_with_header_replaces_different_case() {
    let r = response(200, &header_array(&[("Foo", Value::from("Bar"))]));
    let r2 = r.with_header(b"foO", HeaderValue::from("Bam")).unwrap();
    assert_eq!(expected(&[("Foo", &["Bar"])]), headers_of(&r));
    assert_eq!(expected(&[("foO", &["Bam"])]), headers_of(&r2));
    assert_eq!("Bam", t(&r2.get_header_line(b"foo")));
    assert_eq!(vec!["Bam"], lines(&r2.get_header(b"foo")));
}

#[test]
fn test_with_added_header() {
    let r = response(200, &header_array(&[("Foo", Value::from("Bar"))]));
    let r2 = r
        .with_added_header(b"foO", HeaderValue::from("Baz"))
        .unwrap();
    assert_eq!(expected(&[("Foo", &["Bar"])]), headers_of(&r));
    assert_eq!(expected(&[("Foo", &["Bar", "Baz"])]), headers_of(&r2));
    assert_eq!("Bar, Baz", t(&r2.get_header_line(b"foo")));
    assert_eq!(vec!["Bar", "Baz"], lines(&r2.get_header(b"foo")));
}

#[test]
fn test_with_added_header_as_array() {
    let r = response(200, &header_array(&[("Foo", Value::from("Bar"))]));
    let r2 = r
        .with_added_header(b"foO", HeaderValue::from(["Baz", "Bam"]))
        .unwrap();
    assert_eq!(expected(&[("Foo", &["Bar"])]), headers_of(&r));
    assert_eq!(
        expected(&[("Foo", &["Bar", "Baz", "Bam"])]),
        headers_of(&r2)
    );
    assert_eq!("Bar, Baz, Bam", t(&r2.get_header_line(b"foo")));
    assert_eq!(vec!["Bar", "Baz", "Bam"], lines(&r2.get_header(b"foo")));
}

#[test]
fn test_with_added_header_that_does_not_exist() {
    let r = response(200, &header_array(&[("Foo", Value::from("Bar"))]));
    let r2 = r
        .with_added_header(b"nEw", HeaderValue::from("Baz"))
        .unwrap();
    assert_eq!(expected(&[("Foo", &["Bar"])]), headers_of(&r));
    assert_eq!(
        expected(&[("Foo", &["Bar"]), ("nEw", &["Baz"])]),
        headers_of(&r2)
    );
    assert_eq!("Baz", t(&r2.get_header_line(b"new")));
    assert_eq!(vec!["Baz"], lines(&r2.get_header(b"new")));
}

#[test]
fn test_without_header_that_exists() {
    let r = response(
        200,
        &header_array(&[("Foo", Value::from("Bar")), ("Baz", Value::from("Bam"))]),
    );
    let r2 = r.without_header(b"foO");
    assert!(r.has_header(b"foo"));
    assert_eq!(
        expected(&[("Foo", &["Bar"]), ("Baz", &["Bam"])]),
        headers_of(&r)
    );
    assert!(!r2.has_header(b"foo"));
    assert_eq!(expected(&[("Baz", &["Bam"])]), headers_of(&r2));
}

#[test]
fn test_without_header_that_does_not_exist() {
    let r = response(200, &header_array(&[("Baz", Value::from("Bam"))]));
    let r2 = r.without_header(b"foO");
    assert_same_response(&r, &r2);
    assert!(!r2.has_header(b"foo"));
    assert_eq!(expected(&[("Baz", &["Bam"])]), headers_of(&r2));
}

#[test]
fn test_same_instance_when_removing_missing_header() {
    let r = Response::ok();
    assert_same_response(&r, &r.without_header(b"foo"));
}

#[test]
fn test_pass_numeric_header_name_in_constructor() {
    let mut headers = header_array(&[("Location", Value::from("foo"))]);
    // `'123' => 'bar'`: PHP makes the key the int 123.
    headers.insert(Key::from(123), Value::from("bar"));
    let r = response(200, &headers);
    assert_eq!("bar", t(&r.get_header_line(b"123")));
}

#[test]
fn test_construct_response_empty_list_header_value_is_rejected() {
    assert_thrown(
        Response::new(
            200,
            &header_array(&[("Foo", list(&[]))]),
            None,
            b"1.1",
            None,
        ),
        INVALID_ARGUMENT,
        "Header value must be a non-empty array or string.",
    );
}

#[test]
fn test_construct_response_invalid_header() {
    for case in provider(CLASS, "invalidHeaderProvider") {
        let mut headers = PhpArray::new();
        headers.insert(
            Key::from(PhpString::from(case.bytes(0))),
            case.args[1].clone(),
        );
        let error = Response::new(200, &headers, None, b"1.1", None)
            .err()
            .unwrap();
        assert!(exception::instance_of(&error, INVALID_ARGUMENT));
        let expected = String::from_utf8(case.bytes(2)).unwrap();
        assert!(
            message(&error).contains(&expected),
            "{}: {}",
            case.name,
            message(&error)
        );
    }
}

#[test]
fn test_with_invalid_header() {
    for case in provider(CLASS, "invalidWithHeaderProvider") {
        let error = Response::ok()
            .with_header_value(&case.bytes(0), &case.args[1])
            .err()
            .unwrap();
        assert!(exception::instance_of(&error, INVALID_ARGUMENT));
        let expected = String::from_utf8(case.bytes(2)).unwrap();
        assert!(
            message(&error).contains(&expected),
            "{}: {}",
            case.name,
            message(&error)
        );
    }
}

#[test]
fn test_with_invalid_added_header() {
    for case in provider(CLASS, "invalidWithHeaderProvider") {
        let error = Response::ok()
            .with_added_header_value(&case.bytes(0), &case.args[1])
            .err()
            .unwrap();
        assert!(exception::instance_of(&error, INVALID_ARGUMENT));
        let expected = String::from_utf8(case.bytes(2)).unwrap();
        assert!(
            message(&error).contains(&expected),
            "{}: {}",
            case.name,
            message(&error)
        );
    }
}

#[test]
fn test_header_values_are_trimmed() {
    let value = " \t \tFoo\t \t ";
    let r1 = response(200, &header_array(&[("OWS", Value::from(value))]));
    let r2 = Response::ok()
        .with_header(b"OWS", HeaderValue::from(value))
        .unwrap();
    let r3 = Response::ok()
        .with_added_header(b"OWS", HeaderValue::from(value))
        .unwrap();
    for r in [r1, r2, r3] {
        assert_eq!(expected(&[("OWS", &["Foo"])]), headers_of(&r));
        assert_eq!("Foo", t(&r.get_header_line(b"OWS")));
        assert_eq!(vec!["Foo"], lines(&r.get_header(b"OWS")));
    }
}

#[test]
fn test_with_added_header_array_value_and_keys() {
    let message = Response::ok()
        .with_added_header_value(
            b"list",
            &Value::Array(header_array(&[("foo", Value::from("one"))])),
        )
        .unwrap();
    let message = message
        .with_added_header_value(
            b"list",
            &Value::Array(header_array(&[
                ("foo", Value::from("two")),
                ("bar", Value::from("three")),
            ])),
        )
        .unwrap();
    assert_eq!("one, two, three", t(&message.get_header_line(b"list")));
}

#[test]
fn test_construct_response_with_invalid_range_status_code() {
    for case in provider(CLASS, "invalidStatusCodeRangeProvider") {
        let status = case.int_or_null(0).unwrap();
        assert_thrown(
            Response::new(status, &PhpArray::new(), None, b"1.1", None),
            INVALID_ARGUMENT,
            "Status code must be an integer value between 1xx and 5xx.",
        );
    }
}

#[test]
fn test_response_change_status_code_with_with_invalid_range() {
    for case in provider(CLASS, "invalidStatusCodeRangeProvider") {
        let status = case.int_or_null(0).unwrap();
        assert_thrown(
            Response::ok().with_status(status, b""),
            INVALID_ARGUMENT,
            "Status code must be an integer value between 1xx and 5xx.",
        );
    }
}
