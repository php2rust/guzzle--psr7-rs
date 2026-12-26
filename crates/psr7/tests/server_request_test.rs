//! Port of tests/ServerRequestTest.php.
//!
//! `fromGlobals()` and `getUriFromGlobals()` read the superglobals the
//! tests set; here the tests pass them ([`Globals`]). The tests run by
//! the CLI, where `apache_request_headers()` does not exist
//! (`apache_request_headers: None`), except those that define it (`Some`).
//! `assertEquals()` of uploaded files compares their properties
//! ([`assert_files_equal`]). A `ServerRequest` is a value here, so
//! `assertNotSame()` of two requests holds by construction, and
//! `assertSame()` compares their state.
//!
//! Upstream: guzzlehttp/psr7 tests/ServerRequestTest.php

use std::sync::Arc;

use php2rs_compatibility_tools::value::object::StdClass;
use php2rs_compatibility_tools::value::{Key, PhpArray, PhpObject, PhpString, Thrown, Value};
use php2rs_guzzle_psr7::server_request::{Globals, ServerRequest};
use php2rs_guzzle_psr7::uploaded_file::{self, UPLOAD_ERR_NO_FILE, UPLOAD_ERR_OK, UploadedFile};
use php2rs_guzzle_psr7::utils::StreamSource;
use php2rs_guzzle_psr7::{exception, uri};
use psr_http_message::{
    MessageInterface, RequestInterface, ServerRequestInterface, UploadedFile as PsrUploadedFile,
    UploadedFileEntry, UploadedFiles,
};
use symfony_deprecation_contracts::collect;

use crate::response_test::{headers_of, t};
use crate::support::{assert_thrown, provider};

const CLASS: &str = "ServerRequestTest";

/// A PHP array with string keys.
fn a(entries: Vec<(&str, Value)>) -> Value {
    let mut array = PhpArray::new();
    for (key, value) in entries {
        array.insert(Key::from(key), value);
    }
    Value::Array(array)
}

/// A PHP list.
fn l(values: Vec<Value>) -> Value {
    Value::Array(PhpArray::list(values))
}

fn s(value: &str) -> Value {
    Value::from(value)
}

fn array(value: Value) -> PhpArray {
    let Value::Array(array) = value else {
        panic!("no array: {value:?}")
    };
    array
}

fn server(entries: Vec<(&str, &str)>) -> PhpArray {
    array(a(entries.into_iter().map(|(k, v)| (k, s(v))).collect()))
}

/// `$_SERVER = $server; $_COOKIE = $_POST = $_GET = $_FILES = [];`.
fn globals(server: PhpArray) -> Globals {
    Globals {
        server,
        ..Globals::default()
    }
}

fn from_globals(server: PhpArray) -> ServerRequest {
    ServerRequest::from_globals(&globals(server)).unwrap()
}

fn new_request() -> ServerRequest {
    ServerRequest::new(b"GET", "/", &PhpArray::new(), None, b"1.1", PhpArray::new()).unwrap()
}

fn uploaded(
    file: &str,
    size: i64,
    error: i64,
    name: Option<&str>,
    media_type: Option<&str>,
) -> PsrUploadedFile {
    UploadedFile::new(
        StreamSource::from(file),
        Some(size),
        error,
        name.map(str::as_bytes),
        media_type.map(str::as_bytes),
    )
    .unwrap()
}

/// `new UploadedFile($file, $size, $error, $name, $type)` in a PHP array.
fn file_value(
    file: &str,
    size: i64,
    error: i64,
    name: Option<&str>,
    media_type: Option<&str>,
) -> Value {
    uploaded_file::to_value(uploaded(file, size, error, name, media_type))
}

/// An expected uploaded file tree, as `assertEquals()` compares it.
enum Expected {
    File(
        &'static str,
        i64,
        i64,
        Option<&'static str>,
        Option<&'static str>,
    ),
    Nested(Vec<(Key, Self)>),
}

const fn file(
    file: &'static str,
    size: i64,
    error: i64,
    name: Option<&'static str>,
    media_type: Option<&'static str>,
) -> Expected {
    Expected::File(file, size, error, name, media_type)
}

const fn nested(entries: Vec<(Key, Expected)>) -> Expected {
    Expected::Nested(entries)
}

fn k(key: &str) -> Key {
    Key::from(key)
}

fn ki(key: i64) -> Key {
    Key::from(key)
}

/// `assertEquals($expected, $files)`: the same keys, and uploaded files
/// with the same properties.
fn assert_files_equal(expected: &[(Key, Expected)], actual: &UploadedFiles, at: &str) {
    assert_eq!(expected.len(), actual.len(), "{at}: entry count");
    for ((expected_key, expected), (key, entry)) in expected.iter().zip(actual) {
        assert_eq!(expected_key, key, "{at}");
        match (expected, entry) {
            (Expected::File(path, size, error, name, media_type), UploadedFileEntry::File(f)) => {
                let file = UploadedFile::downcast(f).unwrap();
                // An upload with an error keeps no file (`$file` is null).
                let expected_file = (*error == UPLOAD_ERR_OK).then(|| PhpString::from(*path));
                assert_eq!(expected_file.as_ref(), file.file(), "{at}: file");
                assert_eq!(Some(*size), f.get_size(), "{at}: size");
                assert_eq!(*error, f.get_error(), "{at}: error");
                assert_eq!(
                    name.map(PhpString::from),
                    f.get_client_filename(),
                    "{at}: name"
                );
                assert_eq!(
                    media_type.map(PhpString::from),
                    f.get_client_media_type(),
                    "{at}: type"
                );
                assert!(!file.is_moved(), "{at}: moved");
            }
            (Expected::Nested(expected), UploadedFileEntry::Nested(actual)) => {
                assert_files_equal(expected, actual, at);
            }
            _ => panic!("{at}: a file where a tree was expected, or the reverse"),
        }
    }
}

/// `assertSame($files, $request->getUploadedFiles())`: the same keys and
/// the same uploaded file instances.
fn assert_same_files(expected: &PhpArray, actual: &UploadedFiles) {
    assert_eq!(expected.len(), actual.len());
    for ((expected_key, expected), (key, entry)) in expected.iter().zip(actual) {
        assert_eq!(expected_key, key);
        match (expected, entry) {
            (Value::Array(expected), UploadedFileEntry::Nested(actual)) => {
                assert_same_files(expected, actual);
            }
            (value, UploadedFileEntry::File(file)) => {
                let expected = uploaded_file::from_value(value).unwrap();
                assert!(Arc::ptr_eq(&expected, file));
            }
            _ => panic!("tree shapes differ"),
        }
    }
}

/// A `dataNormalizeFiles()` case: name, `$_FILES`, expected tree.
type NormalizeFilesCase = (&'static str, Value, Vec<(Key, Expected)>);

#[expect(clippy::too_many_lines, reason = "the upstream data provider")]
fn data_normalize_files() -> Vec<NormalizeFilesCase> {
    let spec = |name: &str, media_type: &str, tmp_name: &str, error: i64, size: i64| {
        a(vec![
            ("name", s(name)),
            ("type", s(media_type)),
            ("tmp_name", s(tmp_name)),
            ("error", Value::Int(error)),
            ("size", Value::Int(size)),
        ])
    };
    let my_file = || {
        file(
            "/tmp/php/php1h4j1o",
            123,
            UPLOAD_ERR_OK,
            Some("MyFile.txt"),
            Some("text/plain"),
        )
    };
    let no_file = || file("", 0, UPLOAD_ERR_NO_FILE, Some(""), Some(""));
    vec![
        ("No files", a(vec![]), vec![]),
        (
            "Single file",
            a(vec![(
                "file",
                spec(
                    "MyFile.txt",
                    "text/plain",
                    "/tmp/php/php1h4j1o",
                    UPLOAD_ERR_OK,
                    123,
                ),
            )]),
            vec![(k("file"), my_file())],
        ),
        (
            "Single file without optional metadata",
            a(vec![(
                "file",
                a(vec![
                    ("tmp_name", s("/tmp/php/php1h4j1o")),
                    ("error", Value::Int(UPLOAD_ERR_OK)),
                    ("size", Value::Int(123)),
                ]),
            )]),
            vec![(
                k("file"),
                file("/tmp/php/php1h4j1o", 123, UPLOAD_ERR_OK, None, None),
            )],
        ),
        (
            "Empty file",
            a(vec![(
                "image_file",
                spec("", "", "", UPLOAD_ERR_NO_FILE, 0),
            )]),
            vec![(k("image_file"), no_file())],
        ),
        (
            "Already Converted",
            a(vec![(
                "file",
                file_value(
                    "/tmp/php/php1h4j1o",
                    123,
                    UPLOAD_ERR_OK,
                    Some("MyFile.txt"),
                    Some("text/plain"),
                ),
            )]),
            vec![(k("file"), my_file())],
        ),
        (
            "Already Converted array",
            a(vec![(
                "file",
                l(vec![
                    file_value(
                        "/tmp/php/php1h4j1o",
                        123,
                        UPLOAD_ERR_OK,
                        Some("MyFile.txt"),
                        Some("text/plain"),
                    ),
                    file_value("", 0, UPLOAD_ERR_NO_FILE, Some(""), Some("")),
                ]),
            )]),
            vec![(
                k("file"),
                nested(vec![(ki(0), my_file()), (ki(1), no_file())]),
            )],
        ),
        (
            "Multiple files",
            a(vec![
                (
                    "text_file",
                    spec(
                        "MyFile.txt",
                        "text/plain",
                        "/tmp/php/php1h4j1o",
                        UPLOAD_ERR_OK,
                        123,
                    ),
                ),
                ("image_file", spec("", "", "", UPLOAD_ERR_NO_FILE, 0)),
            ]),
            vec![(k("text_file"), my_file()), (k("image_file"), no_file())],
        ),
        (
            "Nested files",
            a(vec![
                (
                    "file",
                    a(vec![
                        ("name", l(vec![s("MyFile.txt"), s("Image.png")])),
                        ("type", l(vec![s("text/plain"), s("image/png")])),
                        (
                            "tmp_name",
                            l(vec![s("/tmp/php/hp9hskjhf"), s("/tmp/php/php1h4j1o")]),
                        ),
                        (
                            "error",
                            l(vec![Value::Int(UPLOAD_ERR_OK), Value::Int(UPLOAD_ERR_OK)]),
                        ),
                        ("size", l(vec![Value::Int(123), Value::Int(7349)])),
                    ]),
                ),
                (
                    "nested",
                    a(vec![
                        (
                            "name",
                            a(vec![
                                ("other", s("Flag.txt")),
                                ("test", l(vec![s("Stuff.txt"), s("")])),
                            ]),
                        ),
                        (
                            "type",
                            a(vec![
                                ("other", s("text/plain")),
                                ("test", l(vec![s("text/plain"), s("")])),
                            ]),
                        ),
                        (
                            "tmp_name",
                            a(vec![
                                ("other", s("/tmp/php/hp9hskjhf")),
                                ("test", l(vec![s("/tmp/php/asifu2gp3"), s("")])),
                            ]),
                        ),
                        (
                            "error",
                            a(vec![
                                ("other", Value::Int(UPLOAD_ERR_OK)),
                                (
                                    "test",
                                    l(vec![
                                        Value::Int(UPLOAD_ERR_OK),
                                        Value::Int(UPLOAD_ERR_NO_FILE),
                                    ]),
                                ),
                            ]),
                        ),
                        (
                            "size",
                            a(vec![
                                ("other", Value::Int(421)),
                                ("test", l(vec![Value::Int(32), Value::Int(0)])),
                            ]),
                        ),
                    ]),
                ),
            ]),
            vec![
                (
                    k("file"),
                    nested(vec![
                        (
                            ki(0),
                            file(
                                "/tmp/php/hp9hskjhf",
                                123,
                                UPLOAD_ERR_OK,
                                Some("MyFile.txt"),
                                Some("text/plain"),
                            ),
                        ),
                        (
                            ki(1),
                            file(
                                "/tmp/php/php1h4j1o",
                                7349,
                                UPLOAD_ERR_OK,
                                Some("Image.png"),
                                Some("image/png"),
                            ),
                        ),
                    ]),
                ),
                (
                    k("nested"),
                    nested(vec![
                        (
                            k("other"),
                            file(
                                "/tmp/php/hp9hskjhf",
                                421,
                                UPLOAD_ERR_OK,
                                Some("Flag.txt"),
                                Some("text/plain"),
                            ),
                        ),
                        (
                            k("test"),
                            nested(vec![
                                (
                                    ki(0),
                                    file(
                                        "/tmp/php/asifu2gp3",
                                        32,
                                        UPLOAD_ERR_OK,
                                        Some("Stuff.txt"),
                                        Some("text/plain"),
                                    ),
                                ),
                                (ki(1), no_file()),
                            ]),
                        ),
                    ]),
                ),
            ],
        ),
        (
            "Nested files without optional metadata",
            a(vec![(
                "file",
                a(vec![
                    ("tmp_name", l(vec![s("/tmp/php/hp9hskjhf")])),
                    ("error", l(vec![Value::Int(UPLOAD_ERR_OK)])),
                    ("size", l(vec![Value::Int(123)])),
                ]),
            )]),
            vec![(
                k("file"),
                nested(vec![(
                    ki(0),
                    file("/tmp/php/hp9hskjhf", 123, UPLOAD_ERR_OK, None, None),
                )]),
            )],
        ),
        (
            "Nested files ignore metadata without a matching temporary file",
            a(vec![(
                "file",
                a(vec![
                    ("tmp_name", l(vec![s("/tmp/php/hp9hskjhf")])),
                    (
                        "error",
                        l(vec![
                            Value::Int(UPLOAD_ERR_OK),
                            Value::Int(UPLOAD_ERR_NO_FILE),
                        ]),
                    ),
                    ("size", l(vec![Value::Int(123), Value::Int(0)])),
                    ("name", l(vec![s("MyFile.txt"), s("")])),
                    ("type", l(vec![s("text/plain"), s("")])),
                ]),
            )]),
            vec![(
                k("file"),
                nested(vec![(
                    ki(0),
                    file(
                        "/tmp/php/hp9hskjhf",
                        123,
                        UPLOAD_ERR_OK,
                        Some("MyFile.txt"),
                        Some("text/plain"),
                    ),
                )]),
            )],
        ),
    ]
}

#[test]
fn test_normalize_files() {
    for (name, files, expected) in data_normalize_files() {
        let result = ServerRequest::normalize_files(&array(files)).unwrap();
        assert_files_equal(&expected, &result, name);
    }
}

#[test]
fn test_normalize_files_raises_exception() {
    for case in provider(CLASS, "invalidFileSpecifications") {
        let Value::Array(files) = &case.args[0] else {
            panic!("{}: no array", case.name)
        };
        let message = String::from_utf8(case.bytes(1)).unwrap();
        let result = ServerRequest::normalize_files(files);
        let Err(e) = result else {
            panic!("{}: no exception", case.name)
        };
        assert!(
            exception::instance_of(&e, "InvalidArgumentException"),
            "{}",
            case.name
        );
        assert!(
            t(&e.message).contains(&message),
            "{}: {}",
            case.name,
            t(&e.message)
        );
    }
}

#[test]
fn test_get_uri_from_globals() {
    for case in provider(CLASS, "dataGetUriFromGlobals") {
        let Value::Array(server) = &case.args[1] else {
            panic!("{}: no array", case.name)
        };
        let uri = ServerRequest::get_uri_from_globals(server).unwrap();
        // assertEquals(new Uri($expected), ...)
        assert_eq!(
            case.bytes(0),
            uri.to_php_string().as_bytes(),
            "{}",
            case.name
        );
        assert_eq!(Some(uri::Uri::CLASS), uri::class_of(&uri), "{}", case.name);
    }
}

#[test]
fn test_get_uri_from_globals_request_target_forms() {
    for case in provider(CLASS, "dataGetUriFromGlobalsRequestTargetForms") {
        let Value::Array(server) = &case.args[0] else {
            panic!("{}: no array", case.name)
        };
        let uri = ServerRequest::get_uri_from_globals(server).unwrap();
        assert_eq!(
            case.bytes(1),
            uri.to_php_string().as_bytes(),
            "{}",
            case.name
        );
        assert_eq!(case.bytes(2), uri.get_host().as_bytes(), "{}", case.name);
        assert_eq!(case.int_or_null(3), uri.get_port(), "{}", case.name);
        assert_eq!(case.bytes(4), uri.get_path().as_bytes(), "{}", case.name);
        assert_eq!(case.bytes(5), uri.get_query().as_bytes(), "{}", case.name);
    }
}

#[test]
fn test_from_globals_request_target_forms() {
    for case in provider(CLASS, "dataFromGlobalsRequestTargetForms") {
        let Value::Array(server) = &case.args[0] else {
            panic!("{}: no array", case.name)
        };
        let request = from_globals(server.clone());
        assert_eq!(
            case.bytes(1),
            request.get_request_target().as_bytes(),
            "{}",
            case.name
        );
        assert_eq!(
            case.bytes(2),
            request.get_uri().to_php_string().as_bytes(),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_from_globals_keeps_valid_host_header_when_absolute_form_authority_differs() {
    let request = from_globals(server(vec![
        ("REQUEST_METHOD", "GET"),
        ("REQUEST_URI", "http://up.example:8080/admin?x=1"),
        ("HTTP_HOST", "good.example"),
    ]));
    assert_eq!("up.example", t(&request.get_uri().get_host()));
    assert_eq!("good.example", t(&request.get_header_line(b"Host")));
    assert_eq!(
        "http://up.example:8080/admin?x=1",
        t(&request.get_request_target())
    );
}

#[test]
fn test_from_globals_keeps_valid_host_header_when_connect_authority_differs() {
    let request = from_globals(server(vec![
        ("REQUEST_METHOD", "CONNECT"),
        ("REQUEST_URI", "up.example:443"),
        ("HTTP_HOST", "good.example"),
        ("SERVER_PORT", "+443"),
    ]));
    assert_eq!("up.example", t(&request.get_uri().get_host()));
    assert_eq!("up.example:443", t(&request.get_request_target()));
    assert_eq!("good.example", t(&request.get_header_line(b"Host")));
    assert_eq!(
        "http://up.example:443",
        t(&request.get_uri().to_php_string())
    );
}

#[test]
fn test_from_globals_normalizes_absolute_form_user_info_without_synthesizing_authorization() {
    let request = from_globals(server(vec![
        ("REQUEST_METHOD", "GET"),
        ("REQUEST_URI", "http://user:pass@evil.example/admin"),
        ("HTTP_HOST", "good.example"),
        ("SERVER_PORT", "+443"),
    ]));
    assert_eq!(
        "http://evil.example/admin",
        t(&request.get_uri().to_php_string())
    );
    assert_eq!(
        "http://evil.example/admin",
        t(&request.get_request_target())
    );
    assert_eq!("evil.example", t(&request.get_uri().get_host()));
    assert_eq!("", t(&request.get_uri().get_user_info()));
    assert_eq!("good.example", t(&request.get_header_line(b"Host")));
    assert_eq!("", t(&request.get_header_line(b"Authorization")));
}

#[test]
fn test_from_globals_normalizes_empty_absolute_form_user_info_in_request_target() {
    let request = from_globals(server(vec![
        ("REQUEST_METHOD", "GET"),
        ("REQUEST_URI", "http://@evil.example/admin"),
        ("HTTP_HOST", "good.example"),
        ("SERVER_PORT", "+443"),
    ]));
    assert_eq!(
        "http://evil.example/admin",
        t(&request.get_uri().to_php_string())
    );
    assert_eq!(
        "http://evil.example/admin",
        t(&request.get_request_target())
    );
    assert_eq!("evil.example", t(&request.get_uri().get_host()));
    assert_eq!("", t(&request.get_uri().get_user_info()));
}

#[test]
fn test_from_globals_normalizes_absolute_form_request_target_with_control_character() {
    let request = from_globals(server(vec![
        ("REQUEST_METHOD", "GET"),
        ("REQUEST_URI", "http://up.example/admin\x7Fpath"),
        ("HTTP_HOST", "good.example"),
    ]));
    assert_eq!(
        "http://up.example/admin%7Fpath",
        t(&request.get_uri().to_php_string())
    );
    assert_eq!(
        "http://up.example/admin%7Fpath",
        t(&request.get_request_target())
    );
}

#[test]
fn test_get_uri_from_globals_rejects_invalid_server_port() {
    for case in provider(CLASS, "dataInvalidServerPort") {
        let mut server = server(vec![
            ("REQUEST_URI", "/blog/article.php?id=10&user=foo"),
            ("SERVER_ADDR", "217.112.82.20"),
            ("SERVER_NAME", "www.example.org"),
            ("SERVER_PROTOCOL", "HTTP/1.1"),
            ("REQUEST_METHOD", "POST"),
            ("QUERY_STRING", "id=10&user=foo"),
            ("HTTP_HOST", "www.example.org"),
            ("HTTPS", "on"),
        ]);
        server.insert(Key::from("SERVER_PORT"), case.args[0].clone());
        assert_thrown(
            ServerRequest::get_uri_from_globals(&server),
            "InvalidArgumentException",
            "Invalid SERVER_PORT",
        );
    }
}

#[test]
fn test_get_uri_from_globals_rejects_invalid_server_port_for_asterisk_form() {
    let server = server(vec![
        ("REQUEST_METHOD", "OPTIONS"),
        ("REQUEST_URI", "*"),
        ("HTTP_HOST", "www.example.org"),
        ("SERVER_PORT", "+443"),
    ]);
    assert_thrown(
        ServerRequest::get_uri_from_globals(&server),
        "InvalidArgumentException",
        "Invalid SERVER_PORT",
    );
}

#[test]
fn test_get_uri_from_globals_rejects_invalid_server_port_when_request_uri_is_missing() {
    let server = server(vec![
        ("HTTP_HOST", "www.example.org"),
        ("SERVER_PORT", "+443"),
    ]);
    assert_thrown(
        ServerRequest::get_uri_from_globals(&server),
        "InvalidArgumentException",
        "Invalid SERVER_PORT",
    );
}

#[test]
fn test_get_uri_from_globals_rejects_invalid_server_port_for_malformed_absolute_form_fallback() {
    let server = server(vec![
        ("REQUEST_URI", "http://up.example:bad/admin"),
        ("HTTP_HOST", "www.example.org"),
        ("SERVER_PORT", "+443"),
    ]);
    assert_thrown(
        ServerRequest::get_uri_from_globals(&server),
        "InvalidArgumentException",
        "Invalid SERVER_PORT",
    );
}

#[test]
fn test_get_uri_from_globals_accepts_absolute_form_zero_port_before_malformed_server_port() {
    let uri = ServerRequest::get_uri_from_globals(&server(vec![
        ("REQUEST_URI", "http://up.example:0/admin"),
        ("HTTP_HOST", "www.example.org"),
        ("SERVER_PORT", "+443"),
    ]))
    .unwrap();
    assert_eq!("http://up.example:0/admin", t(&uri.to_php_string()));
    assert_eq!("up.example", t(&uri.get_host()));
    assert_eq!(Some(0), uri.get_port());
    assert_eq!("/admin", t(&uri.get_path()));
}

#[test]
fn test_get_uri_from_globals_accepts_absolute_form_zero_padded_zero_port_before_malformed_server_port()
 {
    let uri = ServerRequest::get_uri_from_globals(&server(vec![
        ("REQUEST_URI", "http://up.example:0000/admin"),
        ("HTTP_HOST", "www.example.org"),
        ("SERVER_PORT", "+443"),
    ]))
    .unwrap();
    assert_eq!("http://up.example:0/admin", t(&uri.to_php_string()));
    assert_eq!("up.example", t(&uri.get_host()));
    assert_eq!(Some(0), uri.get_port());
    assert_eq!("/admin", t(&uri.get_path()));
}

#[test]
fn test_get_uri_from_globals_rejects_invalid_server_port_for_malformed_connect_fallback() {
    let server = server(vec![
        ("REQUEST_METHOD", "CONNECT"),
        ("REQUEST_URI", "up.example:not-a-port"),
        ("HTTP_HOST", "www.example.org"),
        ("SERVER_PORT", "+443"),
    ]);
    assert_thrown(
        ServerRequest::get_uri_from_globals(&server),
        "InvalidArgumentException",
        "Invalid SERVER_PORT",
    );
}

#[test]
fn test_from_globals_rejects_invalid_server_port_for_request_target_fallback() {
    for case in provider(
        CLASS,
        "dataFromGlobalsRejectsInvalidServerPortForRequestTargetFallback",
    ) {
        let Value::Array(params) = &case.args[0] else {
            panic!("{}: no array", case.name)
        };
        // `$serverParams + [...]`: the keys of the left array win.
        let mut server = params.clone();
        for (key, value) in [("HTTP_HOST", "www.example.org"), ("SERVER_PORT", "+443")] {
            if !server.contains_key(&Key::from(key)) {
                server.insert(Key::from(key), s(value));
            }
        }
        assert_thrown(
            ServerRequest::from_globals(&globals(server)),
            "InvalidArgumentException",
            "Invalid SERVER_PORT",
        );
    }
}

#[test]
fn test_from_globals() {
    let server = server(vec![
        ("REQUEST_URI", "/blog/article.php?id=10&user=foo"),
        ("SERVER_PORT", "443"),
        ("SERVER_ADDR", "217.112.82.20"),
        ("SERVER_NAME", "www.example.org"),
        ("SERVER_PROTOCOL", "HTTP/1.1"),
        ("REQUEST_METHOD", "POST"),
        ("QUERY_STRING", "id=10&user=foo"),
        ("DOCUMENT_ROOT", "/path/to/your/server/root/"),
        ("CONTENT_TYPE", "text/plain"),
        ("CONTENT_LENGTH", "123"),
        ("CONTENT_MD5", "Q2hlY2sgSW50ZWdyaXR5IQ=="),
        ("HTTP_HOST", "www.example.org"),
        ("HTTP_ACCEPT", "text/html"),
        ("HTTP_REFERRER", "https://example.com"),
        ("HTTP_USER_AGENT", "My User Agent"),
        ("HTTPS", "on"),
        ("REMOTE_ADDR", "193.60.168.69"),
        ("REMOTE_PORT", "5390"),
        ("SCRIPT_NAME", "/blog/article.php"),
        (
            "SCRIPT_FILENAME",
            "/path/to/your/server/root/blog/article.php",
        ),
        ("PHP_SELF", "/blog/article.php"),
    ]);
    let cookie = array(a(vec![("logged-in", s("yes!"))]));
    let post = array(a(vec![
        ("name", s("Pesho")),
        ("email", s("pesho@example.com")),
    ]));
    let get = array(a(vec![("id", Value::Int(10)), ("user", s("foo"))]));
    let files = array(a(vec![(
        "file",
        a(vec![
            ("name", s("MyFile.txt")),
            ("type", s("text/plain")),
            ("tmp_name", s("/tmp/php/php1h4j1o")),
            ("error", Value::Int(UPLOAD_ERR_OK)),
            ("size", Value::Int(123)),
        ]),
    )]));
    let request = ServerRequest::from_globals(&Globals {
        server,
        get: get.clone(),
        post: post.clone(),
        cookie: cookie.clone(),
        files,
        ..Globals::default()
    })
    .unwrap();

    assert_eq!("POST", t(&request.get_method()));
    let mut headers = headers_of(&request);
    headers.sort();
    let mut expected: Vec<(String, Vec<String>)> = [
        ("Host", "www.example.org"),
        ("Content-Type", "text/plain"),
        ("Content-Length", "123"),
        ("Content-Md5", "Q2hlY2sgSW50ZWdyaXR5IQ=="),
        ("Accept", "text/html"),
        ("Referrer", "https://example.com"),
        ("User-Agent", "My User Agent"),
    ]
    .into_iter()
    .map(|(name, value)| (name.to_owned(), vec![value.to_owned()]))
    .collect();
    expected.sort();
    // assertEquals() of arrays with string keys ignores their order.
    assert_eq!(expected, headers);
    assert_eq!("", t(&request.get_body().to_php_string().unwrap()));
    assert_eq!("1.1", t(&request.get_protocol_version()));
    assert!(Value::Array(cookie).identical(&Value::Array(request.get_cookie_params())));
    assert!(Value::Array(post).identical(&request.get_parsed_body()));
    assert!(Value::Array(get).identical(&Value::Array(request.get_query_params())));
    assert_eq!(
        "https://www.example.org/blog/article.php?id=10&user=foo",
        t(&request.get_uri().to_php_string())
    );
    assert_files_equal(
        &[(
            k("file"),
            file(
                "/tmp/php/php1h4j1o",
                123,
                UPLOAD_ERR_OK,
                Some("MyFile.txt"),
                Some("text/plain"),
            ),
        )],
        &request.get_uploaded_files(),
        "files",
    );
}

#[test]
fn test_from_globals_represents_empty_file_input_as_no_file_upload() {
    let files = array(a(vec![(
        "test_file",
        a(vec![
            ("name", s("")),
            ("type", s("")),
            ("tmp_name", s("")),
            ("error", Value::Int(UPLOAD_ERR_NO_FILE)),
            ("size", Value::Int(0)),
        ]),
    )]));
    let request = ServerRequest::from_globals(&Globals {
        server: server(vec![
            ("REQUEST_METHOD", "POST"),
            ("HTTP_HOST", "www.example.org"),
        ]),
        files,
        ..Globals::default()
    })
    .unwrap();
    assert_files_equal(
        &[(
            k("test_file"),
            file("", 0, UPLOAD_ERR_NO_FILE, Some(""), Some("")),
        )],
        &request.get_uploaded_files(),
        "files",
    );
}

#[test]
fn test_from_globals_normalizes_request_method() {
    for case in provider(CLASS, "requestMethodFromGlobalsProvider") {
        let mut server = server(vec![("REQUEST_URI", "/"), ("HTTP_HOST", "www.example.org")]);
        server.insert(Key::from("REQUEST_METHOD"), case.args[0].clone());
        let request = from_globals(server);
        assert_eq!(
            case.bytes(1),
            request.get_method().as_bytes(),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_from_globals_drops_invalid_host_header_when_uri_falls_back() {
    for case in provider(CLASS, "dataInvalidHostHeaderFromGlobals") {
        let mut server = server(vec![
            ("REQUEST_URI", "/"),
            ("SERVER_NAME", "good.example"),
            ("SERVER_PORT", "443"),
            ("HTTPS", "on"),
        ]);
        server.insert(Key::from("HTTP_HOST"), case.args[0].clone());
        let request = from_globals(server);
        assert_eq!(
            "good.example",
            t(&request.get_uri().get_host()),
            "{}",
            case.name
        );
        assert_eq!(
            "good.example",
            t(&request.get_header_line(b"Host")),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_from_globals_preserves_valid_host_header() {
    let request = from_globals(server(vec![
        ("REQUEST_URI", "/"),
        ("HTTP_HOST", "www.example.org:8324"),
        ("SERVER_NAME", "good.example"),
        ("SERVER_PORT", "443"),
        ("HTTPS", "on"),
    ]));
    assert_eq!("www.example.org", t(&request.get_uri().get_host()));
    assert_eq!(Some(8324), request.get_uri().get_port());
    assert_eq!("www.example.org:8324", t(&request.get_header_line(b"Host")));
}

#[test]
fn test_from_globals_does_not_trigger_the_host_deprecation() {
    let server = server(vec![
        ("REQUEST_URI", "/"),
        ("HTTP_HOST", "яндекс.рф"),
        ("SERVER_NAME", "good.example"),
        ("SERVER_PORT", "443"),
        ("HTTPS", "on"),
    ]);
    let ((request, uri), deprecations) = collect(|| {
        let request = from_globals(server.clone());
        let _ = request
            .with_uri(request.get_uri().with_path(b"/other").unwrap(), false)
            .unwrap();
        let uri = ServerRequest::get_uri_from_globals(&server).unwrap();
        (request, uri)
    });
    assert_eq!("яндекс.рф", t(&request.get_uri().get_host()));
    assert_eq!("яндекс.рф", t(&uri.get_host()));
    assert_eq!(0, deprecations.len());
}

#[test]
fn test_from_globals_preserves_leading_zero_host_header_port() {
    let request = from_globals(server(vec![
        ("REQUEST_URI", "/"),
        ("HTTP_HOST", "www.example.org:008324"),
        ("SERVER_NAME", "good.example"),
        ("SERVER_PORT", "443"),
        ("HTTPS", "on"),
    ]));
    assert_eq!("www.example.org", t(&request.get_uri().get_host()));
    assert_eq!(Some(8324), request.get_uri().get_port());
    assert_eq!(
        "www.example.org:008324",
        t(&request.get_header_line(b"Host"))
    );
}

#[test]
fn test_from_globals_derives_host_header_when_host_header_missing() {
    let request = from_globals(server(vec![
        ("REQUEST_URI", "/"),
        ("SERVER_NAME", "good.example"),
        ("SERVER_PORT", "443"),
        ("HTTPS", "on"),
    ]));
    assert_eq!("good.example", t(&request.get_uri().get_host()));
    assert_eq!("good.example", t(&request.get_header_line(b"Host")));
}

#[test]
fn test_from_globals_builds_headers_from_server_when_apache_request_headers_unavailable() {
    let request = from_globals(server(vec![
        ("REQUEST_URI", "/"),
        ("HTTP_HOST", "www.example.org"),
        ("HTTP_ACCEPT_LANGUAGE", "en-US"),
        ("HTTP_CONTENT_TYPE", "ignored/content-type"),
        ("HTTP_CONTENT_LENGTH", "999"),
        ("HTTP_CONTENT_MD5", "ignored-content-md5"),
        ("CONTENT_TYPE", "application/json"),
        ("CONTENT_LENGTH", "14"),
        ("CONTENT_MD5", "Q2hlY2sgSW50ZWdyaXR5IQ=="),
        ("HTTP_X_EMPTY", ""),
    ]));
    let mut headers = headers_of(&request);
    headers.sort();
    let mut expected: Vec<(String, Vec<String>)> = [
        ("Host", "www.example.org"),
        ("Accept-Language", "en-US"),
        ("Content-Type", "application/json"),
        ("Content-Length", "14"),
        ("Content-Md5", "Q2hlY2sgSW50ZWdyaXR5IQ=="),
        ("X-Empty", ""),
    ]
    .into_iter()
    .map(|(name, value)| (name.to_owned(), vec![value.to_owned()]))
    .collect();
    expected.sort();
    assert_eq!(expected, headers);
}

#[test]
fn test_from_globals_builds_authorization_header_from_server_fallback() {
    for case in provider(CLASS, "dataAuthorizationHeaderFromServer") {
        let Value::Array(params) = &case.args[0] else {
            panic!("{}: no array", case.name)
        };
        // array_merge([...], $serverParams)
        let mut server = server(vec![("REQUEST_URI", "/"), ("HTTP_HOST", "www.example.org")]);
        for (key, value) in params.iter() {
            server.insert(key.clone(), value.clone());
        }
        let request = from_globals(server);
        assert_eq!(
            vec![PhpString::from(case.bytes(1))],
            request.get_header(b"Authorization"),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_from_globals_ignores_non_string_server_headers() {
    let not_a_string = || l(vec![s("not a string")]);
    let server = array(a(vec![
        ("REQUEST_URI", s("/")),
        ("HTTP_HOST", s("www.example.org")),
        ("HTTP_X_BAD", not_a_string()),
        ("CONTENT_TYPE", not_a_string()),
        ("HTTP_CONTENT_TYPE", s("text/plain")),
        ("REDIRECT_HTTP_AUTHORIZATION", not_a_string()),
        ("PHP_AUTH_USER", not_a_string()),
        ("PHP_AUTH_DIGEST", not_a_string()),
    ]));
    let request = from_globals(server);
    assert!(!request.has_header(b"X-Bad"));
    assert!(!request.has_header(b"Authorization"));
    assert_eq!(
        vec![PhpString::from("text/plain")],
        request.get_header(b"Content-Type")
    );
}

/// `new class { public function __toString(): string { return
/// 'stringable'; } }`.
#[derive(Debug)]
struct Stringable;

impl PhpObject for Stringable {
    fn class(&self) -> &'static str {
        "class@anonymous"
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }

    fn to_php_string(&self) -> Option<PhpString> {
        Some(PhpString::from("stringable"))
    }
}

/// `fromGlobals()` where `apache_request_headers()` returns `headers`.
fn from_globals_with_apache(server: PhpArray, headers: Value) -> ServerRequest {
    ServerRequest::from_globals(&Globals {
        server,
        apache_request_headers: Some(headers),
        ..Globals::default()
    })
    .unwrap()
}

#[test]
fn test_from_globals_prefers_apache_request_headers_when_available() {
    let mut headers = array(a(vec![
        ("X-Native", s("native")),
        ("X-Int", Value::Int(123)),
        ("X-False", Value::Bool(false)),
        ("X-Stringable", Value::new_object(Stringable)),
        ("X-Array", l(vec![s("bad")])),
        ("X-Object", StdClass::object(PhpArray::new())),
    ]));
    headers.insert(Key::from(123), s("numeric header"));
    let request = from_globals_with_apache(
        server(vec![
            ("REQUEST_URI", "/"),
            ("HTTP_HOST", "www.example.org"),
            ("HTTP_X_FALLBACK", "fallback"),
        ]),
        Value::Array(headers),
    );
    assert_eq!(
        vec![PhpString::from("native")],
        request.get_header(b"X-Native")
    );
    assert_eq!("123", t(&request.get_header_line(b"X-Int")));
    assert_eq!(vec![PhpString::from("")], request.get_header(b"X-False"));
    assert_eq!("stringable", t(&request.get_header_line(b"X-Stringable")));
    assert_eq!("numeric header", t(&request.get_header_line(b"123")));
    assert!(!request.has_header(b"X-Array"));
    assert!(!request.has_header(b"X-Object"));
    assert!(!request.has_header(b"X-Fallback"));
}

#[test]
fn test_from_globals_drops_invalid_apache_host_header_when_uri_falls_back() {
    let request = from_globals_with_apache(
        server(vec![
            ("REQUEST_URI", "/"),
            ("HTTP_HOST", "bad.example:443:8443"),
            ("SERVER_NAME", "good.example"),
            ("SERVER_PORT", "443"),
            ("HTTPS", "on"),
        ]),
        a(vec![
            ("Host", s("bad.example:443:8443")),
            ("X-Native", s("native")),
        ]),
    );
    assert_eq!("good.example", t(&request.get_uri().get_host()));
    assert_eq!("good.example", t(&request.get_header_line(b"Host")));
    assert_eq!(
        vec![PhpString::from("native")],
        request.get_header(b"X-Native")
    );
}

#[test]
fn test_from_globals_drops_zero_port_apache_host_header_when_uri_falls_back() {
    let request = from_globals_with_apache(
        server(vec![
            ("REQUEST_URI", "/"),
            ("HTTP_HOST", "bad.example:0"),
            ("SERVER_NAME", "good.example"),
            ("SERVER_PORT", "443"),
            ("HTTPS", "on"),
        ]),
        a(vec![
            ("Host", s("bad.example:0")),
            ("X-Native", s("native")),
        ]),
    );
    assert_eq!("good.example", t(&request.get_uri().get_host()));
    assert_eq!("good.example", t(&request.get_header_line(b"Host")));
    assert_eq!(
        vec![PhpString::from("native")],
        request.get_header(b"X-Native")
    );
}

#[test]
fn test_from_globals_falls_back_when_apache_request_headers_returns_false() {
    let request = from_globals_with_apache(
        server(vec![
            ("REQUEST_URI", "/"),
            ("HTTP_HOST", "www.example.org"),
            ("HTTP_X_FALLBACK", "fallback"),
        ]),
        Value::Bool(false),
    );
    assert_eq!(
        vec![PhpString::from("fallback")],
        request.get_header(b"X-Fallback")
    );
}

#[test]
fn test_from_globals_defaults_non_string_method_and_protocol() {
    let request = from_globals(array(a(vec![
        ("REQUEST_METHOD", l(vec![s("POST")])),
        ("SERVER_PROTOCOL", l(vec![s("HTTP/1.1")])),
        ("REQUEST_URI", s("/")),
        ("SERVER_PORT", s("80")),
    ])));
    assert_eq!("GET", t(&request.get_method()));
    assert_eq!("1.1", t(&request.get_protocol_version()));
}

#[test]
fn test_from_globals_rejects_invalid_string_method() {
    for case in provider(CLASS, "invalidRequestMethodFromGlobalsProvider") {
        let mut server = server(vec![("REQUEST_URI", "/"), ("SERVER_PORT", "80")]);
        server.insert(Key::from("REQUEST_METHOD"), case.args[0].clone());
        let result = ServerRequest::from_globals(&globals(server));
        assert!(
            result.is_err_and(|e| exception::instance_of(&e, "InvalidArgumentException")),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_from_globals_rejects_invalid_string_server_protocol() {
    for case in provider(CLASS, "invalidServerProtocolFromGlobalsProvider") {
        let mut server = server(vec![
            ("REQUEST_METHOD", "GET"),
            ("REQUEST_URI", "/"),
            ("SERVER_PORT", "80"),
        ]);
        server.insert(Key::from("SERVER_PROTOCOL"), case.args[0].clone());
        let result = ServerRequest::from_globals(&globals(server));
        assert!(
            result.is_err_and(|e| exception::instance_of(&e, "InvalidArgumentException")),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_uploaded_files() {
    let request1 = new_request();
    let files = array(a(vec![(
        "file",
        file_value("test", 123, UPLOAD_ERR_OK, None, None),
    )]));
    let request2 = request1.with_uploaded_files_array(&files).unwrap();
    assert!(request1.get_uploaded_files().is_empty());
    assert_same_files(&files, &request2.get_uploaded_files());
}

/// `validUploadedFilesProvider()`: one uploaded file in every leaf.
fn valid_uploaded_files() -> Vec<(&'static str, PhpArray)> {
    let file = file_value("test", 123, UPLOAD_ERR_OK, None, None);
    vec![
        ("empty tree", PhpArray::new()),
        ("flat list", array(l(vec![file.clone(), file.clone()]))),
        (
            "nested named tree",
            array(a(vec![(
                "files",
                a(vec![
                    ("a", file.clone()),
                    ("b", l(vec![file.clone(), file])),
                ]),
            )])),
        ),
    ]
}

#[test]
fn test_with_uploaded_files_accepts_valid_trees() {
    for (name, files) in valid_uploaded_files() {
        let request = new_request();
        let new = request.with_uploaded_files_array(&files).unwrap();
        assert!(request.get_uploaded_files().is_empty(), "{name}");
        assert_same_files(&files, &new.get_uploaded_files());
    }
}

/// `invalidUploadedFilesProvider()`.
fn invalid_uploaded_files() -> Vec<(&'static str, PhpArray, &'static str)> {
    let file = || file_value("test", 123, UPLOAD_ERR_OK, None, None);
    vec![
        (
            "string leaf",
            array(a(vec![("file", s("not-a-file"))])),
            "string",
        ),
        (
            "integer leaf",
            array(a(vec![("file", Value::Int(1))])),
            "int",
        ),
        ("null leaf", array(a(vec![("file", Value::Null)])), "null"),
        (
            "object leaf",
            array(a(vec![("file", StdClass::object(PhpArray::new()))])),
            "stdClass",
        ),
        (
            "deeply nested invalid leaf",
            array(a(vec![(
                "files",
                a(vec![("nested", a(vec![("deep", s("not-a-file"))]))]),
            )])),
            "string",
        ),
        (
            "valid then invalid",
            array(a(vec![("a", file()), ("b", s("not-a-file"))])),
            "string",
        ),
    ]
}

#[test]
fn test_with_uploaded_files_rejects_invalid_trees() {
    for (name, files, expected_type) in invalid_uploaded_files() {
        let original = array(a(vec![(
            "file",
            file_value("test", 123, UPLOAD_ERR_OK, None, None),
        )]));
        let request = new_request().with_uploaded_files_array(&original).unwrap();
        let result = request.with_uploaded_files_array(&files);
        let Err(e) = result else {
            panic!("{name}: Uploaded file tree should have been rejected.")
        };
        assert!(
            exception::instance_of(&e, "InvalidArgumentException"),
            "{name}"
        );
        assert_eq!(
            format!(
                "Invalid uploaded file tree; expected UploadedFileInterface instances but {expected_type} provided."
            ),
            t(&e.message),
            "{name}"
        );
        assert_same_files(&original, &request.get_uploaded_files());
    }
}

#[test]
fn test_server_params() {
    let params = array(a(vec![("name", s("value"))]));
    let request =
        ServerRequest::new(b"GET", "/", &PhpArray::new(), None, b"1.1", params.clone()).unwrap();
    assert!(Value::Array(params).identical(&Value::Array(request.get_server_params())));
}

#[test]
fn test_cookie_params() {
    let request1 = new_request();
    let params = array(a(vec![("name", s("value"))]));
    let request2 = request1.with_cookie_params(params.clone());
    assert!(request1.get_cookie_params().is_empty());
    assert!(Value::Array(params).identical(&Value::Array(request2.get_cookie_params())));
}

#[test]
fn test_query_params() {
    let request1 = new_request();
    let params = array(a(vec![("name", s("value"))]));
    let request2 = request1.with_query_params(params.clone());
    assert!(request1.get_query_params().is_empty());
    assert!(Value::Array(params).identical(&Value::Array(request2.get_query_params())));
}

#[test]
fn test_parsed_body() {
    let request1 = new_request();
    let params = a(vec![("name", s("value"))]);
    let request2 = request1.with_parsed_body(params.clone()).unwrap();
    // assertEmpty(null)
    assert!(!request1.get_parsed_body().is_truthy());
    assert!(params.identical(&request2.get_parsed_body()));
}

#[test]
fn test_with_parsed_body_accepts_valid_values() {
    let values = [
        ("null", Value::Null),
        ("array", a(vec![("name", s("value"))])),
        (
            "object",
            StdClass::object(array(a(vec![("name", s("value"))]))),
        ),
    ];
    for (name, value) in values {
        let request = new_request();
        let new = request.with_parsed_body(value.clone()).unwrap();
        assert!(matches!(request.get_parsed_body(), Value::Null), "{name}");
        assert!(value.identical(&new.get_parsed_body()), "{name}");
    }
}

#[test]
fn test_with_parsed_body_rejects_invalid_values() {
    let values = [
        ("integer", Value::Int(1)),
        ("float", Value::Float(1.1)),
        ("string", s("body")),
        ("true", Value::Bool(true)),
        ("false", Value::Bool(false)),
    ];
    for (name, value) in values {
        let original = a(vec![("original", s("value"))]);
        let request = new_request().with_parsed_body(original.clone()).unwrap();
        let result: Result<ServerRequest, Thrown> = request.with_parsed_body(value);
        let Err(e) = result else {
            panic!("{name}: Parsed body value should have been rejected.")
        };
        assert!(
            exception::instance_of(&e, "InvalidArgumentException"),
            "{name}"
        );
        assert_eq!(
            "Parsed body must be an array, object, or null.",
            t(&e.message),
            "{name}"
        );
        assert!(original.identical(&request.get_parsed_body()), "{name}");
    }
}

fn attributes(request: &ServerRequest) -> Value {
    Value::Array(request.get_attributes())
}

#[test]
fn test_attributes() {
    let request1 = new_request();
    let request2 = request1.with_attribute(b"name", s("value"));
    let request3 = request2.with_attribute(b"other", s("otherValue"));
    let request4 = request3.without_attribute(b"other");
    let request5 = request3.without_attribute(b"unknown");

    // assertSame($request5, $request3): the same state.
    assert!(attributes(&request5).identical(&attributes(&request3)));

    assert!(request1.get_attributes().is_empty());
    assert!(matches!(
        request1.get_attribute(b"name", Value::Null),
        Value::Null
    ));
    assert!(
        s("something").identical(&request1.get_attribute(b"name", s("something"))),
        "Should return the default value"
    );

    assert!(s("value").identical(&request2.get_attribute(b"name", Value::Null)));
    assert!(a(vec![("name", s("value"))]).identical(&attributes(&request2)));
    assert!(
        a(vec![("name", s("value")), ("other", s("otherValue"))]).identical(&attributes(&request3))
    );
    assert!(a(vec![("name", s("value"))]).identical(&attributes(&request4)));
}

#[test]
fn test_null_attribute() {
    let request = new_request().with_attribute(b"name", Value::Null);
    assert!(a(vec![("name", Value::Null)]).identical(&attributes(&request)));
    assert!(matches!(
        request.get_attribute(b"name", s("different-default")),
        Value::Null
    ));

    let request_without_attribute = request.without_attribute(b"name");
    assert!(request_without_attribute.get_attributes().is_empty());
    assert!(
        s("different-default")
            .identical(&request_without_attribute.get_attribute(b"name", s("different-default")))
    );
}
