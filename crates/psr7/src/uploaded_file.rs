//! Port of UploadedFile.php: a file uploaded with a request, from a
//! temporary file name or a stream.
//!
//! Upstream opens a file-backed upload's stream, and the target of a
//! stream-backed `moveTo()`, as `LazyOpenStream`s, which open the file on
//! first use. That class is not ported here yet: these streams are opened
//! when they are created (`getStream()`, `moveTo()`), so a file that
//! cannot be opened fails there rather than at the first read or write.
//! `moveTo()` of a file-backed upload renames the file, as upstream does
//! under the CLI SAPI (`move_uploaded_file()` of the web SAPIs is not
//! modelled). `Utils::copyToStream()` is not ported yet either: its loop
//! is copied here.
//!
//! Upstream: guzzlehttp/psr7 src/UploadedFile.php

#![expect(
    clippy::disallowed_types,
    reason = "a PHP uploaded file object is a handle shared by every request and variable holding it"
)]

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError, Weak};
use std::{fmt, fs, ptr};

use php_value::{PhpArray, PhpObject, PhpString, Thrown, Value, path};
use psr_http_message::{
    Stream as PsrStream, StreamInterface, UploadedFile as PsrUploadedFile, UploadedFileInterface,
};

use crate::diagnostic_value::escape;
use crate::exception::{self, TIMEOUT_EXCEPTION};
use crate::lock::lock;
use crate::stream::Stream;
use crate::utils::{self, StreamSource};
use crate::{integers, stream_timeout};

/// PHP's `UPLOAD_ERR_OK`.
pub const UPLOAD_ERR_OK: i64 = 0;
/// PHP's `UPLOAD_ERR_INI_SIZE`.
pub const UPLOAD_ERR_INI_SIZE: i64 = 1;
/// PHP's `UPLOAD_ERR_FORM_SIZE`.
pub const UPLOAD_ERR_FORM_SIZE: i64 = 2;
/// PHP's `UPLOAD_ERR_PARTIAL`.
pub const UPLOAD_ERR_PARTIAL: i64 = 3;
/// PHP's `UPLOAD_ERR_NO_FILE`.
pub const UPLOAD_ERR_NO_FILE: i64 = 4;
/// PHP's `UPLOAD_ERR_NO_TMP_DIR`.
pub const UPLOAD_ERR_NO_TMP_DIR: i64 = 6;
/// PHP's `UPLOAD_ERR_CANT_WRITE`.
pub const UPLOAD_ERR_CANT_WRITE: i64 = 7;
/// PHP's `UPLOAD_ERR_EXTENSION`.
pub const UPLOAD_ERR_EXTENSION: i64 = 8;

/// `UploadedFile::ERROR_MAP`.
const ERROR_MAP: [(i64, &str); 8] = [
    (UPLOAD_ERR_OK, "UPLOAD_ERR_OK"),
    (UPLOAD_ERR_INI_SIZE, "UPLOAD_ERR_INI_SIZE"),
    (UPLOAD_ERR_FORM_SIZE, "UPLOAD_ERR_FORM_SIZE"),
    (UPLOAD_ERR_PARTIAL, "UPLOAD_ERR_PARTIAL"),
    (UPLOAD_ERR_NO_FILE, "UPLOAD_ERR_NO_FILE"),
    (UPLOAD_ERR_NO_TMP_DIR, "UPLOAD_ERR_NO_TMP_DIR"),
    (UPLOAD_ERR_CANT_WRITE, "UPLOAD_ERR_CANT_WRITE"),
    (UPLOAD_ERR_EXTENSION, "UPLOAD_ERR_EXTENSION"),
];

/// The live [`UploadedFile`]s by address, for `$file instanceof
/// UploadedFile` on an uploaded file trait object.
static UPLOADED_FILES: LazyLock<Mutex<HashMap<usize, Weak<UploadedFile>>>> =
    LazyLock::new(Mutex::default);

#[expect(
    clippy::disallowed_methods,
    reason = "the map holds plain addresses: a panic elsewhere cannot leave it half-updated"
)]
fn registry() -> MutexGuard<'static, HashMap<usize, Weak<UploadedFile>>> {
    UPLOADED_FILES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// `GuzzleHttp\Psr7\UploadedFile`.
pub struct UploadedFile {
    client_filename: Option<PhpString>,
    client_media_type: Option<PhpString>,
    error: i64,
    file: Option<PhpString>,
    moved: Mutex<bool>,
    size: Option<i64>,
    stream: Option<PsrStream>,
}

impl fmt::Debug for UploadedFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UploadedFile")
            .field("client_filename", &self.client_filename)
            .field("client_media_type", &self.client_media_type)
            .field("error", &self.error)
            .field("file", &self.file)
            .field("moved", &self.is_moved())
            .field("size", &self.size)
            .field("stream", &self.stream.as_ref().map(Arc::as_ptr))
            .finish()
    }
}

impl Drop for UploadedFile {
    fn drop(&mut self) {
        let address = ptr::from_ref::<Self>(self).cast::<()>() as usize;
        registry().remove(&address);
    }
}

impl UploadedFile {
    /// `GuzzleHttp\Psr7\UploadedFile`.
    pub const CLASS: &'static str = "GuzzleHttp\\Psr7\\UploadedFile";

    /// `new UploadedFile($streamOrFile, $size, $errorStatus,
    /// $clientFilename, $clientMediaType)`: `stream_or_file` is a
    /// temporary file name (a string), a resource or a stream; with an
    /// upload error it is not looked at.
    pub fn new(
        stream_or_file: StreamSource,
        size: Option<i64>,
        error_status: i64,
        client_filename: Option<&[u8]>,
        client_media_type: Option<&[u8]>,
    ) -> Result<Arc<Self>, Thrown> {
        if !ERROR_MAP.iter().any(|(code, _)| *code == error_status) {
            return Err(exception::invalid_argument(
                "Invalid error status for UploadedFile",
            ));
        }
        let size = integers::assert_optional_non_negative_size(
            &size.map_or(Value::Null, Value::Int),
            "Uploaded file size",
        )?;
        let mut file = Self {
            client_filename: client_filename.map(PhpString::from),
            client_media_type: client_media_type.map(PhpString::from),
            error: error_status,
            file: None,
            moved: Mutex::new(false),
            size,
            stream: None,
        };
        if file.is_ok() {
            file.set_stream_or_file(stream_or_file)?;
        }
        let file = Arc::new(file);
        registry().insert(
            Arc::as_ptr(&file).cast::<()>() as usize,
            Arc::downgrade(&file),
        );
        Ok(file)
    }

    /// The [`UploadedFile`] behind an uploaded file trait object, `None`
    /// for other implementations (`$file instanceof UploadedFile`).
    pub fn downcast(file: &PsrUploadedFile) -> Option<Arc<Self>> {
        let address = Arc::as_ptr(file).cast::<()>() as usize;
        registry().get(&address).and_then(Weak::upgrade)
    }

    /// `setStreamOrFile($streamOrFile)`.
    fn set_stream_or_file(&mut self, stream_or_file: StreamSource) -> Result<(), Thrown> {
        match stream_or_file {
            StreamSource::Value(Value::String(file)) => self.file = Some(file),
            StreamSource::Value(Value::Resource(resource)) => {
                self.stream = Some(Stream::new(&Value::Resource(resource), &PhpArray::new())?);
            }
            StreamSource::Stream(stream) => self.stream = Some(stream),
            _ => {
                return Err(exception::invalid_argument(
                    "Invalid stream or file provided for UploadedFile",
                ));
            }
        }
        Ok(())
    }

    /// `isOk()`.
    const fn is_ok(&self) -> bool {
        self.error == UPLOAD_ERR_OK
    }

    /// `isMoved()`.
    pub fn is_moved(&self) -> bool {
        *lock(&self.moved)
    }

    /// The temporary file name of a file-backed upload (`$file`).
    pub const fn file(&self) -> Option<&PhpString> {
        self.file.as_ref()
    }

    /// `validateActive()`.
    fn validate_active(&self) -> Result<(), Thrown> {
        if !self.is_ok() {
            let name = ERROR_MAP
                .iter()
                .find(|(code, _)| *code == self.error)
                .map_or("", |(_, name)| name);
            return Err(exception::runtime(format!(
                "Cannot retrieve stream due to upload error ({name})"
            )));
        }
        if self.is_moved() {
            return Err(exception::runtime(
                "Cannot retrieve stream after it has already been moved",
            ));
        }
        Ok(())
    }

    /// The stream of a file-backed upload (upstream's `LazyOpenStream`).
    fn open(filename: &[u8], mode: &[u8]) -> Result<PsrStream, Thrown> {
        let resource = utils::try_fopen(filename, mode)?;
        utils::stream_for(StreamSource::from(resource), &PhpArray::new())
    }
}

/// `Utils::copyToStream($source, $dest)`: copies to the end of `source`.
fn copy_to_stream(source: &dyn StreamInterface, dest: &dyn StreamInterface) -> Result<i64, Thrown> {
    let mut copied = 0;
    while !source.eof() {
        let buf = stream_timeout::read(source, 8192, "Unable to read from stream: timed out")?;
        if buf.as_bytes().is_empty() {
            break;
        }
        write_all(dest, buf.as_bytes())?;
        let len = i64::try_from(buf.as_bytes().len()).unwrap_or(i64::MAX);
        copied = integers::add(copied, len)?;
    }
    Ok(copied)
}

/// `Utils::writeAll($dest, $buf)`.
fn write_all(dest: &dyn StreamInterface, buf: &[u8]) -> Result<(), Thrown> {
    let mut written = 0;
    while written < buf.len() {
        let result = match dest.write(&buf[written..]) {
            Ok(result) => result,
            Err(e) if exception::instance_of(&e, TIMEOUT_EXCEPTION) => return Err(e),
            Err(e) if exception::instance_of(&e, "RuntimeException") => {
                stream_timeout::throw_if_write_timed_out(dest, Some(e.clone()))?;
                return Err(e);
            }
            Err(e) => return Err(e),
        };
        if result <= 0 {
            stream_timeout::throw_if_write_timed_out(dest, None)?;
            return Err(exception::runtime("Unable to write to stream"));
        }
        written += usize::try_from(result).unwrap_or(usize::MAX);
    }
    Ok(())
}

impl UploadedFileInterface for UploadedFile {
    fn get_stream(&self) -> Result<PsrStream, Thrown> {
        self.validate_active()?;
        if let Some(stream) = &self.stream {
            return Ok(stream.clone());
        }
        Self::open(
            self.file.as_ref().map_or(&b""[..], PhpString::as_bytes),
            b"r+",
        )
    }

    fn move_to(&self, target_path: &[u8]) -> Result<(), Thrown> {
        self.validate_active()?;
        if target_path.is_empty() {
            return Err(exception::invalid_argument(
                "Invalid path provided for move operation; must be a non-empty string",
            ));
        }
        // `if ($this->file)`: a name other than '' and '0'.
        let moved = if let Some(file) = self
            .file
            .as_ref()
            .filter(|f| !matches!(f.as_bytes(), b"" | b"0"))
        {
            // PHP_SAPI === 'cli': rename().
            if let (Some(from), Some(to)) =
                (path::to_path(file.as_bytes()), path::to_path(target_path))
            {
                fs::rename(from, to).is_ok()
            } else {
                false
            }
        } else {
            let stream = self.get_stream()?;
            if stream.is_seekable() {
                stream.rewind()?;
            }
            let dest = Self::open(target_path, b"w")?;
            copy_to_stream(&*stream, &*dest)?;
            true
        };
        if !moved {
            return Err(exception::runtime(format!(
                "Uploaded file could not be moved to {}",
                escape(target_path)
            )));
        }
        *lock(&self.moved) = true;
        Ok(())
    }

    fn get_size(&self) -> Option<i64> {
        self.size
    }

    fn get_error(&self) -> i64 {
        self.error
    }

    fn get_client_filename(&self) -> Option<PhpString> {
        self.client_filename.clone()
    }

    fn get_client_media_type(&self) -> Option<PhpString> {
        self.client_media_type.clone()
    }
}

/// An `UploadedFileInterface` object as a PHP value, for the PHP arrays
/// that hold uploaded files (`normalizeFiles()`, `withUploadedFiles()`).
pub struct UploadedFileObject {
    file: PsrUploadedFile,
}

impl fmt::Debug for UploadedFileObject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("UploadedFileObject")
            .field(&Arc::as_ptr(&self.file).cast::<()>())
            .finish()
    }
}

impl PhpObject for UploadedFileObject {
    fn class(&self) -> &str {
        UploadedFile::CLASS
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }

    fn instance_of(&self, class: &str) -> bool {
        class == "Psr\\Http\\Message\\UploadedFileInterface"
    }
}

/// An uploaded file as a PHP object value.
pub fn to_value(file: PsrUploadedFile) -> Value {
    Value::new_object(UploadedFileObject { file })
}

/// The uploaded file a PHP value holds (`$value instanceof
/// UploadedFileInterface`).
pub fn from_value(value: &Value) -> Option<PsrUploadedFile> {
    let Value::Object(object) = value else {
        return None;
    };
    object
        .downcast_ref::<UploadedFileObject>()
        .map(|o| o.file.clone())
}
