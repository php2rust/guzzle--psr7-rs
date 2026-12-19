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
mod header_test;
mod http_factory_test;
mod idna_test;
mod inflate_stream_test;
mod integers_test;
mod lazy_open_stream_test;
mod limit_stream_test;
mod message_test;
mod mime_type_test;
mod multipart_stream_test;
mod no_seek_stream_test;
mod non_serializable_stream_trait_test;
mod pump_stream_test;
mod query_test;
mod request_test;
mod response_test;
mod rfc3986_test;
mod rfc9110_test;
mod rfc9112_test;
mod server_request_from_globals_test;
mod server_request_globals_factory_test;
mod server_request_test;
mod stream_decorator_trait_test;
mod stream_test;
mod stream_to_string_test;
mod stream_wrapper_test;
mod uploaded_file_test;
mod uri_comparator_test;
mod uri_normalizer_test;
mod uri_redactor_test;
mod uri_resolver_test;
mod uri_test;
mod utils_test;
