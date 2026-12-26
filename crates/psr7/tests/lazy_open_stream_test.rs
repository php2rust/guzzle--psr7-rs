//! Port of tests/LazyOpenStreamTest.php.
//!
//! Upstream: guzzlehttp/psr7 tests/LazyOpenStreamTest.php

use std::path::{Path, PathBuf};
use std::{env, fs, process};

use php2rs_compatibility_tools::value::{PhpArray, PhpString, Value, stream};
use php2rs_guzzle_psr7::lazy_open_stream::LazyOpenStream;
use php2rs_guzzle_psr7::non_serializable_stream_trait::NonSerializableStreamTrait;
use psr_http_message::{StreamInterface, Whence};

use crate::support::{assert_thrown, unserialize_in_an_object_with_a_destructor};

/// `setUp()`: a temporary file name, with no file; `tearDown()` removes
/// the file.
struct Fname(PathBuf);

impl Fname {
    fn new(test: &str) -> Self {
        let path = env::temp_dir().join(format!("tfile-lazy-{test}-{}", process::id()));
        if path.exists() {
            fs::remove_file(&path).unwrap();
        }
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> &[u8] {
        self.0.to_str().unwrap().as_bytes()
    }
}

impl Drop for Fname {
    fn drop(&mut self) {
        if self.0.exists() {
            let _ = fs::remove_file(&self.0);
        }
    }
}

#[test]
fn test_opens_lazily() {
    let fname = Fname::new("opens");
    let l = LazyOpenStream::new(fname.bytes(), b"w+");
    l.write(b"foo").unwrap();
    assert!(matches!(l.get_metadata(None), Value::Array(_)));
    assert!(fname.path().exists());
    assert_eq!(b"foo", fs::read(fname.path()).unwrap().as_slice());
    assert_eq!(b"foo", l.to_php_string().unwrap().as_bytes());
}

#[test]
fn test_proxies_to_file() {
    let fname = Fname::new("proxies");
    fs::write(fname.path(), "foo").unwrap();
    let l = LazyOpenStream::new(fname.bytes(), b"r");
    assert_eq!(b"foo", l.read(4).unwrap().as_bytes());
    assert!(l.eof());
    assert_eq!(3, l.tell().unwrap());
    assert!(l.is_readable());
    assert!(l.is_seekable());
    assert!(!l.is_writable());
    l.seek(1, Whence::Set).unwrap();
    assert_eq!(b"oo", l.get_contents().unwrap().as_bytes());
    assert_eq!(b"foo", l.to_php_string().unwrap().as_bytes());
    assert_eq!(Some(3), l.get_size().unwrap());
    assert!(matches!(l.get_metadata(None), Value::Array(_)));
    l.close().unwrap();
}

#[test]
fn test_read_rejects_negative_length_without_opening_file() {
    let fname = Fname::new("negative");
    let l = LazyOpenStream::new(fname.bytes(), b"r");
    assert_thrown(
        l.read(-1),
        "RuntimeException",
        "Length parameter cannot be negative",
    );
    assert!(!fname.path().exists());
}

#[test]
fn test_detaches_underlying_stream() {
    let fname = Fname::new("detaches");
    fs::write(fname.path(), "foo").unwrap();
    let l = LazyOpenStream::new(fname.bytes(), b"r");
    let r = l.detach().unwrap();
    assert!(stream::is_resource(&Value::Resource(r.clone())));
    stream::fseek(&r, 0, 0).unwrap();
    assert_eq!(
        b"foo",
        stream::stream_get_contents(&r, None, -1)
            .unwrap()
            .unwrap()
            .as_bytes()
    );
    stream::fclose(&r).unwrap();
}

#[test]
fn test_do_not_allow_unserialization() {
    assert_thrown(
        LazyOpenStream::unserialize(&PhpArray::new()).map(|_| ()),
        "LogicException",
        "GuzzleHttp\\Psr7\\LazyOpenStream should never be unserialized",
    );
}

/// PHP destructs the outer object, whose stream was never set; here
/// `unserialize()` throws before that object exists.
#[test]
fn test_unserialization_cannot_open_file_from_destructor() {
    let fname = Fname::new("unserialize");
    let (result, destructed) = unserialize_in_an_object_with_a_destructor(
        LazyOpenStream::allow_class,
        LazyOpenStream::CLASS,
        "\0GuzzleHttp\\Psr7\\LazyOpenStream\0filename",
        &Value::from(PhpString::from(fname.bytes())),
    );
    assert_thrown(
        result,
        "LogicException",
        "GuzzleHttp\\Psr7\\LazyOpenStream should never be unserialized",
    );
    assert_eq!(0, destructed);
    assert!(!fname.path().exists());
}
