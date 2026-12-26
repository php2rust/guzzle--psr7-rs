//! Port of tests/FnStreamTest.php.
//!
//! A PHP callable is a Rust closure; `unset($s)` drops the last handle.
//!
//! Upstream: guzzlehttp/psr7 tests/FnStreamTest.php

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use php2rs_compatibility_tools::value as php_value;
use php2rs_compatibility_tools::value::stream::{self, Resource};
use php2rs_compatibility_tools::value::{PhpArray, PhpString, Value};
use php2rs_guzzle_psr7::fn_stream::{FnMethods, FnStream};
use php2rs_guzzle_psr7::non_serializable_stream_trait::NonSerializableStreamTrait;
use php2rs_guzzle_psr7::{exception, utils};
use psr_http_message::{Stream as PsrStream, StreamInterface, Whence};

use crate::support::{assert_thrown, message, unserialize_in_an_object_with_a_destructor};

fn s(string: &PhpString) -> String {
    String::from_utf8_lossy(string.as_bytes()).into_owned()
}

fn stream_for(contents: &str) -> PsrStream {
    utils::stream_for(contents.into(), &PhpArray::new()).unwrap()
}

/// A close callable that counts its calls.
fn counting_close(called: &Arc<AtomicUsize>) -> FnMethods {
    let called = called.clone();
    FnMethods::new().close(move || {
        called.fetch_add(1, Ordering::SeqCst);
        Ok(())
    })
}

#[test]
fn test_throws_when_not_implemented() {
    assert_thrown(
        FnStream::new(FnMethods::new()).seek(1, Whence::Set),
        "BadMethodCallException",
        "seek() is not implemented in the FnStream",
    );
}

#[test]
fn test_proxies_to_function() {
    let s = FnStream::new(FnMethods::new().read(|len| {
        assert_eq!(3, len);
        Ok(PhpString::from("foo"))
    }));
    assert_eq!("foo", self::s(&s.read(3).unwrap()));
}

#[test]
fn test_read_rejects_negative_length_without_calling_callback() {
    let called = Arc::new(AtomicBool::new(false));
    let flag = called.clone();
    let s = FnStream::new(FnMethods::new().read(move |_| {
        flag.store(true, Ordering::SeqCst);
        Ok(PhpString::from("foo"))
    }));
    assert_thrown(
        s.read(-1),
        "RuntimeException",
        "Length parameter cannot be negative",
    );
    assert!(!called.load(Ordering::SeqCst));
}

#[test]
fn test_proxies_to_non_closure_callable() {
    // 'write' => 'strlen'
    let s =
        FnStream::new(FnMethods::new().write(|string| Ok(i64::try_from(string.len()).unwrap())));
    assert_eq!(3, s.write(b"foo").unwrap());
}

#[test]
fn test_decorates_with_non_closure_callable() {
    // [$source, 'read'] of an object whose read() repeats 'x'.
    let s = FnStream::decorate(
        &stream_for("foo"),
        FnMethods::new().read(|length| {
            Ok(PhpString::from(
                "x".repeat(usize::try_from(length).unwrap()),
            ))
        }),
    );
    assert_eq!("xxx", self::s(&s.read(3).unwrap()));
}

#[test]
fn test_can_close_on_destruct() {
    let called = Arc::new(AtomicUsize::new(0));
    let s = FnStream::new(counting_close(&called));
    drop(s);
    assert_eq!(1, called.load(Ordering::SeqCst));
}

#[test]
fn test_swallows_close_exception_on_destruct() {
    let called = Arc::new(AtomicUsize::new(0));
    let count = called.clone();
    let s = FnStream::new(FnMethods::new().close(move || {
        count.fetch_add(1, Ordering::SeqCst);
        Err(exception::runtime("close failed"))
    }));
    drop(s);
    assert_eq!(1, called.load(Ordering::SeqCst));
}

#[test]
fn test_can_close_using_callable() {
    let called = Arc::new(AtomicUsize::new(0));
    let s = FnStream::new(counting_close(&called));
    s.close().unwrap();
    assert_eq!(1, called.load(Ordering::SeqCst));
}

#[test]
fn test_explicit_close_and_destructor_only_close_once() {
    let called = Arc::new(AtomicUsize::new(0));
    let s = FnStream::new(counting_close(&called));
    s.close().unwrap();
    drop(s);
    assert_eq!(1, called.load(Ordering::SeqCst));
}

#[test]
fn test_close_is_idempotent() {
    let called = Arc::new(AtomicUsize::new(0));
    let s = FnStream::new(counting_close(&called));
    s.close().unwrap();
    s.close().unwrap();
    drop(s);
    assert_eq!(1, called.load(Ordering::SeqCst));
}

/// The names of the callables called, in order.
type Called = Arc<Mutex<Vec<&'static str>>>;

/// `createInstrumentedStream($called, $overrides)`: every slot records
/// its call; `overrides` (applied last) wins.
fn create_instrumented_stream(
    called: &Called,
    overrides: impl FnOnce(FnMethods) -> FnMethods,
) -> Arc<FnStream> {
    let log = |name: &'static str| {
        let called = called.clone();
        move || called.lock().unwrap().push(name)
    };
    let (to_string, close, detach, get_size, tell, eof, is_seekable, rewind) = (
        log("__toString"),
        log("close"),
        log("detach"),
        log("getSize"),
        log("tell"),
        log("eof"),
        log("isSeekable"),
        log("rewind"),
    );
    let (seek, is_writable, write, is_readable, read, get_contents, get_metadata) = (
        log("seek"),
        log("isWritable"),
        log("write"),
        log("isReadable"),
        log("read"),
        log("getContents"),
        log("getMetadata"),
    );
    let methods = FnMethods::new()
        .to_string(move || {
            to_string();
            Ok(PhpString::from("stream"))
        })
        .close(move || {
            close();
            Ok(())
        })
        .detach(move || {
            detach();
            Ok(None)
        })
        .get_size(move || {
            get_size();
            Ok(Some(3))
        })
        .tell(move || {
            tell();
            Ok(0)
        })
        .eof(move || {
            eof();
            Ok(false)
        })
        .is_seekable(move || {
            is_seekable();
            Ok(true)
        })
        .rewind(move || {
            rewind();
            Ok(())
        })
        .seek(move |_, _| {
            seek();
            Ok(())
        })
        .is_writable(move || {
            is_writable();
            Ok(true)
        })
        .write(move |string| {
            write();
            Ok(i64::try_from(string.len()).unwrap())
        })
        .is_readable(move || {
            is_readable();
            Ok(true)
        })
        .read(move |length| {
            read();
            Ok(PhpString::from(
                "x".repeat(usize::try_from(length).unwrap()),
            ))
        })
        .get_contents(move || {
            get_contents();
            Ok(PhpString::from("contents"))
        })
        .get_metadata(move |key| {
            get_metadata();
            Ok(if key.is_none() {
                let mut metadata = PhpArray::new();
                metadata.insert("foo", Value::from("bar"));
                Value::Array(metadata)
            } else {
                Value::from("bar")
            })
        });
    FnStream::new(overrides(methods))
}

/// `assertDetachedOperationThrows($operation)`.
#[track_caller]
fn assert_detached_operation_throws<T>(result: Result<T, php_value::Thrown>) {
    let Err(e) = result else {
        panic!("Expected stream to be detached");
    };
    assert!(exception::instance_of(&e, "RuntimeException"));
    assert_eq!("Stream is detached", message(&e));
}

/// `assertFnStreamIsDetached($stream)`.
fn assert_fn_stream_is_detached(stream: &FnStream) {
    assert_eq!(None, stream.get_size().unwrap());
    assert!(!stream.try_is_readable().unwrap());
    assert!(!stream.try_is_writable().unwrap());
    assert!(!stream.try_is_seekable().unwrap());
    assert_eq!(
        Value::Array(PhpArray::new()),
        stream.try_get_metadata(None).unwrap()
    );
    assert_eq!(Value::Null, stream.try_get_metadata(Some(b"foo")).unwrap());
    assert_detached_operation_throws(stream.to_php_string());
    assert_detached_operation_throws(stream.get_contents());
    assert_detached_operation_throws(stream.read(1));
    assert_detached_operation_throws(stream.read(-1));
    assert_detached_operation_throws(stream.write(b"foo"));
    assert_detached_operation_throws(stream.seek(0, Whence::Set));
    assert_detached_operation_throws(stream.rewind());
    assert_detached_operation_throws(stream.tell());
    assert_detached_operation_throws(stream.try_eof());
    assert!(stream.try_detach().unwrap().is_none());
    stream.close().unwrap();
}

#[test]
fn test_close_terminates_stream_and_prevents_further_delegation() {
    let called = Called::default();
    let s = create_instrumented_stream(&called, |m| m);
    s.close().unwrap();
    s.close().unwrap();
    assert_eq!(vec!["close"], *called.lock().unwrap());
    assert_fn_stream_is_detached(&s);
    assert_eq!(vec!["close"], *called.lock().unwrap());
}

#[test]
fn test_detach_after_close_does_not_require_detach_callback() {
    let s = FnStream::new(FnMethods::new().close(|| Ok(())));
    s.close().unwrap();
    assert!(s.try_detach().unwrap().is_none());
}

#[test]
fn test_close_failure_is_not_retried() {
    let called = Arc::new(AtomicUsize::new(0));
    let count = called.clone();
    let s = FnStream::new(FnMethods::new().close(move || {
        count.fetch_add(1, Ordering::SeqCst);
        Err(exception::runtime("close failed"))
    }));
    let e = s.close().unwrap_err();
    assert!(exception::instance_of(&e, "RuntimeException"));
    assert_eq!("close failed", message(&e));
    s.close().unwrap();
    assert_fn_stream_is_detached(&s);
    assert_eq!(1, called.load(Ordering::SeqCst));
    drop(s);
}

#[test]
fn test_close_still_throws_when_not_implemented() {
    assert_thrown(
        FnStream::new(FnMethods::new()).close(),
        "BadMethodCallException",
        "close() is not implemented in the FnStream",
    );
}

#[test]
fn test_detach_still_throws_when_not_implemented() {
    assert_thrown(
        FnStream::new(FnMethods::new()).try_detach(),
        "BadMethodCallException",
        "detach() is not implemented in the FnStream",
    );
}

fn temp_resource() -> Resource {
    stream::fopen(b"php://temp", b"r+").unwrap().unwrap()
}

#[test]
fn test_detach_terminates_stream_and_prevents_further_delegation() {
    let called = Called::default();
    let resource = temp_resource();
    let log = called.clone();
    let detached = resource.clone();
    let s = create_instrumented_stream(&called, move |m| {
        m.detach(move || {
            log.lock().unwrap().push("detach");
            Ok(Some(detached.clone()))
        })
    });
    assert!(s.try_detach().unwrap().unwrap().same(&resource));
    assert_eq!(vec!["detach"], *called.lock().unwrap());
    assert_fn_stream_is_detached(&s);
    assert_eq!(vec!["detach"], *called.lock().unwrap());
    drop(s);
    assert_eq!(vec!["detach"], *called.lock().unwrap());
    if resource.is_open() {
        stream::fclose(&resource).unwrap();
    }
}

#[test]
fn test_close_after_detach_does_not_require_close_callback() {
    let resource = temp_resource();
    let detached = resource.clone();
    let s = FnStream::new(FnMethods::new().detach(move || Ok(Some(detached.clone()))));
    assert!(s.try_detach().unwrap().unwrap().same(&resource));
    s.close().unwrap();
    drop(s);
    if resource.is_open() {
        stream::fclose(&resource).unwrap();
    }
}

#[test]
fn test_detach_failure_does_not_terminate_stream() {
    let called = Arc::new(AtomicUsize::new(0));
    let count = called.clone();
    let s = FnStream::new(
        FnMethods::new()
            .detach(move || {
                count.fetch_add(1, Ordering::SeqCst);
                Err(exception::runtime("detach failed"))
            })
            .read(|length| {
                Ok(PhpString::from(
                    "x".repeat(usize::try_from(length).unwrap()),
                ))
            }),
    );
    let e = s.try_detach().unwrap_err();
    assert!(exception::instance_of(&e, "RuntimeException"));
    assert_eq!("detach failed", message(&e));
    assert_eq!(1, called.load(Ordering::SeqCst));
    assert_eq!("xxx", self::s(&s.read(3).unwrap()));
}

#[test]
fn test_does_not_require_close() {
    let s = FnStream::new(FnMethods::new());
    drop(s);
}

#[test]
fn test_decorates_stream() {
    let a = stream_for("foo");
    let b = FnStream::decorate(&a, FnMethods::new());
    assert_eq!(Some(3), b.get_size().unwrap());
    assert!(b.is_writable());
    assert!(b.is_readable());
    assert!(b.is_seekable());
    assert_eq!("foo", s(&b.read(3).unwrap()));
    assert_eq!(3, b.tell().unwrap());
    assert_eq!(3, a.tell().unwrap());
    assert_eq!("", s(&a.read(1).unwrap()));
    assert!(b.eof());
    assert!(a.eof());
    b.seek(0, Whence::Set).unwrap();
    assert_eq!("foo", s(&b.to_php_string().unwrap()));
    b.seek(0, Whence::Set).unwrap();
    assert_eq!("foo", s(&b.get_contents().unwrap()));
    assert_eq!(a.get_metadata(None), b.get_metadata(None));
    b.seek(0, Whence::End).unwrap();
    b.write(b"bar").unwrap();
    assert_eq!("foobar", s(&b.to_php_string().unwrap()));
    let resource = b.try_detach().unwrap().unwrap();
    assert!(stream::is_resource(&Value::Resource(resource.clone())));
    b.close().unwrap();
    stream::fclose(&resource).unwrap();
}

#[test]
fn test_decorates_with_customizations() {
    let called = Arc::new(AtomicBool::new(false));
    let a = stream_for("foo");
    let (flag, inner) = (called.clone(), a.clone());
    let b = FnStream::decorate(
        &a,
        FnMethods::new().read(move |len| {
            flag.store(true, Ordering::SeqCst);
            inner.read(len)
        }),
    );
    assert_eq!("foo", s(&b.read(3).unwrap()));
    assert!(called.load(Ordering::SeqCst));
}

#[test]
fn test_do_not_allow_unserialization() {
    assert_thrown(
        FnStream::unserialize(&PhpArray::new()).map(|_| ()),
        "LogicException",
        "GuzzleHttp\\Psr7\\FnStream should never be unserialized",
    );
}

#[test]
fn test_that_converting_stream_to_string_will_throw_exception() {
    let a = FnStream::new(FnMethods::new().to_string(|| Err(exception::new("Exception", "foo"))));
    assert_thrown(a.to_php_string(), "Exception", "foo");
}

/// PHP destructs the outer object, whose stream was never set; here
/// `unserialize()` throws before that object exists.
#[test]
fn test_unserialization_cannot_invoke_to_string_callback_from_destructor() {
    let (result, destructed) = unserialize_in_an_object_with_a_destructor(
        FnStream::allow_class,
        FnStream::CLASS,
        "_fn___toString",
        &Value::from("mark"),
    );
    assert_thrown(
        result,
        "LogicException",
        "GuzzleHttp\\Psr7\\FnStream should never be unserialized",
    );
    assert_eq!(0, destructed);
}
