//! Port of tests/HttpFactoryTest.php.
//!
//! The `FnStream` whose `getSize()` returns -1 is a test double here
//! ([`NegativeSize`]).
//!
//! Upstream: guzzlehttp/psr7 tests/HttpFactoryTest.php

use std::sync::Arc;

use php2rs_compatibility_tools::value::stream::Resource;
use php2rs_compatibility_tools::value::{PhpArray, PhpString, Thrown, Value};
use php2rs_guzzle_psr7::{HttpFactory, exception};
use psr_http_factory::{
    ServerRequestFactoryInterface, StreamFactoryInterface, UploadedFileFactoryInterface, UriArg,
};
use psr_http_message::{RequestInterface, StreamInterface, Whence};
use symfony_deprecation_contracts::collect;

use crate::support::{assert_thrown, message, provider};

const CLASS: &str = "HttpFactoryTest";

#[test]
fn test_create_server_request_does_not_trigger_deprecations() {
    for case in provider(CLASS, "deprecatedUriStringProvider") {
        let uri = PhpString::from(case.bytes(0));
        let (request, deprecations) = collect(|| {
            HttpFactory::new()
                .create_server_request(b"GET", UriArg::String(uri), PhpArray::new())
                .unwrap()
        });
        assert_eq!(
            case.bytes(1),
            request.get_uri().get_host().as_bytes(),
            "{}",
            case.name
        );
        assert!(deprecations.is_empty(), "{}", case.name);
    }
}

#[test]
fn test_create_stream_from_file_escapes_invalid_mode() {
    let factory = HttpFactory::new();
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/http_factory_test.rs");
    let Err(e) = factory.create_stream_from_file(file.as_bytes(), b"\n") else {
        panic!("Expected InvalidArgumentException was not thrown.");
    };
    assert!(exception::instance_of(&e, "InvalidArgumentException"));
    assert_eq!("Invalid file opening mode: \\x0A", message(&e));
    let previous = e.previous.as_deref().expect("a previous exception");
    assert!(exception::instance_of(previous, "RuntimeException"));
}

/// `new FnStream(['getSize' => fn (): int => -1])`: the other methods
/// are not called.
struct NegativeSize;

impl StreamInterface for NegativeSize {
    fn to_php_string(&self) -> Result<PhpString, Thrown> {
        Ok(PhpString::default())
    }
    fn close(&self) -> Result<(), Thrown> {
        Ok(())
    }
    fn detach(&self) -> Option<Resource> {
        None
    }
    fn get_size(&self) -> Result<Option<i64>, Thrown> {
        Ok(Some(-1))
    }
    fn tell(&self) -> Result<i64, Thrown> {
        Err(exception::runtime("not mocked"))
    }
    fn eof(&self) -> bool {
        true
    }
    fn is_seekable(&self) -> bool {
        false
    }
    fn seek(&self, _: i64, _: Whence) -> Result<(), Thrown> {
        Err(exception::runtime("not mocked"))
    }
    fn is_writable(&self) -> bool {
        false
    }
    fn write(&self, _: &[u8]) -> Result<i64, Thrown> {
        Err(exception::runtime("not mocked"))
    }
    fn is_readable(&self) -> bool {
        false
    }
    fn read(&self, _: i64) -> Result<PhpString, Thrown> {
        Err(exception::runtime("not mocked"))
    }
    fn get_contents(&self) -> Result<PhpString, Thrown> {
        Err(exception::runtime("not mocked"))
    }
    fn get_metadata(&self, _: Option<&[u8]>) -> Value {
        Value::Null
    }
}

#[test]
fn test_create_uploaded_file_rejects_invalid_inferred_size() {
    let factory = HttpFactory::new();
    assert_thrown(
        factory.create_uploaded_file(Arc::new(NegativeSize), None, 0, None, None),
        "InvalidArgumentException",
        "Uploaded file size must be a non-negative integer or null",
    );
}
