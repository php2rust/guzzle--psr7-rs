//! Port of tests/DroppingStreamTest.php.
//!
//! Upstream: guzzlehttp/psr7 tests/DroppingStreamTest.php

use std::sync::Arc;

use php2rs_guzzle_psr7::buffer_stream::BufferStream;
use php2rs_guzzle_psr7::dropping_stream::DroppingStream;
use psr_http_message::StreamInterface;

use crate::support::assert_thrown;

#[test]
fn test_rejects_negative_maximum_length() {
    assert_thrown(
        DroppingStream::new(Arc::new(BufferStream::with_default_hwm()), -1),
        "InvalidArgumentException",
        "Maximum length must be a non-negative integer",
    );
}

#[test]
fn test_begins_dropping_when_size_exceeded() {
    let stream = Arc::new(BufferStream::with_default_hwm());
    let drop = DroppingStream::new(stream.clone(), 5).unwrap();
    assert_eq!(3, drop.write(b"hel").unwrap());
    assert_eq!(2, drop.write(b"lo").unwrap());
    assert_eq!(Some(5), drop.get_size().unwrap());
    assert_eq!(b"hello", drop.read(5).unwrap().as_bytes());
    assert_eq!(Some(0), drop.get_size().unwrap());
    drop.write(b"12345678910").unwrap();
    assert_eq!(Some(5), stream.get_size().unwrap());
    assert_eq!(Some(5), drop.get_size().unwrap());
    assert_eq!(b"12345", drop.to_php_string().unwrap().as_bytes());
    assert_eq!(Some(0), drop.get_size().unwrap());
    drop.write(b"hello").unwrap();
    assert_eq!(0, drop.write(b"test").unwrap());
}

#[test]
fn test_read_rejects_negative_length() {
    let drop = DroppingStream::new(Arc::new(BufferStream::with_default_hwm()), 5).unwrap();
    assert_thrown(
        drop.read(-1),
        "RuntimeException",
        "Length parameter cannot be negative",
    );
}
