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

mod append_stream_test;
mod buffer_stream_test;
mod caching_stream_test;
mod diagnostic_value_test;
mod dropping_stream_test;
mod error_scope_test;
mod fn_stream_test;
mod idna_test;
mod inflate_stream_test;
mod integers_test;
mod lazy_open_stream_test;
mod limit_stream_test;
mod no_seek_stream_test;
mod non_serializable_stream_trait_test;
mod pump_stream_test;
mod request_test;
mod response_test;
mod rfc3986_test;
mod rfc9110_test;
mod rfc9112_test;
mod stream_decorator_trait_test;
mod stream_test;
mod uri_redactor_test;
mod uri_resolver_test;
mod uri_test;
mod utils_test;
