//! Port of tests/StreamWrapperTest.php.
//!
//! PHPUnit mocks are `FnStream`s with the mocked methods. Registrations
//! are per thread, and the test harness gives each test its own.
//!
//! Not ported: the tests of `XMLReader` and `XMLWriter` on a wrapper's
//! resource, neither of which php-value has.
//!
//! Upstream: guzzlehttp/psr7 tests/StreamWrapperTest.php

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use php2rs_compatibility_tools::value::error_handler::silence;
use php2rs_compatibility_tools::value::stream::{
    Resource, SEEK_END, SEEK_SET, fclose, feof, fflush, fopen_with_context, fread, fseek, fstat,
    ftell, fwrite, stream_context_create, stream_get_meta_data, stream_select,
};
use php2rs_compatibility_tools::value::stream_wrapper::{
    self, Answer, StreamWrapper as UserWrapper, stream_get_wrappers, stream_wrapper_register,
    stream_wrapper_unregister,
};
use php2rs_compatibility_tools::value::{Key, PhpArray, PhpString, Thrown, Value};
use php2rs_guzzle_psr7::caching_stream::CachingStream;
use php2rs_guzzle_psr7::fn_stream::{FnMethods, FnStream};
use php2rs_guzzle_psr7::no_seek_stream::NoSeekStream;
use php2rs_guzzle_psr7::pump_stream::PumpStream;
use php2rs_guzzle_psr7::stream_wrapper::StreamWrapper;
use php2rs_guzzle_psr7::{exception, utils};
use psr_http_message::{Stream as PsrStream, StreamInterface};

use crate::support::assert_thrown;

fn stream_for(contents: &str) -> PsrStream {
    utils::stream_for(contents.into(), &PhpArray::new()).unwrap()
}

fn read(resource: &Resource, length: i64) -> Option<String> {
    let data = fread(resource, length).unwrap()?;
    Some(String::from_utf8(data.as_bytes().to_vec()).unwrap())
}

/// A mock that can be read and not written.
fn readable() -> FnMethods {
    FnMethods::new()
        .is_readable(|| Ok(true))
        .is_writable(|| Ok(false))
        .eof(|| Ok(false))
}

fn failed<T>(what: &str) -> Result<T, Thrown> {
    Err(exception::runtime(format!("{what} failed")))
}

fn resource(methods: FnMethods) -> Resource {
    StreamWrapper::get_resource(FnStream::new(methods)).unwrap()
}

/// PHP's `fstat()` array with this mode and size, zeros otherwise.
fn stat(mode: i64, size: i64) -> Value {
    let values = [0, 0, mode, 0, 0, 0, 0, size, 0, 0, 0, 0, 0];
    let names = [
        "dev", "ino", "mode", "nlink", "uid", "gid", "rdev", "size", "atime", "mtime", "ctime",
        "blksize", "blocks",
    ];
    let mut stat = PhpArray::list(values.map(Value::Int));
    for (name, value) in names.into_iter().zip(values) {
        stat.insert(name, Value::Int(value));
    }
    Value::Array(stat)
}

#[test]
fn test_resource() {
    let stream = stream_for("foo");
    let handle = StreamWrapper::get_resource(stream.clone()).unwrap();
    assert_eq!(Some("foo"), read(&handle, 3).as_deref());
    assert_eq!(Some(3), ftell(&handle).unwrap());
    assert_eq!(Some(3), fwrite(&handle, b"bar").unwrap());
    assert!(fflush(&handle).unwrap());
    assert_eq!(0, fseek(&handle, 0, SEEK_SET).unwrap());
    assert_eq!(Some("foobar"), read(&handle, 6).as_deref());
    assert_eq!(Some(""), read(&handle, 1).as_deref());
    assert!(feof(&handle).unwrap());

    assert!(stat(33206, 6).identical(&Value::Array(fstat(&handle).unwrap().unwrap())));

    assert!(fclose(&handle).unwrap());
    assert_eq!(b"foobar", stream.to_php_string().unwrap().as_bytes());
}

#[test]
fn test_stream_cast() {
    let mut streams = vec![
        StreamWrapper::get_resource(stream_for("foo")).unwrap(),
        StreamWrapper::get_resource(stream_for("bar")).unwrap(),
    ];
    stream_select(&mut streams, Some(0), 0).unwrap();
}

#[test]
fn test_stream_cast_failure_removes_stream_from_selection() {
    let failing = resource(readable().detach(|| failed("detach")));
    let valid = StreamWrapper::get_resource(stream_for("foo")).unwrap();
    let mut streams = vec![failing, valid.clone()];

    let selected = silence(|| stream_select(&mut streams, Some(0), 0)).unwrap();

    assert_eq!(1, selected);
    let [selected] = streams.as_slice() else {
        panic!("{} streams are left", streams.len());
    };
    assert!(Value::Resource(selected.clone()).identical(&Value::Resource(valid)));
}

/// A cast leaves the stream usable: its copy is detached, not the stream.
#[test]
fn stream_cast_keeps_the_stream() {
    let stream = stream_for("foo");
    let mut streams = vec![StreamWrapper::get_resource(stream.clone()).unwrap()];

    stream_select(&mut streams, Some(0), 0).unwrap();

    assert!(stream.is_readable());
    assert_eq!(b"foo", stream.to_php_string().unwrap().as_bytes());
}

/// Only the copy of a stream is detached; a copy of a decorator shares the
/// decorated stream, so that one is.
#[test]
fn detach_clone_detaches_what_a_copy_shares() {
    let stream = stream_for("foo");
    assert!(stream.detach_clone().unwrap().is_some());
    assert!(stream.is_readable());

    let decorated = NoSeekStream::new(stream.clone());
    assert!(decorated.detach_clone().unwrap().is_some());
    assert!(!stream.is_readable());
    assert!(decorated.detach_clone().unwrap().is_none());
}

/// `wrapper_data` is the `StreamWrapper`, with its stream.
#[test]
fn wrapper_data_is_the_wrapper() {
    let handle = StreamWrapper::get_resource(stream_for("foo")).unwrap();
    let meta = stream_get_meta_data(&handle).unwrap();
    let Some(Value::Object(wrapper)) = meta.get(&Key::from("wrapper_data")) else {
        panic!("no wrapper_data");
    };
    let wrapper = wrapper.downcast_ref::<StreamWrapper>().unwrap();
    assert_eq!(b"foo", wrapper.stream().to_php_string().unwrap().as_bytes());
}

#[test]
fn test_stream_context() {
    let stream = stream_for("foo");
    let context = StreamWrapper::create_stream_context(stream).unwrap();
    StreamWrapper::register().unwrap();

    let contents =
        stream_wrapper::file_get_contents(b"guzzle://stream", Some(&context), 0, None).unwrap();
    assert_eq!(Some(PhpString::from("foo")), contents);
}

#[test]
fn test_validates_stream() {
    let calls = Arc::new(AtomicUsize::new(0));
    let (readable, writable) = (calls.clone(), calls.clone());
    let stream = FnStream::new(
        FnMethods::new()
            .is_readable(move || {
                readable.fetch_add(1, Ordering::Relaxed);
                Ok(false)
            })
            .is_writable(move || {
                writable.fetch_add(1, Ordering::Relaxed);
                Ok(false)
            }),
    );
    assert_thrown(
        StreamWrapper::get_resource(stream),
        "InvalidArgumentException",
        "The stream must be readable, writable, or both.",
    );
    assert_eq!(2, calls.load(Ordering::Relaxed));
}

#[test]
fn test_returns_false_when_stream_does_not_exist() {
    StreamWrapper::register().unwrap();
    let result = silence(|| fopen_with_context(b"guzzle://foo", b"r", None));
    assert!(result.unwrap().is_none());
}

#[test]
fn test_returns_false_when_stream_context_does_not_contain_stream() {
    StreamWrapper::register().unwrap();

    let mut guzzle = PhpArray::new();
    guzzle.insert("stream", Value::from("not a stream"));
    let mut options = PhpArray::new();
    options.insert("guzzle", Value::Array(guzzle));
    let context = stream_context_create(&options).unwrap();

    let result = silence(|| fopen_with_context(b"guzzle://stream", b"r", Some(&context)));
    assert!(result.unwrap().is_none());
}

/// `FailingGuzzleStreamWrapper`.
struct FailingGuzzleStreamWrapper;

impl UserWrapper for FailingGuzzleStreamWrapper {
    fn stream_open(&self, _path: &[u8], _mode: &[u8]) -> Answer<bool> {
        Ok(false)
    }
}

#[test]
fn test_get_resource_throws_when_fopen_fails() {
    if stream_get_wrappers().iter().any(|name| name == "guzzle") {
        stream_wrapper_unregister("guzzle").unwrap();
    }
    let registered = stream_wrapper_register("guzzle", "FailingGuzzleStreamWrapper", |_| {
        Box::new(FailingGuzzleStreamWrapper)
    });
    assert!(registered.unwrap());

    assert_thrown(
        StreamWrapper::get_resource(stream_for("foo")),
        "RuntimeException",
        "Unable to create stream resource",
    );
}

#[test]
fn test_can_open_readonly_stream() {
    let r = resource(
        FnMethods::new()
            .is_readable(|| Ok(false))
            .is_writable(|| Ok(true)),
    );
    assert!(r.is_open());
    fclose(&r).unwrap();
}

#[test]
fn test_read_failure_returns_false() {
    let resource = resource(readable().read(|_| failed("read")));

    assert_eq!(None, read(&resource, 1));
}

#[test]
fn test_write_failure_returns_false() {
    let resource = resource(
        FnMethods::new()
            .is_readable(|| Ok(false))
            .is_writable(|| Ok(true))
            .write(|_| failed("write")),
    );

    assert_eq!(None, fwrite(&resource, b"x").unwrap());
}

#[test]
fn test_seek_failure_returns_minus_one() {
    let resource = resource(readable().seek(|_, _| failed("seek")));

    assert_eq!(-1, fseek(&resource, 0, SEEK_SET).unwrap());
}

#[test]
fn test_tell_failure_makes_seek_return_minus_one() {
    let resource = resource(readable().seek(|_, _| Ok(())).tell(|| failed("tell")));

    assert_eq!(-1, fseek(&resource, 0, SEEK_SET).unwrap());
}

#[test]
fn test_seek_to_negative_target_returns_minus_one() {
    let stream = CachingStream::new(stream_for("foo"), None).unwrap();
    let resource = StreamWrapper::get_resource(stream).unwrap();

    assert_eq!(-1, fseek(&resource, -100, SEEK_END).unwrap());
}

#[test]
fn test_seek_to_negative_target_with_unknown_size_does_not_move_cursor() {
    let stream = FnStream::decorate(&stream_for("foo"), FnMethods::new().get_size(|| Ok(None)));
    let stream = CachingStream::new(stream, None).unwrap();
    let resource = StreamWrapper::get_resource(stream).unwrap();

    assert_eq!(-1, fseek(&resource, -100, SEEK_END).unwrap());
    assert_eq!(Some("foo"), read(&resource, 3).as_deref());
}

#[test]
fn test_eof_failure_returns_true() {
    let resource = resource(readable().eof(|| failed("eof")));

    assert!(feof(&resource).unwrap());
}

#[test]
fn test_stat_failure_returns_false() {
    let resource = resource(readable().get_size(|| failed("size")));

    assert!(fstat(&resource).unwrap().is_none());
}

#[test]
fn non_runtime_size_failures_propagate() {
    let resource = resource(readable().get_size(|| Err(exception::new("Error", "size failed"))));

    assert_thrown(fstat(&resource), "Error", "size failed");
}

#[test]
fn test_non_runtime_read_failures_still_propagate() {
    let resource = resource(readable().read(|_| Err(exception::new("Error", "read failed"))));

    assert_thrown(fread(&resource, 1), "Error", "read failed");
}

#[test]
fn test_url_stat() {
    StreamWrapper::register().unwrap();

    let answer = stream_wrapper::stat(b"guzzle://stream").unwrap().unwrap();
    assert!(stat(0, 0).identical(&Value::Array(answer)));
}

#[test]
fn test_wrapped_null_sized_stream_stays_null_sized() {
    let null_sized = PumpStream::new(
        Box::new(|_| Ok(Some(PhpString::default()))),
        &PhpArray::new(),
    )
    .unwrap();
    assert_eq!(None, null_sized.get_size().unwrap());

    let resource = StreamWrapper::get_resource(null_sized).unwrap();
    let stream = utils::stream_for(resource.into(), &PhpArray::new()).unwrap();

    assert_eq!(None, stream.get_size().unwrap());
}
