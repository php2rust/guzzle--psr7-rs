//! Port of MimeType.php: the MIME type of a file extension.
//!
//! Upstream's table (`MimeType::MIME_TYPES`, from jshttp/mime-db) is data:
//! `mime_types.tsv` holds it as `oracle/recorders/mime_types.php` writes
//! it from the pinned upstream file.
//!
//! Upstream: guzzlehttp/psr7 src/MimeType.php

use std::sync::LazyLock;

use php2rs_compatibility_tools::value::path;

use crate::utils;

/// `MimeType::MIME_TYPES`: extension and MIME type, sorted by extension.
static MIME_TYPES: LazyLock<Vec<(&'static [u8], &'static [u8])>> = LazyLock::new(|| {
    let mut types: Vec<_> = include_str!("mime_types.tsv")
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split_once('\t'))
        .map(|(extension, mime)| (extension.as_bytes(), mime.as_bytes()))
        .collect();
    types.sort_unstable();
    types
});

/// `MimeType::fromFilename($filename)`: the MIME type of the file's
/// extension (`pathinfo($filename, PATHINFO_EXTENSION)`).
pub fn from_filename(filename: &[u8]) -> Option<&'static [u8]> {
    from_extension(path::pathinfo_extension(filename))
}

/// `MimeType::fromExtension($extension)`: the MIME type of an extension,
/// compared without regard to ASCII case.
pub fn from_extension(extension: &[u8]) -> Option<&'static [u8]> {
    let extension = utils::ascii_to_lower(extension);
    MIME_TYPES
        .binary_search_by(|(e, _)| (*e).cmp(extension.as_slice()))
        .ok()
        .map(|i| MIME_TYPES[i].1)
}
