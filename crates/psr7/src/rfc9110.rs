//! Port of Rfc9110.php: HTTP semantics (RFC 9110) token and field value
//! checks.
//!
//! Upstream: guzzlehttp/psr7 src/Rfc9110.php

/// Whether `byte` is a `tchar` (`Rfc9110::TOKEN_PATTERN`).
pub const fn is_tchar(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'.'
                | b'^'
                | b'_'
                | b'`'
                | b'|'
                | b'~'
                | b'-'
        )
}

/// `Rfc9110::isToken($value)`: one or more `tchar`s.
pub fn is_token(value: &[u8]) -> bool {
    !value.is_empty() && value.iter().all(|&b| is_tchar(b))
}

/// `Rfc9110::isFieldValue($value)`: HTAB, visible ASCII, SP and obs-text
/// only.
pub fn is_field_value(value: &[u8]) -> bool {
    value
        .iter()
        .all(|&b| b == 0x09 || (0x20..=0x7e).contains(&b) || b >= 0x80)
}
