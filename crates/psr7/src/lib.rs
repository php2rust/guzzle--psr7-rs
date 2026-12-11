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

pub mod buffer_stream;
pub mod diagnostic_value;
pub mod exception;
pub mod idna;
pub mod integers;
mod lock;
pub mod message_trait;
pub mod pump_stream;
pub mod request;
pub mod response;
pub mod rfc3986;
pub mod rfc9110;
pub mod rfc9112;
pub mod stream;
pub mod stream_timeout;
pub mod uri;
pub mod uri_parser;
pub mod uri_redactor;
pub mod uri_resolver;
pub mod utils;

pub use request::Request;
pub use response::Response;
pub use uri::{Uri, UriRef};
