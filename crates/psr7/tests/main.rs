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
mod header_test;
mod http_factory_test;
mod idna_test;
mod integers_test;
mod message_test;
mod mime_type_test;
mod pump_stream_test;
mod query_test;
mod request_test;
mod response_test;
mod rfc3986_test;
mod rfc9110_test;
mod rfc9112_test;
mod server_request_globals_factory_test;
mod server_request_test;
mod stream_test;
mod uploaded_file_test;
mod uri_comparator_test;
mod uri_normalizer_test;
mod uri_redactor_test;
mod uri_resolver_test;
mod uri_test;
