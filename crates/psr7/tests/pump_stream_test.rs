//! Port of tests/PumpStreamTest.php.
//!
//! PHP callables (closures, `Class::method`
//! strings, `[$object, 'method']` arrays and invokable objects) are all
//! Rust closures here.
//!
//! Upstream: guzzlehttp/psr7 tests/PumpStreamTest.php

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use php2rs_compatibility_tools::value::{Key, PhpArray, PhpString, Thrown, Value};
use php2rs_guzzle_psr7::limit_stream::LimitStream;
use php2rs_guzzle_psr7::non_serializable_stream_trait::NonSerializableStreamTrait;
use php2rs_guzzle_psr7::pump_stream::{PumpSource, PumpStream};
use php2rs_guzzle_psr7::utils::{self, StreamSource};
use psr_http_message::{Stream as PsrStream, StreamInterface};

use crate::support::{assert_thrown, message, unserialize_in_an_object_with_a_destructor};

/// A source that returns `chunks` in turn (`array_shift($chunks)`), then
/// `null`. `None` in the list is PHP's `false`.
fn chunks(chunks: &[Option<&str>]) -> PumpSource {
    let mut chunks: VecDeque<Option<PhpString>> =
        chunks.iter().map(|c| c.map(PhpString::from)).collect();
    Box::new(move |_| Ok(chunks.pop_front().flatten()))
}

fn pump(source: PumpSource) -> PsrStream {
    PumpStream::new(source, &PhpArray::new()).unwrap()
}

fn s(string: &PhpString) -> String {
    String::from_utf8_lossy(string.as_bytes()).into_owned()
}

/// `function (): void {}`: returns null, the end.
fn nothing() -> PumpSource {
    Box::new(|_| Ok(None))
}

/// `function () { return $chunk; }`.
fn always(chunk: &'static str) -> PumpSource {
    Box::new(move |_| Ok(Some(PhpString::from(chunk))))
}

#[test]
fn test_has_metadata_and_size() {
    let mut metadata = PhpArray::new();
    metadata.insert(Key::from("foo"), Value::from("bar"));
    let mut options = PhpArray::new();
    options.insert(Key::from("metadata"), Value::Array(metadata.clone()));
    options.insert(Key::from("size"), Value::Int(100));
    let p = PumpStream::new(nothing(), &options).unwrap();
    assert_eq!(Value::from("bar"), p.get_metadata(Some(b"foo")));
    assert_eq!(Value::Array(metadata), p.get_metadata(None));
    assert_eq!(Some(100), p.get_size().unwrap());
}

#[test]
fn test_rejects_invalid_size_option() {
    for size in [Value::Int(-1), Value::from("100")] {
        let mut options = PhpArray::new();
        options.insert(Key::from("size"), size);
        assert_thrown(
            PumpStream::new(nothing(), &options),
            "InvalidArgumentException",
            "Stream size must be a non-negative integer or null",
        );
    }
}

#[test]
fn test_can_read_from_callable() {
    let p = utils::stream_for(StreamSource::Callable(always("a")), &PhpArray::new()).unwrap();
    assert_eq!("a", s(&p.read(1).unwrap()));
    assert_eq!(1, p.tell().unwrap());
    assert_eq!("aaaaa", s(&p.read(5).unwrap()));
    assert_eq!(6, p.tell().unwrap());
}

#[test]
fn test_read_rejects_negative_length_without_calling_source() {
    let called = Arc::new(Mutex::new(false));
    let flag = Arc::clone(&called);
    let p = pump(Box::new(move |_| {
        *flag.lock().unwrap() = true;
        Ok(Some(PhpString::from("abc")))
    }));
    assert_thrown(
        p.read(-1),
        "RuntimeException",
        "Length parameter cannot be negative",
    );
    assert!(!*called.lock().unwrap());
}

#[test]
fn test_read_throws_when_source_returns_empty_string() {
    let p = pump(chunks(&[Some(""), None]));
    assert_thrown(
        p.read(1),
        "RuntimeException",
        "PumpStream source returned an empty string",
    );
}

#[test]
fn test_false_and_null_still_mean_eof() {
    assert_eq!("", s(&pump(chunks(&[None])).read(1).unwrap()));
    assert_eq!("", s(&pump(nothing()).read(1).unwrap()));
}

#[test]
fn test_read_accepts_string_zero_from_source() {
    assert_eq!("0", s(&pump(always("0")).read(1).unwrap()));
}

#[test]
fn test_read_failure_does_not_discard_buffered_bytes() {
    let p = pump(chunks(&[Some("abc"), Some(""), None]));
    assert_eq!("ab", s(&p.read(2).unwrap()));
    assert_eq!(2, p.tell().unwrap());
    let error = p.read(2).err().unwrap();
    assert_eq!(
        "PumpStream source returned an empty string",
        message(&error)
    );
    assert_eq!(2, p.tell().unwrap());
    assert_eq!("c", s(&p.read(2).unwrap()));
    assert_eq!(3, p.tell().unwrap());
    assert!(p.eof());
}

#[test]
fn test_read_failure_does_not_discard_bytes_buffered_during_same_read() {
    let p = pump(chunks(&[Some("a"), Some(""), None]));
    let error = p.read(2).err().unwrap();
    assert_eq!(
        "PumpStream source returned an empty string",
        message(&error)
    );
    assert_eq!(0, p.tell().unwrap());
    assert_eq!("a", s(&p.read(1).unwrap()));
    assert_eq!(1, p.tell().unwrap());
    assert!(!p.eof());
    assert_eq!("", s(&p.read(1).unwrap()));
    assert_eq!(1, p.tell().unwrap());
    assert!(p.eof());
}

/// `PumpStreamTest::dequeueChunk()` over the static `$chunks`.
static CHUNKS: Mutex<VecDeque<&str>> = Mutex::new(VecDeque::new());

#[test]
fn test_can_read_from_callable_string() {
    CHUNKS.lock().unwrap().extend(["foo"]);
    // `self::class.'::dequeueChunk'`: false once the queue is empty.
    let p = pump(Box::new(|_| {
        Ok(CHUNKS.lock().unwrap().pop_front().map(PhpString::from))
    }));
    assert_eq!("foo", s(&p.get_contents().unwrap()));
}

/// The anonymous class of `testCanReadFromCallableArray` and
/// `testCanReadFromInvokableObject`.
struct ChunkSource {
    chunks: VecDeque<&'static str>,
}

impl ChunkSource {
    fn read(&mut self, _length: i64) -> Option<PhpString> {
        self.chunks.pop_front().map(PhpString::from)
    }
}

#[test]
fn test_can_read_from_callable_array() {
    let mut source = ChunkSource {
        chunks: VecDeque::from(["foo"]),
    };
    // `[$source, 'read']`.
    let p = pump(Box::new(move |length| Ok(source.read(length))));
    assert_eq!("foo", s(&p.get_contents().unwrap()));
}

#[test]
fn test_can_read_from_invokable_object() {
    let mut source = ChunkSource {
        chunks: VecDeque::from(["foo"]),
    };
    // `$source` with `__invoke()`.
    let p = pump(Box::new(move |length| Ok(source.read(length))));
    assert_eq!("foo", s(&p.get_contents().unwrap()));
}

#[test]
fn test_stores_excess_data_in_buffer() {
    let called = Arc::new(Mutex::new(Vec::new()));
    let calls = Arc::clone(&called);
    let p = utils::stream_for(
        StreamSource::Callable(Box::new(move |size| {
            calls.lock().unwrap().push(size);
            Ok(Some(PhpString::from("abcdef")))
        })),
        &PhpArray::new(),
    )
    .unwrap();
    assert_eq!("a", s(&p.read(1).unwrap()));
    assert_eq!("b", s(&p.read(1).unwrap()));
    assert_eq!("cdef", s(&p.read(4).unwrap()));
    assert_eq!("abcdefabc", s(&p.read(9).unwrap()));
    assert_eq!(vec![1, 9, 3], *called.lock().unwrap());
}

#[test]
fn test_describes_capabilities() {
    let p = utils::stream_for(StreamSource::Callable(nothing()), &PhpArray::new()).unwrap();
    assert!(p.is_readable());
    assert!(!p.is_seekable());
    assert!(!p.is_writable());
    assert_eq!(None, p.get_size().unwrap());
    assert_eq!("", s(&p.get_contents().unwrap()));
    assert_eq!("", s(&p.to_php_string().unwrap()));
    p.close().unwrap();
    assert_eq!("", s(&p.read(10).unwrap()));
    assert!(p.eof());
    assert!(p.write(b"aa").is_err());
}

#[test]
fn test_close_clears_buffered_bytes_and_resets_position() {
    let p = pump(always("abc"));
    assert_eq!("a", s(&p.read(1).unwrap()));
    assert_eq!(1, p.tell().unwrap());
    p.close().unwrap();
    assert!(p.eof());
    assert_eq!(0, p.tell().unwrap());
    assert_eq!("", s(&p.read(10).unwrap()));
    assert_eq!(0, p.tell().unwrap());
    assert_eq!("", s(&p.get_contents().unwrap()));
}

#[test]
fn test_detach_clears_buffered_bytes_and_resets_position() {
    let p = pump(always("abc"));
    assert_eq!("a", s(&p.read(1).unwrap()));
    assert_eq!(1, p.tell().unwrap());
    assert!(p.detach().is_none());
    assert!(p.eof());
    assert_eq!(0, p.tell().unwrap());
    assert_eq!("", s(&p.get_contents().unwrap()));
    assert_eq!("", s(&p.read(10).unwrap()));
    assert_eq!(0, p.tell().unwrap());
}

#[test]
fn test_that_converting_stream_to_string_will_throw_exception() {
    let p = utils::stream_for(
        StreamSource::Callable(Box::new(|_| Err(Thrown::new("Exception", "foo", 0)))),
        &PhpArray::new(),
    )
    .unwrap();
    // `(string) $p` lets the exception out; the PSR trait's string form
    // cannot, so the exception is the one `getContents()` throws.
    assert_thrown(p.get_contents(), "Exception", "foo");
}

#[test]
fn test_inifinite_stream_wrapped_in_limit_stream() {
    let p = utils::stream_for(
        StreamSource::Callable(Box::new(|_| Ok(Some(PhpString::from("a"))))),
        &PhpArray::new(),
    )
    .unwrap();
    let s = LimitStream::new(p, 5, 0).unwrap();
    assert_eq!(b"aaaaa", s.to_php_string().unwrap().as_bytes());
}

/// PHP destructs the outer object, whose stream was never set; here
/// `unserialize()` throws before that object exists.
#[test]
fn test_unserialization_cannot_invoke_source_from_destructor() {
    let (result, destructed) = unserialize_in_an_object_with_a_destructor(
        PumpStream::allow_class,
        PumpStream::CLASS,
        "\0GuzzleHttp\\Psr7\\PumpStream\0source",
        &Value::from("mark"),
    );
    assert_thrown(
        result,
        "LogicException",
        "GuzzleHttp\\Psr7\\PumpStream should never be unserialized",
    );
    assert_eq!(0, destructed);
}
