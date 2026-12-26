//! Port of tests/MultipartStreamTest.php.
//!
//! The elements are PHP arrays; a stream in them is
//! `utils::stream_to_value()` and a closure a php-value `Closure`.
//!
//! Upstream: guzzlehttp/psr7 tests/MultipartStreamTest.php

use std::sync::{Arc, Mutex};

use php2rs_compatibility_tools::value::object::{Closure, StdClass};
use php2rs_compatibility_tools::value::{Key, PhpArray, PhpString, Thrown, Value, stream};
use php2rs_guzzle_psr7::fn_stream::{FnMethods, FnStream};
use php2rs_guzzle_psr7::limit_stream::LimitStream;
use php2rs_guzzle_psr7::multipart_stream::{self, MultipartStream};
use php2rs_guzzle_psr7::utils::{self, StreamSource};
use psr_http_message::{Stream as PsrStream, StreamInterface};

use crate::support::{assert_thrown, message, provider};

const CLASS: &str = "MultipartStreamTest";

/// A PHP string value.
fn s(value: &str) -> Value {
    Value::from(value)
}

/// A PHP array value of `key => value` entries.
fn a<K: Into<Key>>(entries: Vec<(K, Value)>) -> Value {
    Value::Array(entries.into_iter().collect())
}

/// A list of elements.
fn elements(elements: Vec<Value>) -> PhpArray {
    PhpArray::list(elements)
}

/// `['name' => $name, 'contents' => $contents]`.
fn field(name: &str, contents: Value) -> Value {
    a(vec![("name", s(name)), ("contents", contents)])
}

/// `new MultipartStream($elements, 'boundary')`.
fn multipart(list: Vec<Value>) -> Arc<MultipartStream> {
    MultipartStream::new(&elements(list), Some(b"boundary")).unwrap()
}

/// `new MultipartStream($elements, 'boundary')`, with what it throws.
fn try_multipart(list: Vec<Value>) -> Result<Arc<MultipartStream>, Thrown> {
    MultipartStream::new(&elements(list), Some(b"boundary"))
}

/// `(string) $stream`.
fn string(stream: &MultipartStream) -> String {
    String::from_utf8(stream.to_php_string().unwrap().as_bytes().to_vec()).unwrap()
}

/// `FnStream::decorate(Utils::streamFor($contents), ['getMetadata' =>
/// fn () => $uri])` as a PHP value.
fn file(contents: &str, uri: &'static str) -> Value {
    let stream: PsrStream = utils::stream_for(contents.into(), &PhpArray::new()).unwrap();
    let decorated: PsrStream = FnStream::decorate(
        &stream,
        FnMethods::new().get_metadata(move |_| Ok(Value::from(uri))),
    );
    utils::stream_to_value(decorated)
}

#[test]
fn test_creates_default_boundary() {
    let b = MultipartStream::new(&PhpArray::new(), None).unwrap();
    assert_ne!(b"".as_slice(), b.get_boundary());
}

#[test]
fn test_can_provide_boundary() {
    let b = MultipartStream::new(&PhpArray::new(), Some(b"foo")).unwrap();
    assert_eq!(b"foo", b.get_boundary());
}

#[test]
fn test_can_provide_rfc2046_boundary() {
    for case in provider(CLASS, "validCustomBoundaryProvider") {
        let boundary = case.bytes(0);
        let b = MultipartStream::new(&PhpArray::new(), Some(&boundary)).unwrap();
        assert_eq!(boundary, b.get_boundary(), "{}", case.name);
    }
}

#[test]
fn test_rejects_invalid_custom_boundary() {
    for case in provider(CLASS, "invalidCustomBoundaryProvider") {
        assert_thrown(
            MultipartStream::new(&PhpArray::new(), Some(&case.bytes(0))),
            "InvalidArgumentException",
            "Invalid multipart boundary.",
        );
    }
}

#[test]
fn test_is_not_writable() {
    let b = MultipartStream::new(&PhpArray::new(), None).unwrap();
    assert!(!b.is_writable());
}

#[test]
fn test_can_create_empty_stream() {
    let b = MultipartStream::new(&PhpArray::new(), None).unwrap();
    let mut expected = b"--".to_vec();
    expected.extend_from_slice(b.get_boundary());
    expected.extend_from_slice(b"--\r\n");
    assert_eq!(expected, b.get_contents().unwrap().as_bytes());
    assert_eq!(
        Some(i64::try_from(b.get_boundary().len()).unwrap() + 6),
        b.get_size().unwrap()
    );
}

#[test]
fn test_validates_files_array_element() {
    assert_thrown(
        MultipartStream::new(&elements(vec![a(vec![("foo", s("bar"))])]), None),
        "InvalidArgumentException",
        "",
    );
}

#[test]
fn test_ensures_file_has_name() {
    assert_thrown(
        MultipartStream::new(&elements(vec![a(vec![("contents", s("bar"))])]), None),
        "InvalidArgumentException",
        "",
    );
}

#[test]
fn test_throws_when_name_is_not_string_or_int() {
    assert_thrown(
        MultipartStream::new(
            &elements(vec![a(vec![
                ("name", Value::Array(PhpArray::list([s("invalid")]))),
                ("contents", s("value")),
            ])]),
            None,
        ),
        "InvalidArgumentException",
        "The 'name' key must be a string or integer",
    );
}

#[test]
fn test_serializes_fields() {
    let b = multipart(vec![field("foo", s("bar")), field("baz", s("bam"))]);
    let expected = [
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"foo\"\r\n",
        "\r\n",
        "bar\r\n",
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"baz\"\r\n",
        "\r\n",
        "bam\r\n",
        "--boundary--\r\n",
    ]
    .concat();
    assert_eq!(expected, string(&b));
}

#[test]
fn test_serializes_raw_callable_contents() {
    let chunks = Mutex::new(vec![s("callable body"), Value::Bool(false)]);
    let callable = Closure::object(move |_| {
        let mut chunks = chunks.lock().unwrap();
        if chunks.is_empty() {
            return Value::Bool(false);
        }
        chunks.remove(0)
    });
    let b = multipart(vec![field("foo", callable)]);
    let expected = [
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"foo\"\r\n",
        "\r\n",
        "callable body\r\n",
        "--boundary--\r\n",
    ]
    .concat();
    assert_eq!(expected, string(&b));
}

#[test]
fn test_escapes_generated_content_disposition_name() {
    let b = multipart(vec![field("field\"\r\nname", s("value"))]);
    let expected = [
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"field%22%0D%0Aname\"\r\n",
        "\r\n",
        "value\r\n",
        "--boundary--\r\n",
    ]
    .concat();
    assert_eq!(expected, string(&b));
}

/// `preg_match_all('/(?:^|\r\n)' . $needle . $tail . '/', $subject)` for
/// needles that cannot overlap.
fn count_after_line_start(subject: &str, needle: &str, tails: &[&str]) -> usize {
    subject
        .match_indices(needle)
        .filter(|(i, _)| *i == 0 || subject[..*i].ends_with("\r\n"))
        .filter(|(i, _)| {
            let rest = &subject[i + needle.len()..];
            tails.iter().any(|tail| rest.starts_with(tail))
        })
        .count()
}

#[test]
fn test_generated_content_disposition_name_cannot_smuggle_additional_parts() {
    let evil_name = [
        "x\"\r\n\r\n--BOUND\r\n",
        "Content-Disposition: form-data; name=\"role\"\r\n\r\n",
        "admin\r\n--BOUND\r\n",
        "Content-Disposition: form-data; name=\"_ignore",
    ]
    .concat();
    let body = MultipartStream::new(
        &elements(vec![
            field(&evil_name, s("")),
            field("realfield", s("real-value")),
        ]),
        Some(b"BOUND"),
    )
    .unwrap();
    let serialized = string(&body);
    let escaped_name = [
        "x%22%0D%0A%0D%0A--BOUND%0D%0A",
        "Content-Disposition: form-data; name=%22role%22%0D%0A%0D%0A",
        "admin%0D%0A--BOUND%0D%0A",
        "Content-Disposition: form-data; name=%22_ignore",
    ]
    .concat();
    assert_eq!(
        3,
        count_after_line_start(&serialized, "--BOUND", &["\r\n", "--\r\n"])
    );
    assert_eq!(
        2,
        count_after_line_start(&serialized, "Content-Disposition: form-data; ", &[""])
    );
    assert!(
        !serialized
            .contains("\r\n--BOUND\r\nContent-Disposition: form-data; name=\"role\"\r\n\r\nadmin")
    );
    assert!(serialized.contains(&format!(
        "Content-Disposition: form-data; name=\"{escaped_name}\""
    )));
    assert!(
        serialized.contains("Content-Disposition: form-data; name=\"realfield\"\r\n\r\nreal-value")
    );
}

#[test]
fn test_serializes_literal_backslashes_unchanged_in_generated_content_disposition_name() {
    let b = multipart(vec![field("field\\name", s("value"))]);
    let expected = [
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"field\\name\"\r\n",
        "\r\n",
        "value\r\n",
        "--boundary--\r\n",
    ]
    .concat();
    assert_eq!(expected, string(&b));
}

#[test]
fn test_rejects_generated_content_disposition_name_with_nul() {
    assert_thrown(
        try_multipart(vec![field("field\0name", s("value"))]),
        "InvalidArgumentException",
        "Multipart part header \"Content-Disposition\" contains an invalid control character.",
    );
}

#[test]
fn test_serializes_non_string_fields() {
    let b = multipart(vec![
        field("int", Value::Int(1)),
        field("bool", Value::Bool(false)),
        field("bool2", Value::Bool(true)),
        field("float", Value::Float(1.1)),
    ]);
    let expected = [
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"int\"\r\n",
        "\r\n",
        "1\r\n",
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"bool\"\r\n",
        "\r\n",
        "\r\n",
        "--boundary",
        "\r\n",
        "Content-Disposition: form-data; name=\"bool2\"\r\n",
        "\r\n",
        "1\r\n",
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"float\"\r\n",
        "\r\n",
        "1.1\r\n",
        "--boundary--\r\n",
        "",
    ]
    .concat();
    assert_eq!(expected, string(&b));
}

#[test]
fn test_expands_nested_array_contents() {
    let b = multipart(vec![field(
        "foo",
        Value::Array(PhpArray::list([
            a(vec![("key", s("bar"))]),
            a(vec![("key", s("baz"))]),
        ])),
    )]);
    let expected = [
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"foo[0][key]\"\r\n",
        "\r\n",
        "bar\r\n",
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"foo[1][key]\"\r\n",
        "\r\n",
        "baz\r\n",
        "--boundary--\r\n",
    ]
    .concat();
    assert_eq!(expected, string(&b));
}

#[test]
fn test_expands_flat_array_contents() {
    let b = multipart(vec![field(
        "tags",
        Value::Array(PhpArray::list([s("php"), s("guzzle"), s("psr7")])),
    )]);
    let expected = [
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"tags[0]\"\r\n",
        "\r\n",
        "php\r\n",
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"tags[1]\"\r\n",
        "\r\n",
        "guzzle\r\n",
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"tags[2]\"\r\n",
        "\r\n",
        "psr7\r\n",
        "--boundary--\r\n",
    ]
    .concat();
    assert_eq!(expected, string(&b));
}

#[test]
fn test_expands_associative_array_contents() {
    let b = multipart(vec![field(
        "user",
        a(vec![("name", s("John")), ("email", s("john@example.com"))]),
    )]);
    let expected = [
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"user[name]\"\r\n",
        "\r\n",
        "John\r\n",
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"user[email]\"\r\n",
        "\r\n",
        "john@example.com\r\n",
        "--boundary--\r\n",
    ]
    .concat();
    assert_eq!(expected, string(&b));
}

#[test]
fn test_expands_deeply_nested_array_contents() {
    let b = multipart(vec![field(
        "data",
        a(vec![(
            "level1",
            a(vec![("level2", a(vec![("level3", s("deep"))]))]),
        )]),
    )]);
    let expected = [
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"data[level1][level2][level3]\"\r\n",
        "\r\n",
        "deep\r\n",
        "--boundary--\r\n",
    ]
    .concat();
    assert_eq!(expected, string(&b));
}

#[test]
fn test_expands_empty_array_contents() {
    let b = multipart(vec![field("empty", Value::Array(PhpArray::new()))]);
    assert_eq!("--boundary--\r\n", string(&b));
}

#[test]
#[expect(clippy::approx_constant, reason = "upstream's field value")]
fn test_expands_array_contents_with_mixed_scalar_types() {
    let b = multipart(vec![field(
        "mixed",
        a(vec![
            ("int", Value::Int(42)),
            ("float", Value::Float(3.14)),
            ("bool_true", Value::Bool(true)),
            ("bool_false", Value::Bool(false)),
            ("string", s("hello")),
        ]),
    )]);
    let expected = [
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"mixed[int]\"\r\n",
        "\r\n",
        "42\r\n",
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"mixed[float]\"\r\n",
        "\r\n",
        "3.14\r\n",
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"mixed[bool_true]\"\r\n",
        "\r\n",
        "1\r\n",
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"mixed[bool_false]\"\r\n",
        "\r\n",
        "\r\n",
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"mixed[string]\"\r\n",
        "\r\n",
        "hello\r\n",
        "--boundary--\r\n",
    ]
    .concat();
    assert_eq!(expected, string(&b));
}

#[test]
fn test_rejects_non_finite_float_contents() {
    for case in provider(CLASS, "nonFiniteFloatContentsProvider") {
        assert_thrown(
            MultipartStream::new(&elements(vec![field("field", case.args[0].clone())]), None),
            "InvalidArgumentException",
            "Cannot create a stream from a non-finite float.",
        );
    }
}

#[test]
fn test_rejects_non_finite_float_in_array_contents() {
    for case in provider(CLASS, "nonFiniteFloatContentsProvider") {
        assert_thrown(
            MultipartStream::new(
                &elements(vec![field(
                    "field",
                    a(vec![("nested", case.args[0].clone())]),
                )]),
                None,
            ),
            "InvalidArgumentException",
            "Cannot create a stream from a non-finite float.",
        );
    }
}

#[test]
fn test_expands_array_contents_with_numeric_string_keys() {
    // `['10' => 'ten', '20' => 'twenty']`: the keys are ints.
    let b = multipart(vec![field(
        "items",
        a(vec![("10", s("ten")), ("20", s("twenty"))]),
    )]);
    let expected = [
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"items[10]\"\r\n",
        "\r\n",
        "ten\r\n",
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"items[20]\"\r\n",
        "\r\n",
        "twenty\r\n",
        "--boundary--\r\n",
    ]
    .concat();
    assert_eq!(expected, string(&b));
}

const ARRAY_CONTENTS_OPTIONS: &str =
    "The 'filename' and 'headers' options cannot be used when 'contents' is an array";

/// `['name' => 'foo', 'contents' => ['bar' => 'baz'], $key => $value]`.
fn array_contents_with(key: &str, value: Value) -> PhpArray {
    elements(vec![a(vec![
        ("name", s("foo")),
        ("contents", a(vec![("bar", s("baz"))])),
        (key, value),
    ])])
}

#[test]
fn test_throws_when_filename_used_with_array_contents() {
    assert_thrown(
        MultipartStream::new(&array_contents_with("filename", s("test.txt")), None),
        "InvalidArgumentException",
        ARRAY_CONTENTS_OPTIONS,
    );
}

#[test]
fn test_throws_when_headers_used_with_array_contents() {
    assert_thrown(
        MultipartStream::new(
            &array_contents_with("headers", a(vec![("X-Custom", s("value"))])),
            None,
        ),
        "InvalidArgumentException",
        ARRAY_CONTENTS_OPTIONS,
    );
}

#[test]
fn test_expands_array_contents_with_zero_name() {
    let b = multipart(vec![field("0", a(vec![("a", s("value"))]))]);
    let expected = [
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"0[a]\"\r\n",
        "\r\n",
        "value\r\n",
        "--boundary--\r\n",
    ]
    .concat();
    assert_eq!(expected, string(&b));
}

#[test]
fn test_expands_array_contents_with_integer_name() {
    let b = multipart(vec![a(vec![
        ("name", Value::Int(0)),
        ("contents", a(vec![("a", s("value"))])),
    ])]);
    let expected = [
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"0[a]\"\r\n",
        "\r\n",
        "value\r\n",
        "--boundary--\r\n",
    ]
    .concat();
    assert_eq!(expected, string(&b));
}

#[test]
fn test_throws_when_zero_filename_used_with_array_contents() {
    assert_thrown(
        MultipartStream::new(&array_contents_with("filename", s("0")), None),
        "InvalidArgumentException",
        ARRAY_CONTENTS_OPTIONS,
    );
}

#[test]
fn test_expands_array_contents_with_nested_empty_branches() {
    let b = multipart(vec![field(
        "data",
        a(vec![
            ("a", Value::Array(PhpArray::new())),
            ("b", s("value")),
        ]),
    )]);
    let expected = [
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"data[b]\"\r\n",
        "\r\n",
        "value\r\n",
        "--boundary--\r\n",
    ]
    .concat();
    assert_eq!(expected, string(&b));
}

#[test]
fn test_expands_array_contents_with_empty_string_name() {
    let b = multipart(vec![field("", a(vec![("a", s("value"))]))]);
    let expected = [
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"[a]\"\r\n",
        "\r\n",
        "value\r\n",
        "--boundary--\r\n",
    ]
    .concat();
    assert_eq!(expected, string(&b));
}

#[test]
fn test_throws_when_null_filename_key_exists_with_array_contents() {
    assert_thrown(
        MultipartStream::new(&array_contents_with("filename", Value::Null), None),
        "InvalidArgumentException",
        ARRAY_CONTENTS_OPTIONS,
    );
}

#[test]
fn test_throws_when_empty_headers_key_exists_with_array_contents() {
    assert_thrown(
        MultipartStream::new(
            &array_contents_with("headers", Value::Array(PhpArray::new())),
            None,
        ),
        "InvalidArgumentException",
        ARRAY_CONTENTS_OPTIONS,
    );
}

#[test]
fn test_expands_array_contents_with_stream_leaves() {
    let b = multipart(vec![field(
        "files",
        a(vec![
            ("doc", file("file contents", "/path/to/document.pdf")),
            ("note", s("plain text")),
        ]),
    )]);
    let expected = [
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"files[doc]\"; filename=\"document.pdf\"\r\n",
        "Content-Type: application/pdf\r\n",
        "\r\n",
        "file contents\r\n",
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"files[note]\"\r\n",
        "\r\n",
        "plain text\r\n",
        "--boundary--\r\n",
    ]
    .concat();
    assert_eq!(expected, string(&b));
}

#[test]
fn test_serializes_files() {
    let b = multipart(vec![
        field("foo", file("foo", "/foo/bar.txt")),
        field("qux", file("baz", "/foo/baz.jpg")),
        field("qux", file("bar", "/foo/bar.unknown")),
    ]);
    let expected = [
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"foo\"; filename=\"bar.txt\"\r\n",
        "Content-Type: text/plain\r\n",
        "\r\n",
        "foo\r\n",
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"qux\"; filename=\"baz.jpg\"\r\n",
        "Content-Type: image/jpeg\r\n",
        "\r\n",
        "baz\r\n",
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"qux\"; filename=\"bar.unknown\"\r\n",
        "Content-Type: application/octet-stream\r\n",
        "\r\n",
        "bar\r\n",
        "--boundary--\r\n",
    ]
    .concat();
    assert_eq!(expected, string(&b));
}

/// `['name' => 'upload', 'contents' => 'body', 'filename' => $filename]`.
fn upload_named(filename: &str) -> Value {
    a(vec![
        ("name", s("upload")),
        ("contents", s("body")),
        ("filename", s(filename)),
    ])
}

#[test]
fn test_escapes_generated_content_disposition_filename() {
    let b = multipart(vec![upload_named("avatar\"\r\n.txt")]);
    let expected = [
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"upload\"; filename=\"avatar%22%0D%0A.txt\"\r\n",
        "Content-Type: text/plain\r\n",
        "\r\n",
        "body\r\n",
        "--boundary--\r\n",
    ]
    .concat();
    assert_eq!(expected, string(&b));
}

#[test]
fn test_serializes_literal_backslashes_unchanged_in_generated_content_disposition_filename() {
    let b = multipart(vec![upload_named("avatar\\name.txt")]);
    let expected = [
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"upload\"; filename=\"avatar\\name.txt\"\r\n",
        "Content-Type: text/plain\r\n",
        "\r\n",
        "body\r\n",
        "--boundary--\r\n",
    ]
    .concat();
    assert_eq!(expected, string(&b));
}

#[test]
fn test_escapes_uri_derived_content_disposition_filename() {
    let b = multipart(vec![field("upload", file("body", "/foo/avatar\"\r\n.txt"))]);
    let expected = [
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"upload\"; filename=\"avatar%22%0D%0A.txt\"\r\n",
        "Content-Type: text/plain\r\n",
        "\r\n",
        "body\r\n",
        "--boundary--\r\n",
    ]
    .concat();
    assert_eq!(expected, string(&b));
}

#[test]
fn test_serializes_literal_backslashes_unchanged_in_uri_derived_content_disposition_filename() {
    let b = multipart(vec![field("upload", file("body", "/foo/avatar\\name.txt"))]);
    let expected = [
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"upload\"; filename=\"avatar\\name.txt\"\r\n",
        "Content-Type: text/plain\r\n",
        "\r\n",
        "body\r\n",
        "--boundary--\r\n",
    ]
    .concat();
    assert_eq!(expected, string(&b));
}

#[test]
fn test_rejects_generated_content_disposition_filename_with_nul() {
    assert_thrown(
        try_multipart(vec![upload_named("avatar\0.txt")]),
        "InvalidArgumentException",
        "Multipart part header \"Content-Disposition\" contains an invalid control character.",
    );
}

#[test]
fn test_serializes_files_with_mixed_newlines() {
    let content = "LF\nCRLF\r\nCR\r";
    let b = multipart(vec![field("newlines", file(content, "/foo/newlines.txt"))]);
    let expected = [
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"newlines\"; filename=\"newlines.txt\"\r\n",
        "Content-Type: text/plain\r\n",
        "\r\n",
        &format!("{content}\r\n"),
        "--boundary--\r\n",
    ]
    .concat();
    // The content is embedded as it is, without newline normalization.
    assert_eq!(expected, string(&b));
}

/// `['name' => $name, 'contents' => $contents, 'headers' => $headers]`.
fn with_headers(name: &str, contents: Value, headers: Value) -> Value {
    a(vec![
        ("name", s(name)),
        ("contents", contents),
        ("headers", headers),
    ])
}

#[test]
fn test_serializes_files_with_custom_headers() {
    let b = multipart(vec![with_headers(
        "foo",
        file("foo", "/foo/bar.txt"),
        a(vec![
            ("x-foo", s("bar")),
            ("content-disposition", s("custom")),
        ]),
    )]);
    let expected = [
        "--boundary\r\n",
        "x-foo: bar\r\n",
        "content-disposition: custom\r\n",
        "Content-Type: text/plain\r\n",
        "\r\n",
        "foo\r\n",
        "--boundary--\r\n",
    ]
    .concat();
    assert_eq!(expected, string(&b));
}

#[test]
fn test_preserves_trailing_whitespace_in_final_custom_part_header() {
    let b = multipart(vec![with_headers(
        "field",
        s("body"),
        a(vec![
            ("Content-Disposition", s("form-data; name=\"field\"")),
            ("X-Trailing", s("value \t")),
        ]),
    )]);
    let expected = [
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"field\"\r\n",
        "X-Trailing: value \t\r\n",
        "\r\n",
        "body\r\n",
        "--boundary--\r\n",
    ]
    .concat();
    assert_eq!(expected, string(&b));
    assert_eq!(
        Some(i64::try_from(expected.len()).unwrap()),
        b.get_size().unwrap()
    );
}

#[test]
fn test_preserves_all_whitespace_final_custom_part_header_value() {
    let b = multipart(vec![with_headers(
        "field",
        s("body"),
        a(vec![
            ("Content-Disposition", s("form-data; name=\"field\"")),
            ("X-Blank", s(" \t ")),
        ]),
    )]);
    let expected = [
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"field\"\r\n",
        "X-Blank:  \t \r\n",
        "\r\n",
        "body\r\n",
        "--boundary--\r\n",
    ]
    .concat();
    assert_eq!(expected, string(&b));
    assert_eq!(
        Some(i64::try_from(expected.len()).unwrap()),
        b.get_size().unwrap()
    );
}

/// A part with the header `X-Test` set to `value`.
fn x_test(value: Value) -> Result<Arc<MultipartStream>, Thrown> {
    try_multipart(vec![with_headers(
        "field",
        s("body"),
        a(vec![("X-Test", value)]),
    )])
}

#[test]
fn test_rejects_unstringable_custom_header_values() {
    let cases = provider(CLASS, "unstringableCustomHeaderValueProvider");
    assert_eq!(2, cases.len());
    for case in cases {
        let value = case.args[0].clone();
        assert!(
            matches!(&value, Value::Array(_))
                || matches!(&value, Value::Object(o) if o.class() == StdClass::CLASS),
            "{}",
            case.name
        );
        assert_thrown(
            x_test(value),
            "InvalidArgumentException",
            "Multipart part header value must be a string.",
        );
    }
}

#[test]
fn test_rejects_resource_custom_header_value() {
    let resource = utils::try_fopen(b"php://temp", b"r").unwrap();
    let result = x_test(Value::Resource(resource.clone()));
    stream::fclose(&resource).unwrap();
    assert_thrown(
        result,
        "InvalidArgumentException",
        "Multipart part header value must be a string.",
    );
}

#[test]
fn test_serializes_numeric_custom_header_names() {
    let b = multipart(vec![with_headers(
        "field",
        s("body"),
        a(vec![(123_i64, s("value"))]),
    )]);
    let expected = [
        "--boundary\r\n",
        "123: value\r\n",
        "Content-Disposition: form-data; name=\"field\"\r\n",
        "\r\n",
        "body\r\n",
        "--boundary--\r\n",
    ]
    .concat();
    assert_eq!(expected, string(&b));
}

#[test]
fn test_serializes_files_with_custom_headers_and_multiple_values() {
    let b = multipart(vec![
        with_headers(
            "foo",
            file("foo", "/foo/bar.txt"),
            a(vec![
                ("x-foo", s("bar")),
                ("content-disposition", s("custom")),
            ]),
        ),
        with_headers(
            "foo",
            file("baz", "/foo/baz.jpg"),
            a(vec![("cOntenT-Type", s("custom"))]),
        ),
    ]);
    let expected = [
        "--boundary\r\n",
        "x-foo: bar\r\n",
        "content-disposition: custom\r\n",
        "Content-Type: text/plain\r\n",
        "\r\n",
        "foo\r\n",
        "--boundary\r\n",
        "cOntenT-Type: custom\r\n",
        "Content-Disposition: form-data; name=\"foo\"; filename=\"baz.jpg\"\r\n",
        "\r\n",
        "baz\r\n",
        "--boundary--\r\n",
    ]
    .concat();
    assert_eq!(expected, string(&b));
}

#[test]
fn test_rejects_invalid_custom_part_header_names() {
    for case in provider(CLASS, "invalidCustomPartHeaderNameProvider") {
        let header = PhpString::from(case.bytes(0));
        let result = try_multipart(vec![with_headers(
            "field",
            s("body"),
            a(vec![(header, s("value"))]),
        )]);
        assert_thrown(
            result,
            "InvalidArgumentException",
            &String::from_utf8(case.bytes(1)).unwrap(),
        );
    }
}

#[test]
fn test_rejects_invalid_custom_part_header_values() {
    for case in provider(CLASS, "invalidCustomPartHeaderValueProvider") {
        let Err(e) = x_test(Value::String(PhpString::from(case.bytes(0)))) else {
            panic!("Expected an invalid multipart part header value exception.");
        };
        assert_eq!("InvalidArgumentException", e.class, "{}", case.name);
        assert_eq!(
            String::from_utf8(case.bytes(1)).unwrap(),
            message(&e),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_rejects_non_string_custom_part_header_value() {
    assert_thrown(
        x_test(Value::Int(123)),
        "InvalidArgumentException",
        "Multipart part header value must be a string.",
    );
}

#[test]
fn test_can_create_with_none_metadata_stream_field() {
    let str = "dummy text";
    let a = utils::stream_for(
        StreamSource::Callable(Box::new(move |_| Ok(Some(PhpString::from(str))))),
        &PhpArray::new(),
    )
    .unwrap();
    let b: PsrStream = LimitStream::new(a, i64::try_from(str.len()).unwrap(), 0).unwrap();
    let c = multipart(vec![field("foo", utils::stream_to_value(b))]);
    let expected = [
        "--boundary\r\n",
        "Content-Disposition: form-data; name=\"foo\"\r\n",
        "\r\n",
        &format!("{str}\r\n"),
        "--boundary--\r\n",
    ]
    .concat();
    assert_eq!(expected, string(&c));
}

#[test]
fn a_multipart_stream_is_known_behind_the_stream_trait() {
    let stream: PsrStream = MultipartStream::new(&PhpArray::new(), Some(b"foo")).unwrap();
    let other = utils::stream_for("bar".into(), &PhpArray::new()).unwrap();
    assert_eq!(
        Some(PhpString::from("foo")),
        multipart_stream::boundary_of(&stream)
    );
    assert_eq!(None, multipart_stream::boundary_of(&other));
}
