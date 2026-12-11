//! The tests of guzzlehttp/psr7, one binary.
//!
//! Upstream: none

#![expect(clippy::unwrap_used, reason = "tests")]
#![expect(clippy::panic, reason = "tests")]
#![expect(
    clippy::disallowed_types,
    reason = "PSR-7 URIs are Arc handles: the tests build and compare them"
)]

mod support;

mod buffer_stream_test;
mod diagnostic_value_test;
mod idna_test;
mod integers_test;
mod pump_stream_test;
mod request_test;
mod response_test;
mod rfc3986_test;
mod rfc9110_test;
mod rfc9112_test;
mod stream_test;
mod uri_redactor_test;
mod uri_resolver_test;
mod uri_test;
