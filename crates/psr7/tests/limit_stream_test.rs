//! Port of tests/LimitStreamTest.php.
//!
//! PHP callables sharing `&$position` and `&$chunks` are closures over a
//! shared `Mutex`.
//!
//! Upstream: guzzlehttp/psr7 tests/LimitStreamTest.php

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use php2rs_compatibility_tools::value::{PhpArray, PhpString, Value, stream};
use php2rs_guzzle_psr7::fn_stream::{FnMethods, FnStream};
use php2rs_guzzle_psr7::limit_stream::LimitStream;
use php2rs_guzzle_psr7::no_seek_stream::NoSeekStream;
use php2rs_guzzle_psr7::stream::Stream;
use php2rs_guzzle_psr7::utils;
use psr_http_message::{Stream as PsrStream, StreamInterface, Whence};

use crate::support::assert_thrown;

fn stream_for(contents: &str) -> PsrStream {
    utils::stream_for(contents.into(), &PhpArray::new()).unwrap()
}

/// `setUp()`: this file, limited to 10 bytes from offset 3.
fn set_up() -> (Arc<LimitStream>, Arc<Stream>) {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/limit_stream_test.rs");
    let handle = stream::fopen(file.as_bytes(), b"r").unwrap().unwrap();
    let decorated = Stream::create(&Value::Resource(handle), &PhpArray::new()).unwrap();
    let body = LimitStream::new(decorated.clone(), 10, 3).unwrap();
    (body, decorated)
}

#[test]
fn test_returns_subset() {
    let body = LimitStream::new(stream_for("foo"), -1, 1).unwrap();
    assert_eq!(b"oo", body.to_php_string().unwrap().as_bytes());
    assert!(body.eof());
    body.seek(0, Whence::Set).unwrap();
    assert!(!body.eof());
    assert_eq!(b"oo", body.read(100).unwrap().as_bytes());
    assert_eq!(b"", body.read(1).unwrap().as_bytes());
    assert!(body.eof());
}

#[test]
fn test_returns_subset_when_cast_to_string() {
    let limited = LimitStream::new(stream_for("foo_baz_bar"), 3, 4).unwrap();
    assert_eq!(b"baz", limited.to_php_string().unwrap().as_bytes());
}

#[test]
fn test_returns_subset_of_empty_body_when_cast_to_string() {
    let limited = LimitStream::new(stream_for("01234567891234"), 0, 10).unwrap();
    assert_eq!(b"", limited.to_php_string().unwrap().as_bytes());
}

#[test]
fn test_returns_specific_subset_o_body_when_cast_to_string() {
    let limited = LimitStream::new(stream_for("0123456789abcdef"), 3, 10).unwrap();
    assert_eq!(b"abc", limited.to_php_string().unwrap().as_bytes());
}

#[test]
fn test_seeks_when_constructed() {
    let (body, decorated) = set_up();
    assert_eq!(0, body.tell().unwrap());
    assert_eq!(3, decorated.tell().unwrap());
}

#[test]
fn test_allows_bounded_seek() {
    let (body, decorated) = set_up();
    body.seek(100, Whence::Set).unwrap();
    assert_eq!(10, body.tell().unwrap());
    assert_eq!(13, decorated.tell().unwrap());
    body.seek(0, Whence::Set).unwrap();
    assert_eq!(0, body.tell().unwrap());
    assert_eq!(3, decorated.tell().unwrap());
    assert_thrown(body.seek(-10, Whence::Set), "RuntimeException", "");
    assert_eq!(0, body.tell().unwrap());
    assert_eq!(3, decorated.tell().unwrap());
    body.seek(5, Whence::Set).unwrap();
    assert_eq!(5, body.tell().unwrap());
    assert_eq!(8, decorated.tell().unwrap());
    // Fail
    assert_thrown(body.seek(1000, Whence::End), "RuntimeException", "");
}

#[test]
fn test_reads_only_subset_of_data() {
    let (body, _decorated) = set_up();
    let data = body.read(100).unwrap();
    assert_eq!(10, data.as_bytes().len());
    assert_eq!(b"", body.read(1000).unwrap().as_bytes());

    body.set_offset(10).unwrap();
    let new_data = body.read(100).unwrap();
    assert_eq!(10, new_data.as_bytes().len());
    assert_ne!(data, new_data);
}

#[test]
fn test_throws_when_current_greater_than_offset_seek() {
    let a = stream_for("foo_bar");
    let b = NoSeekStream::new(a.clone());
    let c = LimitStream::unlimited(b).unwrap();
    a.get_contents().unwrap();
    assert_thrown(
        c.set_offset(2),
        "RuntimeException",
        "Could not seek to stream offset 2",
    );
}

/// The non-seekable stream of the `FnStream` tests: `read` gives the next
/// chunk and moves the position.
fn chunked(chunks: &[&str], size: Option<i64>) -> Arc<FnStream> {
    let position = Arc::new(Mutex::new(0_i64));
    let chunks = Arc::new(Mutex::new(
        chunks
            .iter()
            .map(|c| (*c).to_owned())
            .collect::<VecDeque<_>>(),
    ));
    let (tell_position, read_position) = (position.clone(), position);
    let (eof_chunks, read_chunks) = (chunks.clone(), chunks);
    let mut methods = FnMethods::new()
        .tell(move || Ok(*tell_position.lock().unwrap()))
        .is_seekable(|| Ok(false))
        .eof(move || Ok(eof_chunks.lock().unwrap().is_empty()))
        .read(move |_| {
            let chunk = read_chunks.lock().unwrap().pop_front().unwrap_or_default();
            *read_position.lock().unwrap() += i64::try_from(chunk.len()).unwrap();
            Ok(PhpString::from(chunk))
        });
    if let Some(size) = size {
        methods = methods.get_size(move || Ok(Some(size)));
    }
    FnStream::new(methods)
}

#[test]
fn test_skips_short_non_seekable_reads_until_offset_is_reached() {
    let limited = LimitStream::new(chunked(&["a", "b", "c", "d"], None), -1, 3).unwrap();
    assert_eq!(0, limited.tell().unwrap());
    assert_eq!(b"d", limited.read(1).unwrap().as_bytes());
}

#[test]
fn test_offset_past_end_of_non_seekable_stream_stops_at_end() {
    let limited = LimitStream::new(chunked(&["a", "b", "c"], Some(3)), -1, 4).unwrap();
    assert_eq!(0, limited.tell().unwrap());
    assert_eq!(Some(0), limited.get_size().unwrap());
    assert_eq!(b"", limited.read(1).unwrap().as_bytes());
}

#[test]
fn test_throws_when_non_seekable_read_makes_no_progress_before_end() {
    let stream = FnStream::new(
        FnMethods::new()
            .tell(|| Ok(0))
            .is_seekable(|| Ok(false))
            .eof(|| Ok(false))
            .read(|_| Ok(PhpString::default())),
    );
    assert_thrown(
        LimitStream::new(stream, -1, 3),
        "RuntimeException",
        "Could not seek to stream offset 3",
    );
}

#[test]
fn test_rejects_negative_offset() {
    assert_thrown(
        LimitStream::new(stream_for("foo"), -1, -1),
        "InvalidArgumentException",
        "Offset must be a non-negative integer",
    );
}

#[test]
fn test_rejects_invalid_limit() {
    assert_thrown(
        LimitStream::new(stream_for("foo"), -2, 0),
        "InvalidArgumentException",
        "Limit must be -1 or a non-negative integer",
    );
}

#[test]
fn test_can_get_contents_without_seeking() {
    let a = stream_for("foo_bar");
    let b = NoSeekStream::new(a);
    let c = LimitStream::unlimited(b).unwrap();
    assert_eq!(b"foo_bar", c.get_contents().unwrap().as_bytes());
}

#[test]
fn test_close_closes_decorated_stream() {
    let handle = stream::fopen(b"php://temp", b"r+").unwrap().unwrap();
    let stream =
        LimitStream::unlimited(utils::stream_for(handle.clone().into(), &PhpArray::new()).unwrap())
            .unwrap();
    stream.close().unwrap();
    assert!(!stream::is_resource(&Value::Resource(handle)));
}

#[test]
fn test_read_rejects_negative_length() {
    let (body, _decorated) = set_up();
    assert_thrown(
        body.read(-1),
        "RuntimeException",
        "Length parameter cannot be negative",
    );
}

#[test]
fn test_read_throws_when_offset_and_limit_overflow() {
    let stream = FnStream::new(
        FnMethods::new()
            .tell(|| Ok(0))
            .is_seekable(|| Ok(true))
            .seek(|_, _| Ok(()))
            .eof(|| Ok(false)),
    );
    let limited = LimitStream::new(stream, 1, i64::MAX).unwrap();
    assert_thrown(
        limited.read(1),
        "OverflowException",
        "Stream byte count exceeds the maximum integer size supported on this platform",
    );
}

#[test]
fn test_claims_consumed_when_read_limit_is_reached() {
    let (body, _decorated) = set_up();
    assert!(!body.eof());
    body.read(1000).unwrap();
    assert!(body.eof());
}

#[test]
fn test_content_length_is_bounded() {
    let (body, _decorated) = set_up();
    assert_eq!(Some(10), body.get_size().unwrap());
}

#[test]
fn test_get_contents_is_based_on_subset() {
    let body = LimitStream::new(stream_for("foobazbar"), 3, 3).unwrap();
    assert_eq!(b"baz", body.get_contents().unwrap().as_bytes());
}

#[test]
fn test_returns_null_if_size_cannot_be_determined() {
    let a = FnStream::new(FnMethods::new().get_size(|| Ok(None)).tell(|| Ok(0)));
    let b = LimitStream::unlimited(a).unwrap();
    assert_eq!(None, b.get_size().unwrap());
}

#[test]
fn test_length_less_offset_when_no_limit_size() {
    let b = LimitStream::new(stream_for("foo_bar"), -1, 4).unwrap();
    assert_eq!(Some(3), b.get_size().unwrap());
}

#[test]
fn test_size_is_zero_when_offset_exceeds_underlying_size_without_limit() {
    let a = NoSeekStream::new(stream_for("foo"));
    let b = LimitStream::new(a, -1, 4).unwrap();
    assert_eq!(Some(0), b.get_size().unwrap());
}

#[test]
fn test_size_is_zero_when_offset_exceeds_underlying_size_with_limit() {
    let a = NoSeekStream::new(stream_for("foo"));
    let b = LimitStream::new(a, 5, 4).unwrap();
    assert_eq!(Some(0), b.get_size().unwrap());
}
