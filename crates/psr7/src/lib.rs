//! Port of guzzlehttp/psr7 3.6.1: PSR-7 message, URI and stream
//! implementations, with the RFC 3986, 9110 and 9112 checks they use.
//!
//! This port holds the parts that symfony/http-client's
//! `GuzzleHttpHandler` uses; the other classes are pending (see
//! `parity/classes/`). Byte strings are `&[u8]` and php-value
//! [`PhpString`](php_value::PhpString)s; errors are the exceptions
//! upstream throws, as php-value [`Thrown`](php_value::Thrown)s.
//!
//! guzzlehttp/psr7 copyright (c) 2015-2016 Michael Dowling, Graham Campbell,
//! Márk Sági-Kazár, Tobias Schultze and George Mponos; MIT.
//!
//! Upstream: none

#![forbid(unsafe_code)]

pub mod append_stream;
pub mod buffer_stream;
pub mod caching_stream;
pub mod diagnostic_value;
pub mod dropping_stream;
pub mod error_scope;
pub mod exception;
pub mod fn_stream;
pub mod idna;
pub mod inflate_stream;
pub mod integers;
pub mod lazy_open_stream;
pub mod limit_stream;
mod lock;
pub mod message_trait;
pub mod no_seek_stream;
pub mod non_serializable_stream_trait;
pub mod pump_stream;
pub mod read_failure_capturing_stream;
pub mod request;
pub mod response;
pub mod rfc3986;
pub mod rfc9110;
pub mod rfc9112;
pub mod stream;
pub mod stream_decorator_trait;
pub mod stream_timeout;
pub mod uri;
pub mod uri_parser;
pub mod uri_redactor;
pub mod uri_resolver;
pub mod utils;

pub use request::Request;
pub use response::Response;
pub use uri::{Uri, UriRef};
