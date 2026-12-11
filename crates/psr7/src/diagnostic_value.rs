//! Port of DiagnosticValue.php: escapes control characters of a value
//! shown in an exception message.
//!
//! Upstream: guzzlehttp/psr7 src/DiagnosticValue.php

use std::fmt::Write;
use std::str;

/// `DiagnosticValue::escape($value)`: C0 controls, DEL and C1 controls
/// as `\xNN` (the code point). A value that is not valid UTF-8 has every
/// byte outside printable ASCII escaped instead.
pub fn escape(value: &[u8]) -> String {
    let Ok(text) = str::from_utf8(value) else {
        return escape_bytes(value);
    };
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        let code = u32::from(c);
        if code <= 0x1f || (0x7f..=0x9f).contains(&code) {
            let _ = write!(escaped, "\\x{code:02X}");
        } else {
            escaped.push(c);
        }
    }
    escaped
}

fn escape_bytes(value: &[u8]) -> String {
    let mut escaped = String::with_capacity(value.len());
    for &byte in value {
        if (0x20..=0x7e).contains(&byte) {
            escaped.push(char::from(byte));
        } else {
            let _ = write!(escaped, "\\x{byte:02X}");
        }
    }
    escaped
}
