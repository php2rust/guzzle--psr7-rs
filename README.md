<a href="https://php2rust.io"><img src="https://raw.githubusercontent.com/php2rust/.github/main/php2rust.svg" alt="php2rust — PHP to Rust" width="360" height="88"></a>

[Website](https://php2rust.io) · [All projects](https://github.com/php2rust)

_php2rust is an independent project. It is not affiliated with, or endorsed by, the authors of the original PHP software._

# guzzle--psr7-rs

## Purpose

The main purpose of php2rust is to support the migration of applications
built on PHP's Symfony framework to Rust. The long-term goal is to replace
all non-Rust code in those applications while preserving application behavior.

Dependencies are ported as separate projects to keep the code modular,
reduce complexity, and make each component easier to develop and maintain.

**These ports are migration components, not drop-in replacements for PHP
packages.** They provide building blocks for converting applications to Rust;
they are not intended to be installed in an existing PHP application as
package substitutes. Supported behavior is limited to each project's
documented scope.

An unofficial Rust port of [guzzlehttp/psr7](https://github.com/guzzle/psr7) 3.8.0, the PSR-7 message, stream and URI implementation. The upstream revision is pinned in `parity/packages.tsv`; `parity/classes/` lists every upstream file and whether it is ported yet.

## Status

| Package | Tests | Ported | n/a | Pending |
|---|---:|---:|---:|---:|
| guzzlehttp/psr7 | 982 | 978 | 4 | 0 |
| **Total** | 982 | 978 | 4 | 0 |

The crate `php2rs-guzzle-psr7` (`crates/psr7`) ports the whole package:
`Uri` (with `UriParser`, `UriResolver`, `UriRedactor` and `Idna`), the
RFC 3986, 9110 and 9112 checks, `DiagnosticValue`, `Integers`, `Request`
and `Response` (with `MessageTrait`), `Stream`, `PumpStream`,
`BufferStream`, `StreamTimeout`, `TimeoutException`, the stream
decorators (`AppendStream`, `CachingStream`, `DroppingStream`, `FnStream`,
`InflateStream`, `LazyOpenStream`, `LimitStream`, `NoSeekStream`, with
`StreamDecoratorTrait` and `NonSerializableStreamTrait`),
`StreamWrapper`, `ErrorScope`, `Utils`, `Message` (with `MessageParser`), `Header`, `Query`, `MimeType`,
`MultipartStream`, `UriNormalizer`, `UriComparator`, `ServerRequest` (with
`ServerRequestGlobalsFactory` and `UploadedFileNormalizer`),
`UploadedFile` and `HttpFactory`. A
message is a Rust value: a `with*()` call that changes nothing gives a
copy that shares the URI and body. A stream is a `psr_http_message::Stream`
over a `php_value::stream::Resource`. A URI
is a `psr_http_message::Uri` (`Arc<dyn UriInterface>`); a PHP subclass of
`Uri` that changes no behavior is `Uri::subclass()`. Errors are the
exceptions upstream throws, as `php_value::Thrown`.

`Idna` converts with php2rust-intl's `idn_to_ascii()`, which answers as
PHP 8.4.27 with ICU 72.1 does; a newer ICU differs for a few characters
(that crate's README lists them). The ini setting `intl.use_exceptions`
does not exist here. Data providers of the
upstream tests are recorded with `oracle/recorders/providers.php` into
`crates/psr7/tests/data/providers/`, and what `(string) $stream` gives or
throws for every stream class with `oracle/recorders/stream_to_string.php`. The manifest does not list the
tests that upstream inherits from php-http/psr7-integration-tests and
http-interop/http-factory-tests (those packages are not checked out).

`InflateStream` inflates with flate2 (zlib-rs) as PHP's `zlib.inflate`
filter does over a `StreamWrapper` resource; php-value has no stream
filters, so the resource `InflateStream::detach()` gives is a php-value
custom stream over the same state. `StreamWrapper` is a php-value user
stream wrapper, registered per thread; the `wrapper_data` of its resources
is the `StreamWrapper`, which gives its stream (`stream()`). Its
`stream_cast()` detaches a clone of the stream, for which the stream answers
(`StreamInterface::detach_clone()`): a stream of another crate that does not
answer, and the stream inside an `InflateStream`, are a `LogicException`. `ErrorScope` runs on php-value's error handlers; its errors
have no file and line (`''` and `0`).

An exception of a class that `exception::PARENTS` does not know is an
`\Exception` and no `\RuntimeException`: a `catch (\RuntimeException)` of
upstream does not catch it.

`ServerRequest::fromGlobals()` reads no process state: the caller passes
the superglobals, the `php://input` body and what
`apache_request_headers()` returns as a `server_request::Globals`. The
body is a `CachingStream` over a `php://temp` stream holding that input,
where upstream's wraps a `LazyOpenStream` of `php://input`. `moveTo()` of
a file-backed upload renames the file, as upstream does under the CLI
SAPI. Where upstream silences `E_USER_DEPRECATED` with an `ErrorScope`
(the `Uri` host deprecation), a symfony-deprecation-contracts handler
drops the deprecations. `HttpFactory` implements every
factory trait of psr-http-factory. The MIME type table is data
(`crates/psr7/src/mime_types.tsv`, recorded from upstream with
`oracle/recorders/mime_types.php`).

`ServerRequestFromGlobalsTest` runs against a small server in the
test in place of PHP's built-in web server.
`UploadedFileTest::testGetStreamReturnsStreamForFile` reads
`LazyOpenStream`'s private `filename` by reflection: here
`LazyOpenStream::downcast()` and `filename()`.

`MultipartStream` takes its elements as the PHP array upstream takes; a
stream in it is a `utils::stream_to_value()` object and a callable a
php-value `Closure`, which `Utils::streamFor()` accepts. The default
boundary comes from `getrandom` (`random_bytes()`).

Not applicable: `CachingStreamTest::testEnsuresValidWhence` (`Whence` has no
invalid value), the two tests of PHP's `XMLReader` and `XMLWriter`, and the
test with a `stream_get_meta_data()` that throws. The tests that use fibers
run them as threads that take turns; `popen()` and `gzopen()` are custom
streams with the same metadata.

The differences from PHP, with their reasons and tests, are in
[docs/differences.md](docs/differences.md).

## Checks

There is no hosted CI. Run every gate locally, from any directory:

```sh
python scripts/port_check.py
```

It runs `cargo +nightly fmt --check` (rustfmt.toml has nightly-only options),
clippy with `-D warnings` (the workspace has no optional features, so
this covers `--all-features`), `cargo test --workspace --all-features`,
the script tests and the sources, parity and classes checks.
It reuses `dev_check.py full`, which runs the same with
the pinned toolchain's `cargo fmt`. Every check runs even after a
failure; the failures are listed at the end.

Not affiliated with or endorsed by the Guzzle project. See LICENSE and LICENSE-UPSTREAM for copyright and license notices.

