//! Port of tests/InflateStreamTest.php.
//!
//! `gzencode()`, `gzcompress()`, `gzdeflate()` and `deflate_add()` are
//! flate2 encoders: the compressed bytes may differ from PHP's, the data
//! they hold does not.
//!
//! Upstream: guzzlehttp/psr7 tests/InflateStreamTest.php

use std::collections::VecDeque;
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use flate2::write::{DeflateEncoder, GzEncoder, ZlibEncoder};
use flate2::{Compress, Compression, FlushCompress};
use php2rs_compatibility_tools::hash::{Output, hash};
use php2rs_compatibility_tools::value::{Key, PhpArray, PhpString, Thrown, Value, stream};
use php2rs_guzzle_psr7::exception::{self, TIMEOUT_EXCEPTION};
use php2rs_guzzle_psr7::fn_stream::{FnMethods, FnStream};
use php2rs_guzzle_psr7::inflate_stream::InflateStream;
use php2rs_guzzle_psr7::no_seek_stream::NoSeekStream;
use php2rs_guzzle_psr7::stream::Stream;
use php2rs_guzzle_psr7::stream_wrapper::StreamWrapper;
use php2rs_guzzle_psr7::utils;
use psr_http_message::{Stream as PsrStream, StreamInterface};

use crate::support::{assert_thrown, message};

fn stream_for(contents: &[u8]) -> PsrStream {
    utils::stream_for(contents.into(), &PhpArray::new()).unwrap()
}

/// `gzencode($data)`.
fn gzencode(data: &[u8]) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data).unwrap();
    encoder.finish().unwrap()
}

/// `gzcompress($data)`.
fn gzcompress(data: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data).unwrap();
    encoder.finish().unwrap()
}

/// `gzdeflate($data)`.
fn gzdeflate(data: &[u8]) -> Vec<u8> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data).unwrap();
    encoder.finish().unwrap()
}

/// `deflate_init(ZLIB_ENCODING_GZIP)` and `deflate_add()`.
struct GzipDeflate {
    compress: Compress,
}

impl GzipDeflate {
    fn new() -> Self {
        Self {
            compress: Compress::new_gzip(Compression::default(), 15),
        }
    }

    /// `deflate_add($context, $data, $flush)`.
    fn add(&mut self, data: &[u8], flush: FlushCompress) -> Vec<u8> {
        let mut out = Vec::with_capacity(data.len() + 64);
        let mut input = data;
        loop {
            let before_in = self.compress.total_in();
            self.compress.compress_vec(input, &mut out, flush).unwrap();
            let consumed = usize::try_from(self.compress.total_in() - before_in).unwrap();
            input = &input[consumed..];
            if input.is_empty() && out.len() < out.capacity() {
                return out;
            }
            out.reserve(out.capacity());
        }
    }
}

#[test]
fn test_inflates_rfc1952_streams() {
    let b = InflateStream::new(stream_for(&gzencode(b"test"))).unwrap();
    assert_eq!(b"test", b.to_php_string().unwrap().as_bytes());
}

#[test]
fn test_inflates_streams_rfc1952_with_filename() {
    let b = InflateStream::new(stream_for(&get_gzip_string_with_filename(b"test"))).unwrap();
    assert_eq!(b"test", b.to_php_string().unwrap().as_bytes());
}

#[test]
fn test_inflates_rfc1950_streams() {
    let b = InflateStream::new(stream_for(&gzcompress(b"test"))).unwrap();
    assert_eq!(b"test", b.to_php_string().unwrap().as_bytes());
}

#[test]
fn test_inflates_rfc1952_streams_with_extra_flags() {
    let content = gzdeflate(b"test"); // RFC 1951. Raw deflate. No header.

    let mut header = b"\x1f\x8b\x08".to_vec();
    // set flags FHCRC, FEXTRA, FNAME and FCOMMENT
    header.push(0b0001_1110);
    header.extend_from_slice(b"\x00\x00\x00\x00"); // MTIME
    header.extend_from_slice(b"\x02\x03"); // XFL, OS
    // 4 byte extra data
    header.extend_from_slice(b"\x04\x00\x41\x70\x00\x00"); // XLEN + EXTRA
    // file name (2 bytes + terminator)
    header.extend_from_slice(b"\x41\x70\x00");
    // file comment (3 bytes + terminator)
    header.extend_from_slice(b"\x41\x42\x43\x00");

    // crc16: pack('v', crc32($header))
    let crc = hash(b"crc32b", &header, Output::Binary).unwrap();
    let [.., high, low] = crc.as_bytes() else {
        unreachable!("four bytes");
    };
    header.extend_from_slice(&[*low, *high]);

    header.extend_from_slice(&content);
    let b = InflateStream::new(stream_for(&header)).unwrap();
    assert_eq!(b"test", b.to_php_string().unwrap().as_bytes());
}

#[test]
fn test_inflates_streams_preserve_seekable() {
    let content = gzencode(b"test");

    let seekable_inflate = InflateStream::new(stream_for(&content)).unwrap();
    assert!(seekable_inflate.is_seekable());
    assert_eq!(
        b"test",
        seekable_inflate.to_php_string().unwrap().as_bytes()
    );

    let non_seekable = NoSeekStream::new(stream_for(&content));
    let non_seekable_inflate = InflateStream::new(non_seekable).unwrap();
    assert!(!non_seekable_inflate.is_seekable());
    assert_eq!(
        b"test",
        non_seekable_inflate.to_php_string().unwrap().as_bytes()
    );
}

#[test]
fn test_rewind_restarts_inflation() {
    let stream = InflateStream::new(stream_for(&gzencode(b"test"))).unwrap();
    assert_eq!(b"te", stream.read(2).unwrap().as_bytes());

    stream.rewind().unwrap();

    assert_eq!(0, stream.tell().unwrap());
    assert_eq!(b"test", stream.get_contents().unwrap().as_bytes());
    assert_eq!(b"test", stream.to_php_string().unwrap().as_bytes());
}

/// The methods every source of these tests has.
fn source(seekable: bool) -> FnMethods {
    FnMethods::new()
        .is_readable(|| Ok(true))
        .is_writable(|| Ok(false))
        .is_seekable(move || Ok(seekable))
}

#[test]
fn test_rewind_drops_source_read_failure() {
    let chunk = gzencode(b"foo");
    let reads = Arc::new(AtomicUsize::new(0));
    let fail = Arc::new(AtomicBool::new(true));
    let (eof_reads, seek_reads, read_reads) = (reads.clone(), reads.clone(), reads);
    let (seek_fail, read_fail) = (fail.clone(), fail);

    let source = FnStream::new(
        source(true)
            .eof(move || Ok(eof_reads.load(Ordering::SeqCst) > 1))
            .tell(|| Ok(0))
            .seek(move |_, _| {
                seek_reads.store(0, Ordering::SeqCst);
                seek_fail.store(false, Ordering::SeqCst);
                Ok(())
            })
            .read(move |_| {
                if read_reads.fetch_add(1, Ordering::SeqCst) + 1 == 1 {
                    return Ok(PhpString::from(chunk.clone()));
                }
                if read_fail.load(Ordering::SeqCst) {
                    return Err(exception::runtime("Connection reset"));
                }
                Ok(PhpString::default())
            }),
    );

    let stream = InflateStream::new(source).unwrap();

    assert_eq!(b"foo", stream.read(1024).unwrap().as_bytes());

    stream.rewind().unwrap();

    assert_eq!(b"foo", stream.get_contents().unwrap().as_bytes());
}

#[test]
fn test_read_rejects_negative_length() {
    let stream = InflateStream::new(stream_for(&gzencode(b"test"))).unwrap();
    assert_thrown(
        stream.read(-1),
        "RuntimeException",
        "Length parameter cannot be negative",
    );
}

/// `$key === 'timed_out' ? $timedOut : null`.
fn timed_out_metadata(
    timed_out: Arc<AtomicBool>,
) -> impl Fn(Option<&[u8]>) -> Result<Value, Thrown> {
    move |key| {
        Ok(if key == Some(b"timed_out".as_slice()) {
            Value::Bool(timed_out.load(Ordering::SeqCst))
        } else {
            Value::Null
        })
    }
}

fn timeout() -> Thrown {
    exception::new(TIMEOUT_EXCEPTION, "Unable to read from stream: timed out")
}

#[test]
fn test_read_surfaces_source_read_timeout() {
    let source = FnStream::new(
        source(false)
            .eof(|| Ok(false))
            .read(|_| Err(timeout()))
            .get_metadata(timed_out_metadata(Arc::new(AtomicBool::new(true)))),
    );

    let stream = InflateStream::new(source).unwrap();

    assert_thrown(
        stream.read(1024),
        TIMEOUT_EXCEPTION,
        "Unable to read from stream: timed out",
    );
}

#[test]
fn test_read_returns_empty_string_on_clean_eof_without_timeout() {
    let stream = InflateStream::new(stream_for(&gzencode(b"test"))).unwrap();
    assert_eq!(b"test", stream.to_php_string().unwrap().as_bytes());
    assert_eq!(b"", stream.read(1024).unwrap().as_bytes());
}

#[test]
fn test_close_closes_source_stream() {
    let resource = utils::try_fopen(b"php://temp", b"r+").unwrap();
    stream::fwrite(&resource, &gzencode(b"test")).unwrap();
    stream::rewind(&resource).unwrap();

    let stream =
        InflateStream::new(utils::stream_for(resource.clone().into(), &PhpArray::new()).unwrap())
            .unwrap();

    stream.close().unwrap();

    assert!(!stream::is_resource(&Value::Resource(resource)));
}

#[test]
fn test_close_closes_source_stream_only_once() {
    let closed = Arc::new(AtomicUsize::new(0));
    let count = closed.clone();
    let source = FnStream::new(
        source(false)
            .eof(|| Ok(true))
            .read(|_| Ok(PhpString::default()))
            .close(move || {
                count.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }),
    );

    let stream = InflateStream::new(source).unwrap();

    stream.close().unwrap();
    stream.close().unwrap();

    assert_eq!(1, closed.load(Ordering::SeqCst));
}

#[test]
#[expect(
    clippy::significant_drop_tightening,
    reason = "the offset stays locked for the read"
)]
fn test_read_surfaces_partial_gzip_source_read_timeout() {
    let compressed = gzencode(&vec![b'A'; 100_000]);
    let offset = Mutex::new(0_usize);
    let timed_out = Arc::new(AtomicBool::new(false));
    let read_timed_out = timed_out.clone();

    let source = FnStream::new(
        source(false)
            .eof(|| Ok(false))
            .read(move |length| {
                let mut offset = offset.lock().unwrap();
                if *offset >= 64 {
                    read_timed_out.store(true, Ordering::SeqCst);
                    return Err(timeout());
                }
                let n = usize::try_from(length).unwrap().min(64 - *offset);
                let chunk = compressed[*offset..*offset + n].to_vec();
                *offset += chunk.len();
                Ok(PhpString::from(chunk))
            })
            .get_metadata(timed_out_metadata(timed_out)),
    );

    let stream = InflateStream::new(source).unwrap();

    assert_thrown(
        utils::copy_to_string(&*stream, -1),
        TIMEOUT_EXCEPTION,
        "Unable to read from stream: timed out",
    );
}

/// A source giving `chunks` in turn (`Err` is thrown), at its end when
/// none is left.
fn chunked_source(chunks: Vec<Result<Vec<u8>, Thrown>>) -> PsrStream {
    let chunks = Arc::new(Mutex::new(VecDeque::from(chunks)));
    let eof_chunks = chunks.clone();
    FnStream::new(
        source(false)
            .eof(move || Ok(eof_chunks.lock().unwrap().is_empty()))
            .read(move |_| {
                let chunk = chunks.lock().unwrap().pop_front();
                chunk.map_or_else(|| Ok(PhpString::default()), |c| c.map(PhpString::from))
            }),
    )
}

#[test]
fn test_read_reports_source_read_timeout_after_decoded_bytes() {
    let mut deflate = GzipDeflate::new();
    let chunks = vec![
        Ok(deflate.add(b"foo", FlushCompress::Sync)),
        Err(timeout()),
        Ok(deflate.add(b"bar", FlushCompress::Finish)),
    ];

    let stream = InflateStream::new(chunked_source(chunks)).unwrap();

    assert_eq!(b"foo", stream.read(1024).unwrap().as_bytes());
    assert!(!stream.eof());

    let e = stream.read(1024).unwrap_err();
    assert!(exception::instance_of(&e, TIMEOUT_EXCEPTION));
    assert_eq!(Some(&timeout()), e.previous.as_deref());

    assert_eq!(b"bar", stream.read(1024).unwrap().as_bytes());
    assert!(stream.eof());
}

#[test]
fn test_read_reports_source_read_failure_before_eof() {
    let chunk = GzipDeflate::new().add(b"foo", FlushCompress::Sync);
    let reads = Arc::new(AtomicUsize::new(0));
    let (eof_reads, read_reads) = (reads.clone(), reads);

    let source = FnStream::new(
        source(false)
            .eof(move || Ok(eof_reads.load(Ordering::SeqCst) > 1))
            .read(move |_| {
                if read_reads.fetch_add(1, Ordering::SeqCst) + 1 == 1 {
                    return Ok(PhpString::from(chunk.clone()));
                }
                Err(exception::runtime("Connection reset"))
            }),
    );

    let stream = InflateStream::new(source).unwrap();

    assert_eq!(b"foo", stream.read(1024).unwrap().as_bytes());
    assert!(!stream.eof());

    let e = stream.read(1024).unwrap_err();
    assert!(exception::instance_of(&e, "RuntimeException"));
    assert_eq!("Connection reset", message(e.previous.as_deref().unwrap()));

    assert!(stream.eof());
}

#[test]
fn test_read_returns_decoded_bytes_before_source_logic_exception() {
    let failure = exception::new("LogicException", "Not supported");
    let chunk = GzipDeflate::new().add(b"foo", FlushCompress::Sync);
    let reads = AtomicUsize::new(0);
    let thrown = failure.clone();

    let source = FnStream::new(source(false).eof(|| Ok(false)).read(move |_| {
        if reads.fetch_add(1, Ordering::SeqCst) + 1 == 1 {
            return Ok(PhpString::from(chunk.clone()));
        }
        Err(thrown.clone())
    }));

    let stream = InflateStream::new(source).unwrap();

    assert_eq!(b"foo", stream.read(1024).unwrap().as_bytes());

    let e = stream.read(1024).unwrap_err();
    assert!(exception::instance_of(&e, "RuntimeException"));
    assert_eq!(Some(&failure), e.previous.as_deref());
}

#[test]
fn test_detached_resource_reads_the_source_directly() {
    let source = FnStream::new(
        source(false)
            .eof(|| Ok(false))
            .read(|_| Err(exception::runtime("Connection reset"))),
    );

    let resource = InflateStream::new(source).unwrap().detach().unwrap();

    assert_eq!(None, stream::fread(&resource, 1024).unwrap());
}

#[test]
fn test_detach_does_not_close_or_detach_source_stream() {
    let closed = Arc::new(AtomicUsize::new(0));
    let detached = Arc::new(AtomicUsize::new(0));
    let (on_close, on_detach) = (closed.clone(), detached.clone());
    let source: PsrStream = FnStream::new(
        source(false)
            .eof(|| Ok(true))
            .read(|_| Ok(PhpString::default()))
            .close(move || {
                on_close.fetch_add(1, Ordering::SeqCst);
                Ok(())
            })
            .detach(move || {
                on_detach.fetch_add(1, Ordering::SeqCst);
                Ok(None)
            }),
    );

    let stream = InflateStream::new(source.clone()).unwrap();
    let resource = stream.detach().unwrap();

    assert!(resource.is_open());
    assert_eq!(0, closed.load(Ordering::SeqCst));
    assert_eq!(0, detached.load(Ordering::SeqCst));
    stream::fclose(&resource).unwrap();
    source.close().unwrap();
}

#[test]
fn test_closing_detached_resource_releases_the_source_stream() {
    let handle = utils::try_fopen(b"php://temp", b"r+").unwrap();
    stream::fwrite(&handle, &gzencode(b"test")).unwrap();
    stream::rewind(&handle).unwrap();
    let source = Stream::new(&Value::Resource(handle.clone()), &PhpArray::new()).unwrap();
    let stream = InflateStream::new(source).unwrap();

    stream::fclose(&stream.detach().unwrap()).unwrap();

    assert!(!handle.is_open());
}

/// The detached resource goes on where the stream was, and is a
/// `StreamWrapper` resource.
#[test]
fn a_detached_resource_goes_on_inflating() {
    let source = stream_for(&gzencode(b"decoded data"));
    let stream = InflateStream::new(source).unwrap();
    assert_eq!(b"decoded", stream.read(7).unwrap().as_bytes());

    let resource = stream.detach().unwrap();
    assert!(stream.detach().is_none());
    assert_thrown(stream.read(1), "RuntimeException", "Stream is detached");

    assert_eq!(Some(7), stream::ftell(&resource).unwrap());
    let contents = stream::stream_get_contents(&resource, None, -1).unwrap();
    assert_eq!(Some(PhpString::from(" data")), contents);
    assert!(stream::feof(&resource).unwrap());
    let meta = stream::stream_get_meta_data(&resource).unwrap();
    let Some(Value::Object(wrapper)) = meta.get(&Key::from("wrapper_data")) else {
        panic!("no wrapper_data");
    };
    assert_eq!(StreamWrapper::CLASS, wrapper.class());
}

/// `getGzipStringWithFilename($original_string)`: the gzip data with the
/// FNAME flag and the file name `dummy`.
fn get_gzip_string_with_filename(original_string: &[u8]) -> Vec<u8> {
    let gzipped = gzencode(original_string);
    let mut out = gzipped[..10].to_vec();
    // set FNAME flag
    out[3] = 0x08;
    // make a dummy filename
    out.extend_from_slice(b"dummy\0");
    out.extend_from_slice(&gzipped[10..]);
    out
}
