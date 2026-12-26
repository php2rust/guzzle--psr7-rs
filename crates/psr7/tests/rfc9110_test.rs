//! Port of tests/Rfc9110Test.php.
//!
//! Upstream: guzzlehttp/psr7 tests/Rfc9110Test.php

use php2rs_guzzle_psr7::rfc9110;

use crate::support::chr;

#[test]
fn test_is_token_classifies_every_byte() {
    let token_bytes =
        b"!#$%&'*+-.^_`|~0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    for byte in 0..=0xff_u8 {
        assert_eq!(
            token_bytes.contains(&byte),
            rfc9110::is_token(&chr(byte)),
            "Unexpected token result for byte 0x{byte:02X}"
        );
    }
    assert!(!rfc9110::is_token(b""));
    assert!(rfc9110::is_token(b"M-SEARCH"));
    assert!(!rfc9110::is_token(b"GET\n"));
}

#[test]
fn test_is_field_value_classifies_every_byte() {
    for byte in 0..=0xff_u8 {
        let expected = byte == 0x09 || (byte >= 0x20 && byte != 0x7f);
        assert_eq!(
            expected,
            rfc9110::is_field_value(&chr(byte)),
            "Unexpected field value result for byte 0x{byte:02X}"
        );
    }
    assert!(rfc9110::is_field_value(b""));
    assert!(rfc9110::is_field_value(b"value \t\x80"));
    assert!(!rfc9110::is_field_value(b"value\n"));
}
