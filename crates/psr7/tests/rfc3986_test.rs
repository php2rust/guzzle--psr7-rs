//! Port of tests/Rfc3986Test.php.
//!
//! Upstream: guzzlehttp/psr7 tests/Rfc3986Test.php

use php2rs_guzzle_psr7::{exception, rfc3986};

use crate::support::provider;

const CLASS: &str = "Rfc3986Test";

#[test]
fn test_is_valid_scheme() {
    for case in provider(CLASS, "schemeProvider") {
        assert_eq!(
            case.boolean(1),
            rfc3986::is_valid_scheme(&case.bytes(0)),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_is_valid_host() {
    for case in provider(CLASS, "hostProvider") {
        assert_eq!(
            case.boolean(1),
            rfc3986::is_valid_host(&case.bytes(0)),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_is_valid_port() {
    for case in provider(CLASS, "portProvider") {
        assert_eq!(
            case.boolean(1),
            rfc3986::is_valid_port(&case.bytes(0)),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_canonicalize_ipv6() {
    for case in provider(CLASS, "canonicalIpv6Provider") {
        let canonical = rfc3986::canonicalize_ipv6(&case.bytes(0)).unwrap();
        assert_eq!(case.bytes(1), canonical.as_bytes(), "{}", case.name);
    }
}

#[test]
fn test_canonicalize_ipv6_rejects_invalid_addresses() {
    for case in provider(CLASS, "invalidIpv6Provider") {
        let error = rfc3986::canonicalize_ipv6(&case.bytes(0)).unwrap_err();
        assert!(
            exception::instance_of(&error, "InvalidArgumentException"),
            "{}",
            case.name
        );
    }
}
