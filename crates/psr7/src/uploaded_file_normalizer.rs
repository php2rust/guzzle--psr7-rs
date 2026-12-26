//! Port of UploadedFileNormalizer.php: the uploaded file tree of a
//! `$_FILES`-shaped array (`@internal` upstream; `ServerRequest::
//! normalizeFiles()` is the public API).
//!
//! `new UploadedFile()` is called with `declare(strict_types=1)`, so a
//! client file name or media type that is not a string or null is the
//! `TypeError` PHP throws for the typed parameter.
//!
//! Upstream: guzzlehttp/psr7 src/UploadedFileNormalizer.php

use php2rs_compatibility_tools::value::{Key, PhpArray, PhpString, Thrown, Value};
use psr_http_message::{UploadedFileEntry, UploadedFiles};

use crate::uploaded_file::{self, UploadedFile};
use crate::utils::StreamSource;
use crate::{exception, integers};

/// `UploadedFileNormalizer::normalize($files)`: each `$_FILES` entry (or
/// uploaded file) as an uploaded file, keeping the nesting.
pub fn normalize(files: &PhpArray) -> Result<UploadedFiles, Thrown> {
    let mut normalized = Vec::new();
    for (key, value) in files.iter() {
        let entry = if let Some(file) = uploaded_file::from_value(value) {
            UploadedFileEntry::File(file)
        } else if let Value::Array(value) = value {
            if value.contains_key(&Key::from("tmp_name")) {
                create_uploaded_file_from_spec(value)?
            } else {
                UploadedFileEntry::Nested(normalize(value)?)
            }
        } else {
            return Err(exception::invalid_argument(
                "Invalid value in files specification",
            ));
        };
        normalized.push((key.clone(), entry));
    }
    Ok(normalized)
}

/// `$value[$key]`, `None` for a missing key.
fn get<'a>(array: &'a PhpArray, key: &str) -> Option<&'a Value> {
    array.get(&Key::from(key))
}

/// `isset($value[$key])`.
fn isset(array: &PhpArray, key: &str) -> bool {
    get(array, key).is_some_and(|v| !matches!(v, Value::Null))
}

/// `UploadedFileNormalizer::createUploadedFileFromSpec($value)`.
fn create_uploaded_file_from_spec(value: &PhpArray) -> Result<UploadedFileEntry, Thrown> {
    if !(isset(value, "tmp_name") && isset(value, "size") && isset(value, "error")) {
        return Err(exception::invalid_argument(
            "Invalid file specification; expected keys \"tmp_name\", \"size\", and \"error\".",
        ));
    }
    if matches!(get(value, "tmp_name"), Some(Value::Array(_))) {
        return Ok(UploadedFileEntry::Nested(normalize_nested_file_spec(
            value,
        )?));
    }
    let tmp_name = get(value, "tmp_name").cloned().unwrap_or_default();
    let size = integers::assert_non_negative_integer(
        get(value, "size").unwrap_or(&Value::Null),
        "Uploaded file size",
    )?;
    let error = integers::assert_non_negative_integer(
        get(value, "error").unwrap_or(&Value::Null),
        "Uploaded file error",
    )?;
    let name = optional_string(get(value, "name"), 4, "clientFilename")?;
    let media_type = optional_string(get(value, "type"), 5, "clientMediaType")?;
    let file = UploadedFile::new(
        StreamSource::Value(tmp_name),
        Some(size),
        error,
        name.as_ref().map(PhpString::as_bytes),
        media_type.as_ref().map(PhpString::as_bytes),
    )?;
    Ok(UploadedFileEntry::File(file))
}

/// A `?string` argument of `new UploadedFile()` under strict types.
fn optional_string(
    value: Option<&Value>,
    position: u8,
    name: &str,
) -> Result<Option<PhpString>, Thrown> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(other) => Err(exception::new(
            "TypeError",
            format!(
                "{}::__construct(): Argument #{position} (${name}) must be of type ?string, {} given",
                UploadedFile::CLASS,
                other.debug_type()
            ),
        )),
    }
}

/// `UploadedFileNormalizer::normalizeNestedFileSpec($files)`.
fn normalize_nested_file_spec(files: &PhpArray) -> Result<UploadedFiles, Thrown> {
    assert_nested_file_spec(files)?;
    let array = |key: &str| match get(files, key) {
        Some(Value::Array(a)) => Some(a),
        _ => None,
    };
    let empty = PhpArray::new();
    let tmp_names = array("tmp_name").unwrap_or(&empty);
    let sizes = array("size").unwrap_or(&empty);
    let errors = array("error").unwrap_or(&empty);
    let mut normalized = Vec::new();
    for (key, tmp_name) in tmp_names.iter() {
        let (Some(size), Some(error)) = (sizes.get(key), errors.get(key)) else {
            return Err(exception::invalid_argument(
                "Invalid nested file specification; expected \"tmp_name\", \"size\", and \"error\" arrays to have matching keys.",
            ));
        };
        // `$files['name'][$key] ?? null`.
        let optional = |name: &str| match get(files, name) {
            Some(Value::Array(a)) => a.get(key).cloned().unwrap_or_default(),
            _ => Value::Null,
        };
        let mut spec = PhpArray::new();
        spec.insert(Key::from("tmp_name"), tmp_name.clone());
        spec.insert(Key::from("size"), size.clone());
        spec.insert(Key::from("error"), error.clone());
        spec.insert(Key::from("name"), optional("name"));
        spec.insert(Key::from("type"), optional("type"));
        normalized.push((key.clone(), create_uploaded_file_from_spec(&spec)?));
    }
    Ok(normalized)
}

/// `UploadedFileNormalizer::assertNestedFileSpec($files)`.
fn assert_nested_file_spec(files: &PhpArray) -> Result<(), Thrown> {
    for key in ["tmp_name", "size", "error"] {
        if !matches!(get(files, key), Some(Value::Array(_))) {
            return Err(exception::invalid_argument(
                "Invalid nested file specification; expected keys \"tmp_name\", \"size\", and \"error\" to be arrays.",
            ));
        }
    }
    for key in ["name", "type"] {
        if isset(files, key) && !matches!(get(files, key), Some(Value::Array(_))) {
            return Err(exception::invalid_argument(format!(
                "Invalid nested file specification; expected key \"{key}\" to be an array when present."
            )));
        }
    }
    Ok(())
}
