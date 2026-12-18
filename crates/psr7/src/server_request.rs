//! Port of ServerRequest.php: a server-side request, with the server
//! parameters, cookies, query parameters, parsed body, uploaded files and
//! attributes of an incoming request.
//!
//! `ServerRequest extends Request`: here it holds a [`Request`] and
//! forwards the message and request methods to it. `fromGlobals()` reads
//! PHP's superglobals; here the caller passes them ([`Globals`]).
//!
//! Upstream: guzzlehttp/psr7 src/ServerRequest.php

use php_value::{Key, PhpArray, PhpString, Thrown, Value};
use psr_http_message::{
    HeaderValue, Headers, MessageInterface, RequestInterface, ServerRequestInterface,
    Stream as PsrStream, UploadedFileEntry, UploadedFiles, Uri as PsrUri,
};

use crate::request::{Request, UriArg};
use crate::utils::StreamSource;
use crate::{exception, server_request_globals_factory, uploaded_file, uploaded_file_normalizer};

/// What `fromGlobals()` reads from the PHP process.
#[derive(Debug, Clone, Default)]
pub struct Globals {
    /// `$_SERVER`.
    pub server: PhpArray,
    /// `$_GET`.
    pub get: PhpArray,
    /// `$_POST`.
    pub post: PhpArray,
    /// `$_COOKIE`.
    pub cookie: PhpArray,
    /// `$_FILES`.
    pub files: PhpArray,
    /// The request body, as `php://input` reads it.
    pub input: PhpString,
    /// What `apache_request_headers()` returns (an array, or `false`);
    /// `None` where the function does not exist (the CLI, PHP-FPM before
    /// 7.3).
    pub apache_request_headers: Option<Value>,
}

/// `GuzzleHttp\Psr7\ServerRequest`.
#[derive(Clone)]
pub struct ServerRequest {
    request: Request,
    attributes: PhpArray,
    cookie_params: PhpArray,
    parsed_body: Value,
    query_params: PhpArray,
    server_params: PhpArray,
    uploaded_files: UploadedFiles,
}

impl ServerRequest {
    /// `GuzzleHttp\Psr7\ServerRequest`.
    pub const CLASS: &'static str = "GuzzleHttp\\Psr7\\ServerRequest";

    /// `new ServerRequest($method, $uri, $headers, $body, $version,
    /// $serverParams)`.
    pub fn new(
        method: &[u8],
        uri: impl Into<UriArg>,
        headers: &PhpArray,
        body: Option<StreamSource>,
        version: &[u8],
        server_params: PhpArray,
    ) -> Result<Self, Thrown> {
        Ok(Self {
            request: Request::new(method, uri, headers, body, version)?,
            attributes: PhpArray::new(),
            cookie_params: PhpArray::new(),
            parsed_body: Value::Null,
            query_params: PhpArray::new(),
            server_params,
            uploaded_files: Vec::new(),
        })
    }

    /// `ServerRequest::normalizeFiles($files)`: the uploaded file tree of a
    /// `$_FILES`-shaped array.
    pub fn normalize_files(files: &PhpArray) -> Result<UploadedFiles, Thrown> {
        uploaded_file_normalizer::normalize(files)
    }

    /// `ServerRequest::fromGlobals()`: a request from the superglobals.
    pub fn from_globals(globals: &Globals) -> Result<Self, Thrown> {
        let provider = globals
            .apache_request_headers
            .as_ref()
            .map(|headers| move || headers.clone());
        server_request_globals_factory::from_arrays(
            &globals.server,
            &globals.get,
            &globals.post,
            &globals.cookie,
            &globals.files,
            provider.as_ref().map(|p| p as &dyn Fn() -> Value),
            globals.input.as_bytes(),
        )
    }

    /// `ServerRequest::getUriFromGlobals()`: the URI of the request
    /// `$_SERVER` describes.
    pub fn get_uri_from_globals(server: &PhpArray) -> Result<PsrUri, Thrown> {
        server_request_globals_factory::get_uri_from_server_params(server)
    }

    /// The request this server request extends.
    pub const fn request(&self) -> &Request {
        &self.request
    }

    fn with_request(&self, request: Request) -> Self {
        Self {
            request,
            ..self.clone()
        }
    }

    /// `withProtocolVersion($version)`, with the check that can throw.
    pub fn try_with_protocol_version(&self, version: &[u8]) -> Result<Self, Thrown> {
        Ok(self.with_request(self.request.try_with_protocol_version(version)?))
    }

    /// `withRequestTarget($requestTarget)`, with the check that can throw.
    pub fn try_with_request_target(&self, request_target: &[u8]) -> Result<Self, Thrown> {
        Ok(self.with_request(self.request.try_with_request_target(request_target)?))
    }

    /// `withUri($uri, $preserveHost)`, with the checks that can throw.
    pub fn try_with_uri(&self, uri: PsrUri, preserve_host: bool) -> Result<Self, Thrown> {
        Ok(self.with_request(self.request.try_with_uri(uri, preserve_host)?))
    }

    /// `withHeader($name, $value)` with any PHP value.
    pub fn with_header_value(&self, name: &[u8], value: &Value) -> Result<Self, Thrown> {
        Ok(self.with_request(self.request.with_header_value(name, value)?))
    }

    /// `withUploadedFiles($uploadedFiles)` with a PHP array: every leaf
    /// must be an uploaded file ([`uploaded_file::to_value`]), else the
    /// `InvalidArgumentException` upstream throws.
    pub fn with_uploaded_files_array(&self, uploaded_files: &PhpArray) -> Result<Self, Thrown> {
        Ok(Self {
            uploaded_files: uploaded_file_tree(uploaded_files)?,
            ..self.clone()
        })
    }
}

/// The uploaded file tree of a PHP array, checked as `withUploadedFiles()`
/// checks it.
fn uploaded_file_tree(files: &PhpArray) -> Result<UploadedFiles, Thrown> {
    // Upstream checks the levels breadth first, so the first invalid
    // leaf it reports is the one of the shallowest level.
    let mut stack = vec![files];
    let mut i = 0;
    while let Some(level) = stack.get(i).copied() {
        for value in level.values() {
            if uploaded_file::from_value(value).is_some() {
                continue;
            }
            if let Value::Array(nested) = value {
                stack.push(nested);
                continue;
            }
            return Err(exception::invalid_argument(format!(
                "Invalid uploaded file tree; expected UploadedFileInterface instances but {} provided.",
                value.debug_type()
            )));
        }
        i += 1;
    }
    Ok(build_tree(files))
}

/// A checked PHP array as an uploaded file tree.
fn build_tree(files: &PhpArray) -> UploadedFiles {
    files
        .iter()
        .filter_map(|(key, value)| {
            let entry = match value {
                Value::Array(nested) => UploadedFileEntry::Nested(build_tree(nested)),
                other => UploadedFileEntry::File(uploaded_file::from_value(other)?),
            };
            Some((key.clone(), entry))
        })
        .collect()
}

impl MessageInterface for ServerRequest {
    fn get_protocol_version(&self) -> PhpString {
        self.request.get_protocol_version()
    }

    fn with_protocol_version(&self, version: &[u8]) -> Self {
        self.with_request(self.request.with_protocol_version(version))
    }

    fn get_headers(&self) -> Headers {
        self.request.get_headers()
    }

    fn has_header(&self, name: &[u8]) -> bool {
        self.request.has_header(name)
    }

    fn get_header(&self, name: &[u8]) -> Vec<PhpString> {
        self.request.get_header(name)
    }

    fn get_header_line(&self, name: &[u8]) -> PhpString {
        self.request.get_header_line(name)
    }

    fn with_header(&self, name: &[u8], value: HeaderValue) -> Result<Self, Thrown> {
        Ok(self.with_request(self.request.with_header(name, value)?))
    }

    fn with_added_header(&self, name: &[u8], value: HeaderValue) -> Result<Self, Thrown> {
        Ok(self.with_request(self.request.with_added_header(name, value)?))
    }

    fn without_header(&self, name: &[u8]) -> Self {
        self.with_request(self.request.without_header(name))
    }

    fn get_body(&self) -> PsrStream {
        self.request.get_body()
    }

    fn with_body(&self, body: PsrStream) -> Result<Self, Thrown> {
        Ok(self.with_request(self.request.with_body(body)?))
    }
}

impl RequestInterface for ServerRequest {
    fn get_request_target(&self) -> PhpString {
        self.request.get_request_target()
    }

    fn with_request_target(&self, request_target: &[u8]) -> Self {
        self.with_request(self.request.with_request_target(request_target))
    }

    fn get_method(&self) -> PhpString {
        self.request.get_method()
    }

    fn with_method(&self, method: &[u8]) -> Result<Self, Thrown> {
        Ok(self.with_request(self.request.with_method(method)?))
    }

    fn get_uri(&self) -> PsrUri {
        self.request.get_uri()
    }

    fn with_uri(&self, uri: PsrUri, preserve_host: bool) -> Self {
        self.with_request(self.request.with_uri(uri, preserve_host))
    }
}

impl ServerRequestInterface for ServerRequest {
    fn get_server_params(&self) -> PhpArray {
        self.server_params.clone()
    }

    fn get_cookie_params(&self) -> PhpArray {
        self.cookie_params.clone()
    }

    fn with_cookie_params(&self, cookies: PhpArray) -> Self {
        Self {
            cookie_params: cookies,
            ..self.clone()
        }
    }

    fn get_query_params(&self) -> PhpArray {
        self.query_params.clone()
    }

    fn with_query_params(&self, query: PhpArray) -> Self {
        Self {
            query_params: query,
            ..self.clone()
        }
    }

    fn get_uploaded_files(&self) -> UploadedFiles {
        self.uploaded_files.clone()
    }

    fn with_uploaded_files(&self, uploaded_files: UploadedFiles) -> Result<Self, Thrown> {
        Ok(Self {
            uploaded_files,
            ..self.clone()
        })
    }

    fn get_parsed_body(&self) -> Value {
        self.parsed_body.clone()
    }

    fn with_parsed_body(&self, data: Value) -> Result<Self, Thrown> {
        if !matches!(data, Value::Null | Value::Array(_) | Value::Object(_)) {
            return Err(exception::invalid_argument(
                "Parsed body must be an array, object, or null.",
            ));
        }
        Ok(Self {
            parsed_body: data,
            ..self.clone()
        })
    }

    fn get_attributes(&self) -> PhpArray {
        self.attributes.clone()
    }

    fn get_attribute(&self, name: &[u8], default: Value) -> Value {
        self.attributes
            .get(&Key::from(PhpString::from(name)))
            .cloned()
            .unwrap_or(default)
    }

    fn with_attribute(&self, name: &[u8], value: Value) -> Self {
        let mut new = self.clone();
        new.attributes
            .insert(Key::from(PhpString::from(name)), value);
        new
    }

    fn without_attribute(&self, name: &[u8]) -> Self {
        let key = Key::from(PhpString::from(name));
        if !self.attributes.contains_key(&key) {
            return self.clone();
        }
        let mut new = self.clone();
        new.attributes.remove(&key);
        new
    }
}
