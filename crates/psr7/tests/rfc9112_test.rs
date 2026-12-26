//! Port of tests/Rfc9112Test.php.
//!
//! Upstream: guzzlehttp/psr7 tests/Rfc9112Test.php

use php2rs_guzzle_psr7::rfc9112;

use crate::support::{chr, provider};

const CLASS: &str = "Rfc9112Test";

#[test]
fn test_is_valid_protocol_version() {
    for case in provider(CLASS, "protocolVersionProvider") {
        assert_eq!(
            case.boolean(1),
            rfc9112::is_valid_protocol_version(&case.bytes(0)),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_is_valid_request_target_classifies_every_byte() {
    for byte in 0..=0xff_u8 {
        let expected = byte >= 0x21 && byte != 0x7f;
        assert_eq!(
            expected,
            rfc9112::is_valid_request_target(&chr(byte)),
            "Unexpected request target result for byte 0x{byte:02X}"
        );
    }
    assert!(!rfc9112::is_valid_request_target(b""));
    assert!(rfc9112::is_valid_request_target(b"/path?query=value"));
    assert!(!rfc9112::is_valid_request_target(b"/path\n"));
}

#[test]
fn test_is_valid_reason_phrase_classifies_every_byte() {
    for byte in 0..=0xff_u8 {
        let expected = byte == 0x09 || (byte >= 0x20 && byte != 0x7f);
        assert_eq!(
            expected,
            rfc9112::is_valid_reason_phrase(&chr(byte)),
            "Unexpected reason phrase result for byte 0x{byte:02X}"
        );
    }
    assert!(rfc9112::is_valid_reason_phrase(b""));
    assert!(rfc9112::is_valid_reason_phrase(b"OK \t\x80"));
    assert!(!rfc9112::is_valid_reason_phrase(b"OK\r\n"));
}

#[test]
fn test_is_absolute_form_request_target() {
    for case in provider(CLASS, "absoluteFormProvider") {
        assert_eq!(
            case.boolean(1),
            rfc9112::is_absolute_form_request_target(&case.bytes(0)),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_is_asterisk_form_request_target() {
    for case in provider(CLASS, "asteriskFormProvider") {
        assert_eq!(
            case.boolean(2),
            rfc9112::is_asterisk_form_request_target(&case.bytes(0), &case.bytes(1)),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_is_connect_authority_form_request_target() {
    for case in provider(CLASS, "connectAuthorityFormProvider") {
        assert_eq!(
            case.boolean(2),
            rfc9112::is_connect_authority_form_request_target(&case.bytes(0), &case.bytes(1)),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_parse_port() {
    for case in provider(CLASS, "portProvider") {
        assert_eq!(
            case.int_or_null(1),
            rfc9112::parse_port(&case.bytes(0)),
            "{}",
            case.name
        );
    }
}
