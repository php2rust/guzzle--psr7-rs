//! Port of tests/ServerRequestGlobalsFactoryTest.php.
//!
//! The superglobals are inputs here, never read by the factory, so the
//! assertions that they are left unchanged hold by construction.
//!
//! Upstream: guzzlehttp/psr7 tests/ServerRequestGlobalsFactoryTest.php

use php2rs_compatibility_tools::value::object::StdClass;
use php2rs_compatibility_tools::value::{Key, PhpArray, PhpString, Value};
use php2rs_guzzle_psr7::server_request::ServerRequest;
use php2rs_guzzle_psr7::server_request_globals_factory::{from_arrays, get_uri_from_server_params};
use php2rs_guzzle_psr7::uploaded_file::{UPLOAD_ERR_OK, UploadedFile};
use psr_http_message::{
    MessageInterface, RequestInterface, ServerRequestInterface, UploadedFileEntry,
};

use crate::response_test::t;
use crate::support::{assert_thrown, provider};

const CLASS: &str = "ServerRequestGlobalsFactoryTest";

fn array(entries: Vec<(&str, Value)>) -> PhpArray {
    let mut array = PhpArray::new();
    for (key, value) in entries {
        array.insert(Key::from(key), value);
    }
    array
}

fn strings(entries: &[(&str, &str)]) -> PhpArray {
    array(entries.iter().map(|(k, v)| (*k, Value::from(*v))).collect())
}

/// `ServerRequestGlobalsFactory::fromArrays($server, [], [], [], [])`.
fn from_server(server: &PhpArray) -> ServerRequest {
    let empty = PhpArray::new();
    from_arrays(server, &empty, &empty, &empty, &empty, None, b"").unwrap()
}

/// `fromArrays()` with the header provider returning `headers`.
fn from_server_with_headers(server: &PhpArray, headers: Value) -> ServerRequest {
    let empty = PhpArray::new();
    let provider = move || headers.clone();
    from_arrays(server, &empty, &empty, &empty, &empty, Some(&provider), b"").unwrap()
}

#[test]
fn test_from_arrays_hydrates_request_without_mutating_superglobals() {
    let server = strings(&[
        ("REQUEST_METHOD", "post"),
        ("REQUEST_URI", "/local?foo=bar"),
        ("HTTP_HOST", "local.example"),
        ("SERVER_PROTOCOL", "HTTP/2"),
        ("CONTENT_TYPE", "application/json"),
    ]);
    let query = strings(&[("foo", "bar")]);
    let post = strings(&[("name", "Pesho")]);
    let cookies = strings(&[("sid", "abc")]);
    let files = array(vec![(
        "file",
        Value::Array(array(vec![
            ("name", Value::from("MyFile.txt")),
            ("type", Value::from("text/plain")),
            ("tmp_name", Value::from("/tmp/php/php1h4j1o")),
            ("error", Value::Int(UPLOAD_ERR_OK)),
            ("size", Value::Int(123)),
        ])),
    )]);

    let request = from_arrays(&server, &query, &post, &cookies, &files, None, b"").unwrap();

    assert_eq!("POST", t(&request.get_method()));
    assert_eq!("2", t(&request.get_protocol_version()));
    assert_eq!(
        "http://local.example/local?foo=bar",
        t(&request.get_uri().to_php_string())
    );
    assert_eq!("/local?foo=bar", t(&request.get_request_target()));
    assert_eq!("local.example", t(&request.get_header_line(b"Host")));
    assert_eq!(
        "application/json",
        t(&request.get_header_line(b"Content-Type"))
    );
    assert!(Value::Array(server).identical(&Value::Array(request.get_server_params())));
    assert!(Value::Array(query).identical(&Value::Array(request.get_query_params())));
    assert!(Value::Array(post).identical(&request.get_parsed_body()));
    assert!(Value::Array(cookies).identical(&Value::Array(request.get_cookie_params())));

    let uploaded_files = request.get_uploaded_files();
    assert_eq!(1, uploaded_files.len());
    let (key, UploadedFileEntry::File(file)) = &uploaded_files[0] else {
        panic!("no file");
    };
    assert_eq!(&Key::from("file"), key);
    let upload = UploadedFile::downcast(file).unwrap();
    assert_eq!(Some(&PhpString::from("/tmp/php/php1h4j1o")), upload.file());
    assert_eq!(Some(123), file.get_size());
    assert_eq!(UPLOAD_ERR_OK, file.get_error());
    assert_eq!(
        Some(PhpString::from("MyFile.txt")),
        file.get_client_filename()
    );
    assert_eq!(
        Some(PhpString::from("text/plain")),
        file.get_client_media_type()
    );
}

#[test]
fn test_get_uri_from_server_params_ignores_superglobal() {
    let uri = get_uri_from_server_params(&strings(&[
        ("REQUEST_URI", "/local?foo=bar"),
        ("HTTP_HOST", "local.example"),
    ]))
    .unwrap();
    assert_eq!(
        "http://local.example/local?foo=bar",
        t(&uri.to_php_string())
    );
}

#[test]
fn test_from_arrays_builds_headers_from_server_when_header_provider_is_missing() {
    let request = from_server(&strings(&[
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
    let header = |name: &[u8]| request.get_header(name);
    assert_eq!(vec![PhpString::from("www.example.org")], header(b"Host"));
    assert_eq!(vec![PhpString::from("en-US")], header(b"Accept-Language"));
    assert_eq!(
        vec![PhpString::from("application/json")],
        header(b"Content-Type")
    );
    assert_eq!(vec![PhpString::from("14")], header(b"Content-Length"));
    assert_eq!(
        vec![PhpString::from("Q2hlY2sgSW50ZWdyaXR5IQ==")],
        header(b"Content-Md5")
    );
    assert_eq!(vec![PhpString::from("")], header(b"X-Empty"));
}

#[test]
fn test_from_arrays_prefers_provided_headers_over_server_headers() {
    let request = from_server_with_headers(
        &strings(&[
            ("REQUEST_URI", "/"),
            ("HTTP_HOST", "server.example"),
            ("HTTP_X_FALLBACK", "fallback"),
        ]),
        Value::Array(array(vec![
            ("Host", Value::from("native.example")),
            ("X-Native", Value::from("native")),
            ("X-Int", Value::Int(123)),
            ("X-False", Value::Bool(false)),
            (
                "X-Array",
                Value::Array(PhpArray::list([Value::from("bad")])),
            ),
            ("X-Object", StdClass::object(PhpArray::new())),
        ])),
    );
    assert_eq!("server.example", t(&request.get_uri().get_host()));
    assert_eq!("native.example", t(&request.get_header_line(b"Host")));
    assert_eq!("native", t(&request.get_header_line(b"X-Native")));
    assert_eq!("123", t(&request.get_header_line(b"X-Int")));
    assert_eq!("", t(&request.get_header_line(b"X-False")));
    assert!(!request.has_header(b"X-Array"));
    assert!(!request.has_header(b"X-Object"));
    assert!(!request.has_header(b"X-Fallback"));
}

#[test]
fn test_from_arrays_falls_back_to_server_headers_when_header_provider_returns_non_array() {
    let request = from_server_with_headers(
        &strings(&[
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
fn test_from_arrays_drops_invalid_provided_host_header_when_uri_falls_back() {
    let request = from_server_with_headers(
        &strings(&[
            ("REQUEST_URI", "/"),
            ("HTTP_HOST", "bad.example:443:8443"),
            ("SERVER_NAME", "good.example"),
            ("SERVER_PORT", "443"),
            ("HTTPS", "on"),
        ]),
        Value::Array(strings(&[
            ("Host", "bad.example:443:8443"),
            ("X-Native", "native"),
        ])),
    );
    assert_eq!("good.example", t(&request.get_uri().get_host()));
    assert_eq!("good.example", t(&request.get_header_line(b"Host")));
    assert_eq!(
        vec![PhpString::from("native")],
        request.get_header(b"X-Native")
    );
}

#[test]
fn test_from_arrays_rejects_invalid_server_port() {
    let empty = PhpArray::new();
    assert_thrown(
        from_arrays(
            &strings(&[
                ("REQUEST_URI", "/"),
                ("HTTP_HOST", "www.example.org"),
                ("SERVER_PORT", "0"),
            ]),
            &empty,
            &empty,
            &empty,
            &empty,
            None,
            b"",
        ),
        "InvalidArgumentException",
        "Invalid SERVER_PORT; expected an integer between 1 and 65535.",
    );
}

#[test]
fn test_from_arrays_builds_authorization_header_from_server_fallback() {
    for case in provider(CLASS, "authorizationHeaderFromServerProvider") {
        let Value::Array(params) = &case.args[0] else {
            panic!("{}: no array", case.name)
        };
        // array_merge([...], $serverParams)
        let mut server = strings(&[("REQUEST_URI", "/"), ("HTTP_HOST", "www.example.org")]);
        for (key, value) in params.iter() {
            server.insert(key.clone(), value.clone());
        }
        let request = from_server(&server);
        assert_eq!(
            vec![PhpString::from(case.bytes(1))],
            request.get_header(b"Authorization"),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_from_arrays_request_target_forms() {
    for case in provider(CLASS, "requestTargetFormsProvider") {
        let Value::Array(server) = &case.args[0] else {
            panic!("{}: no array", case.name)
        };
        let request = from_server(server);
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
