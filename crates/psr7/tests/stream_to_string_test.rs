//! `(string) $stream` of every stream class, and `Message::toString()` of a
//! body that throws, against what PHP gives or throws
//! (`oracle/recorders/stream_to_string.php`).
//!
//! Upstream: none

use std::sync::Arc;
use std::{env, fs, process};

use php2rs_compatibility_tools::value::json::decode_assoc;
use php2rs_compatibility_tools::value::{Key, PhpArray, PhpString, Thrown, Value, php_array};
use php2rs_guzzle_psr7::append_stream::AppendStream;
use php2rs_guzzle_psr7::buffer_stream::BufferStream;
use php2rs_guzzle_psr7::caching_stream::CachingStream;
use php2rs_guzzle_psr7::dropping_stream::DroppingStream;
use php2rs_guzzle_psr7::fn_stream::{FnMethods, FnStream};
use php2rs_guzzle_psr7::inflate_stream::InflateStream;
use php2rs_guzzle_psr7::lazy_open_stream::LazyOpenStream;
use php2rs_guzzle_psr7::limit_stream::LimitStream;
use php2rs_guzzle_psr7::message::{self, AnyMessage};
use php2rs_guzzle_psr7::multipart_stream::MultipartStream;
use php2rs_guzzle_psr7::no_seek_stream::NoSeekStream;
use php2rs_guzzle_psr7::pump_stream::PumpStream;
use php2rs_guzzle_psr7::read_failure_capturing_stream::ReadFailureCapturingStream;
use php2rs_guzzle_psr7::stream::Stream;
use php2rs_guzzle_psr7::utils::{self, StreamSource};
use php2rs_guzzle_psr7::{Response, exception};
use psr_http_message::{Stream as PsrStream, StreamInterface};

/// `new \DomainException('For test.', 5)`.
fn for_test() -> Thrown {
    Thrown::new("DomainException", "For test.", 5)
}

/// `Utils::streamFor('body')`.
fn body() -> PsrStream {
    utils::stream_for("body".into(), &PhpArray::new()).unwrap()
}

/// A readable stream whose `read()`, `getContents()` and `__toString()`
/// throw.
fn broken(seekable: bool) -> PsrStream {
    FnStream::decorate(
        &body(),
        FnMethods::new()
            .read(|_| Err(for_test()))
            .get_contents(|| Err(for_test()))
            .to_string(|| Err(for_test()))
            .is_seekable(move || Ok(seekable)),
    )
}

/// A stream that says it can seek, and throws.
fn unseekable() -> PsrStream {
    FnStream::decorate(
        &body(),
        FnMethods::new().seek(|_, _| Err(Thrown::new("DomainException", "For seek.", 6))),
    )
}

/// `new Stream(fopen($file, 'w'))`.
fn write_only() -> PsrStream {
    let file = env::temp_dir().join(format!("stream-to-string-{}", process::id()));
    let handle = utils::try_fopen(file.to_str().unwrap().as_bytes(), b"w").unwrap();
    fs::remove_file(&file).unwrap();
    let stream: PsrStream = Stream::new(&Value::Resource(handle), &PhpArray::new()).unwrap();
    stream
}

/// The recorder's case `name`.
fn stream(name: &str) -> PsrStream {
    match name {
        "Stream" => body(),
        "Stream, detached" => {
            let stream = body();
            stream.detach();
            stream
        }
        "Stream, closed" => {
            let stream = body();
            stream.close().unwrap();
            stream
        }
        "Stream, write only" => write_only(),
        "FnStream" => broken(true),
        "FnStream, no method" => FnStream::new(FnMethods::new()),
        "AppendStream" => AppendStream::new([broken(true)]).unwrap(),
        "AppendStream, not seekable" => AppendStream::new([broken(false)]).unwrap(),
        "BufferStream" => {
            let stream = BufferStream::with_default_hwm();
            stream.write(b"body").unwrap();
            Arc::new(stream)
        }
        "CachingStream" => CachingStream::new(broken(true), None).unwrap(),
        "DroppingStream" => DroppingStream::new(broken(true), 10).unwrap(),
        "DroppingStream, seek" => DroppingStream::new(unseekable(), 10).unwrap(),
        "InflateStream" => InflateStream::new(broken(false)).unwrap(),
        "LazyOpenStream" => LazyOpenStream::new(b"/no/such/file", b"r"),
        "LimitStream" => LimitStream::new(broken(true), 3, 0).unwrap(),
        "MultipartStream" => {
            let element = php_array![
                "name" => "a",
                "contents" => utils::stream_to_value(broken(true)),
            ];
            MultipartStream::new(&PhpArray::list([Value::Array(element)]), Some(b"boundary"))
                .unwrap()
        }
        "NoSeekStream" => NoSeekStream::new(broken(true)),
        "NoSeekStream, seek" => NoSeekStream::new(unseekable()),
        "PumpStream" => PumpStream::new(Box::new(|_| Err(for_test())), &PhpArray::new()).unwrap(),
        "ReadFailureCapturingStream" => ReadFailureCapturingStream::new(broken(true)),
        "ReadFailureCapturingStream, seek" => ReadFailureCapturingStream::new(unseekable()),
        _ => panic!("no case {name}"),
    }
}

/// `(string)` of the recorder's case `name`.
fn to_string(name: &str) -> Result<PhpString, Thrown> {
    if name == "Message::toString()" {
        let body = Some(StreamSource::Stream(broken(true)));
        let response = Response::new(200, &PhpArray::new(), body, b"1.1", None).unwrap();
        return message::to_string(AnyMessage::Response(&response));
    }
    stream(name).to_php_string()
}

#[test]
fn to_string_gives_and_throws_what_php_does() {
    let json = include_bytes!("data/stream_to_string.json");
    let Value::Array(cases) = decode_assoc(json, 512, false).unwrap() else {
        panic!("stream_to_string.json holds no object");
    };
    assert_eq!(cases.len(), 22);
    for (name, expected) in &cases {
        let Value::Array(expected) = expected else {
            panic!("bad case");
        };
        let Key::Str(name) = name else {
            panic!("bad name");
        };
        let name = String::from_utf8_lossy(name.as_bytes());
        let mut result = PhpArray::new();
        match to_string(&name) {
            Ok(string) => result.insert("string", Value::String(string)),
            Err(e) => {
                result.insert("class", Value::from(e.class.as_str()));
                result.insert("message", Value::String(e.message.clone()));
                result.insert("code", Value::Int(e.code));
            }
        }
        assert_eq!(&result, expected, "{name}");
    }
}

/// A stream in a PHP value: the conversion that cannot throw is refused,
/// and the method call throws.
#[test]
fn a_stream_value_is_not_an_empty_string_when_the_stream_throws() {
    let value = utils::stream_to_value(broken(true));
    assert_eq!(value.to_php_string_or_stringable(), None);
    let object = value.as_object().unwrap();
    assert!(object.is_stringable());
    let thrown = object.call_method("__toString", &[]).unwrap().unwrap_err();
    assert_eq!(thrown, for_test());
    assert!(!exception::instance_of(&thrown, "RuntimeException"));
}
