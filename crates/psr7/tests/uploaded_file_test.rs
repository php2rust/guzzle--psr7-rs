//! Port of tests/UploadedFileTest.php.
//!
//! `NoSeekStream` and `FnStream::decorate()` are test doubles here
//! ([`NoSeek`], [`RewindFails`]); `tempnam()` files are removed when the
//! test ends ([`TempFile`]).
//!
//! Upstream: guzzlehttp/psr7 tests/UploadedFileTest.php

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{env, fs, process};

use php2rs_compatibility_tools::value::stream::Resource;
use php2rs_compatibility_tools::value::{PhpArray, PhpString, Thrown, Value};
use php2rs_guzzle_psr7::exception;
use php2rs_guzzle_psr7::lazy_open_stream::LazyOpenStream;
use php2rs_guzzle_psr7::stream::Stream;
use php2rs_guzzle_psr7::uploaded_file::{UPLOAD_ERR_OK, UploadedFile};
use php2rs_guzzle_psr7::utils::{self, StreamSource};
use psr_http_message::{Stream as PsrStream, StreamInterface, UploadedFileInterface, Whence};

use crate::support::{assert_thrown, provider};

const CLASS: &str = "UploadedFileTest";

fn stream_for(content: &str) -> PsrStream {
    utils::stream_for(StreamSource::from(content), &PhpArray::new()).unwrap()
}

/// `tempnam(sys_get_temp_dir(), $prefix)`, unlinked when dropped (the
/// test's `tearDown()`).
struct TempFile(PathBuf);

impl TempFile {
    fn new(prefix: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = env::temp_dir().join(format!("{prefix}{}_{n}", process::id()));
        fs::write(&path, b"").unwrap();
        Self(path)
    }

    fn name(&self) -> Vec<u8> {
        self.0.to_str().unwrap().as_bytes().to_vec()
    }

    fn contents(&self) -> Vec<u8> {
        fs::read(&self.0).unwrap()
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// A uniquely named path that does not exist.
fn random_path(dir: &Path, suffix: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    dir.join(format!("missing-{}-{n}{suffix}", process::id()))
}

fn upload(stream: &PsrStream, size: Option<i64>) -> Arc<UploadedFile> {
    UploadedFile::new(
        StreamSource::Stream(Arc::clone(stream)),
        size,
        UPLOAD_ERR_OK,
        Some(b"filename.txt"),
        Some(b"text/plain"),
    )
    .unwrap()
}

fn not_ok(status: i64) -> Arc<UploadedFile> {
    UploadedFile::new(StreamSource::from("not ok"), Some(0), status, None, None).unwrap()
}

/// Every method forwards to the decorated stream.
macro_rules! forward {
    ($($method:ident($($arg:ident: $ty:ty),*) -> $ret:ty;)*) => {
        $(fn $method(&self, $($arg: $ty),*) -> $ret {
            self.0.$method($($arg),*)
        })*
    };
}

/// `new NoSeekStream($stream)`: not seekable.
struct NoSeek(PsrStream);

impl StreamInterface for NoSeek {
    forward! {
        to_php_string() -> Result<PhpString, Thrown>;
        close() -> Result<(), Thrown>;
        detach() -> Option<Resource>;
        get_size() -> Result<Option<i64>, Thrown>;
        tell() -> Result<i64, Thrown>;
        eof() -> bool;
        is_writable() -> bool;
        write(string: &[u8]) -> Result<i64, Thrown>;
        is_readable() -> bool;
        read(length: i64) -> Result<PhpString, Thrown>;
        get_contents() -> Result<PhpString, Thrown>;
        get_metadata(key: Option<&[u8]>) -> Value;
    }
    fn is_seekable(&self) -> bool {
        false
    }
    fn seek(&self, _: i64, _: Whence) -> Result<(), Thrown> {
        Err(exception::runtime("Cannot seek a NoSeekStream"))
    }
}

/// `FnStream::decorate($stream, ['isSeekable' => fn () => true, 'rewind'
/// => fn () => throw new \RuntimeException('Unable to rewind stream')])`.
struct RewindFails(PsrStream);

impl StreamInterface for RewindFails {
    forward! {
        to_php_string() -> Result<PhpString, Thrown>;
        close() -> Result<(), Thrown>;
        detach() -> Option<Resource>;
        get_size() -> Result<Option<i64>, Thrown>;
        tell() -> Result<i64, Thrown>;
        eof() -> bool;
        seek(offset: i64, whence: Whence) -> Result<(), Thrown>;
        is_writable() -> bool;
        write(string: &[u8]) -> Result<i64, Thrown>;
        is_readable() -> bool;
        read(length: i64) -> Result<PhpString, Thrown>;
        get_contents() -> Result<PhpString, Thrown>;
        get_metadata(key: Option<&[u8]>) -> Value;
    }
    fn is_seekable(&self) -> bool {
        true
    }
    fn rewind(&self) -> Result<(), Thrown> {
        Err(exception::runtime("Unable to rewind stream"))
    }
}

#[test]
fn test_raises_exception_on_invalid_stream_or_file() {
    for case in provider(CLASS, "invalidStreams") {
        let result = UploadedFile::new(
            StreamSource::Value(case.args[0].clone()),
            Some(0),
            UPLOAD_ERR_OK,
            None,
            None,
        );
        assert!(
            result.is_err_and(|e| exception::instance_of(&e, "InvalidArgumentException")),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_get_stream_returns_original_stream_object() {
    let resource = utils::try_fopen(b"php://temp", b"r").unwrap();
    let stream = Stream::new(&Value::Resource(resource), &PhpArray::new()).unwrap();
    let upload = UploadedFile::new(
        StreamSource::Stream(Arc::clone(&stream)),
        Some(0),
        UPLOAD_ERR_OK,
        None,
        None,
    )
    .unwrap();
    assert!(Arc::ptr_eq(&stream, &upload.get_stream().unwrap()));
}

#[test]
fn test_get_stream_returns_wrapped_php_stream() {
    let stream = utils::try_fopen(b"php://temp", b"wb+").unwrap();
    let upload = UploadedFile::new(
        StreamSource::from(stream.clone()),
        Some(0),
        UPLOAD_ERR_OK,
        None,
        None,
    )
    .unwrap();
    let upload_stream = upload.get_stream().unwrap().detach().unwrap();
    assert_eq!(stream.id(), upload_stream.id());
}

/// `ReflectionProperty($stream, 'filename')`: the stream is a
/// `LazyOpenStream` and this is its `$filename`.
#[test]
fn test_get_stream_returns_stream_for_file() {
    let stream = TempFile::new("stream_file");
    let upload = UploadedFile::new(
        StreamSource::from(PhpString::from(stream.name())),
        Some(0),
        UPLOAD_ERR_OK,
        None,
        None,
    )
    .unwrap();
    let upload_stream = upload.get_stream().unwrap();
    let r = LazyOpenStream::downcast(&upload_stream).unwrap();
    assert_eq!(stream.name(), r.filename());
}

#[test]
fn test_rejects_negative_size() {
    assert_thrown(
        UploadedFile::new(StreamSource::from("not ok"), Some(-1), 4, None, None),
        "InvalidArgumentException",
        "Uploaded file size must be a non-negative integer or null",
    );
}

#[test]
fn test_successful() {
    let stream = stream_for("Foo bar!");
    let upload = upload(&stream, stream.get_size().unwrap());
    assert_eq!(stream.get_size().unwrap(), upload.get_size());
    assert_eq!(
        Some(PhpString::from("filename.txt")),
        upload.get_client_filename()
    );
    assert_eq!(
        Some(PhpString::from("text/plain")),
        upload.get_client_media_type()
    );

    let to = TempFile::new("successful");
    upload.move_to(&to.name()).unwrap();
    assert!(to.0.exists());
    assert_eq!(stream.to_php_string().unwrap().as_bytes(), to.contents());
}

#[test]
fn test_move_raises_exception_for_empty_path() {
    let stream = stream_for("Foo bar!");
    let upload = upload(&stream, Some(0));
    assert_thrown(upload.move_to(b""), "InvalidArgumentException", "path");
}

#[test]
fn test_move_cannot_be_called_more_than_once() {
    let stream = stream_for("Foo bar!");
    let upload = upload(&stream, Some(0));
    let to = TempFile::new("diac");
    upload.move_to(&to.name()).unwrap();
    assert!(to.0.exists());
    assert_thrown(upload.move_to(&to.name()), "RuntimeException", "moved");
}

#[test]
fn test_cannot_retrieve_stream_after_move() {
    let stream = stream_for("Foo bar!");
    let upload = upload(&stream, Some(0));
    let to = TempFile::new("diac");
    upload.move_to(&to.name()).unwrap();
    assert!(to.0.exists());
    assert_thrown(upload.get_stream(), "RuntimeException", "moved");
}

#[test]
fn test_constructor_does_not_raise_exception_for_invalid_stream_when_error_status_present() {
    for case in provider(CLASS, "nonOkErrorStatus") {
        let status = case.int_or_null(0).unwrap();
        assert_eq!(status, not_ok(status).get_error(), "{}", case.name);
    }
}

/// The port renames only local files, so the target needs no wrapper whose
/// `rename()` fails.
#[test]
fn test_move_to_redacts_user_info_in_exception() {
    let uploaded_file = UploadedFile::new(
        StreamSource::from("psr7-upload://host/from"),
        Some(0),
        UPLOAD_ERR_OK,
        None,
        None,
    )
    .unwrap();

    assert_thrown(
        uploaded_file.move_to(b"psr7-upload://user:pass@host/to?versionId=1"),
        "RuntimeException",
        "Uploaded file could not be moved to psr7-upload://***@host/to?versionId=1",
    );
}

#[test]
fn test_move_to_raises_exception_when_error_status_present() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests");
    for case in provider(CLASS, "nonOkErrorStatus") {
        let uploaded_file = not_ok(case.int_or_null(0).unwrap());
        let target = random_path(&dir, "");
        assert_thrown(
            uploaded_file.move_to(target.to_str().unwrap().as_bytes()),
            "RuntimeException",
            "upload error",
        );
    }
}

#[test]
fn test_get_stream_raises_exception_when_error_status_present() {
    for case in provider(CLASS, "nonOkErrorStatus") {
        let uploaded_file = not_ok(case.int_or_null(0).unwrap());
        assert_thrown(
            uploaded_file.get_stream(),
            "RuntimeException",
            "upload error",
        );
    }
}

#[test]
fn test_move_to_creates_stream_if_only_a_filename_was_provided() {
    let this_file = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/uploaded_file_test.rs"
    ));
    let from = TempFile::new("copy_from");
    let to = TempFile::new("copy_to");
    fs::copy(this_file, &from.0).unwrap();

    let basename = from
        .0
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .as_bytes()
        .to_vec();
    let uploaded_file = UploadedFile::new(
        StreamSource::Value(Value::String(PhpString::from(from.name()))),
        Some(100),
        UPLOAD_ERR_OK,
        Some(&basename),
        Some(b"text/plain"),
    )
    .unwrap();
    uploaded_file.move_to(&to.name()).unwrap();

    assert_eq!(fs::read(this_file).unwrap(), to.contents());
}

#[test]
fn test_move_to_moves_complete_file_backed_upload_after_reading_stream() {
    let from = TempFile::new("copy_from");
    let to = TempFile::new("copy_to");
    let contents = "Foo bar!";
    fs::write(&from.0, contents).unwrap();

    let basename = from
        .0
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .as_bytes()
        .to_vec();
    let uploaded_file = UploadedFile::new(
        StreamSource::Value(Value::String(PhpString::from(from.name()))),
        Some(8),
        UPLOAD_ERR_OK,
        Some(&basename),
        Some(b"text/plain"),
    )
    .unwrap();
    assert_eq!(
        b"Foo",
        uploaded_file
            .get_stream()
            .unwrap()
            .read(3)
            .unwrap()
            .as_bytes()
    );

    uploaded_file.move_to(&to.name()).unwrap();

    assert!(to.0.exists());
    assert_eq!(contents.as_bytes(), to.contents());
}

#[test]
fn test_move_to_leaves_upload_active_when_target_path_is_invalid() {
    let stream = stream_for("Foo bar!");
    let uploaded_file = upload(&stream, stream.get_size().unwrap());
    let result = uploaded_file.move_to(b"");
    assert!(result.is_err_and(|e| exception::instance_of(&e, "InvalidArgumentException")));
    assert!(!uploaded_file.is_moved());
    assert!(Arc::ptr_eq(&stream, &uploaded_file.get_stream().unwrap()));
}

#[test]
fn test_move_to_leaves_upload_active_when_target_cannot_be_opened() {
    let stream = stream_for("Foo bar!");
    let uploaded_file = upload(&stream, stream.get_size().unwrap());
    let target = random_path(&env::temp_dir(), "/target.txt");

    let result = uploaded_file.move_to(target.to_str().unwrap().as_bytes());
    assert!(result.is_err_and(|e| exception::instance_of(&e, "RuntimeException")));
    assert!(!uploaded_file.is_moved());
    assert!(Arc::ptr_eq(&stream, &uploaded_file.get_stream().unwrap()));
    assert!(!target.exists());
}

#[test]
fn test_move_to_copies_non_seekable_stream_backed_upload_from_current_position() {
    let stream: PsrStream = Arc::new(NoSeek(stream_for("Foo bar!")));
    let uploaded_file = upload(&stream, None);
    assert_eq!(
        b"Foo ",
        uploaded_file
            .get_stream()
            .unwrap()
            .read(4)
            .unwrap()
            .as_bytes()
    );

    let to = TempFile::new("non_seekable_upload");
    uploaded_file.move_to(&to.name()).unwrap();

    assert_eq!(b"bar!".to_vec(), to.contents());
}

#[test]
fn test_move_to_copies_complete_seekable_stream_backed_upload_after_partial_read() {
    let stream = stream_for("Foo bar!");
    let uploaded_file = upload(&stream, stream.get_size().unwrap());
    assert_eq!(
        b"Foo ",
        uploaded_file
            .get_stream()
            .unwrap()
            .read(4)
            .unwrap()
            .as_bytes()
    );

    let to = TempFile::new("seekable_upload");
    uploaded_file.move_to(&to.name()).unwrap();

    assert_eq!(b"Foo bar!".to_vec(), to.contents());
}

#[test]
fn test_move_to_copies_complete_seekable_stream_backed_upload_from_end() {
    let stream = stream_for("Foo bar!");
    let uploaded_file = upload(&stream, stream.get_size().unwrap());
    assert_eq!(
        b"Foo bar!",
        uploaded_file
            .get_stream()
            .unwrap()
            .get_contents()
            .unwrap()
            .as_bytes()
    );

    let to = TempFile::new("seekable_upload");
    uploaded_file.move_to(&to.name()).unwrap();

    assert_eq!(b"Foo bar!".to_vec(), to.contents());
}

#[test]
fn test_move_to_leaves_upload_active_when_seekable_stream_cannot_rewind() {
    let stream: PsrStream = Arc::new(RewindFails(stream_for("Foo bar!")));
    let uploaded_file = upload(&stream, Some(8));
    let to = TempFile::new("seekable_upload");

    let result = uploaded_file.move_to(&to.name());
    assert!(!uploaded_file.is_moved());
    assert_thrown(result, "RuntimeException", "Unable to rewind stream");
}
