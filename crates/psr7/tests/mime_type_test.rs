//! Port of tests/MimeTypeTest.php.
//!
//! Upstream: guzzlehttp/psr7 tests/MimeTypeTest.php

use php2rs_guzzle_psr7::mime_type;

#[test]
fn test_determine_from_extension() {
    assert_eq!(None, mime_type::from_extension(b"not-a-real-extension"));
    assert_eq!(
        Some(&b"application/json"[..]),
        mime_type::from_extension(b"json")
    );
}

#[test]
fn test_determine_from_filename() {
    assert_eq!(
        Some(&b"image/jpeg"[..]),
        mime_type::from_filename(b"/tmp/images/IMG034821.JPEG")
    );
}
