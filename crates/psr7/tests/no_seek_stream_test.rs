//! Port of tests/NoSeekStreamTest.php.
//!
//! The PHPUnit mock is an `FnStream` whose `seek` and `isSeekable` fail
//! the test when called.
//!
//! Upstream: guzzlehttp/psr7 tests/NoSeekStreamTest.php

use php2rs_compatibility_tools::value::{PhpArray, Value, stream};
use php2rs_guzzle_psr7::fn_stream::{FnMethods, FnStream};
use php2rs_guzzle_psr7::no_seek_stream::NoSeekStream;
use php2rs_guzzle_psr7::utils;
use psr_http_message::{Stream as PsrStream, StreamInterface, Whence};

use crate::support::assert_thrown;

fn stream_for(contents: &str) -> PsrStream {
    utils::stream_for(contents.into(), &PhpArray::new()).unwrap()
}

#[test]
fn test_cannot_seek() {
    let s = FnStream::new(
        FnMethods::new()
            .seek(|_, _| panic!("seek() must never be called"))
            .is_seekable(|| panic!("isSeekable() must never be called")),
    );
    let wrapped = NoSeekStream::new(s);
    assert!(!wrapped.is_seekable());
    assert_thrown(
        wrapped.seek(2, Whence::Set),
        "RuntimeException",
        "Cannot seek a NoSeekStream",
    );
}

#[test]
fn test_to_string_does_not_seek() {
    let s = stream_for("foo");
    s.seek(1, Whence::Set).unwrap();
    let wrapped = NoSeekStream::new(s);
    assert_eq!(b"oo", wrapped.to_php_string().unwrap().as_bytes());
    wrapped.close().unwrap();
}

#[test]
fn test_detach_delegates_to_decorated_stream() {
    let resource = stream::fopen(b"php://temp", b"r+").unwrap().unwrap();
    let wrapped = NoSeekStream::new(
        utils::stream_for(Value::Resource(resource.clone()).into(), &PhpArray::new()).unwrap(),
    );
    assert!(!wrapped.is_seekable());
    assert!(wrapped.detach().unwrap().same(&resource));
    assert!(wrapped.detach().is_none());
    stream::fclose(&resource).unwrap();
}

#[test]
fn test_read_rejects_negative_length() {
    let wrapped = NoSeekStream::new(stream_for("foo"));
    assert_thrown(
        wrapped.read(-1),
        "RuntimeException",
        "Length parameter cannot be negative",
    );
}
