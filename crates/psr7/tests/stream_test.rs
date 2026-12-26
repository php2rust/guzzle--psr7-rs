//! Port of tests/StreamTest.php.
//!
//! php-value has no `popen()` and no `gzopen()`: the tests that use them
//! have a custom stream with the same metadata (`ModeStream`).
//! `PhpStreamMock`, which
//! replaces PHP's stream functions to inject failures and timeouts, is a
//! custom stream that gives those answers (`StreamMock`); its failing
//! `stream_get_meta_data()` is n/a, as php-value's cannot throw for an open
//! stream. `php://input` and `php://output` are no php-value
//! streams: the tests that use them for a read-only or write-only stream
//! use a file opened `r` or `w`.
//!
//! Upstream: guzzlehttp/psr7 tests/StreamTest.php

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::{env, fs, process};

use php2rs_compatibility_tools::value as php_value;
use php2rs_compatibility_tools::value::stream::{self, Resource};
use php2rs_compatibility_tools::value::{PhpArray, PhpString, Thrown, Value};
use php2rs_guzzle_psr7::exception::{self, TIMEOUT_EXCEPTION};
use php2rs_guzzle_psr7::fn_stream::{FnMethods, FnStream};
use php2rs_guzzle_psr7::stream::Stream;
use php2rs_guzzle_psr7::stream_wrapper::StreamWrapper;
use psr_http_message::{StreamInterface, Whence};

use crate::support::{ModeStream, StreamMock, assert_thrown, message, provider};

const CLASS: &str = "StreamTest";

fn fopen(filename: &str, mode: &str) -> Resource {
    stream::fopen(filename.as_bytes(), mode.as_bytes())
        .unwrap()
        .unwrap()
}

fn new_stream(resource: &Resource) -> Arc<Stream> {
    Stream::create(&Value::Resource(resource.clone()), &PhpArray::new()).unwrap()
}

fn s(string: &PhpString) -> String {
    String::from_utf8_lossy(string.as_bytes()).into_owned()
}

/// `tempnam(sys_get_temp_dir(), $prefix)`: a new empty file.
fn tempnam(prefix: &str) -> PathBuf {
    let dir = env::temp_dir();
    for n in 0_u32.. {
        let path = dir.join(format!("{prefix}{}-{n}", process::id()));
        if fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .is_ok()
        {
            return path;
        }
    }
    unreachable!()
}

fn path_str(path: &Path) -> &str {
    path.to_str().unwrap()
}

#[test]
fn test_constructor_throws_exception_on_invalid_argument() {
    assert_thrown(
        Stream::new(&Value::Bool(true), &PhpArray::new()),
        "InvalidArgumentException",
        "",
    );
}

fn check_initialized_properties(mode: &str) {
    let handle = fopen("php://temp", mode);
    stream::fwrite(&handle, b"data").unwrap();
    let stream = new_stream(&handle);
    assert!(stream.is_readable());
    assert!(stream.is_writable());
    assert!(stream.is_seekable());
    assert_eq!(Value::from("php://temp"), stream.get_metadata(Some(b"uri")));
    assert!(matches!(stream.get_metadata(None), Value::Array(_)));
    assert_eq!(Some(4), stream.get_size().unwrap());
    assert!(!stream.eof());
    stream.close().unwrap();
}

#[test]
fn test_constructor_initializes_properties() {
    check_initialized_properties("r+");
}

#[test]
fn test_constructor_initializes_properties_with_rb_plus() {
    check_initialized_properties("rb+");
}

#[test]
fn test_stream_closes_handle_on_destruct() {
    let handle = fopen("php://temp", "r");
    let stream = new_stream(&handle);
    drop(stream);
    assert!(!handle.is_open());
}

#[test]
fn test_converts_to_string() {
    let handle = fopen("php://temp", "w+");
    stream::fwrite(&handle, b"data").unwrap();
    let stream = new_stream(&handle);
    assert_eq!("data", s(&stream.to_php_string().unwrap()));
    assert_eq!("data", s(&stream.to_php_string().unwrap()));
    stream.close().unwrap();
}

#[test]
fn test_gets_contents() {
    let handle = fopen("php://temp", "w+");
    stream::fwrite(&handle, b"data").unwrap();
    let stream = new_stream(&handle);
    assert_eq!("", s(&stream.get_contents().unwrap()));
    stream.seek(0, Whence::Set).unwrap();
    assert_eq!("data", s(&stream.get_contents().unwrap()));
    assert_eq!("", s(&stream.get_contents().unwrap()));
    stream.close().unwrap();
}

#[test]
fn test_checks_eof() {
    let handle = fopen("php://temp", "w+");
    stream::fwrite(&handle, b"data").unwrap();
    let stream = new_stream(&handle);
    assert_eq!(
        4,
        stream.tell().unwrap(),
        "Stream cursor already at the end"
    );
    assert!(!stream.eof(), "Stream still not eof");
    assert_eq!(
        "",
        s(&stream.read(1).unwrap()),
        "Need to read one more byte to reach eof"
    );
    assert!(stream.eof());
    stream.close().unwrap();
}

#[test]
fn test_get_size() {
    // `__FILE__`: this test file.
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stream_test.rs");
    let size = i64::try_from(fs::metadata(&file).unwrap().len()).unwrap();
    let handle = fopen(path_str(&file), "r");
    let stream = new_stream(&handle);
    assert_eq!(Some(size), stream.get_size().unwrap());
    // Load from cache
    assert_eq!(Some(size), stream.get_size().unwrap());
    stream.close().unwrap();
}

#[test]
fn test_ensures_size_is_consistent() {
    let h = fopen("php://temp", "w+");
    assert_eq!(Some(3), stream::fwrite(&h, b"foo").unwrap());
    let stream = new_stream(&h);
    assert_eq!(Some(3), stream.get_size().unwrap());
    assert_eq!(4, stream.write(b"test").unwrap());
    assert_eq!(Some(7), stream.get_size().unwrap());
    assert_eq!(Some(7), stream.get_size().unwrap());
    stream.close().unwrap();
}

#[test]
fn test_provides_stream_position() {
    let handle = fopen("php://temp", "w+");
    let stream = new_stream(&handle);
    assert_eq!(0, stream.tell().unwrap());
    stream.write(b"foo").unwrap();
    assert_eq!(3, stream.tell().unwrap());
    stream.seek(1, Whence::Set).unwrap();
    assert_eq!(1, stream.tell().unwrap());
    assert_eq!(
        stream::ftell(&handle).unwrap(),
        Some(stream.tell().unwrap())
    );
    stream.close().unwrap();
}

/// `assertStreamStateAfterClosedOrDetached($stream)`.
fn assert_stream_state_after_closed_or_detached(stream: &Stream) {
    assert!(!stream.is_readable());
    assert!(!stream.is_writable());
    assert!(!stream.is_seekable());
    assert_eq!(None, stream.get_size().unwrap());
    assert_eq!(Value::Array(PhpArray::new()), stream.get_metadata(None));
    assert_eq!(Value::Null, stream.get_metadata(Some(b"foo")));

    let throws = |error: Option<php_value::Thrown>| {
        let Some(error) = error else {
            panic!("Exception should be thrown after the stream is detached.");
        };
        assert!(message(&error).contains("Stream is detached"));
    };
    throws(stream.read(10).err());
    throws(stream.write(b"bar").err());
    throws(stream.seek(10, Whence::Set).err());
    throws(stream.tell().err());
    throws(stream.try_eof().err());
    throws(stream.get_contents().err());
    throws(stream.to_php_string().err());
}

#[test]
fn test_detach_stream_and_clear_properties() {
    let handle = fopen("php://temp", "r");
    let stream = new_stream(&handle);
    assert!(stream.detach().is_some_and(|r| r.same(&handle)));
    assert!(handle.is_open(), "Stream is not closed");
    assert!(stream.detach().is_none());

    assert_stream_state_after_closed_or_detached(&stream);

    stream.close().unwrap();
}

#[test]
fn test_detach_non_seekable_stream_and_clear_properties() {
    let handle = ModeStream::popen("foo");
    let stream = new_stream(&handle);
    assert!(!stream.is_seekable());
    assert!(stream.detach().is_some_and(|r| r.same(&handle)));
    assert!(handle.is_open());
    assert!(stream.detach().is_none());

    assert_stream_state_after_closed_or_detached(&stream);

    stream::fclose(&handle).unwrap();
}

#[test]
fn test_converts_to_string_non_seekable_stream() {
    let stream = new_stream(&ModeStream::popen("foo"));
    assert!(!stream.is_seekable());
    assert_eq!("foo", s(&stream.to_php_string().unwrap()).trim());
}

#[test]
fn test_converts_to_string_non_seekable_partially_read_stream() {
    let stream = new_stream(&ModeStream::popen("bar"));
    let first_letter = stream.read(1).unwrap();
    assert!(!stream.is_seekable());
    assert_eq!("b", s(&first_letter));
    assert_eq!("ar", s(&stream.to_php_string().unwrap()).trim());
}

#[test]
fn test_gzip_stream_modes() {
    let of_provider = [
        ("rb9", true, false),
        ("wb2", false, true),
        ("wb6f", false, true),
        ("wb1h", false, true),
        ("ab9", false, true),
    ];
    for (mode, readable, writable) in of_provider {
        let stream = new_stream(&ModeStream::gzopen(mode));

        assert_eq!(readable, stream.is_readable(), "{mode}");
        assert_eq!(writable, stream.is_writable(), "{mode}");

        stream.close().unwrap();
    }
}

#[test]
fn test_close_resource_and_clear_properties() {
    let handle = fopen("php://temp", "r");
    let stream = new_stream(&handle);
    stream.close().unwrap();

    assert!(!handle.is_open());

    assert_stream_state_after_closed_or_detached(&stream);
}

#[test]
fn test_stream_reading_with_zero_length() {
    let r = fopen("php://temp", "r");
    let stream = new_stream(&r);
    assert_eq!("", s(&stream.read(0).unwrap()));
    stream.close().unwrap();
}

#[test]
fn test_stream_reading_with_negative_length() {
    let r = fopen("php://temp", "r");
    let stream = new_stream(&r);
    assert_thrown(
        stream.read(-1),
        "RuntimeException",
        "Length parameter cannot be negative",
    );
    stream.close().unwrap();
}

/// A file opened `mode`, removed afterwards.
fn with_file(mode: &str, content: Option<&str>, f: impl FnOnce(Arc<Stream>)) {
    let path = tempnam("guzzle-psr7-mode-");
    match content {
        Some(content) => fs::write(&path, content).unwrap(),
        None => fs::remove_file(&path).unwrap(),
    }
    let stream = new_stream(&fopen(path_str(&path), mode));
    f(Arc::clone(&stream));
    stream.close().unwrap();
    let _ = fs::remove_file(&path);
}

#[test]
fn test_stream_writing_empty_string_still_requires_writable_stream() {
    // `fopen('php://input', 'r')`: a read-only stream.
    with_file("r", Some(""), |stream| {
        assert_thrown(
            stream.write(b""),
            "RuntimeException",
            "Cannot write to a non-writable stream",
        );
    });
}

#[test]
fn test_file_stream_mode_capabilities() {
    for case in provider(CLASS, "fileModeCapabilityProvider") {
        let mode = String::from_utf8(case.bytes(0)).unwrap();
        let content = (!mode.starts_with('x')).then_some("data");
        with_file(&mode, content, |stream| {
            assert_eq!(case.boolean(1), stream.is_readable(), "{}", case.name);
            assert_eq!(case.boolean(2), stream.is_writable(), "{}", case.name);
        });
    }
}

#[test]
fn test_readable_stream() {
    for case in provider(CLASS, "readableModeProvider") {
        let mode = String::from_utf8(case.bytes(0)).unwrap();
        let stream = new_stream(&fopen("php://temp", &mode));
        assert!(stream.is_readable(), "{}", case.name);
        stream.close().unwrap();
    }
}

#[test]
fn test_write_only_stream_is_not_readable() {
    // `fopen('php://output', 'w')`: a write-only stream.
    with_file("w", Some(""), |stream| assert!(!stream.is_readable()));
}

#[test]
fn test_writable_stream() {
    for case in provider(CLASS, "writableModeProvider") {
        let mode = String::from_utf8(case.bytes(0)).unwrap();
        let stream = new_stream(&fopen("php://temp", &mode));
        assert!(stream.is_writable(), "{}", case.name);
        stream.close().unwrap();
    }
}

#[test]
fn test_read_only_stream_is_not_writable() {
    // `fopen('php://input', 'r')`: a read-only stream.
    with_file("r", Some(""), |stream| assert!(!stream.is_writable()));
}

#[test]
fn test_cannot_read_unreadable_stream() {
    with_file("w", Some(""), |stream| {
        stream.write(b"Hello world!!").unwrap();
        stream.seek(0, Whence::Set).unwrap();
        assert_thrown(stream.get_contents(), "RuntimeException", "");
    });
}

/// `new \ErrorException($message)`.
fn error_exception(message: &str) -> Thrown {
    exception::new("ErrorException", message)
}

/// The exception of a call, with its class and message, and what it has as
/// `getPrevious()`.
#[track_caller]
fn assert_failure<T>(
    result: Result<T, Thrown>,
    class: &str,
    expected: &str,
    previous: Option<&Thrown>,
) {
    let e = result.err().unwrap();
    assert_eq!(class, e.class);
    assert_eq!(expected, message(&e));
    assert_eq!(previous, e.previous.as_deref());
}

const READ: &str = "Unable to read from stream";
const READ_TIMED_OUT: &str = "Unable to read from stream: timed out";
const WRITE: &str = "Unable to write to stream";
const WRITE_TIMED_OUT: &str = "Unable to write to stream: timed out";

fn mocked(mock: StreamMock) -> Arc<Stream> {
    new_stream(&mock.resource())
}

#[test]
fn test_stream_reading_fread_false() {
    let stream = mocked(StreamMock {
        read: Ok(None),
        ..StreamMock::default()
    });
    assert_thrown(stream.read(1), "RuntimeException", READ);
}

#[test]
fn test_stream_reading_fread_exception() {
    let stream = FnStream::new(
        FnMethods::new()
            .read(|_| Err(error_exception("Some error")))
            .is_readable(|| Ok(true))
            .is_writable(|| Ok(false))
            .eof(|| Ok(false)),
    );
    let r = StreamWrapper::get_resource(stream).unwrap();

    let stream = new_stream(&r);
    let previous = error_exception("Some error");
    assert_failure(stream.read(1), "RuntimeException", READ, Some(&previous));
}

/// `catch (TimeoutException $e) { throw $e; }`, and an `\Error`, which
/// upstream does not catch.
#[test]
fn a_timeout_or_error_of_a_wrapper_passes() {
    for class in [TIMEOUT_EXCEPTION, "Error"] {
        let thrown = exception::new(class, "from the stream");
        let mock = StreamMock {
            read: Err(thrown.clone()),
            write: Err(thrown.clone()),
            ..StreamMock::default()
        };
        let stream = mocked(mock);
        assert_eq!(Some(&thrown), stream.read(1).err().as_ref());
        assert_eq!(Some(&thrown), stream.write(b"x").err().as_ref());
    }
}

#[test]
fn test_stream_reading_fread_false_when_timed_out_throws_timeout_exception() {
    let stream = mocked(StreamMock {
        read: Ok(None),
        timed_out: true,
        ..StreamMock::default()
    });
    assert_failure(stream.read(1), TIMEOUT_EXCEPTION, READ_TIMED_OUT, None);
}

#[test]
fn test_stream_reading_empty_string_when_timed_out_throws_timeout_exception() {
    let stream = mocked(StreamMock {
        read: Ok(Some(Vec::new())),
        timed_out: true,
        ..StreamMock::default()
    });
    assert_failure(stream.read(1), TIMEOUT_EXCEPTION, READ_TIMED_OUT, None);
}

#[test]
fn test_stream_reading_fread_exception_when_timed_out_throws_timeout_exception_with_previous() {
    let previous = error_exception("Some read error");
    let stream = mocked(StreamMock {
        read: Err(previous.clone()),
        timed_out: true,
        ..StreamMock::default()
    });
    assert_failure(
        stream.read(1),
        TIMEOUT_EXCEPTION,
        READ_TIMED_OUT,
        Some(&previous),
    );
}

#[test]
fn test_stream_reading_empty_string_without_timeout_returns_empty_string() {
    let stream = mocked(StreamMock {
        read: Ok(Some(Vec::new())),
        ..StreamMock::default()
    });
    assert_eq!("", s(&stream.read(1).unwrap()));
}

#[test]
fn test_stream_reading_fread_false_without_timeout_throws_runtime_exception() {
    let stream = mocked(StreamMock {
        read: Ok(None),
        ..StreamMock::default()
    });
    assert_failure(stream.read(1), "RuntimeException", READ, None);
}

#[test]
fn test_stream_writing_fwrite_false_throws_runtime_exception() {
    let stream = mocked(StreamMock {
        write: Ok(None),
        ..StreamMock::default()
    });
    assert_failure(stream.write(b"x"), "RuntimeException", WRITE, None);
}

#[test]
fn test_stream_writing_fwrite_false_when_timed_out_throws_timeout_exception() {
    let stream = mocked(StreamMock {
        write: Ok(None),
        timed_out: true,
        ..StreamMock::default()
    });
    assert_failure(stream.write(b"x"), TIMEOUT_EXCEPTION, WRITE_TIMED_OUT, None);
}

#[test]
fn test_stream_writing_zero_bytes_when_timed_out_throws_timeout_exception() {
    let stream = mocked(StreamMock {
        write: Ok(Some(0)),
        timed_out: true,
        ..StreamMock::default()
    });
    assert_failure(stream.write(b"x"), TIMEOUT_EXCEPTION, WRITE_TIMED_OUT, None);
}

#[test]
fn test_stream_writing_zero_bytes_without_timeout_returns_zero() {
    let stream = mocked(StreamMock {
        write: Ok(Some(0)),
        ..StreamMock::default()
    });
    assert_eq!(0, stream.write(b"x").unwrap());
}

#[test]
fn test_stream_writing_empty_string_returns_zero_without_writing_or_invalidating_size() {
    let stream = mocked(StreamMock {
        write: Err(error_exception("Some write error")),
        timed_out: true,
        ..StreamMock::default()
    });
    assert_eq!(Some(4), stream.get_size().unwrap());
    assert_eq!(0, stream.write(b"").unwrap());
    assert_eq!(Some(4), stream.get_size().unwrap());
}

#[test]
fn test_stream_writing_positive_bytes_ignores_stale_timeout_metadata() {
    let stream = mocked(StreamMock {
        write: Ok(Some(3)),
        timed_out: true,
        ..StreamMock::default()
    });
    assert_eq!(3, stream.write(b"foo").unwrap());
}

#[test]
fn test_stream_writing_fwrite_exception_when_timed_out_throws_timeout_exception_with_previous() {
    let previous = error_exception("Some write error");
    let stream = mocked(StreamMock {
        write: Err(previous.clone()),
        timed_out: true,
        ..StreamMock::default()
    });
    assert_failure(
        stream.write(b"x"),
        TIMEOUT_EXCEPTION,
        WRITE_TIMED_OUT,
        Some(&previous),
    );
}

#[test]
fn test_stream_writing_fwrite_exception_without_timeout_throws_runtime_exception_with_previous() {
    let previous = error_exception("Some write error");
    let stream = mocked(StreamMock {
        write: Err(previous.clone()),
        ..StreamMock::default()
    });
    assert_failure(
        stream.write(b"x"),
        "RuntimeException",
        WRITE,
        Some(&previous),
    );
}
