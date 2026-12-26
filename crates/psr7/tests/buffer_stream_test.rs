//! Port of tests/BufferStreamTest.php.
//!
//! Upstream: guzzlehttp/psr7 tests/BufferStreamTest.php

use php2rs_compatibility_tools::value::{PhpArray, Value};
use php2rs_guzzle_psr7::buffer_stream::BufferStream;
use psr_http_message::StreamInterface;

use crate::support::assert_thrown;

fn buffer(hwm: i64) -> BufferStream {
    BufferStream::new(&Value::Int(hwm)).unwrap()
}

fn text(stream: &dyn StreamInterface) -> String {
    String::from_utf8_lossy(stream.to_php_string().unwrap().as_bytes()).into_owned()
}

#[test]
fn test_has_metadata() {
    let b = buffer(10);
    assert!(b.is_readable());
    assert!(b.is_writable());
    assert!(!b.is_seekable());
    assert_eq!(Value::Null, b.get_metadata(Some(b"foo")));
    assert_eq!(Value::Int(10), b.get_metadata(Some(b"hwm")));
    assert_eq!(Value::Array(PhpArray::new()), b.get_metadata(None));
}

#[test]
fn test_rejects_negative_high_water_mark() {
    assert_thrown(
        BufferStream::new(&Value::Int(-1)),
        "InvalidArgumentException",
        "High water mark must be a non-negative integer",
    );
}

#[test]
fn test_removes_read_data_from_buffer() {
    let b = BufferStream::with_default_hwm();
    assert_eq!(3, b.write(b"foo").unwrap());
    assert_eq!(Some(3), b.get_size().unwrap());
    assert!(!b.eof());
    assert_eq!(b"foo", b.read(10).unwrap().as_bytes());
    assert!(b.eof());
    assert_eq!(b"", b.read(10).unwrap().as_bytes());
}

#[test]
fn test_read_rejects_negative_length() {
    let b = BufferStream::with_default_hwm();
    assert_thrown(
        b.read(-1),
        "RuntimeException",
        "Length parameter cannot be negative",
    );
}

#[test]
fn test_can_cast_to_string_or_get_contents() {
    let b = BufferStream::with_default_hwm();
    b.write(b"foo").unwrap();
    b.write(b"baz").unwrap();
    assert_eq!(b"foo", b.read(3).unwrap().as_bytes());
    b.write(b"bar").unwrap();
    assert_eq!("bazbar", text(&b));
    assert_thrown(
        b.tell(),
        "RuntimeException",
        "Cannot determine the position of a BufferStream",
    );
}

#[test]
fn test_detach_clears_buffer() {
    let b = BufferStream::with_default_hwm();
    b.write(b"foo").unwrap();
    b.detach();
    assert!(b.eof());
    assert_eq!(3, b.write(b"abc").unwrap());
    assert_eq!(b"abc", b.read(10).unwrap().as_bytes());
}

#[test]
fn test_close_clears_buffer() {
    let b = BufferStream::with_default_hwm();
    b.write(b"foo").unwrap();
    b.close().unwrap();
    assert!(b.eof());
    assert_eq!(Some(0), b.get_size().unwrap());
    assert_eq!(3, b.write(b"abc").unwrap());
    assert_eq!(b"abc", b.read(10).unwrap().as_bytes());
}

#[test]
fn test_exceeding_highwater_mark_returns_false_but_still_buffers() {
    let b = buffer(5);
    assert_eq!(3, b.write(b"hi ").unwrap());
    assert_eq!(0, b.write(b"hello").unwrap());
    assert_eq!("hi hello", text(&b));
    assert_eq!(4, b.write(b"test").unwrap());
}

#[test]
fn test_write_returns_zero_when_buffer_reaches_high_water_mark() {
    let b = buffer(5);
    assert_eq!(0, b.write(b"hello").unwrap());
    assert_eq!("hello", text(&b));
}
