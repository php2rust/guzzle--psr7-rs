//! Port of tests/UriRedactorTest.php.
//!
//! Upstream: guzzlehttp/psr7 tests/UriRedactorTest.php

use std::sync::Arc;

use php2rs_compatibility_tools::value::{PhpString, Thrown, Value};
use php2rs_guzzle_psr7::{Uri, exception, uri_redactor};
use psr_http_message::{Uri as PsrUri, UriInterface};

use crate::support::provider;

const CLASS: &str = "UriRedactorTest";

#[test]
fn test_redact_user_info() {
    for case in provider(CLASS, "redactUserInfoProvider") {
        let uri = Uri::new(&case.bytes(1)).unwrap();
        let redacted = uri_redactor::redact_user_info(&uri);
        assert_eq!(
            case.bytes(0),
            redacted.unwrap().to_php_string().as_bytes(),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_redact_user_info_returns_same_instance_without_user_info() {
    let uri = Uri::new(b"http://localhost/").unwrap();
    assert!(Arc::ptr_eq(
        &uri,
        &uri_redactor::redact_user_info(&uri).unwrap()
    ));
}

#[test]
fn test_redact_query_values() {
    for case in provider(CLASS, "redactQueryValuesProvider") {
        let uri = Uri::new(&case.bytes(1)).unwrap();
        let Value::Array(keys) = &case.args[2] else {
            panic!("the keys are an array");
        };
        let keys: Vec<&[u8]> = keys
            .values()
            .map(|key| match key {
                Value::String(key) => key.as_bytes(),
                _ => panic!("a key is a string"),
            })
            .collect();
        let redacted = uri_redactor::redact_query_values(&uri, &keys).unwrap();
        assert_eq!(
            case.bytes(0),
            redacted.to_php_string().as_bytes(),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_redact_query_values_returns_same_instance_without_matching_key() {
    let uri = Uri::new(b"http://localhost/?page=2").unwrap();
    let redacted = uri_redactor::redact_query_values(&uri, &[b"api_token"]).unwrap();
    assert!(Arc::ptr_eq(&uri, &redacted));
}

#[test]
fn test_redact_fragment() {
    for case in provider(CLASS, "redactFragmentProvider") {
        let uri = Uri::new(&case.bytes(1)).unwrap();
        assert_eq!(
            case.bytes(0),
            uri_redactor::redact_fragment(&uri)
                .to_php_string()
                .as_bytes(),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_redact_fragment_returns_same_instance_without_fragment() {
    let uri = Uri::new(b"http://localhost/").unwrap();
    assert!(Arc::ptr_eq(&uri, &uri_redactor::redact_fragment(&uri)));
}

#[test]
fn test_redact_user_info_in_string() {
    for case in provider(CLASS, "redactUserInfoInStringProvider") {
        assert_eq!(
            case.bytes(0),
            uri_redactor::redact_user_info_in_string(&case.bytes(1), &case.bytes(2)),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_redact_user_info_in_filename() {
    for case in provider(CLASS, "redactUserInfoInFilenameProvider") {
        assert_eq!(
            case.bytes(0),
            uri_redactor::redact_user_info_in_filename(&case.bytes(1), &case.bytes(2)),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_redact_uri_for_message() {
    for case in provider(CLASS, "redactUriForMessageProvider") {
        let uri = Uri::new(&case.bytes(1)).unwrap();
        assert_eq!(
            case.bytes(0),
            uri_redactor::redact_uri_for_message(&uri).as_bytes(),
            "{}",
            case.name
        );
    }
}

/// The mock of `testRedactUriForMessageFallsBackWhenComponentAccessThrows`.
/// PSR getters cannot throw in the Rust interface, so the component
/// access that throws is `withQuery()`.
struct ThrowingUri;

impl UriInterface for ThrowingUri {
    fn get_scheme(&self) -> PhpString {
        PhpString::default()
    }
    fn get_authority(&self) -> PhpString {
        PhpString::default()
    }
    fn get_user_info(&self) -> PhpString {
        PhpString::default()
    }
    fn get_host(&self) -> PhpString {
        PhpString::default()
    }
    fn get_port(&self) -> Option<i64> {
        None
    }
    fn get_path(&self) -> PhpString {
        PhpString::default()
    }
    fn get_query(&self) -> PhpString {
        PhpString::default()
    }
    fn get_fragment(&self) -> PhpString {
        PhpString::default()
    }
    fn with_scheme(&self, _: &[u8]) -> Result<PsrUri, Thrown> {
        Ok(Arc::new(Self))
    }
    fn with_user_info(&self, _: &[u8], _: Option<&[u8]>) -> Result<PsrUri, Thrown> {
        Ok(Arc::new(Self))
    }
    fn with_host(&self, _: &[u8]) -> Result<PsrUri, Thrown> {
        Ok(Arc::new(Self))
    }
    fn with_port(&self, _: Option<i64>) -> Result<PsrUri, Thrown> {
        Ok(Arc::new(Self))
    }
    fn with_path(&self, _: &[u8]) -> Result<PsrUri, Thrown> {
        Ok(Arc::new(Self))
    }
    fn with_query(&self, _: &[u8]) -> Result<PsrUri, Thrown> {
        Err(exception::runtime("failed"))
    }
    fn with_fragment(&self, _: &[u8]) -> PsrUri {
        Arc::new(Self)
    }
    fn to_php_string(&self) -> PhpString {
        PhpString::from("https://user:pass@example.com/path?token=secret")
    }
}

#[test]
fn test_redact_uri_for_message_falls_back_when_component_access_throws() {
    let uri: PsrUri = Arc::new(ThrowingUri);
    assert_eq!(
        "https://***@example.com/path",
        uri_redactor::redact_uri_for_message(&uri)
    );
}

#[test]
fn test_redact_uri_string_for_message() {
    for case in provider(CLASS, "redactUriStringForMessageProvider") {
        assert_eq!(
            case.bytes(0),
            uri_redactor::redact_uri_string_for_message(&case.bytes(1)).as_bytes(),
            "{}",
            case.name
        );
    }
}
