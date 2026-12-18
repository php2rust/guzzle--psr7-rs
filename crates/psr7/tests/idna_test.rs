//! Port of tests/IdnaTest.php.
//!
//! The tests that require ext-intl stay pending: the `idna` crate does not
//! give what PHP with intl gives (see README), and this port behaves as
//! upstream does without intl.
//!
//! Upstream: guzzlehttp/psr7 tests/IdnaTest.php

use guzzle_psr7::{Uri, exception, idna};

use crate::support::{assert_thrown, provider};

const CLASS: &str = "IdnaTest";

#[test]
fn test_to_ascii_returns_hosts_without_non_ascii_data_unchanged() {
    for case in provider(CLASS, "asciiHostProvider") {
        let host = case.bytes(0);
        assert_eq!(host, idna::to_ascii(&host).unwrap(), "{}", case.name);
    }
}

#[test]
fn test_uri_for_matches_the_constructor_when_the_host_is_ascii() {
    for case in provider(CLASS, "asciiHostUriProvider") {
        let uri = case.bytes(0);
        assert_eq!(
            Uri::new(&uri).unwrap().to_php_string(),
            idna::uri_for(&uri).unwrap().to_php_string(),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_uri_for_rejects_a_uri_that_cannot_be_parsed() {
    assert_thrown(
        idna::uri_for("http://яндекс.рф:port/".as_bytes()),
        exception::MALFORMED_URI_EXCEPTION,
        "Unable to parse URI",
    );
}
