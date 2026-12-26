//! Port of tests/StreamDecoratorTraitTest.php.
//!
//! `Str` is a decorator taking every method of the trait; the mocked
//! `Str` is an `FnStream` whose `read` throws.
//!
//! Upstream: guzzlehttp/psr7 tests/StreamDecoratorTraitTest.php

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use php2rs_compatibility_tools::value::stream::{self, Resource};
use php2rs_compatibility_tools::value::{PhpArray, PhpString, Thrown, Value};
use php2rs_guzzle_psr7::fn_stream::{FnMethods, FnStream};
use php2rs_guzzle_psr7::stream_decorator_trait::StreamDecoratorTrait;
use php2rs_guzzle_psr7::{exception, utils};
use psr_http_message::{Stream as PsrStream, StreamInterface, Whence};

use crate::support::assert_thrown;

/// `class Str implements StreamInterface { use StreamDecoratorTrait; }`.
struct Str {
    stream: PsrStream,
}

impl StreamDecoratorTrait for Str {
    fn stream(&self) -> Result<PsrStream, Thrown> {
        Ok(self.stream.clone())
    }
}

impl StreamInterface for Str {
    fn to_php_string(&self) -> Result<PhpString, Thrown> {
        self.decorated_to_string()
    }

    fn close(&self) -> Result<(), Thrown> {
        self.decorated_close()
    }

    fn detach(&self) -> Option<Resource> {
        self.decorated_detach()
    }

    fn get_size(&self) -> Result<Option<i64>, Thrown> {
        self.decorated_get_size()
    }

    fn tell(&self) -> Result<i64, Thrown> {
        self.decorated_tell()
    }

    fn eof(&self) -> bool {
        self.decorated_eof()
    }

    fn is_seekable(&self) -> bool {
        self.decorated_is_seekable()
    }

    fn seek(&self, offset: i64, whence: Whence) -> Result<(), Thrown> {
        self.decorated_seek(offset, whence)
    }

    fn is_writable(&self) -> bool {
        self.decorated_is_writable()
    }

    fn write(&self, string: &[u8]) -> Result<i64, Thrown> {
        self.decorated_write(string)
    }

    fn is_readable(&self) -> bool {
        self.decorated_is_readable()
    }

    fn read(&self, length: i64) -> Result<PhpString, Thrown> {
        self.decorated_read(length)
    }

    fn get_contents(&self) -> Result<PhpString, Thrown> {
        self.decorated_get_contents()
    }

    fn get_metadata(&self, key: Option<&[u8]>) -> Value {
        self.decorated_get_metadata(key)
    }
}

/// `class BadStream { use StreamDecoratorTrait; }`: no stream, no
/// `createStream()`.
struct BadStream;

impl StreamDecoratorTrait for BadStream {
    fn stream(&self) -> Result<PsrStream, Thrown> {
        self.create_stream()
    }
}

/// `setUp()`: `a` over the resource `c` holding `'foo'`, `b` a `Str` of
/// `a`.
struct Fixture {
    a: PsrStream,
    b: Str,
    c: Resource,
}

fn set_up() -> Fixture {
    let c = stream::fopen(b"php://temp", b"r+").unwrap().unwrap();
    stream::fwrite(&c, b"foo").unwrap();
    stream::fseek(&c, 0, 0).unwrap();
    let a = utils::stream_for(c.clone().into(), &PhpArray::new()).unwrap();
    let b = Str { stream: a.clone() };
    Fixture { a, b, c }
}

#[test]
fn test_throws_exceptions_when_casting_to_string() {
    let reads = Arc::new(AtomicUsize::new(0));
    let count = reads.clone();
    // A mocked Str: the methods not configured give null or false.
    let s = FnStream::new(
        FnMethods::new()
            .read(move |_| {
                count.fetch_add(1, Ordering::SeqCst);
                Err(exception::runtime("foo"))
            })
            .is_seekable(|| Ok(false))
            .eof(|| Ok(false)),
    );

    assert_thrown(
        Str { stream: s }.decorated_to_string(),
        "RuntimeException",
        "foo",
    );
    assert_eq!(1, reads.load(Ordering::SeqCst));
}

#[test]
fn test_to_string() {
    let f = set_up();
    assert_eq!(b"foo", f.b.to_php_string().unwrap().as_bytes());
}

#[test]
fn test_has_size() {
    let f = set_up();
    assert_eq!(Some(3), f.b.get_size().unwrap());
}

#[test]
fn test_reads() {
    let f = set_up();
    assert_eq!(b"foo", f.b.read(10).unwrap().as_bytes());
}

#[test]
fn test_check_methods() {
    let f = set_up();
    assert_eq!(f.a.is_readable(), f.b.is_readable());
    assert_eq!(f.a.is_writable(), f.b.is_writable());
    assert_eq!(f.a.is_seekable(), f.b.is_seekable());
}

#[test]
fn test_seeks_and_tells() {
    let f = set_up();
    f.b.seek(1, Whence::Set).unwrap();
    assert_eq!(1, f.a.tell().unwrap());
    assert_eq!(1, f.b.tell().unwrap());
    f.b.seek(0, Whence::Set).unwrap();
    assert_eq!(0, f.a.tell().unwrap());
    assert_eq!(0, f.b.tell().unwrap());
    f.b.seek(0, Whence::End).unwrap();
    assert_eq!(3, f.a.tell().unwrap());
    assert_eq!(3, f.b.tell().unwrap());
}

#[test]
fn test_gets_contents() {
    let f = set_up();
    assert_eq!(b"foo", f.b.get_contents().unwrap().as_bytes());
    assert_eq!(b"", f.b.get_contents().unwrap().as_bytes());
    f.b.seek(1, Whence::Set).unwrap();
    assert_eq!(b"oo", f.b.get_contents().unwrap().as_bytes());
}

#[test]
fn test_closes() {
    let f = set_up();
    f.b.close().unwrap();
    assert!(!stream::is_resource(&Value::Resource(f.c)));
}

#[test]
fn test_detaches() {
    let f = set_up();
    f.b.detach();
    assert!(!f.b.is_readable());
}

#[test]
fn test_wraps_metadata() {
    let f = set_up();
    assert_eq!(f.b.get_metadata(None), f.a.get_metadata(None));
    assert_eq!(
        f.b.get_metadata(Some(b"uri")),
        f.a.get_metadata(Some(b"uri"))
    );
}

#[test]
fn test_wraps_writes() {
    let f = set_up();
    f.b.seek(0, Whence::End).unwrap();
    f.b.write(b"foo").unwrap();
    assert_eq!(b"foofoo", f.a.to_php_string().unwrap().as_bytes());
}

#[test]
fn test_throws_with_invalid_getter() {
    let f = set_up();
    assert_thrown(f.b.get(b"foo").map(|_| ()), "UnexpectedValueException", "");
}

#[test]
fn test_throws_when_getter_not_implemented() {
    let s = BadStream;
    assert_thrown(s.get(b"stream").map(|_| ()), "BadMethodCallException", "");
}
