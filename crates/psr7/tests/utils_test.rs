//! Port of tests/UtilsTest.php.
//!
//! PHPUnit mocks are `FnStream`s with the mocked methods; a method the
//! test does not configure gives its type's default, as the mock does.
//!
//! Upstream: guzzlehttp/psr7 tests/UtilsTest.php

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::{any, env, fs, process};

use php2rs_compatibility_tools::hash::{self, Output};
use php2rs_compatibility_tools::value::error_handler::{
    E_USER_DEPRECATED, E_USER_WARNING, silence,
};
use php2rs_compatibility_tools::value::iteration::Generator;
use php2rs_compatibility_tools::value::object::{
    ArrayIterator, Closure, StdClass, StringableObject,
};
use php2rs_compatibility_tools::value::stream::Resource;
use php2rs_compatibility_tools::value::stream_wrapper::{
    Answer, NewWrapper, StreamWrapper as UserWrapper, stream_wrapper_register,
    stream_wrapper_unregister,
};
use php2rs_compatibility_tools::value::{Key, PhpArray, PhpString, Thrown, Value, stream};
use php2rs_guzzle_psr7::buffer_stream::BufferStream;
use php2rs_guzzle_psr7::dropping_stream::DroppingStream;
use php2rs_guzzle_psr7::exception::{self, TIMEOUT_EXCEPTION};
use php2rs_guzzle_psr7::fn_stream::{FnMethods, FnStream};
use php2rs_guzzle_psr7::message as psr7_message;
use php2rs_guzzle_psr7::no_seek_stream::NoSeekStream;
use php2rs_guzzle_psr7::request::Request;
use php2rs_guzzle_psr7::response::Response;
use php2rs_guzzle_psr7::server_request::ServerRequest;
use php2rs_guzzle_psr7::stream::Stream;
use php2rs_guzzle_psr7::stream_wrapper::StreamWrapper;
use php2rs_guzzle_psr7::uploaded_file::{UPLOAD_ERR_OK, UploadedFile};
use php2rs_guzzle_psr7::uri::{self, Uri};
use php2rs_guzzle_psr7::utils::{self, ModifyRequestChanges, StreamSource};
use psr_http_message::{
    HeaderValue, Headers, MessageInterface, RequestInterface, ServerRequestInterface,
    Stream as PsrStream, StreamInterface, UploadedFile as PsrUploadedFile, UploadedFileEntry,
    UploadedFiles, Uri as PsrUri, UriInterface, Whence,
};
use rstest::rstest;

use crate::support::{Fiber, StreamMock, assert_thrown, message, passed_on, trigger_error};

fn stream_for(contents: &str) -> PsrStream {
    utils::stream_for(contents.into(), &PhpArray::new()).unwrap()
}

/// `md5($data)`.
fn md5(data: &[u8]) -> Vec<u8> {
    let digest = hash::hash(b"md5", data, Output::Hex).unwrap();
    digest.as_bytes().to_vec()
}

/// `$key === 'timed_out' ? $value : null`.
fn timed_out(value: Value) -> impl Fn(Option<&[u8]>) -> Result<Value, Thrown> + Send + Sync {
    move |key| {
        Ok(if key == Some(b"timed_out".as_slice()) {
            value.clone()
        } else {
            Value::Null
        })
    }
}

fn metadata_fails(_key: Option<&[u8]>) -> Result<Value, Thrown> {
    Err(exception::runtime("metadata failed"))
}

/// A stream whose `eof` is false and `read` gives `''`.
fn stalled() -> FnMethods {
    FnMethods::new()
        .eof(|| Ok(false))
        .read(|_| Ok(PhpString::default()))
}

#[test]
fn test_ascii_to_lower() {
    assert_eq!(
        b"abcdefghijklmnopqrstuvwxyz".to_vec(),
        utils::ascii_to_lower(b"ABCDEFGHIJKLMNOPQRSTUVWXYZ")
    );
    assert_eq!(b"x-checksum".to_vec(), utils::ascii_to_lower(b"X-Checksum"));
    assert_eq!(
        b"0123456789 !#$%&*+-.^_`|~".to_vec(),
        utils::ascii_to_lower(b"0123456789 !#$%&*+-.^_`|~")
    );
    assert_eq!(b"\xC4\xB0i".to_vec(), utils::ascii_to_lower(b"\xC4\xB0I"));
    assert_eq!(b"".to_vec(), utils::ascii_to_lower(b""));
}

#[test]
fn test_ascii_to_upper() {
    assert_eq!(
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZ".to_vec(),
        utils::ascii_to_upper(b"abcdefghijklmnopqrstuvwxyz")
    );
    assert_eq!(b"X-CHECKSUM".to_vec(), utils::ascii_to_upper(b"x-Checksum"));
    assert_eq!(
        b"0123456789 !#$%&*+-.^_`|~".to_vec(),
        utils::ascii_to_upper(b"0123456789 !#$%&*+-.^_`|~")
    );
    assert_eq!(b"\xC4\xB1I".to_vec(), utils::ascii_to_upper(b"\xC4\xB1i"));
    assert_eq!(b"".to_vec(), utils::ascii_to_upper(b""));
}

#[test]
fn test_ascii_uc_first() {
    assert_eq!(b"Index".to_vec(), utils::ascii_uc_first(b"index"));
    assert_eq!(b"Index".to_vec(), utils::ascii_uc_first(b"Index"));
    assert_eq!(b"X-a".to_vec(), utils::ascii_uc_first(b"x-a"));
    assert_eq!(b"0abc".to_vec(), utils::ascii_uc_first(b"0abc"));
    assert_eq!(b"\xC4\xB1i".to_vec(), utils::ascii_uc_first(b"\xC4\xB1i"));
    assert_eq!(b"".to_vec(), utils::ascii_uc_first(b""));
}

#[test]
fn test_caseless_contains() {
    assert!(utils::caseless_contains(
        b"Connection TIMEOUT after",
        b"timeout"
    ));
    assert!(!utils::caseless_contains(b"Connection reset", b"timeout"));
    assert!(utils::caseless_contains(
        b"Connection timeout after",
        b"timeout"
    ));
    assert!(utils::caseless_contains(b"Connection reset", b""));
}

#[test]
fn test_caseless_equals() {
    assert!(utils::caseless_equals(b"HOST", b"host"));
    assert!(!utils::caseless_equals(b"host", b"hosts"));
    assert!(utils::caseless_equals(b"", b""));
    assert!(!utils::caseless_equals(b"\xC4\xB0", b"i"));
}

#[test]
fn test_copies_to_string() {
    let s = stream_for("foobaz");
    assert_eq!(
        b"foobaz",
        utils::copy_to_string(&*s, -1).unwrap().as_bytes()
    );
    s.seek(0, Whence::Set).unwrap();
    assert_eq!(b"foo", utils::copy_to_string(&*s, 3).unwrap().as_bytes());
    assert_eq!(b"baz", utils::copy_to_string(&*s, 3).unwrap().as_bytes());
    assert_eq!(b"", utils::copy_to_string(&*s, -1).unwrap().as_bytes());
}

#[test]
fn test_copies_to_string_stops_when_read_fails() {
    let s1 = FnStream::decorate(
        &stream_for("foobaz"),
        FnMethods::new().read(|_| Ok(PhpString::default())),
    );
    assert_eq!(b"", utils::copy_to_string(&*s1, -1).unwrap().as_bytes());
}

#[test]
fn test_copy_to_string_throws_when_read_times_out() {
    let s = FnStream::new(stalled().get_metadata(timed_out(Value::Bool(true))));
    assert_thrown(
        utils::copy_to_string(&*s, -1),
        TIMEOUT_EXCEPTION,
        "Unable to read from stream: timed out",
    );
}

#[test]
fn test_copy_to_string_ignores_stale_timeout_metadata_after_successful_read() {
    let read = Arc::new(AtomicBool::new(false));
    let (eof_read, read_read) = (read.clone(), read);
    let s = FnStream::new(
        FnMethods::new()
            .eof(move || Ok(eof_read.load(Ordering::SeqCst)))
            .read(move |_| {
                read_read.store(true, Ordering::SeqCst);
                Ok(PhpString::from("foo"))
            })
            .get_metadata(timed_out(Value::Bool(true))),
    );
    assert_eq!(b"foo", utils::copy_to_string(&*s, -1).unwrap().as_bytes());
}

#[test]
fn test_copy_to_string_ignores_metadata_probe_failure() {
    let s = FnStream::new(stalled().get_metadata(metadata_fails));
    assert_eq!(b"", utils::copy_to_string(&*s, -1).unwrap().as_bytes());
}

#[test]
fn test_copy_to_string_preserves_read_exception_when_metadata_probe_fails() {
    let s = FnStream::new(
        FnMethods::new()
            .eof(|| Ok(false))
            .read(|_| Err(exception::runtime("read failed")))
            .get_metadata(metadata_fails),
    );
    assert_thrown(
        utils::copy_to_string(&*s, -1),
        "RuntimeException",
        "read failed",
    );
}

#[test]
fn test_copy_to_string_ignores_eof_probe_failure_during_timeout_detection() {
    let eof_calls = AtomicUsize::new(0);
    let s = FnStream::new(
        FnMethods::new()
            .eof(move || {
                if eof_calls.fetch_add(1, Ordering::SeqCst) + 1 > 1 {
                    return Err(exception::runtime("eof failed"));
                }
                Ok(false)
            })
            .read(|_| Ok(PhpString::default()))
            .get_metadata(timed_out(Value::Bool(true))),
    );
    assert_eq!(b"", utils::copy_to_string(&*s, -1).unwrap().as_bytes());
}

#[test]
fn test_copy_to_string_ignores_non_boolean_timed_out_metadata() {
    let s = FnStream::new(stalled().get_metadata(timed_out(Value::Int(1))));
    assert_eq!(b"", utils::copy_to_string(&*s, -1).unwrap().as_bytes());
}

#[test]
fn test_copies_to_stream() {
    let s1 = stream_for("foobaz");
    let s2 = stream_for("");
    assert_eq!(6, utils::copy_to_stream(&*s1, &*s2, -1).unwrap());
    assert_eq!(b"foobaz", s2.to_php_string().unwrap().as_bytes());
    let s2 = stream_for("");
    s1.seek(0, Whence::Set).unwrap();
    assert_eq!(3, utils::copy_to_stream(&*s1, &*s2, 3).unwrap());
    assert_eq!(b"foo", s2.to_php_string().unwrap().as_bytes());
    assert_eq!(3, utils::copy_to_stream(&*s1, &*s2, 3).unwrap());
    assert_eq!(b"foobaz", s2.to_php_string().unwrap().as_bytes());
}

#[test]
fn test_copy_to_stream_returns_actual_bytes_when_source_shorter_than_max_len() {
    let dest = stream_for("");
    assert_eq!(
        2,
        utils::copy_to_stream(&*stream_for("ab"), &*dest, 5).unwrap()
    );
    assert_eq!(b"ab", dest.to_php_string().unwrap().as_bytes());
}

#[test]
fn test_copy_to_stream_with_zero_max_len_copies_nothing() {
    let dest = stream_for("");
    assert_eq!(
        0,
        utils::copy_to_stream(&*stream_for("abc"), &*dest, 0).unwrap()
    );
    assert_eq!(b"", dest.to_php_string().unwrap().as_bytes());
}

#[test]
fn test_copy_to_stream_with_negative_max_len_other_than_minus_one_copies_nothing() {
    let dest = stream_for("");
    assert_eq!(
        0,
        utils::copy_to_stream(&*stream_for("abc"), &*dest, -2).unwrap()
    );
    assert_eq!(b"", dest.to_php_string().unwrap().as_bytes());
}

/// A sink whose `write` writes one byte at a time, counting the calls.
fn one_byte_writer(sink: &PsrStream, writes: &Arc<AtomicUsize>) -> PsrStream {
    let (inner, count) = (sink.clone(), writes.clone());
    FnStream::decorate(
        sink,
        FnMethods::new().write(move |string| {
            count.fetch_add(1, Ordering::SeqCst);
            inner.write(&string[..string.len().min(1)])
        }),
    )
}

#[test]
fn test_copy_to_stream_retries_short_writes() {
    let s1 = stream_for("foobaz");
    let sink = stream_for("");
    let writes = Arc::new(AtomicUsize::new(0));
    let s2 = one_byte_writer(&sink, &writes);

    assert_eq!(6, utils::copy_to_stream(&*s1, &*s2, -1).unwrap());

    assert_eq!(b"foobaz", sink.to_php_string().unwrap().as_bytes());
    assert_eq!(6, writes.load(Ordering::SeqCst));
}

#[test]
fn test_copy_to_stream_retries_short_writes_with_max_len() {
    let s1 = stream_for("foobaz");
    let sink = stream_for("");
    let writes = Arc::new(AtomicUsize::new(0));
    let s2 = one_byte_writer(&sink, &writes);

    assert_eq!(3, utils::copy_to_stream(&*s1, &*s2, 3).unwrap());

    assert_eq!(b"foo", sink.to_php_string().unwrap().as_bytes());
    assert_eq!(3, writes.load(Ordering::SeqCst));
}

#[test]
fn test_copy_to_stream_throws_when_read_times_out() {
    let s1 = FnStream::new(stalled().get_metadata(timed_out(Value::Bool(true))));
    let s2 = stream_for("");
    assert_thrown(
        utils::copy_to_stream(&*s1, &*s2, -1),
        TIMEOUT_EXCEPTION,
        "Unable to read from stream: timed out",
    );
}

#[test]
fn test_copy_to_stream_throws_when_read_times_out_with_max_len() {
    let s1 = FnStream::new(stalled().get_metadata(timed_out(Value::Bool(true))));
    let s2 = stream_for("");
    assert_thrown(
        utils::copy_to_stream(&*s1, &*s2, 10),
        TIMEOUT_EXCEPTION,
        "Unable to read from stream: timed out",
    );
}

/// A mocked `getMetadata`.
type MetadataFn = fn(Option<&[u8]>) -> Result<Value, Thrown>;

/// `''` decorated with the given `write` and `getMetadata`.
fn failing_sink(
    write: impl Fn(&[u8]) -> Result<i64, Thrown> + Send + Sync + 'static,
    metadata: Option<MetadataFn>,
    timed_out_metadata: bool,
) -> PsrStream {
    let methods = FnMethods::new().write(write);
    let methods = match (metadata, timed_out_metadata) {
        (Some(metadata), _) => methods.get_metadata(metadata),
        (None, true) => methods.get_metadata(timed_out(Value::Bool(true))),
        (None, false) => methods,
    };
    FnStream::decorate(&stream_for(""), methods)
}

#[test]
fn test_copy_to_stream_throws_when_write_times_out() {
    let s1 = stream_for("foobaz");
    let s2 = failing_sink(|_| Ok(0), None, true);
    assert_thrown(
        utils::copy_to_stream(&*s1, &*s2, -1),
        TIMEOUT_EXCEPTION,
        "Unable to write to stream: timed out",
    );
}

#[test]
fn test_copy_to_stream_preserves_write_failure_when_metadata_probe_fails() {
    let s1 = stream_for("foobaz");
    let s2 = failing_sink(|_| Ok(0), Some(metadata_fails), false);
    assert_thrown(
        utils::copy_to_stream(&*s1, &*s2, -1),
        "RuntimeException",
        "Unable to write to stream",
    );
}

#[test]
fn test_copy_to_stream_preserves_thrown_write_exception_when_metadata_probe_fails() {
    let s1 = stream_for("foobaz");
    let s2 = failing_sink(
        |_| Err(exception::runtime("write failed")),
        Some(metadata_fails),
        false,
    );
    assert_thrown(
        utils::copy_to_stream(&*s1, &*s2, -1),
        "RuntimeException",
        "write failed",
    );
}

#[test]
fn test_copy_to_stream_ignores_stale_timeout_metadata_after_max_len_is_satisfied() {
    let s1 = FnStream::decorate(
        &stream_for("foobaz"),
        FnMethods::new().get_metadata(timed_out(Value::Bool(true))),
    );
    let s2 = stream_for("");

    assert_eq!(3, utils::copy_to_stream(&*s1, &*s2, 3).unwrap());

    assert_eq!(b"foo", s2.to_php_string().unwrap().as_bytes());
}

#[test]
fn test_copy_to_stream_throws_when_write_fails() {
    let s1 = stream_for("foobaz");
    let s2 = failing_sink(|_| Ok(0), None, false);
    assert_thrown(
        utils::copy_to_stream(&*s1, &*s2, -1),
        "RuntimeException",
        "Unable to write to stream",
    );
}

#[test]
fn test_copy_to_stream_throws_when_write_fails_with_max_len() {
    let s1 = stream_for("foobaz");
    let s2 = failing_sink(|_| Ok(0), None, false);
    assert_thrown(
        utils::copy_to_stream(&*s1, &*s2, 10),
        "RuntimeException",
        "Unable to write to stream",
    );
}

#[test]
fn test_copy_to_stream_throws_when_destination_buffer_stream_reaches_high_water_mark() {
    let source = stream_for("foobaz");
    let dest = BufferStream::new(&Value::Int(3)).unwrap();

    let e = utils::copy_to_stream(&*source, &dest, -1).unwrap_err();
    assert!(exception::instance_of(&e, "RuntimeException"));
    assert_eq!("Unable to write to stream", message(&e));

    // The bytes are buffered even though copyToStream reports failure.
    assert_eq!(b"foobaz", dest.to_php_string().unwrap().as_bytes());
}

#[test]
fn test_copy_to_stream_throws_when_destination_dropping_stream_is_full() {
    let source = stream_for("foobaz");
    let underlying: PsrStream = Arc::new(BufferStream::with_default_hwm());
    let dest = DroppingStream::new(underlying.clone(), 3).unwrap();

    let e = utils::copy_to_stream(&*source, &*dest, -1).unwrap_err();
    assert!(exception::instance_of(&e, "RuntimeException"));
    assert_eq!("Unable to write to stream", message(&e));

    // The destination kept up to maxLength bytes and dropped the rest.
    assert_eq!(b"foo", underlying.to_php_string().unwrap().as_bytes());
}

#[test]
fn test_copy_to_stream_reads_in_chunks_instead_of_all_in_memory() {
    let sizes = Arc::new(Mutex::new(Vec::new()));
    let read_sizes = sizes.clone();
    let s1 = FnStream::new(FnMethods::new().eof(|| Ok(false)).read(move |size| {
        read_sizes.lock().unwrap().push(size);
        Ok(PhpString::from(".".repeat(usize::try_from(size).unwrap())))
    }));
    let s2 = stream_for("");
    assert_eq!(16394, utils::copy_to_stream(&*s1, &*s2, 16394).unwrap());
    s2.seek(0, Whence::Set).unwrap();
    assert_eq!(16394, s2.get_contents().unwrap().as_bytes().len());
    let sizes = sizes.lock().unwrap();
    assert_eq!(8192, sizes[0]);
    assert_eq!(8192, sizes[1]);
    assert_eq!(10, sizes[2]);
}

#[test]
fn test_stops_copy_to_steam_when_read_fails_with_max_len() {
    let s1 = FnStream::decorate(
        &stream_for("foobaz"),
        FnMethods::new().read(|_| Ok(PhpString::default())),
    );
    let s2 = stream_for("");
    assert_eq!(0, utils::copy_to_stream(&*s1, &*s2, 10).unwrap());
    assert_eq!(b"", s2.to_php_string().unwrap().as_bytes());
}

#[test]
fn test_reads_lines() {
    let s = stream_for("foo\nbaz\nbar");
    assert_eq!(b"foo\n", utils::read_line(&*s, None).unwrap().as_bytes());
    assert_eq!(b"baz\n", utils::read_line(&*s, None).unwrap().as_bytes());
    assert_eq!(b"bar", utils::read_line(&*s, None).unwrap().as_bytes());
}

#[test]
fn test_reads_lines_up_to_max_length() {
    let s = stream_for("12345\n");
    assert_eq!(b"123", utils::read_line(&*s, Some(4)).unwrap().as_bytes());
    assert_eq!(b"45\n", utils::read_line(&*s, None).unwrap().as_bytes());
}

#[test]
fn test_read_lines_eof() {
    // Should return empty string on EOF
    let s = stream_for("foo\nbar");
    while !s.eof() {
        utils::read_line(&*s, None).unwrap();
    }
    assert_eq!(b"", utils::read_line(&*s, None).unwrap().as_bytes());
}

#[test]
fn test_reads_line_until_empty_string_returned_from_read() {
    let (reads, eofs) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let (read_count, eof_count) = (reads.clone(), eofs.clone());
    let s = FnStream::new(
        FnMethods::new()
            .read(move |_| {
                let called = read_count.fetch_add(1, Ordering::SeqCst) > 0;
                Ok(PhpString::from(if called { "" } else { "h" }))
            })
            .eof(move || {
                eof_count.fetch_add(1, Ordering::SeqCst);
                Ok(false)
            })
            .get_metadata(|_| Ok(Value::Null)),
    );
    assert_eq!(b"h", utils::read_line(&*s, None).unwrap().as_bytes());
    assert_eq!(2, reads.load(Ordering::SeqCst));
    assert_eq!(2, eofs.load(Ordering::SeqCst));
}

#[test]
fn test_read_line_throws_when_read_times_out() {
    let s = FnStream::new(stalled().get_metadata(timed_out(Value::Bool(true))));
    assert_thrown(
        utils::read_line(&*s, None),
        TIMEOUT_EXCEPTION,
        "Unable to read line from stream: timed out",
    );
}

#[test]
fn test_read_line_ignores_metadata_probe_failure() {
    let s = FnStream::new(stalled().get_metadata(metadata_fails));
    assert_eq!(b"", utils::read_line(&*s, None).unwrap().as_bytes());
}

#[test]
fn test_calculates_hash() {
    let s = stream_for("foobazbar");
    assert_eq!(
        md5(b"foobazbar"),
        utils::hash(&*s, b"md5", false).unwrap().as_bytes()
    );
}

#[test]
fn hash_refuses_an_algorithm_it_does_not_have() {
    let s = stream_for("foobazbar");
    assert_thrown(
        utils::hash(&*s, b"whirlpool", false),
        "Error",
        "not supported by this port",
    );
    assert_thrown(
        utils::hash(&*s, b"no-such-algorithm", false),
        "ValueError",
        "must be a valid hashing algorithm",
    );
}

#[test]
fn test_calculates_hash_throws_when_seek_fails() {
    let s = NoSeekStream::new(stream_for("foobazbar"));
    s.read(2).unwrap();
    assert_thrown(utils::hash(&*s, b"md5", false), "RuntimeException", "");
}

#[test]
fn test_calculates_hash_seeks_to_original_position() {
    let s = stream_for("foobazbar");
    s.seek(4, Whence::Set).unwrap();
    assert_eq!(
        md5(b"foobazbar"),
        utils::hash(&*s, b"md5", false).unwrap().as_bytes()
    );
    assert_eq!(4, s.tell().unwrap());
}

#[test]
fn test_calculates_hash_throws_when_read_times_out() {
    let s = FnStream::new(
        stalled()
            .tell(|| Ok(0))
            .seek(|_, _| Ok(()))
            .get_metadata(timed_out(Value::Bool(true))),
    );
    assert_thrown(
        utils::hash(&*s, b"md5", false),
        TIMEOUT_EXCEPTION,
        "Unable to calculate stream hash: timed out",
    );
}

#[test]
fn test_calculates_hash_stops_when_read_returns_empty_string() {
    let seeks = Arc::new(Mutex::new(Vec::new()));
    let seek_log = seeks.clone();
    let s = FnStream::new(
        stalled()
            .tell(|| Ok(0))
            .get_metadata(timed_out(Value::Bool(false)))
            .seek(move |offset, _| {
                seek_log.lock().unwrap().push(offset);
                Ok(())
            }),
    );
    assert_eq!(
        md5(b""),
        utils::hash(&*s, b"md5", false).unwrap().as_bytes()
    );
    assert_eq!(vec![0], *seeks.lock().unwrap());
}

#[test]
fn test_opens_files_successfully() {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/utils_test.rs");
    let r = utils::try_fopen(file.as_bytes(), b"r").unwrap();
    assert!(stream::is_resource(&Value::Resource(r.clone())));
    stream::fclose(&r).unwrap();
}

#[test]
fn test_throws_exception_not_warning() {
    assert_thrown(
        utils::try_fopen(b"/path/to/does/not/exist", b"r"),
        "RuntimeException",
        "Unable to open /path/to/does/not/exist using mode r",
    );
}

#[test]
fn test_try_fopen_escapes_filename_in_exception() {
    assert_thrown(
        utils::try_fopen(b"/path/to/does\nnot-exist", b"r"),
        "RuntimeException",
        "Unable to open /path/to/does\\x0Anot-exist using mode r: fopen(/path/to/does\\x0Anot-exist): ",
    );
}

#[test]
fn test_try_fopen_escapes_mode_in_exception() {
    assert_thrown(
        utils::try_fopen(b"/path/to/does/not/exist", b"r\n"),
        "RuntimeException",
        "Unable to open /path/to/does/not/exist using mode r\\x0A: ",
    );
}

/// `try_fopen()` of a file of a wrapper that exists for this call only.
fn try_fopen_with(scheme: &str, wrapper: NewWrapper, filename: &[u8]) -> Result<Resource, Thrown> {
    stream_wrapper_register(scheme, "class@anonymous", wrapper).unwrap();
    let result = utils::try_fopen(filename, b"r");
    stream_wrapper_unregister(scheme).unwrap();
    result
}

struct FailingWrapper;

impl UserWrapper for FailingWrapper {
    fn stream_open(&self, _path: &[u8], _mode: &[u8]) -> Answer<bool> {
        Ok(false)
    }
}

/// `userInfoFilenameProvider`.
#[rstest]
#[case::password(
    "psr7-failing-a",
    "://***@host/key?versionId=1#entry",
    "://user:pass@host/key?versionId=1#entry"
)]
#[case::raw_at_sign_in_password("psr7-failing-b", "://***@host/key", "://user:p@ss@host/key")]
#[case::raw_at_sign_and_control_byte_in_password(
    "psr7-failing-c",
    "://***@host/key",
    "://user:p@s\ns@host/key"
)]
fn test_try_fopen_redacts_user_info_in_exception(
    #[case] scheme: &str,
    #[case] expected: &str,
    #[case] filename: &str,
) {
    let error = try_fopen_with(
        scheme,
        |_| Box::new(FailingWrapper),
        format!("{scheme}{filename}").as_bytes(),
    )
    .unwrap_err();

    let expected = format!("{scheme}{expected}");
    let start = format!("Unable to open {expected} using mode r: fopen({expected}): ");
    let message = message(&error);
    assert!(message.starts_with(&start), "{message}");
    assert_eq!("RuntimeException", error.class);
}

/// Its `stream_open()` throws a message with the path.
struct DenyingWrapper;

impl UserWrapper for DenyingWrapper {
    fn stream_open(&self, path: &[u8], _mode: &[u8]) -> Answer<bool> {
        let path = String::from_utf8_lossy(path);
        Err(exception::runtime(format!("Access denied for {path}")).into())
    }
}

#[test]
fn test_try_fopen_redacts_user_info_in_embedded_exception_message() {
    assert_thrown(
        try_fopen_with(
            "psr7-denying",
            |_| Box::new(DenyingWrapper),
            b"psr7-denying://user:pass@host/key",
        ),
        "RuntimeException",
        "Unable to open psr7-denying://***@host/key using mode r: Access denied for psr7-denying://***@host/key",
    );
}

/// Its `stream_open()` raises a warning, then throws.
struct ThrowingWrapper;

impl UserWrapper for ThrowingWrapper {
    fn stream_open(&self, _path: &[u8], _mode: &[u8]) -> Answer<bool> {
        trigger_error("warning", E_USER_WARNING);
        Err(Thrown::new("LogicException", "exception", 0).into())
    }
}

#[test]
fn test_try_fopen_prefers_exception_over_warning_raised_while_opening() {
    let error = try_fopen_with(
        "psr7-throwing",
        |_| Box::new(ThrowingWrapper),
        b"psr7-throwing://host/key",
    )
    .unwrap_err();

    assert_eq!("RuntimeException", error.class);
    assert_eq!(
        "Unable to open psr7-throwing://host/key using mode r: exception",
        message(&error)
    );
    assert_eq!("LogicException", error.previous.unwrap().class);
}

#[test]
fn test_throws_exception_not_value_error() {
    assert_thrown(
        utils::try_fopen(b"", b"r"),
        "RuntimeException",
        "Unable to open  using mode r",
    );
}

/// `tempnam(sys_get_temp_dir(), 'guzzle-psr7-')`.
fn tempnam(test: &str) -> String {
    let path = env::temp_dir().join(format!("guzzle-psr7-{test}-{}", process::id()));
    fs::write(&path, "").unwrap();
    path.to_str().unwrap().to_owned()
}

#[test]
fn test_gets_contents_throw_exception_when_not_readable() {
    let path = tempnam("not-readable");
    let r = stream::fopen(path.as_bytes(), b"w").unwrap().unwrap();
    stream::fwrite(&r, b"hello world!").unwrap();

    assert_thrown(
        utils::try_get_contents(&r),
        "RuntimeException",
        "Unable to read stream contents",
    );
    stream::fclose(&r).unwrap();
    fs::remove_file(path).unwrap();
}

#[test]
fn test_gets_contents_throw_exception_when_c_losed() {
    let path = tempnam("closed");
    let r = stream::fopen(path.as_bytes(), b"r+").unwrap().unwrap();
    stream::fclose(&r).unwrap();

    assert_thrown(
        utils::try_get_contents(&r),
        "RuntimeException",
        "Unable to read stream contents",
    );
    fs::remove_file(path).unwrap();
}

struct DeprecatedWrapper;

impl UserWrapper for DeprecatedWrapper {
    fn stream_open(&self, _path: &[u8], _mode: &[u8]) -> Answer<bool> {
        trigger_error("deprecated", E_USER_DEPRECATED);
        Ok(true)
    }
}

#[test]
fn test_try_fopen_passes_on_deprecations_raised_while_opening() {
    stream_wrapper_register("psr7-deprecated", "class@anonymous", |_| {
        Box::new(DeprecatedWrapper)
    })
    .unwrap();
    let (resource, passed_on) =
        passed_on(|| utils::try_fopen(b"psr7-deprecated://stream", b"r").unwrap());
    stream_wrapper_unregister("psr7-deprecated").unwrap();

    assert!(resource.is_open());
    assert_eq!(["deprecated"], passed_on.as_slice());
}

/// `resourceRaisingOnRead($raise)`: its first read calls `raise`.
fn resource_raising_on_read(raise: fn()) -> Resource {
    let source = stream_for("contents");
    let raised = AtomicBool::new(false);
    let read_source = source.clone();
    let methods = FnMethods::new().read(move |length| {
        if !raised.swap(true, Ordering::Relaxed) {
            raise();
        }
        read_source.read(length)
    });
    StreamWrapper::get_resource(FnStream::decorate(&source, methods)).unwrap()
}

#[rstest]
#[case::deprecation(|| trigger_error("raised", E_USER_DEPRECATED))]
#[case::silenced_warning(|| silence(|| trigger_error("raised", E_USER_WARNING)))]
fn test_try_get_contents_passes_on_errors_that_are_not_failures(#[case] raise: fn()) {
    let resource = resource_raising_on_read(raise);
    let (contents, passed_on) = passed_on(|| utils::try_get_contents(&resource).unwrap());
    stream::fclose(&resource).unwrap();

    assert_eq!(b"contents", contents.as_bytes());
    assert_eq!(["raised"], passed_on.as_slice());
}

#[test]
fn test_try_get_contents_passes_on_errors_raised_in_other_fibers() {
    let (contents, passed_on) = passed_on(|| {
        let fiber = Fiber::start(|fiber| {
            let source = stream_for("contents");
            let inner = Arc::clone(&source);
            let methods = FnMethods::new().read(move |length| {
                fiber.suspend();
                inner.read(length)
            });
            let resource = StreamWrapper::get_resource(FnStream::decorate(&source, methods));
            let contents = utils::try_get_contents(&resource.unwrap()).unwrap();
            contents.as_bytes().to_vec()
        });
        trigger_error("unrelated", E_USER_WARNING);
        fiber.finish()
    });

    assert_eq!(b"contents", contents.as_slice());
    assert_eq!(["unrelated"], passed_on.as_slice());
}

#[test]
fn test_try_get_contents_throws_on_warnings_raised_while_reading() {
    let resource = resource_raising_on_read(|| trigger_error("raised", E_USER_WARNING));
    let (result, passed_on) = passed_on(|| utils::try_get_contents(&resource));

    assert_thrown(
        result,
        "RuntimeException",
        "Unable to read stream contents: raised",
    );
    assert_eq!(passed_on, [""; 0]);
    stream::fclose(&resource).unwrap();
}

#[test]
fn test_try_get_contents_throws_when_the_call_itself_is_silenced() {
    let path = tempnam("silenced");
    let r = stream::fopen(path.as_bytes(), b"w").unwrap().unwrap();

    assert_thrown(
        silence(|| utils::try_get_contents(&r)),
        "RuntimeException",
        "Unable to read stream contents",
    );
    stream::fclose(&r).unwrap();
    fs::remove_file(path).unwrap();
}

/// `stream_get_contents()` gives `contents`, and the stream timed out.
fn timed_out_contents(contents: Result<Option<Vec<u8>>, Thrown>) -> Thrown {
    let mock = StreamMock {
        contents,
        timed_out: true,
        ..StreamMock::default()
    };
    let e = utils::try_get_contents(&mock.resource()).unwrap_err();
    assert_eq!(TIMEOUT_EXCEPTION, e.class);
    assert_eq!("Unable to read stream contents: timed out", message(&e));
    e
}

#[test]
fn test_try_get_contents_throws_timeout_when_read_returns_false_and_resource_timed_out() {
    timed_out_contents(Ok(None));
}

#[test]
fn test_try_get_contents_throws_timeout_when_partial_read_times_out() {
    timed_out_contents(Ok(Some(b"partial".to_vec())));
}

#[test]
fn test_try_get_contents_wraps_read_failure_when_resource_timed_out() {
    let previous = exception::new("ErrorException", "read failed");
    let e = timed_out_contents(Err(previous.clone()));
    assert_eq!(Some(&previous), e.previous.as_deref());
}

#[test]
fn test_creates_uri_for_value() {
    assert!(uri::is_guzzle_uri(&utils::uri_for("/foo").unwrap()));
    let foo: PsrUri = Uri::new(b"/foo").unwrap();
    assert!(uri::is_guzzle_uri(&utils::uri_for(foo).unwrap()));
}

#[test]
fn test_validates_uri() {
    assert_thrown(
        utils::uri_for(Value::Array(PhpArray::new())),
        "InvalidArgumentException",
        "",
    );
}

/// This file.
const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/utils_test.rs");

/// `$stream instanceof Stream`: a `Stream` reports the URI of its
/// resource, a `PumpStream` has no metadata.
fn is_stream(stream: &PsrStream) -> bool {
    matches!(stream.get_metadata(Some(b"uri")), Value::String(_))
}

#[test]
fn test_keeps_position_of_resource() {
    let h = stream::fopen(FILE.as_bytes(), b"r").unwrap().unwrap();
    stream::fseek(&h, 10, 0).unwrap();
    let stream = utils::stream_for(h.into(), &PhpArray::new()).unwrap();
    assert_eq!(10, stream.tell().unwrap());
    stream.close().unwrap();
}

#[test]
fn test_creates_with_factory() {
    let stream = stream_for("foo");
    assert!(is_stream(&stream));
    assert_eq!(b"foo", stream.get_contents().unwrap().as_bytes());
    stream.close().unwrap();
}

#[test]
fn test_factory_creates_from_empty_string() {
    let s = utils::stream_for("".into(), &PhpArray::new()).unwrap();
    assert!(is_stream(&s));
}

#[test]
fn test_factory_creates_from_null() {
    let s = utils::stream_for(Value::Null.into(), &PhpArray::new()).unwrap();
    assert!(is_stream(&s));
}

#[test]
fn test_factory_creates_from_resource() {
    let r = stream::fopen(FILE.as_bytes(), b"r").unwrap().unwrap();
    let s = utils::stream_for(r.into(), &PhpArray::new()).unwrap();
    assert!(is_stream(&s));
    assert_eq!(
        fs::read(FILE).unwrap(),
        s.to_php_string().unwrap().as_bytes()
    );
}

#[test]
fn test_factory_creates_from_object_with_to_string() {
    let r = StringableObject::object("GuzzleHttp\\Tests\\Psr7\\HasToString", "foo");
    let s = utils::stream_for(r.into(), &PhpArray::new()).unwrap();
    assert!(is_stream(&s));
    assert_eq!(b"foo", s.to_php_string().unwrap().as_bytes());
}

/// What a `\Closure` throws comes out of `read()`, as the same object.
#[test]
fn exception_of_a_closure_source() {
    let exception = StdClass::object(PhpArray::new());
    let object = exception.as_object().unwrap().clone();
    let closure = Closure::throwing_object(move |_| {
        Err(exception::runtime("no data").with_object(object.clone()))
    });
    let stream = utils::stream_for(closure.into(), &PhpArray::new()).unwrap();

    let e = stream.read(1).unwrap_err();
    assert_eq!(exception::runtime("no data"), e);
    assert!(Value::Object(e.object.unwrap()).identical(&exception));
}

#[test]
fn test_factory_treats_callable_string_as_string_body() {
    let s = stream_for("strlen");
    assert!(is_stream(&s));
    assert_eq!(b"strlen", s.get_contents().unwrap().as_bytes());
}

/// The source of the callable tests: `'foo'`, then `false`.
fn foo_then_false() -> StreamSource {
    let mut chunks = vec![Some(PhpString::from("foo")), None].into_iter();
    StreamSource::Callable(Box::new(move |_| Ok(chunks.next().flatten())))
}

#[test]
fn test_factory_creates_from_callable_array() {
    // [$source, 'read']
    let s = utils::stream_for(foo_then_false(), &PhpArray::new()).unwrap();
    assert!(!is_stream(&s));
    assert_eq!(b"foo", s.get_contents().unwrap().as_bytes());
}

#[test]
fn test_factory_creates_from_invokable_object() {
    let s = utils::stream_for(foo_then_false(), &PhpArray::new()).unwrap();
    assert!(!is_stream(&s));
    assert_eq!(b"foo", s.get_contents().unwrap().as_bytes());
}

#[test]
fn test_create_passes_through() {
    let s = stream_for("foo");
    assert!(Arc::ptr_eq(
        &s,
        &utils::stream_for(s.clone().into(), &PhpArray::new()).unwrap()
    ));
}

#[test]
fn test_throws_exception_for_unknown() {
    assert_thrown(
        utils::stream_for(StdClass::object(PhpArray::new()).into(), &PhpArray::new()),
        "InvalidArgumentException",
        "",
    );
}

/// `['metadata' => [$key => $value]]`, with `size` if given.
fn options(metadata: Option<(&str, Value)>, size: Option<Value>) -> PhpArray {
    let mut options = PhpArray::new();
    if let Some((key, value)) = metadata {
        let mut m = PhpArray::new();
        m.insert(key, value);
        options.insert("metadata", Value::Array(m));
    }
    if let Some(size) = size {
        options.insert("size", size);
    }
    options
}

#[test]
fn test_returns_custom_metadata() {
    let s = utils::stream_for("foo".into(), &options(Some(("hwm", Value::Int(3))), None)).unwrap();
    assert_eq!(Value::Int(3), s.get_metadata(Some(b"hwm")));
    let Value::Array(metadata) = s.get_metadata(None) else {
        panic!("metadata is no array");
    };
    assert!(metadata.get(&"hwm".into()).is_some());
}

#[test]
fn test_custom_uri_metadata_does_not_affect_stream_size() {
    let s = utils::stream_for(
        "foo".into(),
        &options(Some(("uri", Value::Array(PhpArray::new()))), None),
    )
    .unwrap();
    assert_eq!(Value::Array(PhpArray::new()), s.get_metadata(Some(b"uri")));
    assert_eq!(Some(3), s.get_size().unwrap());
}

#[test]
fn test_can_set_size() {
    let s = utils::stream_for("".into(), &options(None, Some(Value::Int(10)))).unwrap();
    assert_eq!(Some(10), s.get_size().unwrap());
}

#[rstest]
#[case::negative_integer(Value::Int(-1))]
#[case::string_integer(Value::from("10"))]
#[case::float(Value::Float(10.0))]
fn test_stream_for_rejects_invalid_size_option(#[case] size: Value) {
    assert_thrown(
        utils::stream_for("".into(), &options(None, Some(size))),
        "InvalidArgumentException",
        "Stream size must be a non-negative integer or null",
    );
}

#[rstest]
#[case::int(Value::Int(1))]
#[case::float(Value::Float(1.5))]
#[case::bool(Value::Bool(true))]
#[case::nan(Value::Float(f64::NAN))]
#[case::inf(Value::Float(f64::INFINITY))]
#[case::neg_inf(Value::Float(f64::NEG_INFINITY))]
fn test_stream_for_rejects_non_string_scalar(#[case] value: Value) {
    assert_thrown(
        utils::stream_for(value.into(), &PhpArray::new()),
        "InvalidArgumentException",
        "Cannot create a stream from",
    );
}

/// `streamFor(new \ArrayIterator($values))`.
fn iterator_stream(values: Vec<Value>) -> PsrStream {
    let iterator = values.into_iter().map(Ok);
    utils::stream_for(StreamSource::Iterator(Box::new(iterator)), &PhpArray::new()).unwrap()
}

/// The same with the `\Iterator` as a PHP object.
#[test]
fn iterator_and_callable_objects_are_stream_sources() {
    let object = |value| utils::stream_for(StreamSource::Value(value), &PhpArray::new()).unwrap();
    let values = PhpArray::list(["foo".into(), "bar".into()]);
    let stream = object(Value::new_object(ArrayIterator::new(values)));
    assert_eq!(b"foobar", stream.get_contents().unwrap().as_bytes());

    // A generator is read from its position on.
    let pairs = ["a", "b", "c"].map(|value| Ok((Value::Null, Value::from(value))));
    let generator = Generator::object(pairs.into_iter());
    let Value::Object(position) = &generator else {
        panic!()
    };
    let mut iterator = position.iterator().unwrap().unwrap();
    assert!(iterator.valid().unwrap());
    iterator.next().unwrap();
    let stream = object(generator.clone());
    assert_eq!(b"bc", stream.get_contents().unwrap().as_bytes());
}

#[test]
fn test_can_create_iterator_based_stream() {
    let p = iterator_stream(vec!["foo".into(), "bar".into(), "123".into()]);
    assert!(!is_stream(&p));
    assert_eq!(b"foo", p.read(3).unwrap().as_bytes());
    assert!(!p.eof());
    assert_eq!(b"b", p.read(1).unwrap().as_bytes());
    assert_eq!(b"a", p.read(1).unwrap().as_bytes());
    assert_eq!(b"r12", p.read(3).unwrap().as_bytes());
    assert!(!p.eof());
    assert_eq!(b"3", p.get_contents().unwrap().as_bytes());
    assert!(p.eof());
    assert_eq!(9, p.tell().unwrap());
}

#[test]
fn test_iterator_based_stream_does_not_treat_false_as_eof() {
    let stream = iterator_stream(vec![Value::Bool(false), "x".into()]);
    assert_eq!(b"x", stream.get_contents().unwrap().as_bytes());
}

#[test]
fn test_iterator_based_stream_does_not_treat_null_as_eof() {
    let stream = iterator_stream(vec![Value::Null, "x".into()]);
    assert_eq!(b"x", stream.get_contents().unwrap().as_bytes());
}

#[test]
fn test_iterator_based_stream_casts_scalar_values_to_strings() {
    let stream = iterator_stream(vec![
        Value::Int(1),
        Value::Float(2.5),
        Value::Bool(true),
        Value::Bool(false),
        "x".into(),
    ]);
    assert_eq!(b"12.51x", stream.get_contents().unwrap().as_bytes());
}

#[test]
fn test_iterator_based_stream_casts_stringable_objects_to_strings() {
    let value = StringableObject::object("class@anonymous", "foo");
    let stream = iterator_stream(vec![value, "bar".into()]);
    assert_eq!(b"foobar", stream.get_contents().unwrap().as_bytes());
}

#[test]
fn test_iterator_based_stream_skips_empty_converted_chunks() {
    let empty_stringable = StringableObject::object("class@anonymous", "");
    let stream = iterator_stream(vec![
        "".into(),
        Value::Bool(false),
        Value::Null,
        empty_stringable,
        "foo".into(),
        "".into(),
        "bar".into(),
        Value::Null,
    ]);
    assert_eq!(b"foobar", stream.get_contents().unwrap().as_bytes());
    assert!(stream.eof());
}

#[test]
fn test_iterator_based_stream_terminates_when_only_empty_converted_chunks_are_yielded() {
    let stream = iterator_stream(vec!["".into(), Value::Bool(false), Value::Null]);
    assert_eq!(b"", stream.get_contents().unwrap().as_bytes());
    assert!(stream.eof());
}

#[test]
fn test_callable_stream_close_clears_buffered_bytes() {
    let stream = utils::stream_for(
        StreamSource::Callable(Box::new(|_| Ok(Some(PhpString::from("abc"))))),
        &PhpArray::new(),
    )
    .unwrap();
    assert_eq!(b"a", stream.read(1).unwrap().as_bytes());
    stream.close().unwrap();
    assert_eq!(b"", stream.read(10).unwrap().as_bytes());
    assert!(stream.eof());
}

#[test]
fn test_iterator_stream_close_clears_buffered_bytes() {
    let stream = iterator_stream(vec!["abc".into()]);
    assert_eq!(b"a", stream.read(1).unwrap().as_bytes());
    stream.close().unwrap();
    assert_eq!(b"", stream.read(10).unwrap().as_bytes());
    assert!(stream.eof());
}

#[test]
fn test_iterator_based_stream_rejects_array_values() {
    let stream = iterator_stream(vec![Value::Array(PhpArray::list([Value::from("x")]))]);
    assert_thrown(
        stream.get_contents(),
        "UnexpectedValueException",
        "Iterator must yield scalar, null, or stringable values",
    );
}

#[test]
fn test_iterator_based_stream_rejects_non_stringable_objects() {
    let stream = iterator_stream(vec![StdClass::object(PhpArray::new())]);
    assert_thrown(
        stream.get_contents(),
        "UnexpectedValueException",
        "Iterator must yield scalar, null, or stringable values",
    );
}

#[rstest]
#[case::nan(f64::NAN)]
#[case::inf(f64::INFINITY)]
#[case::neg_inf(f64::NEG_INFINITY)]
fn test_iterator_based_stream_rejects_non_finite_float_values(#[case] value: f64) {
    let stream = iterator_stream(vec![Value::Float(value)]);
    assert_thrown(
        stream.get_contents(),
        "UnexpectedValueException",
        "Iterator must not yield non-finite float values",
    );
}

#[test]
fn test_iterator_based_stream_rejects_non_finite_float_after_valid_chunks() {
    let stream = iterator_stream(vec!["foo".into(), Value::Float(f64::NAN)]);
    assert_thrown(
        stream.get_contents(),
        "UnexpectedValueException",
        "Iterator must not yield non-finite float values",
    );
}

/// `new Request($method, $uri, $headers)`.
fn request(uri: &str, headers: &PhpArray) -> Request {
    Request::new(b"GET", uri, headers, None, b"1.1").unwrap()
}

fn get(uri: &str) -> Request {
    request(uri, &PhpArray::new())
}

fn uri(uri: &str) -> PsrUri {
    Uri::new(uri.as_bytes()).unwrap()
}

/// `[$key => $value]`.
fn pair(key: &str, value: Value) -> PhpArray {
    let mut array = PhpArray::new();
    array.insert(key, value);
    array
}

fn changes() -> ModifyRequestChanges {
    ModifyRequestChanges::new()
}

fn line(request: &Request, name: &str) -> Vec<u8> {
    request.get_header_line(name.as_bytes()).as_bytes().to_vec()
}

/// `assertSame($r1, $r2)` for a value type: the same state, URI and body.
fn is_same(r1: &impl RequestInterface, r2: &impl RequestInterface) -> bool {
    r1.get_method() == r2.get_method()
        && Arc::ptr_eq(&r1.get_uri(), &r2.get_uri())
        && r1.get_headers() == r2.get_headers()
        && r1.get_protocol_version() == r2.get_protocol_version()
        && Arc::ptr_eq(&r1.get_body(), &r2.get_body())
}

/// `createMock(UriInterface::class)` with `getHost`, `getPort` and
/// `getScheme` configured, or a `Uri` subclass overriding `getHost`
/// (`inner` set): the rest gives a mock's defaults or `inner`'s parts.
#[derive(Default)]
struct CustomUri {
    inner: Option<PsrUri>,
    scheme: &'static [u8],
    host: &'static [u8],
    port: Option<i64>,
}

impl CustomUri {
    fn part(&self, f: impl Fn(&PsrUri) -> PhpString) -> PhpString {
        self.inner.as_ref().map_or_else(PhpString::default, f)
    }

    fn other() -> PsrUri {
        Arc::new(Self::default())
    }
}

impl UriInterface for CustomUri {
    fn get_scheme(&self) -> PhpString {
        self.inner
            .as_ref()
            .map_or_else(|| PhpString::from(self.scheme), |u| u.get_scheme())
    }
    fn get_authority(&self) -> PhpString {
        self.part(|u| u.get_authority())
    }
    fn get_user_info(&self) -> PhpString {
        self.part(|u| u.get_user_info())
    }
    fn get_host(&self) -> PhpString {
        PhpString::from(self.host)
    }
    fn get_port(&self) -> Option<i64> {
        self.inner.as_ref().map_or(self.port, |u| u.get_port())
    }
    fn get_path(&self) -> PhpString {
        self.part(|u| u.get_path())
    }
    fn get_query(&self) -> PhpString {
        self.part(|u| u.get_query())
    }
    fn get_fragment(&self) -> PhpString {
        self.part(|u| u.get_fragment())
    }
    fn with_scheme(&self, _: &[u8]) -> Result<PsrUri, Thrown> {
        Ok(Self::other())
    }
    fn with_user_info(&self, _: &[u8], _: Option<&[u8]>) -> Result<PsrUri, Thrown> {
        Ok(Self::other())
    }
    fn with_host(&self, _: &[u8]) -> Result<PsrUri, Thrown> {
        Ok(Self::other())
    }
    fn with_port(&self, _: Option<i64>) -> Result<PsrUri, Thrown> {
        Ok(Self::other())
    }
    fn with_path(&self, _: &[u8]) -> Result<PsrUri, Thrown> {
        Ok(Self::other())
    }
    fn with_query(&self, _: &[u8]) -> Result<PsrUri, Thrown> {
        Ok(Self::other())
    }
    fn with_fragment(&self, _: &[u8]) -> PsrUri {
        Self::other()
    }
    fn to_php_string(&self) -> PhpString {
        self.part(|u| u.to_php_string())
    }
}

#[test]
fn test_can_modify_request_with_uri() {
    let r1 = get("http://foo.com");
    let r2 = utils::modify_request(&r1, changes().with("uri", uri("http://www.foo.com"))).unwrap();
    assert_eq!(
        b"http://www.foo.com",
        r2.get_uri().to_php_string().as_bytes()
    );
    assert_eq!(b"www.foo.com".to_vec(), line(&r2, "host"));
}

#[test]
fn test_can_modify_request_with_uri_and_port() {
    let r1 = get("http://foo.com:8000");
    let r2 =
        utils::modify_request(&r1, changes().with("uri", uri("http://www.foo.com:8000"))).unwrap();
    assert_eq!(
        b"http://www.foo.com:8000",
        r2.get_uri().to_php_string().as_bytes()
    );
    assert_eq!(b"www.foo.com:8000".to_vec(), line(&r2, "host"));
}

#[test]
fn test_can_modify_request_with_uri_and_zero_port() {
    let r1 = get("http://foo.com");
    let zero = uri("http://www.foo.com").with_port(Some(0)).unwrap();
    let r2 = utils::modify_request(&r1, changes().with("uri", zero)).unwrap();
    assert_eq!(
        b"http://www.foo.com:0",
        r2.get_uri().to_php_string().as_bytes()
    );
    assert_eq!(b"www.foo.com:0".to_vec(), line(&r2, "host"));
}

#[test]
fn test_can_modify_request_with_uri_and_non_http_scheme_port() {
    let r1 = get("http://foo.com");
    let r2 =
        utils::modify_request(&r1, changes().with("uri", uri("ws://www.foo.com:8080"))).unwrap();
    assert_eq!(
        b"ws://www.foo.com:8080",
        r2.get_uri().to_php_string().as_bytes()
    );
    assert_eq!(b"www.foo.com:8080".to_vec(), line(&r2, "host"));
}

#[test]
fn test_modify_request_rejects_invalid_uri_host_from_custom_uri() {
    let mock: PsrUri = Arc::new(CustomUri {
        host: b"foo\nbar",
        ..CustomUri::default()
    });
    assert_thrown(
        utils::modify_request(&get("/"), changes().with("uri", mock)),
        "InvalidArgumentException",
        "",
    );
}

#[test]
fn test_modify_request_omits_default_port_from_custom_uri() {
    let mock: PsrUri = Arc::new(CustomUri {
        scheme: b"http",
        host: b"www.foo.com",
        port: Some(80),
        ..CustomUri::default()
    });
    let r2 = utils::modify_request(&get("/"), changes().with("uri", mock)).unwrap();
    assert_eq!(b"www.foo.com".to_vec(), line(&r2, "host"));
}

#[test]
fn test_can_modify_request_with_falsey_uri_host() {
    let r1 = get("http://foo.com");
    let r2 = utils::modify_request(&r1, changes().with("uri", uri("http://0"))).unwrap();
    assert_eq!(b"http://0", r2.get_uri().to_php_string().as_bytes());
    assert_eq!(b"0".to_vec(), line(&r2, "host"));
}

#[test]
fn test_can_modify_request_with_case_insensitive_header() {
    let r1 = request("http://foo.com", &pair("User-Agent", "foo".into()));
    let r2 = utils::modify_request(
        &r1,
        changes().with("set_headers", pair("User-agent", "bar".into())),
    )
    .unwrap();
    assert_eq!(b"bar".to_vec(), line(&r2, "User-Agent"));
    assert_eq!(b"bar".to_vec(), line(&r2, "User-agent"));
}

#[test]
fn test_returns_uri_as_is_when_no_changes() {
    let r1 = get("http://foo.com");
    let r2 = utils::modify_request(
        &r1,
        changes().with("set_headers", pair("foo", "bar".into())),
    )
    .unwrap();
    assert!(!is_same(&r1, &r2));
    assert_eq!(b"bar".to_vec(), line(&r2, "foo"));
}

#[test]
fn test_removes_headers_from_message() {
    let r1 = request("http://foo.com", &pair("foo", "bar".into()));
    let r2 = utils::modify_request(
        &r1,
        changes().with("remove_headers", PhpArray::list([Value::from("foo")])),
    )
    .unwrap();
    assert!(!is_same(&r1, &r2));
    assert!(!r2.has_header(b"foo"));
}

#[test]
fn test_adds_query_to_uri() {
    let r1 = get("http://foo.com");
    let r2 = utils::modify_request(&r1, changes().with("query", "foo=bar")).unwrap();
    assert!(!is_same(&r1, &r2));
    assert_eq!(b"foo=bar", r2.get_uri().get_query().as_bytes());
}

/// `customUri($uri)`: an anonymous subclass of `Uri`.
fn custom_uri(uri: &str) -> PsrUri {
    Uri::subclass("GuzzleHttp\\Psr7\\Uri@anonymous", uri.as_bytes()).unwrap()
}

/// `customStream($contents)`: an anonymous subclass of `Stream`.
fn custom_stream(contents: &str) -> PsrStream {
    let resource = utils::try_fopen(b"php://temp", b"r+").unwrap();
    stream::fwrite(&resource, contents.as_bytes()).unwrap();
    stream::rewind(&resource).unwrap();
    Stream::new(&Value::Resource(resource), &PhpArray::new()).unwrap()
}

#[test]
fn test_modify_request_preserves_provided_uri_implementation() {
    let custom = custom_uri("http://www.example.com/path");
    let modified = utils::modify_request(
        &get("http://example.com"),
        changes().with("uri", custom.clone()),
    )
    .unwrap();
    assert!(Arc::ptr_eq(&custom, &modified.get_uri()));
    assert_eq!(b"www.example.com".to_vec(), line(&modified, "Host"));
    assert_eq!(
        b"http://www.example.com/path",
        modified.get_uri().to_php_string().as_bytes()
    );
}

#[test]
fn test_modify_request_preserves_provided_uri_implementation_when_changing_query() {
    let custom = custom_uri("http://www.example.com/path");
    let modified = utils::modify_request(
        &get("http://example.com"),
        changes().with("uri", custom.clone()).with("query", "a=b"),
    )
    .unwrap();
    assert_eq!(uri::class_of(&custom), uri::class_of(&modified.get_uri()));
    assert_eq!(b"www.example.com".to_vec(), line(&modified, "Host"));
    assert_eq!(
        b"http://www.example.com/path?a=b",
        modified.get_uri().to_php_string().as_bytes()
    );
}

#[test]
fn test_modify_request_preserves_existing_uri_implementation_when_changing_query() {
    let custom = custom_uri("http://example.com/path");
    let request = Request::new(b"GET", custom.clone(), &PhpArray::new(), None, b"1.1").unwrap();
    let modified = utils::modify_request(&request, changes().with("query", "a=b")).unwrap();
    assert_eq!(uri::class_of(&custom), uri::class_of(&modified.get_uri()));
    assert_eq!(
        b"http://example.com/path?a=b",
        modified.get_uri().to_php_string().as_bytes()
    );
    assert_eq!(b"", custom.get_query().as_bytes());
}

#[test]
fn test_modify_request_preserves_provided_stream_implementation_for_body() {
    let body = custom_stream("payload");
    let modified = utils::modify_request(
        &get("http://example.com"),
        changes().with("body", body.clone()),
    )
    .unwrap();
    assert!(Arc::ptr_eq(&body, &modified.get_body()));
    assert_eq!(
        b"payload",
        modified.get_body().to_php_string().unwrap().as_bytes()
    );
}

#[test]
fn test_modify_request_preserves_request_uri_and_body_implementations_together() {
    // customRequest(): a Request subclass changing nothing is a Request;
    // modifyRequest() gives the type it is given.
    let request = Request::new(
        b"GET",
        custom_uri("http://example.com/original"),
        &PhpArray::new(),
        None,
        b"1.1",
    )
    .unwrap();
    let custom = custom_uri("http://www.example.com/path");
    let body = custom_stream("payload");
    let modified: Request = utils::modify_request(
        &request,
        changes()
            .with("method", "POST")
            .with("uri", custom.clone())
            .with("query", "a=b")
            .with("set_headers", pair("X-Test", "1".into()))
            .with("body", body.clone())
            .with("version", "2"),
    )
    .unwrap();
    assert_eq!(uri::class_of(&custom), uri::class_of(&modified.get_uri()));
    assert_eq!(b"POST", modified.get_method().as_bytes());
    assert_eq!(
        b"http://www.example.com/path?a=b",
        modified.get_uri().to_php_string().as_bytes()
    );
    assert_eq!(b"www.example.com".to_vec(), line(&modified, "Host"));
    assert_eq!(b"1".to_vec(), line(&modified, "X-Test"));
    assert!(Arc::ptr_eq(&body, &modified.get_body()));
    assert_eq!(
        b"payload",
        modified.get_body().to_php_string().unwrap().as_bytes()
    );
    assert_eq!(b"2", modified.get_protocol_version().as_bytes());
    assert_eq!(b"GET", request.get_method().as_bytes());
    assert_eq!(
        b"http://example.com/original",
        request.get_uri().to_php_string().as_bytes()
    );
    assert!(!request.has_header(b"X-Test"));
}

#[test]
fn test_modify_request_converts_body_with_stream_for() {
    let modified = utils::modify_request(
        &get("http://example.com"),
        changes().with("body", "payload"),
    )
    .unwrap();
    assert_eq!(
        b"payload",
        modified.get_body().to_php_string().unwrap().as_bytes()
    );
}

#[test]
fn test_modify_request_converts_callable_array_body_with_stream_for() {
    let mut chunks = vec![Some(PhpString::from("payload")), None].into_iter();
    let source = StreamSource::Callable(Box::new(move |_| Ok(chunks.next().flatten())));
    let modified =
        utils::modify_request(&get("http://example.com"), changes().with("body", source)).unwrap();
    assert!(!is_stream(&modified.get_body()));
    assert_eq!(
        b"payload",
        modified.get_body().get_contents().unwrap().as_bytes()
    );
}

#[test]
fn test_modify_request_converts_stringable_body_with_stream_for() {
    let body = StringableObject::object("GuzzleHttp\\Tests\\Psr7\\HasToString", "foo");
    let modified =
        utils::modify_request(&get("http://example.com"), changes().with("body", body)).unwrap();
    assert_eq!(
        b"foo",
        modified.get_body().get_contents().unwrap().as_bytes()
    );
}

#[test]
fn test_modify_request_treats_callable_string_body_as_string() {
    let modified =
        utils::modify_request(&get("http://example.com"), changes().with("body", "strlen"))
            .unwrap();
    assert!(is_stream(&modified.get_body()));
    assert_eq!(
        b"strlen",
        modified.get_body().get_contents().unwrap().as_bytes()
    );
}

#[test]
fn test_modify_request_readds_host_header_when_final_headers_do_not_contain_host() {
    let request = get("http://example.com").without_header(b"Host");
    let modified = utils::modify_request(
        &request,
        changes().with("set_headers", pair("X-Test", "1".into())),
    )
    .unwrap();
    assert_eq!(b"example.com".to_vec(), line(&modified, "Host"));
    assert_eq!(b"1".to_vec(), line(&modified, "X-Test"));
}

#[test]
fn test_modify_request_validates_readded_host_from_custom_uri() {
    let custom: PsrUri = Arc::new(CustomUri {
        inner: Some(uri("http://safe.example/")),
        host: b"ex%2Fample.com",
        ..CustomUri::default()
    });
    let request = request("http://safe.example/", &pair("Host", "safe.example".into()))
        .with_uri(custom, true)
        .unwrap()
        .without_header(b"Host");
    assert_thrown(
        utils::modify_request(
            &request,
            changes().with("set_headers", pair("X-Test", "1".into())),
        ),
        "InvalidArgumentException",
        "Invalid host",
    );
}

#[rstest]
#[case::canonical("Host")]
#[case::lowercase("host")]
#[case::uppercase("HOST")]
#[case::mixed_case("HoSt")]
fn test_modify_request_rejects_uri_and_explicit_host_header(#[case] host_header: &str) {
    assert_thrown(
        utils::modify_request(
            &get("http://foo.com"),
            changes()
                .with("uri", uri("http://bar.com"))
                .with("set_headers", pair(host_header, "custom".into())),
        ),
        "InvalidArgumentException",
        "Cannot modify request with both a URI containing a host and an explicit Host header.",
    );
}

#[test]
fn test_modify_request_rejects_falsey_uri_host_and_explicit_host_header() {
    assert_thrown(
        utils::modify_request(
            &get("http://foo.com"),
            changes()
                .with("uri", uri("http://0"))
                .with("set_headers", pair("host", "custom".into())),
        ),
        "InvalidArgumentException",
        "Cannot modify request with both a URI containing a host and an explicit Host header.",
    );
}

#[test]
fn test_modify_request_can_set_explicit_host_header_without_uri_change() {
    let modified = utils::modify_request(
        &get("http://foo.com"),
        changes().with("set_headers", pair("host", "custom".into())),
    )
    .unwrap();
    assert_eq!(b"custom".to_vec(), line(&modified, "Host"));
}

#[test]
fn test_modify_request_can_set_explicit_host_header_with_relative_uri_change() {
    let modified = utils::modify_request(
        &get("http://foo.com"),
        changes()
            .with("uri", uri("/relative"))
            .with("set_headers", pair("host", "custom".into())),
    )
    .unwrap();
    assert_eq!(b"custom".to_vec(), line(&modified, "Host"));
    assert_eq!(b"/relative", modified.get_uri().to_php_string().as_bytes());
}

#[test]
fn test_modify_request_preserves_numeric_header_names() {
    let request = request("http://example.com", &pair("123", "old".into()));
    let modified = utils::modify_request(
        &request,
        changes().with("set_headers", pair("X-Test", "1".into())),
    )
    .unwrap();
    assert_eq!(b"old".to_vec(), line(&modified, "123"));
    assert_eq!(b"1".to_vec(), line(&modified, "X-Test"));
}

#[test]
fn test_modify_request_replaces_numeric_header_names() {
    let request = request("http://example.com", &pair("123", "old".into()));
    let modified = utils::modify_request(
        &request,
        changes().with("set_headers", pair("123", "new".into())),
    )
    .unwrap();
    assert_eq!(b"new".to_vec(), line(&modified, "123"));
}

#[test]
fn test_modify_request_removes_numeric_header_names() {
    let request = request("http://example.com", &pair("123", "old".into()));
    let modified = utils::modify_request(
        &request,
        changes().with("remove_headers", PhpArray::list([Value::from("123")])),
    )
    .unwrap();
    assert!(!modified.has_header(b"123"));
}

/// The cases of `providesInvalidModifyRequestChanges()`: the key and
/// value of the change.
#[rstest]
#[case::method_null(
    "method",
    Value::Null,
    "Utils::modifyRequest() change \"method\" must be string; null provided."
)]
#[case::method_int(
    "method",
    Value::Int(123),
    "Utils::modifyRequest() change \"method\" must be string; int provided."
)]
#[case::uri_null(
    "uri",
    Value::Null,
    "Utils::modifyRequest() change \"uri\" must be UriInterface; null provided."
)]
#[case::uri_string(
    "uri",
    Value::from("http://example.com"),
    "Utils::modifyRequest() change \"uri\" must be UriInterface; string provided."
)]
#[case::query_null(
    "query",
    Value::Null,
    "Utils::modifyRequest() change \"query\" must be string; null provided."
)]
#[case::query_int(
    "query",
    Value::Int(123),
    "Utils::modifyRequest() change \"query\" must be string; int provided."
)]
#[case::version_null(
    "version",
    Value::Null,
    "Utils::modifyRequest() change \"version\" must be string; null provided."
)]
#[case::version_int(
    "version",
    Value::Int(2),
    "Utils::modifyRequest() change \"version\" must be string; int provided."
)]
#[case::body_null(
    "body",
    Value::Null,
    "Utils::modifyRequest() change \"body\" must be resource|string|StreamInterface|callable|\\Iterator|\\Stringable; null provided."
)]
#[case::set_headers_null(
    "set_headers",
    Value::Null,
    "Utils::modifyRequest() change \"set_headers\" must be array<array-key, string|non-empty-array<array-key, string>>; null provided."
)]
#[case::set_headers_string(
    "set_headers",
    Value::from("X-Test: value"),
    "Utils::modifyRequest() change \"set_headers\" must be array<array-key, string|non-empty-array<array-key, string>>; string provided."
)]
#[case::set_headers_value_bool(
    "set_headers",
    Value::Array(pair("X-Test", Value::Bool(false))),
    "Utils::modifyRequest() change \"set_headers.X-Test\" must be string|non-empty-array<array-key, string>; bool provided."
)]
#[case::set_headers_control_in_key(
    "set_headers",
    Value::Array(pair("X\nTest", Value::Bool(false))),
    "Utils::modifyRequest() change \"set_headers.X\\x0ATest\" must be string|non-empty-array<array-key, string>; bool provided."
)]
#[case::set_headers_value_empty_array(
    "set_headers",
    Value::Array(pair("X-Test", Value::Array(PhpArray::new()))),
    "Utils::modifyRequest() change \"set_headers.X-Test\" must be string|non-empty-array<array-key, string>; array provided."
)]
#[case::set_headers_value_array_non_string_item("set_headers", Value::Array(pair("X-Test", Value::Array(PhpArray::list([Value::Bool(false)])))), "Utils::modifyRequest() change \"set_headers.X-Test.0\" must be string; bool provided.")]
#[case::remove_headers_null(
    "remove_headers",
    Value::Null,
    "Utils::modifyRequest() change \"remove_headers\" must be array<array-key, string|int>; null provided."
)]
#[case::remove_headers_string(
    "remove_headers",
    Value::from("Host"),
    "Utils::modifyRequest() change \"remove_headers\" must be array<array-key, string|int>; string provided."
)]
#[case::remove_headers_bool_value("remove_headers", Value::Array(PhpArray::list([Value::Bool(false)])), "Utils::modifyRequest() change \"remove_headers.0\" must be string|int; bool provided.")]
fn test_modify_request_rejects_invalid_change_values(
    #[case] key: &str,
    #[case] value: Value,
    #[case] expected_message: &str,
) {
    assert_thrown(
        utils::modify_request(&get("http://example.com"), changes().with(key, value)),
        "InvalidArgumentException",
        expected_message,
    );
}

#[test]
fn test_modify_request_ignores_unknown_change_keys() {
    let request = get("http://example.com");
    let modified = utils::modify_request(
        &request,
        changes().with("unknown", StdClass::object(PhpArray::new())),
    )
    .unwrap();
    assert!(is_same(&request, &modified));
}

/// `providesCaselessRemoveCases()`, as JSON-like arrays of keys and
/// pairs.
fn assoc(pairs: &[(Value, &str)]) -> PhpArray {
    let mut array = PhpArray::new();
    for (key, value) in pairs {
        let key = match key {
            Value::Int(i) => Key::from(*i),
            Value::String(s) => Key::from(s.clone()),
            _ => panic!("bad key"),
        };
        array.insert(key, Value::from(*value));
    }
    array
}

fn s(string: &str) -> Value {
    Value::from(string)
}

#[rstest]
#[case(vec![s("foo-bar")], assoc(&[(s("Foo-Bar"), "hello")]), assoc(&[]))]
#[case(vec![s("foo-bar")], assoc(&[(Value::Int(0), "hello")]), assoc(&[(Value::Int(0), "hello")]))]
#[case(
    vec![s("foo-Bar")],
    assoc(&[(s("Foo-Bar"), "hello"), (Value::Int(123), ""), (s("Foo-BAR"), "hello123"), (s("foobar"), "baz")]),
    assoc(&[(Value::Int(123), ""), (s("foobar"), "baz")]),
)]
#[case(
    vec![s("foo-Bar"), Value::Int(123)],
    assoc(&[(s("Foo-Bar"), "hello"), (Value::Int(123), ""), (s("Foo-BAR"), "hello123"), (s("foobar"), "baz")]),
    assoc(&[(s("foobar"), "baz")]),
)]
#[case(
    vec![s("10")],
    assoc(&[(Value::Int(10), "hello"), (s("1e1"), "hello123"), (s("010"), "baz")]),
    assoc(&[(s("1e1"), "hello123"), (s("010"), "baz")]),
)]
fn test_caseless_remove(
    #[case] keys: Vec<Value>,
    #[case] data: PhpArray,
    #[case] expected: PhpArray,
) {
    assert_eq!(
        expected,
        utils::caseless_remove(&PhpArray::list(keys), &data)
    );
}

/// `['Baz' => 'bar', 'Qux' => 'ipsum']`.
fn baz_qux() -> PhpArray {
    let mut headers = pair("Baz", s("bar"));
    headers.insert("Qux", s("ipsum"));
    headers
}

#[test]
fn test_converts_requests_to_strings() {
    let request = Request::new(
        b"PUT",
        "http://foo.com/hi?123",
        &baz_qux(),
        Some("hello".into()),
        b"1.0",
    )
    .unwrap();
    assert_eq!(
        b"PUT /hi?123 HTTP/1.0\r\nHost: foo.com\r\nBaz: bar\r\nQux: ipsum\r\n\r\nhello",
        psr7_message::to_string((&request).into())
            .unwrap()
            .as_bytes()
    );
}

#[test]
fn test_converts_responses_to_strings() {
    let response =
        Response::new(200, &baz_qux(), Some("hello".into()), b"1.0", Some(b"FOO")).unwrap();
    assert_eq!(
        b"HTTP/1.0 200 FOO\r\nBaz: bar\r\nQux: ipsum\r\n\r\nhello",
        psr7_message::to_string((&response).into())
            .unwrap()
            .as_bytes()
    );
}

#[test]
fn test_correctly_renders_set_cookie_headers_to_string() {
    let headers = pair(
        "Set-Cookie",
        Value::Array(PhpArray::list([s("bar"), s("baz"), s("qux")])),
    );
    let response =
        Response::new(200, &headers, Some("hello".into()), b"1.0", Some(b"FOO")).unwrap();
    assert_eq!(
        b"HTTP/1.0 200 FOO\r\nSet-Cookie: bar\r\nSet-Cookie: baz\r\nSet-Cookie: qux\r\n\r\nhello",
        psr7_message::to_string((&response).into())
            .unwrap()
            .as_bytes()
    );
}

/// `new ServerRequest('GET', $uri)`.
fn server_request(uri: &str) -> ServerRequest {
    ServerRequest::new(b"GET", uri, &PhpArray::new(), None, b"1.1", PhpArray::new()).unwrap()
}

#[test]
fn test_returns_as_is_when_no_changes() {
    let r1 = get("http://foo.com");
    let r2 = utils::modify_request(&r1, changes()).unwrap();
    assert!(is_same(&r1, &r2));

    let r1 = server_request("http://foo.com");
    let r2 = utils::modify_request(&r1, changes()).unwrap();
    assert!(is_same(&r1, &r2));
    assert_eq!(r1.get_attributes(), r2.get_attributes());
    assert_eq!(r1.get_server_params(), r2.get_server_params());
}

/// `assertInstanceOf(ServerRequestInterface::class, $request)`.
const fn assert_server_request(_: &impl ServerRequestInterface) {}

#[test]
fn test_modify_request_keep_instance_of_request() {
    let remove = || changes().with("remove_headers", PhpArray::list([s("non-existent")]));
    let r1 = get("http://foo.com");
    let r2: Request = utils::modify_request(&r1, remove()).unwrap();
    assert_eq!(b"GET", r2.get_method().as_bytes());

    let r1 = server_request("http://foo.com");
    let r2 = utils::modify_request(&r1, remove()).unwrap();
    assert_server_request(&r2);
}

/// An anonymous subclass of `Request` or `ServerRequest` with a private
/// property of its own (`$userId`, `$context`): the parent's methods,
/// returning the subclass.
#[derive(Clone)]
struct Subclass<R> {
    parent: R,
    property: String,
}

impl<R: Clone> Subclass<R> {
    /// `clone $this` with the parent's part replaced.
    fn with(&self, parent: R) -> Self {
        Self {
            parent,
            property: self.property.clone(),
        }
    }
}

impl<R: MessageInterface + Clone> MessageInterface for Subclass<R> {
    fn get_protocol_version(&self) -> PhpString {
        self.parent.get_protocol_version()
    }
    fn with_protocol_version(&self, version: &[u8]) -> Result<Self, Thrown> {
        Ok(self.with(self.parent.with_protocol_version(version)?))
    }
    fn get_headers(&self) -> Headers {
        self.parent.get_headers()
    }
    fn has_header(&self, name: &[u8]) -> bool {
        self.parent.has_header(name)
    }
    fn get_header(&self, name: &[u8]) -> Vec<PhpString> {
        self.parent.get_header(name)
    }
    fn get_header_line(&self, name: &[u8]) -> PhpString {
        self.parent.get_header_line(name)
    }
    fn with_header(&self, name: &[u8], value: HeaderValue) -> Result<Self, Thrown> {
        Ok(self.with(self.parent.with_header(name, value)?))
    }
    fn with_added_header(&self, name: &[u8], value: HeaderValue) -> Result<Self, Thrown> {
        Ok(self.with(self.parent.with_added_header(name, value)?))
    }
    fn without_header(&self, name: &[u8]) -> Self {
        self.with(self.parent.without_header(name))
    }
    fn get_body(&self) -> PsrStream {
        self.parent.get_body()
    }
    fn with_body(&self, body: PsrStream) -> Result<Self, Thrown> {
        Ok(self.with(self.parent.with_body(body)?))
    }
}

impl<R: RequestInterface + Clone> RequestInterface for Subclass<R> {
    fn get_request_target(&self) -> PhpString {
        self.parent.get_request_target()
    }
    fn with_request_target(&self, request_target: &[u8]) -> Result<Self, Thrown> {
        Ok(self.with(self.parent.with_request_target(request_target)?))
    }
    fn get_method(&self) -> PhpString {
        self.parent.get_method()
    }
    fn with_method(&self, method: &[u8]) -> Result<Self, Thrown> {
        Ok(self.with(self.parent.with_method(method)?))
    }
    fn get_uri(&self) -> PsrUri {
        self.parent.get_uri()
    }
    fn with_uri(&self, uri: PsrUri, preserve_host: bool) -> Result<Self, Thrown> {
        Ok(self.with(self.parent.with_uri(uri, preserve_host)?))
    }
}

impl<R: ServerRequestInterface + Clone> ServerRequestInterface for Subclass<R> {
    fn get_server_params(&self) -> PhpArray {
        self.parent.get_server_params()
    }
    fn get_cookie_params(&self) -> PhpArray {
        self.parent.get_cookie_params()
    }
    fn with_cookie_params(&self, cookies: PhpArray) -> Self {
        self.with(self.parent.with_cookie_params(cookies))
    }
    fn get_query_params(&self) -> PhpArray {
        self.parent.get_query_params()
    }
    fn with_query_params(&self, query: PhpArray) -> Self {
        self.with(self.parent.with_query_params(query))
    }
    fn get_uploaded_files(&self) -> UploadedFiles {
        self.parent.get_uploaded_files()
    }
    fn with_uploaded_files(&self, uploaded_files: UploadedFiles) -> Result<Self, Thrown> {
        Ok(self.with(self.parent.with_uploaded_files(uploaded_files)?))
    }
    fn get_parsed_body(&self) -> Value {
        self.parent.get_parsed_body()
    }
    fn with_parsed_body(&self, data: Value) -> Result<Self, Thrown> {
        Ok(self.with(self.parent.with_parsed_body(data)?))
    }
    fn get_attributes(&self) -> PhpArray {
        self.parent.get_attributes()
    }
    fn get_attribute(&self, name: &[u8], default: Value) -> Value {
        self.parent.get_attribute(name, default)
    }
    fn with_attribute(&self, name: &[u8], value: Value) -> Self {
        self.with(self.parent.with_attribute(name, value))
    }
    fn without_attribute(&self, name: &[u8]) -> Self {
        self.with(self.parent.without_attribute(name))
    }
}

/// `get_class($value)`.
fn class_of<T>(_: &T) -> &'static str {
    any::type_name::<T>()
}

#[test]
fn test_modify_request_preserves_concrete_request_subclass() {
    let request = Subclass {
        parent: get("http://example.com"),
        property: "user-123".to_owned(),
    };
    let modified = utils::modify_request(
        &request,
        changes()
            .with("method", "POST")
            .with("uri", uri("http://www.example.com/path"))
            .with("query", "a=b")
            .with("set_headers", pair("X-Test", s("1")))
            .with("body", "payload")
            .with("version", "2"),
    )
    .unwrap();

    assert_eq!(class_of(&request), class_of(&modified));
    assert_eq!("user-123", modified.property);
    assert_eq!(b"POST", modified.get_method().as_bytes());
    assert_eq!(
        b"http://www.example.com/path?a=b",
        modified.get_uri().to_php_string().as_bytes()
    );
    assert_eq!(
        b"www.example.com",
        modified.get_header_line(b"Host").as_bytes()
    );
    assert_eq!(b"1", modified.get_header_line(b"X-Test").as_bytes());
    assert_eq!(
        b"payload",
        modified.get_body().to_php_string().unwrap().as_bytes()
    );
    assert_eq!(b"2", modified.get_protocol_version().as_bytes());

    assert_eq!(b"GET", request.get_method().as_bytes());
    assert!(!request.has_header(b"X-Test"));
}

/// `new UploadedFile('Test', 100, UPLOAD_ERR_OK)`.
fn uploaded_test_file() -> PsrUploadedFile {
    UploadedFile::new(
        StreamSource::from("Test"),
        Some(100),
        UPLOAD_ERR_OK,
        None,
        None,
    )
    .unwrap()
}

#[test]
fn test_modify_request_preserves_concrete_server_request_subclass() {
    let request = Subclass {
        parent: ServerRequest::new(
            b"GET",
            "http://example.com",
            &PhpArray::new(),
            None,
            b"1.1",
            pair("server", s("value")),
        )
        .unwrap(),
        property: "ctx".to_owned(),
    };
    let file = uploaded_test_file();
    let request = request
        .with_cookie_params(pair("cookie", s("value")))
        .with_query_params(pair("query", s("value")))
        .with_parsed_body(Value::Array(pair("body", s("value"))))
        .unwrap()
        .with_uploaded_files(vec![(
            Key::from(0_i64),
            UploadedFileEntry::File(file.clone()),
        )])
        .unwrap()
        .with_attribute(b"attribute", s("value"));

    let modified = utils::modify_request(
        &request,
        changes().with("set_headers", pair("X-Test", s("1"))),
    )
    .unwrap();

    assert_eq!(class_of(&request), class_of(&modified));
    assert_eq!("ctx", modified.property);
    assert_eq!(pair("server", s("value")), modified.get_server_params());
    assert_eq!(pair("cookie", s("value")), modified.get_cookie_params());
    assert_eq!(pair("query", s("value")), modified.get_query_params());
    assert!(Value::Array(pair("body", s("value"))).identical(&modified.get_parsed_body()));
    let files = modified.get_uploaded_files();
    assert_eq!(1, files.len());
    assert_eq!(Key::from(0_i64), files[0].0);
    assert!(matches!(&files[0].1, UploadedFileEntry::File(f) if Arc::ptr_eq(f, &file)));
    assert_eq!(pair("attribute", s("value")), modified.get_attributes());
    assert_eq!(b"1", modified.get_header_line(b"X-Test").as_bytes());
}

/// `Utils::modifyRequest($request, ['set_headers' => [$name => $value]])`.
fn set_header(request: &ServerRequest, name: &str, value: &str) -> ServerRequest {
    utils::modify_request(request, changes().with("set_headers", pair(name, s(value)))).unwrap()
}

#[test]
fn test_modify_server_request_with_uploaded_files() {
    let request = server_request("http://example.com/bla")
        .with_uploaded_files(vec![(
            Key::from(0_i64),
            UploadedFileEntry::File(uploaded_test_file()),
        )])
        .unwrap();
    let modified_request = set_header(&request, "foo", "bar");

    let files = modified_request.get_uploaded_files();
    assert_eq!(1, files.len());
    let UploadedFileEntry::File(file) = &files[0].1 else {
        panic!("no file");
    };
    assert!(UploadedFile::downcast(file).is_some());
}

#[test]
fn test_modify_server_request_with_cookies() {
    let request =
        server_request("http://example.com/bla").with_cookie_params(pair("name", s("value")));
    let modified_request = set_header(&request, "foo", "bar");
    assert_eq!(
        pair("name", s("value")),
        modified_request.get_cookie_params()
    );
}

#[test]
fn test_modify_server_request_parsed_body() {
    let request = server_request("http://example.com/bla")
        .with_parsed_body(Value::Array(pair("name", s("value"))))
        .unwrap();
    let modified_request = set_header(&request, "foo", "bar");
    assert!(Value::Array(pair("name", s("value"))).identical(&modified_request.get_parsed_body()));
}

#[test]
fn test_modify_server_request_query_params() {
    let request =
        server_request("http://example.com/bla").with_query_params(pair("name", s("value")));
    let modified_request = set_header(&request, "foo", "bar");
    assert_eq!(
        pair("name", s("value")),
        modified_request.get_query_params()
    );
}

#[test]
fn test_modify_server_request_retains_attributes() {
    let request = server_request("http://example.com/bla").with_attribute(b"foo", s("bar"));
    let modified_request = set_header(&request, "baz", "qux");
    assert_eq!(pair("foo", s("bar")), modified_request.get_attributes());
}
