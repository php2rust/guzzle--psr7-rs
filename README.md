# guzzle--psr7-rs

<a href="https://www.php2rust.io/"><img src="php2rust.svg" alt="php2rust — PHP to Rust" width="360" height="88"></a>

[Website](https://www.php2rust.io/) · [All projects](https://github.com/php2rust)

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

An unofficial Rust port of [guzzlehttp/psr7](https://github.com/guzzle/psr7) 3.6.1, the PSR-7 message, stream and URI implementation. The upstream revision is pinned in `parity/packages.tsv`; `parity/classes/` lists every upstream file and whether it is ported yet.

## Status

| Package | Tests | Ported | n/a | Pending |
|---|---:|---:|---:|---:|
| guzzlehttp/psr7 | 973 | 939 | 6 | 28 |
| **Total** | 973 | 939 | 6 | 28 |

The crate `guzzle-psr7` (`crates/psr7`) ports the parts that
symfony/http-client's `GuzzleHttpHandler` needs, in steps. Ported now:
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

`Idna` behaves as upstream does without ext-intl (the oracle PHP has no
intl): converting a non-ASCII host throws `RuntimeException`. The 12
`IdnaTest` tests that require intl stay pending: the `idna` crate does
not give what PHP 8.4 with intl (ICU 72.1) gives. It has no transitional
processing (`faß.de` without `IDNA_NONTRANSITIONAL_TO_ASCII`), always
checks bidi and CONTEXTJ (`aא.example`, `exam\u{200D}ple.com` with
options that leave them out), follows a newer Unicode (`ẞ.example` is
`xn--zca.example`, ICU 72 gives `ss.example`) and does not report the
`IDNA_ERROR_*` flags upstream puts in its message. Data providers of the
upstream tests are recorded with `oracle/recorders/providers.php` into
`crates/psr7/tests/data/providers/`. The manifest does not list the
tests that upstream inherits from php-http/psr7-integration-tests and
http-interop/http-factory-tests (those packages are not checked out).

`InflateStream` inflates with flate2 (zlib-rs) as PHP's `zlib.inflate`
filter does over a `StreamWrapper` resource; php-value has no stream
filters, so the resource `InflateStream::detach()` gives is a php-value
custom stream over the same state. `StreamWrapper` is a php-value user
stream wrapper, registered per thread; the `wrapper_data` of its resources
is the `StreamWrapper`, which gives its stream (`stream()`) but has no
`stream_cast()`. `ErrorScope` runs on php-value's error handlers; its errors
have no file and line (`''` and `0`), and there are no fibers.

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
drops the deprecations. `HttpFactory` implements the psr-http-factory
request, server request, uploaded file and URI factory traits;
`createResponse()`, `createStream()` and `createStreamFromResource()` can
throw, which psr-http-factory's `ResponseFactoryInterface` and
`StreamFactoryInterface` cannot express, so they are `HttpFactory`
methods that return the error. The MIME type table is data
(`crates/psr7/src/mime_types.tsv`, recorded from upstream with
`oracle/recorders/mime_types.php`).

Pending besides `IdnaTest`: four tests that run fibers; two of
`stream_select()` and two of `XMLReader` and `XMLWriter` on a
`StreamWrapper` resource; `unserialize()` of an object whose destructor
uses the stream (2);
`MessageTest::testMessageBodySummaryPropagatesOverflow` and the three
`CachingStreamTest` tests of a failing `close()` (psr-http-message's
`StreamInterface::get_size()` and `close()` cannot throw);
`CachingStreamTest::testEnsuresValidWhence` (`Whence` has no invalid
value); and `ServerRequestFromGlobalsTest::testBodyExists` (needs PHP's
built-in web server). `UploadedFileTest::testGetStreamReturnsStreamForFile` reads
`LazyOpenStream`'s private `filename` by reflection: here
`LazyOpenStream::downcast()` and `filename()`.

`MultipartStream` takes its elements as the PHP array upstream takes; a
stream in it is a `utils::stream_to_value()` object and a callable a
php-value `Closure`, which `Utils::streamFor()` accepts. The default
boundary comes from `getrandom` (`random_bytes()`).

Not applicable: stream tests that need `popen()`, `gzopen()`, a
`stream_get_meta_data()` that throws or `unserialize()`, since `php_value`
streams have none of these.

The git dependencies pin an older compatibility-tools revision, so
`Cargo.toml` patches it to the one this crate uses. A crate that depends on
this one needs the same `[patch]` (it applies only in the workspace being
built), or its php-value types are not this crate's.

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

