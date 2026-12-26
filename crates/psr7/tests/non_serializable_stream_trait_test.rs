//! Port of tests/NonSerializableStreamTraitTest.php.
//!
//! `serialize($stream)` is the stream's `serialize()`; `unserialize()` of
//! an object of the class is the class's `unserialize()`.
//!
//! Upstream: guzzlehttp/psr7 tests/NonSerializableStreamTraitTest.php

use std::io::Write;

use flate2::Compression;
use flate2::write::GzEncoder;
use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value};
use php2rs_guzzle_psr7::append_stream::AppendStream;
use php2rs_guzzle_psr7::buffer_stream::BufferStream;
use php2rs_guzzle_psr7::caching_stream::CachingStream;
use php2rs_guzzle_psr7::dropping_stream::DroppingStream;
use php2rs_guzzle_psr7::fn_stream::{FnMethods, FnStream};
use php2rs_guzzle_psr7::inflate_stream::InflateStream;
use php2rs_guzzle_psr7::lazy_open_stream::LazyOpenStream;
use php2rs_guzzle_psr7::limit_stream::LimitStream;
use php2rs_guzzle_psr7::multipart_stream::MultipartStream;
use php2rs_guzzle_psr7::no_seek_stream::NoSeekStream;
use php2rs_guzzle_psr7::non_serializable_stream_trait::NonSerializableStreamTrait;
use php2rs_guzzle_psr7::pump_stream::PumpStream;
use php2rs_guzzle_psr7::stream::Stream;
use php2rs_guzzle_psr7::utils;
use psr_http_message::Stream as PsrStream;
use rstest::rstest;

use crate::support::assert_thrown;

fn stream_for(contents: &[u8]) -> PsrStream {
    utils::stream_for(contents.into(), &PhpArray::new()).unwrap()
}

fn gzencode(data: &[u8]) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data).unwrap();
    encoder.finish().unwrap()
}

/// `serialize($factory())`.
type Serialize = fn() -> Result<PhpArray, Thrown>;

#[rstest]
#[case::append_stream(AppendStream::CLASS, || AppendStream::new([]).unwrap().serialize())]
#[case::buffer_stream(
    "GuzzleHttp\\Psr7\\BufferStream",
    || BufferStream::with_default_hwm().serialize()
)]
#[case::caching_stream(
    CachingStream::CLASS,
    || CachingStream::new(stream_for(b"body"), None).unwrap().serialize()
)]
#[case::dropping_stream(
    DroppingStream::CLASS,
    || DroppingStream::new(stream_for(b""), 1).unwrap().serialize()
)]
#[case::fn_stream(FnStream::CLASS, || FnStream::new(FnMethods::new()).serialize())]
#[case::inflate_stream(
    InflateStream::CLASS,
    || InflateStream::new(stream_for(&gzencode(b"body"))).unwrap().serialize()
)]
#[case::lazy_open_stream(
    LazyOpenStream::CLASS,
    || LazyOpenStream::new(b"/path/to/nonexistent", b"r").serialize()
)]
#[case::limit_stream(
    LimitStream::CLASS,
    || LimitStream::new(stream_for(b"body"), 1, 0).unwrap().serialize()
)]
#[case::multipart_stream(
    MultipartStream::CLASS,
    || MultipartStream::new(&PhpArray::new(), Some(b"guard")).unwrap().serialize()
)]
#[case::no_seek_stream(
    NoSeekStream::CLASS,
    || NoSeekStream::new(stream_for(b"body")).serialize()
)]
#[case::pump_stream(
    PumpStream::CLASS,
    || PumpStream::create(Box::new(|_| Ok(None)), &PhpArray::new()).unwrap().serialize()
)]
#[case::stream(
    Stream::CLASS,
    || Stream::create(
        &Value::Resource(utils::try_fopen(b"php://temp", b"r+").unwrap()),
        &PhpArray::new(),
    )
    .unwrap()
    .serialize()
)]
fn test_do_not_allow_serialization(#[case] class: &str, #[case] factory: Serialize) {
    assert_thrown(
        factory(),
        "LogicException",
        &format!("{class} should never be serialized"),
    );
}

/// `unserialize('O:..:"$class":0:{}')`.
type Unserialize = fn() -> Result<(), Thrown>;

fn unserialize<T: NonSerializableStreamTrait>() -> Result<(), Thrown> {
    T::unserialize(&PhpArray::new()).map(|_| ())
}

#[rstest]
#[case::append_stream(AppendStream::CLASS, unserialize::<AppendStream>)]
#[case::buffer_stream("GuzzleHttp\\Psr7\\BufferStream", unserialize::<BufferStream>)]
#[case::caching_stream(CachingStream::CLASS, unserialize::<CachingStream>)]
#[case::dropping_stream(DroppingStream::CLASS, unserialize::<DroppingStream>)]
#[case::inflate_stream(InflateStream::CLASS, unserialize::<InflateStream>)]
#[case::limit_stream(LimitStream::CLASS, unserialize::<LimitStream>)]
#[case::multipart_stream(MultipartStream::CLASS, unserialize::<MultipartStream>)]
#[case::no_seek_stream(NoSeekStream::CLASS, unserialize::<NoSeekStream>)]
#[case::stream(Stream::CLASS, unserialize::<Stream>)]
fn test_do_not_allow_unserialization(#[case] class: &str, #[case] unserialize: Unserialize) {
    assert_thrown(
        unserialize(),
        "LogicException",
        &format!("{class} should never be unserialized"),
    );
}
