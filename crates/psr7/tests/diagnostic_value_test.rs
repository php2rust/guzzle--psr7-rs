//! Port of tests/DiagnosticValueTest.php.
//!
//! Upstream: guzzlehttp/psr7 tests/DiagnosticValueTest.php

use std::str;

use php2rs_guzzle_psr7::diagnostic_value;

use crate::support::provider;

#[test]
fn test_escapes_diagnostic_values() {
    for case in provider("DiagnosticValueTest", "valueProvider") {
        let escaped = diagnostic_value::escape(&case.bytes(0));
        assert_eq!(case.bytes(1), escaped.as_bytes(), "{}", case.name);
        // preg_match('//u', $escaped): the result is valid UTF-8.
        assert!(str::from_utf8(escaped.as_bytes()).is_ok(), "{}", case.name);
    }
}
