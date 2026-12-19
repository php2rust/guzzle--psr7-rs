//! Port of HttpFactory.php: the PSR-17 factories for this package's
//! requests, responses, server requests, streams, uploaded files and URIs.
//!
//! `createResponse()`, `createStream()` and `createStreamFromResource()`
//! can throw upstream (an invalid status code; a stream that cannot be
//! made), but psr-http-factory's `ResponseFactoryInterface` and
//! `StreamFactoryInterface` give those methods no error: `HttpFactory`
//! has them as its own methods, which return the error, and does not
//! implement those two traits.
//!
//! Upstream: guzzlehttp/psr7 src/HttpFactory.php

use php_value::stream::Resource;
use php_value::{Key, PhpArray, PhpString, Thrown, Value};
use psr_http_factory::{
    RequestFactoryInterface, ServerRequestFactoryInterface, UploadedFileFactoryInterface,
    UriArg as FactoryUriArg, UriFactoryInterface,
};
use psr_http_message::{Stream as PsrStream, UploadedFile as PsrUploadedFile, Uri as PsrUri};
use symfony_deprecation_contracts::{Deprecation, with_handler};

use crate::diagnostic_value::escape;
use crate::request::{Request, UriArg};
use crate::response::Response;
use crate::server_request::ServerRequest;
use crate::uploaded_file::UploadedFile;
use crate::uri::Uri;
use crate::utils::{self, StreamSource};
use crate::{exception, integers};

/// `GuzzleHttp\Psr7\HttpFactory`.
#[derive(Debug, Clone, Copy, Default)]
pub struct HttpFactory;

#[expect(
    clippy::unused_self,
    clippy::trivially_copy_pass_by_ref,
    reason = "upstream's factory methods are instance methods"
)]
impl HttpFactory {
    /// `GuzzleHttp\Psr7\HttpFactory`.
    pub const CLASS: &'static str = "GuzzleHttp\\Psr7\\HttpFactory";

    /// `new HttpFactory()`.
    pub const fn new() -> Self {
        Self
    }

    /// `createResponse($code, $reasonPhrase)`.
    pub fn create_response(&self, code: i64, reason_phrase: &[u8]) -> Result<Response, Thrown> {
        Response::new(code, &PhpArray::new(), None, b"1.1", Some(reason_phrase))
    }

    /// `createStream($content)`.
    pub fn create_stream(&self, content: &[u8]) -> Result<PsrStream, Thrown> {
        utils::stream_for(StreamSource::from(content), &PhpArray::new())
    }

    /// `createStreamFromResource($resource)`.
    pub fn create_stream_from_resource(&self, resource: Resource) -> Result<PsrStream, Thrown> {
        utils::stream_for(StreamSource::from(resource), &PhpArray::new())
    }

    /// `createStreamFromFile($file, $mode)`.
    pub fn create_stream_from_file(&self, file: &[u8], mode: &[u8]) -> Result<PsrStream, Thrown> {
        let resource = match utils::try_fopen(file, mode) {
            Ok(resource) => resource,
            Err(e) if exception::instance_of(&e, "RuntimeException") => {
                if !matches!(mode.first(), Some(b'r' | b'w' | b'a' | b'x' | b'c')) {
                    return Err(exception::with_previous(
                        "InvalidArgumentException",
                        format!("Invalid file opening mode: {}", escape(mode)),
                        e,
                    ));
                }
                return Err(e);
            }
            Err(e) => return Err(e),
        };
        utils::stream_for(StreamSource::from(resource), &PhpArray::new())
    }
}

impl RequestFactoryInterface for HttpFactory {
    type Request = Request;

    fn create_request(&self, method: &[u8], uri: FactoryUriArg) -> Result<Request, Thrown> {
        Request::new(method, uri_arg(uri), &PhpArray::new(), None, b"1.1")
    }
}

/// psr-http-factory's `$uri` argument as `new Request()`'s.
fn uri_arg(uri: FactoryUriArg) -> UriArg {
    match uri {
        FactoryUriArg::Uri(uri) => UriArg::Uri(uri),
        FactoryUriArg::String(uri) => UriArg::String(uri),
    }
}

impl ServerRequestFactoryInterface for HttpFactory {
    type ServerRequest = ServerRequest;

    fn create_server_request(
        &self,
        method: &[u8],
        uri: FactoryUriArg,
        server_params: PhpArray,
    ) -> Result<ServerRequest, Thrown> {
        let mut method = PhpString::from(method);
        // `empty($method)`: '' and '0'.
        if matches!(method.as_bytes(), b"" | b"0") {
            match server_params.get(&Key::from("REQUEST_METHOD")) {
                Some(request_method) if request_method.is_truthy() => {
                    method = match request_method {
                        Value::String(s) => s.clone(),
                        // Under strict types, `$method` stays a typed
                        // string only when the parameter is a string.
                        other => {
                            return Err(exception::new(
                                "TypeError",
                                format!(
                                    "{}::__construct(): Argument #1 ($method) must be of type string, {} given",
                                    ServerRequest::CLASS,
                                    other.debug_type()
                                ),
                            ));
                        }
                    };
                }
                _ => return Err(exception::invalid_argument("Cannot determine HTTP method")),
            }
        }
        let uri: PsrUri = match uri {
            FactoryUriArg::Uri(uri) => uri,
            // A peer must not be able to raise the URI deprecations.
            FactoryUriArg::String(uri) => {
                with_handler(|_: &Deprecation| {}, || Uri::new(uri.as_bytes()))?
            }
        };
        ServerRequest::new(
            method.as_bytes(),
            uri,
            &PhpArray::new(),
            None,
            b"1.1",
            server_params,
        )
    }
}

impl UploadedFileFactoryInterface for HttpFactory {
    fn create_uploaded_file(
        &self,
        stream: PsrStream,
        size: Option<i64>,
        error: i64,
        client_filename: Option<&[u8]>,
        client_media_type: Option<&[u8]>,
    ) -> Result<PsrUploadedFile, Thrown> {
        let size = match size {
            Some(size) => Some(size),
            None => stream.get_size()?,
        };
        let size = integers::assert_optional_non_negative_size(
            &size.map_or(Value::Null, Value::Int),
            "Uploaded file size",
        )?;
        let file = UploadedFile::new(
            StreamSource::Stream(stream),
            size,
            error,
            client_filename,
            client_media_type,
        )?;
        Ok(file)
    }
}

impl UriFactoryInterface for HttpFactory {
    fn create_uri(&self, uri: &[u8]) -> Result<PsrUri, Thrown> {
        Uri::new(uri)
    }
}
