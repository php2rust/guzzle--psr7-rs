//! Port of tests/CachingStreamTest.php.
//!
//! PHPUnit mocks are `FnStream`s: a mocked method not configured gives
//! its type's default, as the mock does. `fstat($resource)['size']` is the
//! size a `Stream` over the resource finds.
//!
//! Not ported: `testEnsuresValidWhence` (`Whence` has no invalid value).
//!
//! Upstream: guzzlehttp/psr7 tests/CachingStreamTest.php

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use php2rs_compatibility_tools::value::stream::{self, Resource};
use php2rs_compatibility_tools::value::{PhpArray, PhpString, Value};
use php2rs_guzzle_psr7::caching_stream::CachingStream;
use php2rs_guzzle_psr7::exception::{self, TIMEOUT_EXCEPTION};
use php2rs_guzzle_psr7::fn_stream::{FnMethods, FnStream};
use php2rs_guzzle_psr7::pump_stream::PumpStream;
use php2rs_guzzle_psr7::stream::Stream;
use php2rs_guzzle_psr7::utils;
use psr_http_message::{Stream as PsrStream, StreamInterface, Whence};

use crate::support::{assert_thrown, message};

fn stream_for(contents: &str) -> PsrStream {
    utils::stream_for(contents.into(), &PhpArray::new()).unwrap()
}

/// `setUp()` and `tearDown()`: a `CachingStream` of `'testing'`.
struct Fixture {
    body: Arc<CachingStream>,
    decorated: PsrStream,
}

impl Fixture {
    fn new() -> Self {
        let decorated = stream_for("testing");
        let body = CachingStream::new(decorated.clone(), None).unwrap();
        Self { body, decorated }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.decorated.close();
        let _ = self.body.close();
    }
}

/// `stream_get_contents($resource)`.
fn contents(resource: &Resource) -> Vec<u8> {
    stream::stream_get_contents(resource, None, -1)
        .unwrap()
        .unwrap()
        .as_bytes()
        .to_vec()
}

/// A counter of calls, for `expects(self::once())`.
fn counter() -> Arc<AtomicUsize> {
    Arc::new(AtomicUsize::new(0))
}

/// A mocked `close()` counting its calls.
fn counting_close(methods: FnMethods, count: &Arc<AtomicUsize>) -> FnMethods {
    let count = count.clone();
    methods.close(move || {
        count.fetch_add(1, Ordering::SeqCst);
        Ok(())
    })
}

/// A mock whose `close()` counts its calls and throws.
fn failing_close(message: &'static str, count: &Arc<AtomicUsize>) -> PsrStream {
    let count = count.clone();
    FnStream::new(FnMethods::new().close(move || {
        count.fetch_add(1, Ordering::SeqCst);
        Err(exception::runtime(message))
    }))
}

#[test]
fn test_uses_remote_size_if_available() {
    let caching = CachingStream::new(stream_for("test"), None).unwrap();
    assert_eq!(Some(4), caching.get_size().unwrap());
}

#[test]
fn test_uses_remote_size_if_not_available() {
    let body = PumpStream::new(
        Box::new(|_| Ok(Some(PhpString::from("a")))),
        &PhpArray::new(),
    )
    .unwrap();
    let caching = CachingStream::new(body, None).unwrap();
    assert_eq!(None, caching.get_size().unwrap());
}

#[test]
fn test_reads_until_cached_to_byte() {
    let f = Fixture::new();
    f.body.seek(5, Whence::Set).unwrap();
    assert_eq!(b"n", f.body.read(1).unwrap().as_bytes());
    f.body.seek(0, Whence::Set).unwrap();
    assert_eq!(b"t", f.body.read(1).unwrap().as_bytes());
}

fn alphabet() -> PsrStream {
    stream_for("abcdefghijklmnopqrstuvwxyz")
}

#[test]
fn test_can_seek_near_end_with_seek_end() {
    let base_stream = alphabet();
    let cached = CachingStream::new(base_stream.clone(), None).unwrap();
    cached.seek(-1, Whence::End).unwrap();
    assert_eq!(25, base_stream.tell().unwrap());
    assert_eq!(b"z", cached.read(1).unwrap().as_bytes());
    assert_eq!(Some(26), cached.get_size().unwrap());
}

#[test]
fn test_can_seek_to_end_with_seek_end() {
    let base_stream = alphabet();
    let cached = CachingStream::new(base_stream.clone(), None).unwrap();
    cached.seek(0, Whence::End).unwrap();
    assert_eq!(26, base_stream.tell().unwrap());
    assert_eq!(b"", cached.read(1).unwrap().as_bytes());
    assert_eq!(Some(26), cached.get_size().unwrap());
}

/// `'testing'` decorated with a `getSize` giving `null`.
fn unknown_size_testing() -> PsrStream {
    FnStream::decorate(
        &stream_for("testing"),
        FnMethods::new().get_size(|| Ok(None)),
    )
}

#[test]
fn test_can_use_seek_end_with_unknown_size() {
    let cached = CachingStream::new(unknown_size_testing(), None).unwrap();
    cached.seek(-1, Whence::End).unwrap();
    assert_eq!(b"g", cached.read(1).unwrap().as_bytes());
}

#[test]
fn test_rewind() {
    let d = CachingStream::new(stream_for("foo"), None).unwrap();
    assert_eq!(b"foo", d.read(3).unwrap().as_bytes());
    d.rewind().unwrap();
    assert_eq!(b"foo", d.read(3).unwrap().as_bytes());
}

#[test]
fn test_can_seek_to_read_bytes() {
    let f = Fixture::new();
    assert_eq!(b"te", f.body.read(2).unwrap().as_bytes());
    f.body.seek(0, Whence::Set).unwrap();
    assert_eq!(b"test", f.body.read(4).unwrap().as_bytes());
    assert_eq!(4, f.body.tell().unwrap());
    f.body.seek(2, Whence::Set).unwrap();
    assert_eq!(2, f.body.tell().unwrap());
    f.body.seek(2, Whence::Cur).unwrap();
    assert_eq!(4, f.body.tell().unwrap());
    assert_eq!(b"ing", f.body.read(3).unwrap().as_bytes());
}

#[test]
fn test_can_seek_to_read_bytes_with_partial_body_returned() {
    let handle = stream::fopen(b"php://temp", b"r+").unwrap().unwrap();
    stream::fwrite(&handle, b"testing").unwrap();
    stream::fseek(&handle, 0, 0).unwrap();

    // A Stream whose read() is mocked: expects(self::exactly(2)).
    let reads = counter();
    let (count, read_handle) = (reads.clone(), handle.clone());
    let real = Stream::new(&Value::Resource(handle), &PhpArray::new()).unwrap();
    let decorated = FnStream::decorate(
        &real,
        FnMethods::new().read(move |_| {
            count.fetch_add(1, Ordering::SeqCst);
            Ok(stream::fread(&read_handle, 2).unwrap().unwrap_or_default())
        }),
    );
    let body = CachingStream::new(decorated.clone(), None).unwrap();

    assert_eq!(0, body.tell().unwrap());
    body.seek(4, Whence::Set).unwrap();
    assert_eq!(4, body.tell().unwrap());

    body.seek(0, Whence::Set).unwrap();
    assert_eq!(b"test", body.read(4).unwrap().as_bytes());
    assert_eq!(2, reads.load(Ordering::SeqCst));
    decorated.close().unwrap();
    body.close().unwrap();
}

#[test]
fn test_read_rejects_negative_length() {
    let f = Fixture::new();
    assert_thrown(
        f.body.read(-1),
        "RuntimeException",
        "Length parameter cannot be negative",
    );
}

/// The remote of the timeout tests: `read` and `getMetadata` as given,
/// `eof` false.
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "the mock variants of the tests"
)]
fn remote(read_fails: bool, timed_out: bool) -> PsrStream {
    let methods = FnMethods::new()
        .read(move |_| {
            if read_fails {
                Err(exception::runtime("read failed"))
            } else {
                Ok(PhpString::default())
            }
        })
        .eof(|| Ok(false));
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
fn test_read_throws_when_remote_stream_times_out() {
    let stream = CachingStream::new(remote(false, true), None).unwrap();
    assert_thrown(
        stream.read(1),
        TIMEOUT_EXCEPTION,
        "Unable to read from stream: timed out",
    );
}

#[test]
fn test_read_ignores_remote_metadata_probe_failure() {
    let stream = CachingStream::new(remote(false, false), None).unwrap();
    assert_eq!(b"", stream.read(1).unwrap().as_bytes());
}

#[test]
fn test_read_preserves_remote_exception_when_metadata_probe_fails() {
    let stream = CachingStream::new(remote(true, false), None).unwrap();
    assert_thrown(stream.read(1), "RuntimeException", "read failed");
}

#[test]
fn test_read_throws_timeout_when_remote_exception_times_out() {
    let stream = CachingStream::new(remote(true, true), None).unwrap();
    let e = stream.read(1).unwrap_err();
    assert!(exception::instance_of(&e, TIMEOUT_EXCEPTION));
    assert_eq!("Unable to read from stream: timed out", message(&e));
    let previous = e.previous.as_deref().unwrap();
    assert!(exception::instance_of(previous, "RuntimeException"));
    assert_eq!("read failed", message(previous));
}

#[test]
fn test_read_returns_cached_bytes_read_before_remote_stream_times_out() {
    let reads = Arc::new(Mutex::new(VecDeque::from(["abc", "", "", "def"])));
    let timed_out = Arc::new(AtomicBool::new(false));
    let (left, set_timed_out) = (reads.clone(), timed_out.clone());
    let remote = FnStream::new(
        FnMethods::new()
            .read(move |_| {
                let data = reads.lock().unwrap().pop_front().unwrap();
                set_timed_out.store(data.is_empty(), Ordering::SeqCst);
                Ok(PhpString::from(data))
            })
            .get_metadata(move |key| {
                Ok(if key == Some(b"timed_out".as_slice()) {
                    Value::Bool(timed_out.load(Ordering::SeqCst))
                } else {
                    Value::Null
                })
            })
            .eof(move || Ok(left.lock().unwrap().is_empty())),
    );
    let stream = CachingStream::new(remote, None).unwrap();

    assert_eq!(b"abc", stream.read(3).unwrap().as_bytes());
    stream.seek(1, Whence::Set).unwrap();

    assert_eq!(b"bc", stream.read(5).unwrap().as_bytes());
    assert_eq!(3, stream.tell().unwrap());

    assert_thrown(
        stream.read(5),
        TIMEOUT_EXCEPTION,
        "Unable to read from stream: timed out",
    );

    assert_eq!(b"def", stream.read(5).unwrap().as_bytes());
    assert_eq!(6, stream.tell().unwrap());
    assert!(stream.eof());
}

#[test]
fn test_read_throws_when_cache_target_does_not_persist_entire_write() {
    let lossy_cache: PsrStream = FnStream::decorate(
        &stream_for(""),
        FnMethods::new().write(|string| Ok(i64::try_from(string.len()).unwrap().max(1) - 1)),
    );
    let stream = CachingStream::new(stream_for("ABCDEFGHIJ"), Some(lossy_cache)).unwrap();
    assert_thrown(
        stream.read(10),
        "RuntimeException",
        "Unable to cache the entire read from the remote stream",
    );
}

#[test]
fn test_read_continues_when_remote_read_only_satisfies_skipped_bytes() {
    let chunks = Arc::new(Mutex::new(VecDeque::from(["a", "b", "cd", "ef"])));
    let left = chunks.clone();
    let remote = FnStream::new(
        FnMethods::new()
            .read(move |_| {
                Ok(PhpString::from(
                    chunks.lock().unwrap().pop_front().unwrap_or(""),
                ))
            })
            .eof(move || Ok(left.lock().unwrap().is_empty()))
            .tell(|| Ok(0))
            .close(|| Ok(())),
    );
    let stream = CachingStream::new(remote, None).unwrap();

    assert_eq!(3, stream.write(b"XYZ").unwrap());
    assert_eq!(b"d", stream.read(3).unwrap().as_bytes());
    assert_eq!(b"ef", stream.get_contents().unwrap().as_bytes());
    stream.seek(0, Whence::Set).unwrap();
    assert_eq!(b"XYZdef", stream.read(6).unwrap().as_bytes());
    stream.close().unwrap();
}

#[test]
fn test_seek_stops_when_remote_read_makes_no_progress() {
    let reads = counter();
    let count = reads.clone();
    let remote = FnStream::new(
        FnMethods::new()
            .read(move |_| {
                count.fetch_add(1, Ordering::SeqCst);
                Ok(PhpString::default())
            })
            .eof(|| Ok(false))
            .get_size(|| Ok(Some(10)))
            .close(|| Ok(())),
    );
    let stream = CachingStream::new(remote, None).unwrap();

    stream.seek(1, Whence::Set).unwrap();

    assert_eq!(1, reads.load(Ordering::SeqCst));
    assert_eq!(0, stream.tell().unwrap());
    stream.close().unwrap();
}

#[test]
fn test_seek_stops_when_remote_stalls_after_skipped_bytes() {
    let chunks = Mutex::new(VecDeque::from(["ab", "", "cd"]));
    let remote = FnStream::new(
        FnMethods::new()
            .read(move |_| {
                Ok(PhpString::from(
                    chunks.lock().unwrap().pop_front().unwrap_or(""),
                ))
            })
            .eof(|| Ok(false))
            .get_size(|| Ok(Some(4)))
            .tell(|| Ok(0))
            .close(|| Ok(())),
    );
    let stream = CachingStream::new(remote, None).unwrap();

    assert_eq!(2, stream.write(b"XX").unwrap());
    stream.seek(4, Whence::Set).unwrap();
    assert_eq!(2, stream.tell().unwrap());

    stream.seek(4, Whence::Set).unwrap();
    assert_eq!(4, stream.tell().unwrap());
    stream.seek(0, Whence::Set).unwrap();
    assert_eq!(b"XXcd", stream.read(4).unwrap().as_bytes());
    stream.close().unwrap();
}

#[test]
fn test_writes_to_buffer_stream() {
    let f = Fixture::new();
    f.body.read(2).unwrap();
    f.body.write(b"hi").unwrap();
    f.body.seek(0, Whence::Set).unwrap();
    assert_eq!(b"tehiing", f.body.to_php_string().unwrap().as_bytes());
}

#[test]
fn test_repeated_writes_skip_only_overwritten_bytes() {
    let f = Fixture::new();
    f.body.write(b"X").unwrap();
    f.body.write(b"Y").unwrap();
    f.body.seek(0, Whence::Set).unwrap();
    assert_eq!(b"XYsting", f.body.to_php_string().unwrap().as_bytes());
}

#[test]
fn test_rewriting_pending_bytes_does_not_skip_more() {
    let f = Fixture::new();
    f.body.write(b"XYZ").unwrap();
    f.body.seek(0, Whence::Set).unwrap();
    f.body.write(b"A").unwrap();
    f.body.seek(0, Whence::Set).unwrap();
    assert_eq!(b"AYZting", f.body.to_php_string().unwrap().as_bytes());
}

#[test]
fn test_detach_returns_complete_resource_without_prior_read() {
    let body = CachingStream::new(stream_for("Hello world!"), None).unwrap();

    let resource = body.detach().unwrap();

    assert!(stream::is_resource(&Value::Resource(resource.clone())));
    assert_eq!(Some(0), stream::ftell(&resource).unwrap());
    let stats = Stream::create(&Value::Resource(resource.clone()), &PhpArray::new()).unwrap();
    assert_eq!(Some(12), stats.get_size().unwrap());
    stats.detach();
    assert_eq!(b"Hello world!", contents(&resource).as_slice());
    stream::fclose(&resource).unwrap();
    body.close().unwrap();
}

#[test]
fn test_detach_returns_complete_resource_after_partial_read() {
    let body = CachingStream::new(stream_for("Hello world!"), None).unwrap();

    assert_eq!(b"Hello ", body.read(6).unwrap().as_bytes());

    let resource = body.detach().unwrap();

    assert!(stream::is_resource(&Value::Resource(resource.clone())));
    assert_eq!(Some(6), stream::ftell(&resource).unwrap());
    assert_eq!(b"world!", contents(&resource).as_slice());

    stream::rewind(&resource).unwrap();
    assert_eq!(b"Hello world!", contents(&resource).as_slice());
    stream::fclose(&resource).unwrap();
    body.close().unwrap();
}

#[test]
fn test_detach_preserves_cached_writes_and_unread_remote_bytes() {
    let body = CachingStream::new(stream_for("testing"), None).unwrap();

    assert_eq!(b"te", body.read(2).unwrap().as_bytes());
    assert_eq!(2, body.write(b"hi").unwrap());
    body.seek(0, Whence::Set).unwrap();

    let resource = body.detach().unwrap();

    assert_eq!(Some(0), stream::ftell(&resource).unwrap());
    assert_eq!(b"tehiing", contents(&resource).as_slice());
    stream::fclose(&resource).unwrap();
    body.close().unwrap();
}

#[test]
fn test_detach_returns_null_after_detach() {
    let body = CachingStream::new(stream_for("testing"), None).unwrap();

    let resource = body.detach().unwrap();
    stream::fclose(&resource).unwrap();

    assert!(body.detach().is_none());

    body.close().unwrap();
}

#[test]
fn test_detach_returns_null_after_close() {
    let body = CachingStream::new(stream_for("testing"), None).unwrap();
    body.close().unwrap();
    assert!(body.detach().is_none());
}

#[test]
fn test_skips_overwritten_bytes() {
    let lines = (0..=25).map(|n| format!("{n:0>4}")).collect::<Vec<_>>();
    let decorated = stream_for(&lines.join("\n"));

    let body = CachingStream::new(decorated, None).unwrap();
    let read_line = || utils::read_line(&*body, None).unwrap();

    assert_eq!(b"0000\n", read_line().as_bytes());
    assert_eq!(b"0001\n", read_line().as_bytes());
    // Write over part of the body yet to be read, so skip some bytes
    assert_eq!(5, body.write(b"TEST\n").unwrap());
    // Read, which skips bytes, then reads
    assert_eq!(b"0003\n", read_line().as_bytes());
    assert_eq!(b"0004\n", read_line().as_bytes());
    assert_eq!(b"0005\n", read_line().as_bytes());

    // Overwrite part of the cached body (so don't skip any bytes)
    body.seek(5, Whence::Set).unwrap();
    assert_eq!(5, body.write(b"ABCD\n").unwrap());
    assert_eq!(b"TEST\n", read_line().as_bytes());
    assert_eq!(b"0003\n", read_line().as_bytes());
    assert_eq!(b"0004\n", read_line().as_bytes());
    assert_eq!(b"0005\n", read_line().as_bytes());
    assert_eq!(b"0006\n", read_line().as_bytes());
    assert_eq!(5, body.write(b"1234\n").unwrap());

    // Seek to 0 and ensure the overwritten bit is replaced
    body.seek(0, Whence::Set).unwrap();
    let expected = "0000\nABCD\nTEST\n0003\n0004\n0005\n0006\n1234\n0008\n0009\n";
    assert_eq!(expected.as_bytes(), body.read(50).unwrap().as_bytes());

    // Ensure that casting it to a string does not include the bit that was overwritten
    let string = body.to_php_string().unwrap();
    assert!(String::from_utf8_lossy(string.as_bytes()).contains(expected));
}

#[test]
fn test_closes_both_streams() {
    let s = stream::fopen(b"php://temp", b"r").unwrap().unwrap();
    let a = utils::stream_for(s.clone().into(), &PhpArray::new()).unwrap();
    let d = CachingStream::new(a, None).unwrap();
    d.close().unwrap();
    assert!(!stream::is_resource(&Value::Resource(s)));
}

#[test]
fn test_close_is_idempotent_and_closes_remote_and_cache_streams_once() {
    let (remote_closes, cache_closes) = (counter(), counter());
    let remote = FnStream::new(counting_close(FnMethods::new(), &remote_closes));
    let cache: PsrStream = FnStream::new(counting_close(FnMethods::new(), &cache_closes));

    let stream = CachingStream::new(remote, Some(cache)).unwrap();

    stream.close().unwrap();
    stream.close().unwrap();

    assert!(stream.detach().is_none());
    assert_eq!(1, remote_closes.load(Ordering::SeqCst));
    assert_eq!(1, cache_closes.load(Ordering::SeqCst));
}

#[test]
fn test_close_after_detach_closes_remote_once_and_keeps_detached_resource_open() {
    let remote_closes = counter();
    let remote = FnStream::new(counting_close(
        FnMethods::new()
            .eof(|| Ok(true))
            .read(|_| Ok(PhpString::default()))
            .get_metadata(|_| Ok(Value::Null)),
        &remote_closes,
    ));

    let cache_resource = stream::fopen(b"php://temp", b"r+").unwrap().unwrap();
    stream::fwrite(&cache_resource, b"cached").unwrap();
    stream::rewind(&cache_resource).unwrap();

    let cache = Stream::new(&Value::Resource(cache_resource), &PhpArray::new()).unwrap();
    let stream = CachingStream::new(remote, Some(cache)).unwrap();
    let detached = stream.detach().unwrap();

    assert!(stream::is_resource(&Value::Resource(detached.clone())));

    stream.close().unwrap();
    stream.close().unwrap();

    assert!(stream::is_resource(&Value::Resource(detached.clone())));
    stream::rewind(&detached).unwrap();
    assert_eq!(b"cached", contents(&detached).as_slice());
    assert_eq!(1, remote_closes.load(Ordering::SeqCst));
    stream::fclose(&detached).unwrap();
}

#[test]
fn test_ensures_seek_cur_target_is_non_negative() {
    let f = Fixture::new();
    assert_thrown(
        f.body.seek(-1, Whence::Cur),
        "RuntimeException",
        "Stream offset must be non-negative",
    );
}

#[test]
fn test_ensures_seek_end_target_is_non_negative() {
    let f = Fixture::new();
    assert_thrown(
        f.body.seek(-100, Whence::End),
        "RuntimeException",
        "Stream offset must be non-negative",
    );
}

#[test]
fn test_rejected_seek_end_with_unknown_size_does_not_move_cursor() {
    let cached = CachingStream::new(unknown_size_testing(), None).unwrap();
    assert_eq!(b"te", cached.read(2).unwrap().as_bytes());

    let e = cached.seek(-100, Whence::End).unwrap_err();
    assert_eq!("Stream offset must be non-negative", message(&e));

    assert_eq!(2, cached.tell().unwrap());
    assert_eq!(b"sting", cached.read(5).unwrap().as_bytes());
}

#[test]
fn test_write_past_end_of_remote_stream_skips_all_remote_bytes() {
    let f = Fixture::new();
    f.body.write(b"overwritten").unwrap();
    f.body.seek(0, Whence::Set).unwrap();
    assert_eq!(b"overwritten", f.body.to_php_string().unwrap().as_bytes());
}

#[test]
fn test_close_does_not_retry_after_remote_close_failure() {
    let (remote_closes, cache_closes) = (counter(), counter());
    let remote = failing_close("remote close failed", &remote_closes);
    let cache: PsrStream = FnStream::new(counting_close(FnMethods::new(), &cache_closes));
    let stream = CachingStream::new(remote, Some(cache)).unwrap();

    let e = stream.close().unwrap_err();
    assert!(exception::instance_of(&e, "RuntimeException"));
    assert_eq!("remote close failed", message(&e));

    stream.close().unwrap();
    assert_eq!(1, remote_closes.load(Ordering::SeqCst));
    assert_eq!(1, cache_closes.load(Ordering::SeqCst));
}

#[test]
fn test_close_does_not_retry_after_cache_close_failure() {
    let (remote_closes, cache_closes) = (counter(), counter());
    let remote = FnStream::new(counting_close(FnMethods::new(), &remote_closes));
    let cache = failing_close("cache close failed", &cache_closes);
    let stream = CachingStream::new(remote, Some(cache)).unwrap();

    let e = stream.close().unwrap_err();
    assert!(exception::instance_of(&e, "RuntimeException"));
    assert_eq!("cache close failed", message(&e));

    stream.close().unwrap();
    assert_eq!(1, remote_closes.load(Ordering::SeqCst));
    assert_eq!(1, cache_closes.load(Ordering::SeqCst));
}

#[test]
fn test_remote_close_failure_takes_priority_over_cache_close_failure() {
    let (remote_closes, cache_closes) = (counter(), counter());
    let remote = failing_close("remote close failed", &remote_closes);
    let cache = failing_close("cache close failed", &cache_closes);
    let stream = CachingStream::new(remote, Some(cache)).unwrap();

    assert_thrown(stream.close(), "RuntimeException", "remote close failed");
    assert_eq!(1, remote_closes.load(Ordering::SeqCst));
    assert_eq!(1, cache_closes.load(Ordering::SeqCst));
}
