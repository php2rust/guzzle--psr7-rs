//! Port of tests/Integration/ServerRequestFromGlobalsTest.php.
//!
//! Upstream runs tests/Integration/server.php in PHP's built-in web server
//! (`TEST_SERVER`), which fills the superglobals. Here a thread answers one
//! request: it fills [`Globals`] from what it reads, as that server does,
//! and then does what server.php does.
//!
//! Upstream: guzzlehttp/psr7 tests/Integration/ServerRequestFromGlobalsTest.php
//! Upstream: guzzlehttp/psr7 tests/Integration/server.php

use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::thread;

use php2rs_compatibility_tools::curl::constants::{
    CURLOPT_HTTPHEADER, CURLOPT_POST, CURLOPT_POSTFIELDS, CURLOPT_RETURNTRANSFER, CURLOPT_URL,
};
use php2rs_compatibility_tools::curl::{curl_exec, curl_init, curl_setopt};
use php2rs_compatibility_tools::value::{Key, PhpArray, PhpString, Value, json};
use php2rs_guzzle_psr7::server_request::{Globals, ServerRequest};
use psr_http_message::{MessageInterface, RequestInterface};

/// server.php: the request from the superglobals, as JSON.
fn server_php(globals: &Globals) -> String {
    let request = ServerRequest::from_globals(globals).unwrap();
    let mut headers = PhpArray::new();
    for (name, values) in request.get_headers() {
        let values = PhpArray::list(values.into_iter().map(Value::String));
        headers.insert(Key::from_bytes(name.as_bytes()), Value::Array(values));
    }
    let mut output = PhpArray::new();
    output.insert("method", Value::String(request.get_method()));
    output.insert("uri", Value::String(request.get_uri().to_php_string()));
    output.insert("headers", Value::Array(headers));
    output.insert(
        "body",
        Value::String(request.get_body().to_php_string().unwrap()),
    );
    let encoded = json::encode(&Value::Array(output), 0, 512).unwrap();
    encoded.json.unwrap()
}

/// Reads a request with a `Content-Length` as the built-in web server does.
fn read_request(connection: &mut BufReader<TcpStream>) -> io::Result<Globals> {
    let mut line = String::new();
    connection.read_line(&mut line)?;
    let mut server = PhpArray::new();
    let start = line.trim_end().split(' ');
    for (key, value) in ["REQUEST_METHOD", "REQUEST_URI", "SERVER_PROTOCOL"]
        .into_iter()
        .zip(start)
    {
        server.insert(key, Value::from(value));
    }

    let mut headers = PhpArray::new();
    let mut length = 0;
    loop {
        line.clear();
        connection.read_line(&mut line)?;
        let Some((name, value)) = line.trim_end().split_once(": ") else {
            break;
        };
        if name.eq_ignore_ascii_case("Content-Length") {
            length = value.parse().unwrap();
        }
        let key = format!("HTTP_{}", name.to_ascii_uppercase().replace('-', "_"));
        server.insert(key.as_str(), Value::from(value));
        headers.insert(name, Value::from(value));
    }

    let mut input = vec![0; length];
    connection.read_exact(&mut input)?;
    Ok(Globals {
        server,
        input: PhpString::from(input),
        apache_request_headers: Some(Value::Array(headers)),
        ..Globals::default()
    })
}

/// Starts a server that answers one request with server.php; gives its URI.
fn start_server() -> String {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let address = listener.local_addr().unwrap();
    thread::spawn(move || {
        let (connection, _) = listener.accept().unwrap();
        let mut connection = BufReader::new(connection);
        let globals = read_request(&mut connection).unwrap();
        let output = server_php(&globals);
        let length = output.len();
        write!(
            connection.get_mut(),
            "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {length}\r\n\r\n{output}"
        )
        .unwrap();
    });
    format!("http://{address}")
}

#[test]
fn test_body_exists() {
    let curl = curl_init(None).unwrap();
    let headers = PhpArray::list([Value::from("X-Guzzle-Test: header-value")]);
    for (option, value) in [
        (CURLOPT_URL, Value::from(start_server().as_str())),
        (CURLOPT_POST, Value::Int(1)),
        (CURLOPT_POSTFIELDS, Value::from("foobar")),
        (CURLOPT_HTTPHEADER, Value::Array(headers)),
        (CURLOPT_RETURNTRANSFER, Value::Bool(true)),
    ] {
        assert!(curl_setopt(&curl, option, &value).unwrap());
    }

    let Value::String(response) = curl_exec(&curl).unwrap() else {
        panic!("curl_exec() gave false");
    };
    let Value::Array(data) = json::decode_assoc(response.as_bytes(), 512, false).unwrap() else {
        panic!("no array: {response:?}");
    };
    for key in ["method", "uri", "headers", "body"] {
        assert!(data.get(&Key::from(key)).is_some(), "{key}");
    }

    let Some(Value::Array(headers)) = data.get(&Key::from("headers")) else {
        panic!("headers is no array");
    };
    let expected = Value::Array(PhpArray::list([Value::from("header-value")]));
    assert_eq!(Some(&expected), headers.get(&Key::from("X-Guzzle-Test")));
    assert_eq!(Some(&Value::from("foobar")), data.get(&Key::from("body")));
}
