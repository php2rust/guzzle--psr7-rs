//! Port of the parts of Utils.php that the ported classes use.
//!
//! Upstream: guzzlehttp/psr7 src/Utils.php

/// `Utils::asciiToLower($string)`: ASCII letters only, whatever the
/// locale.
pub fn ascii_to_lower(string: &[u8]) -> Vec<u8> {
    string.to_ascii_lowercase()
}

/// `Utils::asciiToUpper($string)`.
pub fn ascii_to_upper(string: &[u8]) -> Vec<u8> {
    string.to_ascii_uppercase()
}
