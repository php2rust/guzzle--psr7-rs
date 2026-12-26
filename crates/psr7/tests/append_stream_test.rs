//! Port of tests/AppendStreamTest.php.
//!
//! PHPUnit mocks are `FnStream`s with the mocked methods; `expects(once)`
//! counts the calls.
//!
//! Upstream: guzzlehttp/psr7 tests/AppendStreamTest.php

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use php2rs_compatibility_tools::value as php_value;
use php2rs_compatibility_tools::value::{PhpArray, PhpString, Value, stream};
use php2rs_guzzle_psr7::append_stream::AppendStream;
use php2rs_guzzle_psr7::exception::{self, TIMEOUT_EXCEPTION};
use php2rs_guzzle_psr7::fn_stream::{FnMethods, FnStream};
use php2rs_guzzle_psr7::utils;
use psr_http_message::{Stream as PsrStream, StreamInterface, Whence};

use crate::support::{assert_thrown, message};

fn stream_for(contents: &str) -> PsrStream {
    utils::stream_for(contents.into(), &PhpArray::new()).unwrap()
}

fn empty() -> Arc<AppendStream> {
    AppendStream::new([]).unwrap()
}

/// `->expects(self::once())->method(...)->willReturn($value)`.
fn once<T: Clone + Send + Sync + 'static>(
    value: T,
) -> (
    Arc<AtomicUsize>,
    impl Fn() -> Result<T, php_value::Thrown> + Send + Sync,
) {
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    (calls, move || {
        count.fetch_add(1, Ordering::SeqCst);
        Ok(value.clone())
    })
}

#[test]
fn test_validates_streams_are_readable() {
    let a = empty();
    let (calls, is_readable) = once(false);
    let s = FnStream::new(FnMethods::new().is_readable(is_readable));
    assert_thrown(
        a.add_stream(s),
        "InvalidArgumentException",
        "Each stream must be readable",
    );
    assert_eq!(1, calls.load(Ordering::SeqCst));
}

#[test]
fn test_validates_seek_type() {
    let a = empty();
    assert_thrown(
        a.seek(100, Whence::Cur),
        "RuntimeException",
        "The AppendStream can only seek with SEEK_SET",
    );
}

#[test]
fn test_validates_seek_offset() {
    let a = AppendStream::new([stream_for("foo")]).unwrap();
    assert_eq!(b"f", a.read(1).unwrap().as_bytes());

    let e = a.seek(-1, Whence::Set).unwrap_err();
    assert!(exception::instance_of(&e, "RuntimeException"));
    assert_eq!(
        "The AppendStream cannot seek to a negative offset",
        message(&e)
    );

    assert_eq!(1, a.tell().unwrap());
    assert_eq!(b"oo", a.read(2).unwrap().as_bytes());
}

#[test]
fn test_tries_to_rewind_on_seek() {
    let a = empty();
    let (readable_calls, is_readable) = once(true);
    let (seekable_calls, is_seekable) = once(true);
    let rewinds = Arc::new(AtomicUsize::new(0));
    let count = rewinds.clone();
    let s = FnStream::new(
        FnMethods::new()
            .is_readable(is_readable)
            .is_seekable(is_seekable)
            .rewind(move || {
                count.fetch_add(1, Ordering::SeqCst);
                Err(exception::runtime(""))
            }),
    );
    a.add_stream(s).unwrap();
    assert_thrown(
        a.seek(10, Whence::Set),
        "RuntimeException",
        "Unable to seek stream 0 of the AppendStream",
    );
    assert_eq!(1, readable_calls.load(Ordering::SeqCst));
    assert_eq!(1, seekable_calls.load(Ordering::SeqCst));
    assert_eq!(1, rewinds.load(Ordering::SeqCst));
}

fn foo_bar_baz() -> Arc<AppendStream> {
    AppendStream::new([stream_for("foo"), stream_for("bar"), stream_for("baz")]).unwrap()
}

#[test]
fn test_seeks_to_position_by_reading() {
    let a = foo_bar_baz();

    a.seek(3, Whence::Set).unwrap();
    assert_eq!(3, a.tell().unwrap());
    assert_eq!(b"bar", a.read(3).unwrap().as_bytes());

    a.seek(6, Whence::Set).unwrap();
    assert_eq!(6, a.tell().unwrap());
    assert_eq!(b"baz", a.read(3).unwrap().as_bytes());
}

/// The state of an `AppendStream` with no streams left.
fn assert_emptied(a: &AppendStream) {
    assert_eq!(Some(0), a.get_size().unwrap());
    assert!(a.eof());
    assert!(a.is_readable());
    assert_eq!(b"", a.to_php_string().unwrap().as_bytes());
    assert!(a.is_seekable());
    assert!(!a.is_writable());
}

#[test]
fn test_detach_without_streams() {
    let s = empty();
    s.detach();
    assert_emptied(&s);
}

#[test]
fn test_detaches_each_stream() {
    let handle = stream::fopen(b"php://temp", b"r").unwrap().unwrap();

    let s1 = utils::stream_for(handle.clone().into(), &PhpArray::new()).unwrap();
    let s2 = stream_for("bar");
    let a = AppendStream::new([s1.clone(), s2]).unwrap();

    a.detach();
    assert_emptied(&a);

    assert!(s1.detach().is_none());
    assert!(
        stream::is_resource(&Value::Resource(handle.clone())),
        "resource is not closed when detaching"
    );
    stream::fclose(&handle).unwrap();
}

#[test]
fn test_closes_each_stream() {
    let handle = stream::fopen(b"php://temp", b"r").unwrap().unwrap();

    let s1 = utils::stream_for(handle.clone().into(), &PhpArray::new()).unwrap();
    let s2 = stream_for("bar");
    let a = AppendStream::new([s1, s2]).unwrap();

    a.close().unwrap();
    assert_emptied(&a);

    assert!(!stream::is_resource(&Value::Resource(handle)));
}

#[test]
fn test_is_not_writable() {
    let a = AppendStream::new([stream_for("foo")]).unwrap();
    assert!(!a.is_writable());
    assert!(a.is_seekable());
    assert!(a.is_readable());
    assert_thrown(
        a.write(b"foo"),
        "RuntimeException",
        "Cannot write to an AppendStream",
    );
}

#[test]
fn test_does_not_need_streams() {
    let a = empty();
    assert_eq!(b"", a.to_php_string().unwrap().as_bytes());
}

#[test]
fn test_read_without_streams_returns_empty_string() {
    let stream = empty();
    assert_eq!(b"", stream.read(1).unwrap().as_bytes());
    assert_eq!(0, stream.tell().unwrap());
    assert!(stream.eof());
}

#[test]
fn test_read_rejects_negative_length() {
    assert_thrown(
        empty().read(-1),
        "RuntimeException",
        "Length parameter cannot be negative",
    );
}

#[test]
fn test_read_after_close_returns_empty_string() {
    let stream = AppendStream::new([stream_for("foo")]).unwrap();
    stream.close().unwrap();
    assert_eq!(b"", stream.read(1).unwrap().as_bytes());
    assert!(stream.eof());
}

#[test]
fn test_read_after_detach_returns_empty_string() {
    let stream = AppendStream::new([stream_for("foo")]).unwrap();
    stream.detach();
    assert_eq!(b"", stream.read(1).unwrap().as_bytes());
    assert!(stream.eof());
}

#[test]
fn test_can_read_from_multiple_streams() {
    let a = foo_bar_baz();
    assert!(!a.eof());
    assert_eq!(0, a.tell().unwrap());
    assert_eq!(b"foo", a.read(3).unwrap().as_bytes());
    assert_eq!(b"bar", a.read(3).unwrap().as_bytes());
    assert_eq!(b"baz", a.read(3).unwrap().as_bytes());
    assert_eq!(b"", a.read(1).unwrap().as_bytes());
    assert!(a.eof());
    assert_eq!(9, a.tell().unwrap());
    assert_eq!(b"foobarbaz", a.to_php_string().unwrap().as_bytes());
}

/// The non-seekable stream of the timeout tests: `read` fails or gives
/// `''`; `getMetadata` reports a time-out or fails.
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "the mock variants of the tests"
)]
fn timing_out(read_fails: bool, timed_out: bool) -> PsrStream {
    let methods = FnMethods::new()
        .is_readable(|| Ok(true))
        .is_seekable(|| Ok(false))
        .eof(|| Ok(false))
        .read(move |_| {
            if read_fails {
                Err(exception::runtime("read failed"))
            } else {
                Ok(PhpString::default())
            }
        });
    FnStream::new(if timed_out {
        methods.get_metadata(|key| {
            Ok(if key == Some(b"timed_out".as_slice()) {
                Value::Bool(true)
            } else {
                Value::Null
            })
        })
    } else {
        methods.get_metadata(|_| Err(exception::runtime("metadata failed")))
    })
}

#[test]
fn test_read_throws_when_current_stream_times_out() {
    let a = AppendStream::new([timing_out(false, true)]).unwrap();
    assert_thrown(
        a.read(1),
        TIMEOUT_EXCEPTION,
        "Unable to read from stream: timed out",
    );
}

#[test]
fn test_read_advances_past_current_stream_when_metadata_probe_fails() {
    let a = AppendStream::new([timing_out(false, false), stream_for("foo")]).unwrap();
    assert_eq!(b"foo", a.read(3).unwrap().as_bytes());
}

#[test]
fn test_read_preserves_current_stream_exception_when_metadata_probe_fails() {
    let a = AppendStream::new([timing_out(true, false)]).unwrap();
    assert_thrown(a.read(1), "RuntimeException", "read failed");
}

#[test]
fn test_read_throws_timeout_when_current_stream_exception_times_out() {
    let a = AppendStream::new([timing_out(true, true)]).unwrap();
    let e = a.read(1).unwrap_err();
    assert!(exception::instance_of(&e, TIMEOUT_EXCEPTION));
    assert_eq!("Unable to read from stream: timed out", message(&e));
    let previous = e.previous.as_deref().unwrap();
    assert!(exception::instance_of(previous, "RuntimeException"));
    assert_eq!("read failed", message(previous));
}

#[test]
fn test_read_returns_bytes_read_before_current_stream_times_out() {
    let reads = Arc::new(Mutex::new(VecDeque::from(["foo", "", "", "bar"])));
    let timed_out = Arc::new(AtomicBool::new(false));
    let (eof_reads, read_timed_out, metadata_timed_out) =
        (reads.clone(), timed_out.clone(), timed_out);
    let stream: PsrStream = FnStream::new(
        FnMethods::new()
            .is_readable(|| Ok(true))
            .is_seekable(|| Ok(false))
            .eof(move || Ok(eof_reads.lock().unwrap().is_empty()))
            .read(move |_| {
                let data = reads.lock().unwrap().pop_front().unwrap_or_default();
                read_timed_out.store(data.is_empty(), Ordering::SeqCst);
                Ok(PhpString::from(data))
            })
            .get_metadata(move |key| {
                Ok(if key == Some(b"timed_out".as_slice()) {
                    Value::Bool(metadata_timed_out.load(Ordering::SeqCst))
                } else {
                    Value::Null
                })
            }),
    );
    let a = AppendStream::new([stream, stream_for("baz")]).unwrap();

    assert_eq!(b"foo", a.read(9).unwrap().as_bytes());
    assert_eq!(3, a.tell().unwrap());

    let e = a.read(9).unwrap_err();
    assert!(exception::instance_of(&e, TIMEOUT_EXCEPTION));
    assert_eq!("Unable to read from stream: timed out", message(&e));

    assert_eq!(b"barbaz", a.read(9).unwrap().as_bytes());
    assert_eq!(9, a.tell().unwrap());
    assert!(a.eof());
}

#[test]
fn test_can_determine_size_from_multiple_streams() {
    let a = AppendStream::new([stream_for("foo"), stream_for("bar")]).unwrap();
    assert_eq!(Some(6), a.get_size().unwrap());

    let (seekable_calls, is_seekable) = once(false);
    let (readable_calls, is_readable) = once(true);
    let s = FnStream::new(
        FnMethods::new()
            .is_seekable(is_seekable)
            .is_readable(is_readable)
            .get_size(|| Ok(None)),
    );
    a.add_stream(s).unwrap();
    assert_eq!(None, a.get_size().unwrap());
    assert_eq!(1, seekable_calls.load(Ordering::SeqCst));
    assert_eq!(1, readable_calls.load(Ordering::SeqCst));
}

#[test]
fn test_get_size_throws_when_combined_size_overflows() {
    let mock = |size: i64| -> PsrStream {
        FnStream::new(
            FnMethods::new()
                .is_readable(|| Ok(true))
                .is_seekable(|| Ok(true))
                .get_size(move || Ok(Some(size))),
        )
    };
    let stream = AppendStream::new([mock(i64::MAX), mock(1)]).unwrap();
    assert_thrown(
        stream.get_size(),
        "OverflowException",
        "Stream byte count exceeds the maximum integer size supported on this platform",
    );
}

#[test]
fn test_throws_exceptions_when_casting_to_string() {
    let (seekable_calls, is_seekable) = once(true);
    let (readable_calls, is_readable) = once(true);
    let reads = Arc::new(AtomicUsize::new(0));
    let count = reads.clone();
    let s: PsrStream = FnStream::new(
        FnMethods::new()
            .is_seekable(is_seekable)
            .is_readable(is_readable)
            .read(move |_| {
                count.fetch_add(1, Ordering::SeqCst);
                Err(exception::runtime("foo"))
            })
            .eof(|| Ok(false))
            .rewind(|| Ok(())),
    );
    let a = AppendStream::new([s]).unwrap();
    assert!(!a.eof());

    assert_thrown(a.to_php_string(), "RuntimeException", "foo");
    assert_eq!(1, seekable_calls.load(Ordering::SeqCst));
    assert_eq!(1, readable_calls.load(Ordering::SeqCst));
    assert_eq!(1, reads.load(Ordering::SeqCst));
}

#[test]
fn test_returns_empty_metadata() {
    let s = empty();
    assert_eq!(Value::Array(PhpArray::new()), s.get_metadata(None));
    assert_eq!(Value::Null, s.get_metadata(Some(b"foo")));
}
