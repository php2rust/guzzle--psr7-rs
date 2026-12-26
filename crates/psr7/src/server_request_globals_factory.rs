//! Port of ServerRequestGlobalsFactory.php: a server request from the
//! arrays PHP fills for a request (`@internal` upstream;
//! `ServerRequest::fromGlobals()` is the public API).
//!
//! Upstream's body is `new CachingStream(new LazyOpenStream('php://input',
//! 'r+'))`; php-value has no `php://input`, so the body is a
//! `CachingStream` over a `php://temp` stream holding what `php://input`
//! reads, which the caller passes (`input`). `withoutHostDeprecation()` runs in an
//! `ErrorScope` that silences `E_USER_DEPRECATED`: here a deprecation
//! handler that drops them for the call.
//!
//! Upstream: guzzlehttp/psr7 src/ServerRequestGlobalsFactory.php

use php2rs_compatibility_tools::value::{Key, PhpArray, PhpString, Thrown, Value, base64};
use psr_http_message::{
    RequestInterface, ServerRequestInterface, Stream as PsrStream, Uri as PsrUri,
};
use symfony_deprecation_contracts::{Deprecation, with_handler};

use crate::caching_stream::CachingStream;
use crate::server_request::ServerRequest;
use crate::uri::Uri;
use crate::utils::{self, StreamSource};
use crate::{exception, rfc9112, uploaded_file_normalizer};

/// `ServerRequestGlobalsFactory::fromArrays()`.
///
/// A server request from `$_SERVER`, `$_GET`, `$_POST`, `$_COOKIE` and
/// `$_FILES`-shaped arrays, with the headers `header_provider` returns when it returns an array
/// (`apache_request_headers()`), else those of `$_SERVER`. `input` is the
/// body, as `php://input` reads it.
pub fn from_arrays(
    server: &PhpArray,
    query: &PhpArray,
    post: &PhpArray,
    cookies: &PhpArray,
    files: &PhpArray,
    header_provider: Option<&dyn Fn() -> Value>,
    input: &[u8],
) -> Result<ServerRequest, Thrown> {
    let method = request_method_from_server(server);
    let headers = remove_invalid_host_header(all_headers(server, header_provider));
    let (uri, request_target) = uri_and_request_target_from_server(server, &method)?;
    let body: PsrStream = CachingStream::new(
        utils::stream_for(StreamSource::from(input), &PhpArray::new())?,
        None,
    )?;
    let mut server_request = ServerRequest::new(
        &method,
        uri,
        &headers,
        Some(StreamSource::Stream(body)),
        &protocol_from_server(server),
        server.clone(),
    )?;
    if let Some(request_target) = request_target {
        server_request = server_request.with_request_target(&request_target)?;
    }
    server_request
        .with_cookie_params(cookies.clone())
        .with_query_params(query.clone())
        .with_parsed_body(Value::Array(post.clone()))?
        .with_uploaded_files(uploaded_file_normalizer::normalize(files)?)
}

/// `ServerRequestGlobalsFactory::getUriFromServerParams($server)`.
pub fn get_uri_from_server_params(server: &PhpArray) -> Result<PsrUri, Thrown> {
    let method = request_method_from_server(server);
    Ok(uri_and_request_target_from_server(server, &method)?.0)
}

/// `ServerRequestGlobalsFactory::getAllHeaders($server, $headerProvider)`.
fn all_headers(server: &PhpArray, header_provider: Option<&dyn Fn() -> Value>) -> PhpArray {
    match header_provider.map(|provider| provider()) {
        Some(Value::Array(headers)) => normalize_header_values(&headers),
        _ => normalize_header_values(&headers_from_server(server)),
    }
}

/// `ServerRequestGlobalsFactory::normalizeHeaderValues($headers)`: scalar
/// and `\Stringable` values as strings; others are dropped.
fn normalize_header_values(headers: &PhpArray) -> PhpArray {
    let mut normalized = PhpArray::new();
    for (name, value) in headers.iter() {
        let string = match value {
            Value::Bool(_)
            | Value::Int(_)
            | Value::Float(_)
            | Value::String(_)
            | Value::Object(_) => value.to_php_string_or_stringable(),
            _ => None,
        };
        if let Some(string) = string {
            normalized.insert(name.clone(), Value::String(string));
        }
    }
    normalized
}

/// `$server[$key]` when it is a string.
fn server_string<'a>(server: &'a PhpArray, key: &[u8]) -> Option<&'a PhpString> {
    match server.get(&Key::from_bytes(key)) {
        Some(Value::String(s)) => Some(s),
        _ => None,
    }
}

/// `Utils::asciiUcFirst($string)`.
fn ascii_uc_first(string: &[u8]) -> Vec<u8> {
    let mut out = string.to_vec();
    if let Some(first) = out.first_mut() {
        first.make_ascii_uppercase();
    }
    out
}

/// `ServerRequestGlobalsFactory::getHeadersFromServer($server)`.
fn headers_from_server(server: &PhpArray) -> PhpArray {
    const COPY_SERVER: [(&str, &str); 3] = [
        ("CONTENT_TYPE", "Content-Type"),
        ("CONTENT_LENGTH", "Content-Length"),
        ("CONTENT_MD5", "Content-Md5"),
    ];
    let copied = |key: &[u8]| {
        COPY_SERVER
            .iter()
            .find(|(k, _)| k.as_bytes() == key)
            .map(|(_, header)| *header)
    };
    let mut headers = PhpArray::new();
    for (key, value) in server.iter() {
        let (Key::Str(key), Value::String(value)) = (key, value) else {
            continue;
        };
        let key = key.as_bytes();
        if let Some(header) = key.strip_prefix(b"HTTP_") {
            if copied(header).is_some() && server_string(server, header).is_some() {
                continue;
            }
            let spaced: Vec<u8> = header
                .iter()
                .map(|&b| if b == b'_' { b' ' } else { b })
                .collect();
            let parts: Vec<Vec<u8>> = utils::ascii_to_lower(&spaced)
                .split(|&b| b == b' ')
                .map(ascii_uc_first)
                .collect();
            let header = parts.join(&b'-');
            headers.insert(
                Key::from(PhpString::from(header)),
                Value::String(value.clone()),
            );
            continue;
        }
        if let Some(header) = copied(key) {
            headers.insert(Key::from(header), Value::String(value.clone()));
        }
    }
    if !headers.contains_key(&Key::from("Authorization")) {
        if let Some(authorization) = server_string(server, b"REDIRECT_HTTP_AUTHORIZATION") {
            headers.insert(
                Key::from("Authorization"),
                Value::String(authorization.clone()),
            );
        } else if let Some(user) = server_string(server, b"PHP_AUTH_USER") {
            let password =
                server_string(server, b"PHP_AUTH_PW").map_or(&b""[..], PhpString::as_bytes);
            let mut credentials = user.as_bytes().to_vec();
            credentials.push(b':');
            credentials.extend_from_slice(password);
            headers.insert(
                Key::from("Authorization"),
                Value::from(format!("Basic {}", base64::encode(&credentials))),
            );
        } else if let Some(digest) = server_string(server, b"PHP_AUTH_DIGEST") {
            headers.insert(Key::from("Authorization"), Value::String(digest.clone()));
        }
    }
    headers
}

/// `ServerRequestGlobalsFactory::removeInvalidHostHeader($headers)`.
fn remove_invalid_host_header(mut headers: PhpArray) -> PhpArray {
    let invalid: Vec<Key> = headers
        .iter()
        .filter(|(name, value)| {
            utils::ascii_to_lower(&name.bytes()) == b"host"
                && value
                    .to_php_string()
                    .is_none_or(|v| rfc9112::parse_host_header(v.as_bytes()).is_none())
        })
        .map(|(name, _)| name.clone())
        .collect();
    for name in invalid {
        headers.remove(&name);
    }
    headers
}

/// `ServerRequestGlobalsFactory::getRequestMethodFromServer($server)`.
fn request_method_from_server(server: &PhpArray) -> Vec<u8> {
    utils::ascii_to_upper(
        server_string(server, b"REQUEST_METHOD").map_or(&b"GET"[..], PhpString::as_bytes),
    )
}

/// `ServerRequestGlobalsFactory::getProtocolFromServer($server)`.
fn protocol_from_server(server: &PhpArray) -> Vec<u8> {
    let Some(protocol) = server_string(server, b"SERVER_PROTOCOL") else {
        return b"1.1".to_vec();
    };
    let protocol = protocol.as_bytes();
    protocol.strip_prefix(b"HTTP/").unwrap_or(protocol).to_vec()
}

/// `ServerRequestGlobalsFactory::parseServerPort($port)`.
fn parse_server_port(port: &[u8]) -> Result<i64, Thrown> {
    rfc9112::parse_port(port).ok_or_else(|| {
        exception::invalid_argument("Invalid SERVER_PORT; expected an integer between 1 and 65535.")
    })
}

/// `ServerRequestGlobalsFactory::withoutHostDeprecation($operation)`.
fn without_host_deprecation<T>(operation: impl FnOnce() -> T) -> T {
    with_handler(|_: &Deprecation| {}, operation)
}

/// `ServerRequestGlobalsFactory::withHostFromServer($uri, $host)`.
fn with_host_from_server(uri: &PsrUri, host: Option<&[u8]>) -> Result<Option<PsrUri>, Thrown> {
    let Some(host) = host else {
        return Ok(None);
    };
    match without_host_deprecation(|| uri.with_host(host)) {
        Ok(uri) => Ok(Some(uri)),
        Err(e) if exception::instance_of(&e, "InvalidArgumentException") => Ok(None),
        Err(e) => Err(e),
    }
}

/// `ServerRequestGlobalsFactory::getUriWithSchemeFromServer($server)`.
fn uri_with_scheme_from_server(server: &PhpArray) -> Result<PsrUri, Thrown> {
    let uri = Uri::new(b"")?;
    // `!empty($https) && $https !== 'off'`.
    let https = server_string(server, b"HTTPS")
        .is_some_and(|h| !matches!(h.as_bytes(), b"" | b"0" | b"off"));
    uri.with_scheme(if https { b"https" } else { b"http" })
}

/// `ServerRequestGlobalsFactory::getAuthorityUriFromServer($server)`.
fn authority_uri_from_server(server: &PhpArray) -> Result<PsrUri, Thrown> {
    let mut uri = uri_with_scheme_from_server(server)?;
    let mut has_port = false;
    let mut has_host = false;
    if let Some(authority) = server_string(server, b"HTTP_HOST")
        && let Some((host, port)) = rfc9112::parse_host_header(authority.as_bytes())
        && let Some(host_uri) = with_host_from_server(&uri, Some(&host))?
    {
        uri = host_uri;
        has_host = true;
        if let Some(port) = port {
            has_port = true;
            uri = uri.with_port(Some(port))?;
        }
    }
    for server_param in [&b"SERVER_NAME"[..], b"SERVER_ADDR"] {
        if has_host {
            continue;
        }
        let host = server_string(server, server_param).map(PhpString::as_bytes);
        if let Some(host_uri) = with_host_from_server(&uri, host)? {
            uri = host_uri;
            has_host = true;
        }
    }
    if let Some(server_port) = server_string(server, b"SERVER_PORT")
        && !has_port
    {
        uri = uri.with_port(Some(parse_server_port(server_port.as_bytes())?))?;
    }
    Ok(uri)
}

/// `ServerRequestGlobalsFactory::getUriAndRequestTargetFromServer($server,
/// $method)`: the URI, and the request target to keep when it is not in
/// origin form.
fn uri_and_request_target_from_server(
    server: &PhpArray,
    method: &[u8],
) -> Result<(PsrUri, Option<Vec<u8>>), Thrown> {
    let request_uri = server_string(server, b"REQUEST_URI").map(PhpString::as_bytes);
    let query_string = server_string(server, b"QUERY_STRING").map(PhpString::as_bytes);

    if let Some(request_uri) = request_uri {
        if let Some((host, port)) = parse_connect_authority_form_request_target(method, request_uri)
        {
            let uri =
                without_host_deprecation(|| uri_with_scheme_from_server(server)?.with_host(&host))?;
            let uri = uri.with_port(Some(port))?.with_path(b"")?.with_query(b"")?;
            return Ok((uri, Some(request_uri.to_vec())));
        }
        if let Some((uri, target)) =
            absolute_form_uri_and_request_target(request_uri, query_string)?
        {
            return Ok((uri, Some(target)));
        }
    }

    let mut uri = authority_uri_from_server(server)?;
    let Some(request_uri) = request_uri else {
        if let Some(query_string) = query_string {
            uri = uri.with_query(query_string)?;
        }
        return Ok((uri, None));
    };
    if rfc9112::is_asterisk_form_request_target(method, request_uri) {
        return Ok((uri.with_path(b"")?.with_query(b"")?, Some(b"*".to_vec())));
    }
    let (path, query) = request_uri
        .iter()
        .position(|&b| b == b'?')
        .map_or((request_uri, None), |q| {
            (&request_uri[..q], Some(&request_uri[q + 1..]))
        });
    uri = uri.with_path(&normalize_origin_form_path_from_server(path))?;
    if let Some(query) = query {
        uri = uri.with_query(query)?;
    } else if let Some(query_string) = query_string {
        uri = uri.with_query(query_string)?;
    }
    Ok((uri, None))
}

/// `ServerRequestGlobalsFactory::getAbsoluteFormUriAndRequestTarget(
/// $requestUri, $queryString)`.
fn absolute_form_uri_and_request_target(
    request_uri: &[u8],
    query_string: Option<&[u8]>,
) -> Result<Option<(PsrUri, Vec<u8>)>, Thrown> {
    if !rfc9112::is_absolute_form_request_target(request_uri) {
        return Ok(None);
    }
    let mut target_uri = match without_host_deprecation(|| Uri::new(request_uri)) {
        Ok(uri) => uri.with_fragment(b""),
        Err(e) if exception::instance_of(&e, "InvalidArgumentException") => return Ok(None),
        Err(e) => return Err(e),
    };
    if target_uri.get_host().as_bytes().is_empty() {
        return Ok(None);
    }
    let mut request_target = remove_request_target_fragment(request_uri).to_vec();
    let without_user_info = remove_user_info_from_absolute_form_request_target(&request_target);
    if without_user_info != request_target {
        target_uri = target_uri.with_user_info(b"", None)?;
        request_target = without_user_info;
    }
    if !request_target.contains(&b'?')
        && let Some(query_string) = query_string.filter(|q| !q.is_empty())
    {
        target_uri = target_uri.with_query(query_string)?;
        request_target.push(b'?');
        request_target.extend_from_slice(query_string);
    }
    // Keep the received absolute-form target unless it cannot be used as a
    // PSR-7 request target without normalization.
    let normalize = !rfc9112::is_valid_request_target(&request_target)
        || has_empty_port_in_absolute_form_request_target(&request_target);
    let request_target = if normalize {
        target_uri.to_php_string().as_bytes().to_vec()
    } else {
        request_target
    };
    Ok(Some((target_uri, request_target)))
}

/// The authority of an absolute-form target: its start and length.
fn authority_span(target: &[u8]) -> Option<(usize, usize)> {
    let start = target.windows(3).position(|w| w == b"://")? + 3;
    let length = target[start..]
        .iter()
        .position(|b| matches!(b, b'/' | b'?' | b'#'))
        .unwrap_or(target.len() - start);
    Some((start, length))
}

/// `ServerRequestGlobalsFactory::removeUserInfoFromAbsoluteFormRequestTarget(
/// $target)`.
fn remove_user_info_from_absolute_form_request_target(target: &[u8]) -> Vec<u8> {
    let Some((start, length)) = authority_span(target) else {
        return target.to_vec();
    };
    let authority = &target[start..start + length];
    if authority.is_empty() {
        return target.to_vec();
    }
    let Some(last_at) = authority.iter().rposition(|&b| b == b'@') else {
        return target.to_vec();
    };
    let mut out = target[..start].to_vec();
    out.extend_from_slice(&authority[last_at + 1..]);
    out.extend_from_slice(&target[start + length..]);
    out
}

/// `ServerRequestGlobalsFactory::hasEmptyPortInAbsoluteFormRequestTarget(
/// $target)`.
fn has_empty_port_in_absolute_form_request_target(target: &[u8]) -> bool {
    let Some((start, length)) = authority_span(target) else {
        return false;
    };
    let mut authority = &target[start..start + length];
    if authority.is_empty() {
        return false;
    }
    if let Some(last_at) = authority.iter().rposition(|&b| b == b'@') {
        authority = &authority[last_at + 1..];
    }
    if authority.is_empty() {
        return false;
    }
    if authority.starts_with(b"[") {
        return authority
            .iter()
            .position(|&b| b == b']')
            .is_some_and(|closing| &authority[closing + 1..] == b":");
    }
    authority.ends_with(b":")
}

/// `ServerRequestGlobalsFactory::parseConnectAuthorityFormRequestTarget(
/// $method, $target)`.
fn parse_connect_authority_form_request_target(
    method: &[u8],
    target: &[u8],
) -> Option<(Vec<u8>, i64)> {
    if !rfc9112::is_connect_authority_form_request_target(method, target) {
        return None;
    }
    let (host, port) = rfc9112::parse_host_header(target)?;
    Some((host, port?))
}

/// `ServerRequestGlobalsFactory::removeRequestTargetFragment($target)`.
fn remove_request_target_fragment(target: &[u8]) -> &[u8] {
    target
        .iter()
        .position(|&b| b == b'#')
        .map_or(target, |hash| &target[..hash])
}

/// `ServerRequestGlobalsFactory::normalizeOriginFormPathFromServer($path)`.
fn normalize_origin_form_path_from_server(path: &[u8]) -> Vec<u8> {
    if path.is_empty() || path.starts_with(b"/") {
        return path.to_vec();
    }
    let mut normalized = b"/".to_vec();
    normalized.extend_from_slice(path);
    normalized
}
