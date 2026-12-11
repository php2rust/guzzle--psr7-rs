//! Port of Uri.php: an immutable PSR-7 URI value with RFC 3986
//! normalization of each component.
//!
//! Upstream: guzzlehttp/psr7 src/Uri.php

#![expect(
    clippy::disallowed_types,
    reason = "a PHP URI object is a handle shared by every request and variable holding it"
)]

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError, Weak};
use std::{fmt, ptr};

use php_value::{Key, PhpArray, PhpString, Thrown, Value, numeric, url};
use psr_http_message::{Uri as PsrUri, UriInterface};
use symfony_deprecation_contracts::trigger_deprecation;

use crate::rfc3986::{self, is_sub_delim, is_unreserved, starts_with_hex_octet};
use crate::{diagnostic_value, exception, idna, uri_parser, uri_redactor, uri_resolver, utils};

/// The deprecation for a URI string that starts with `host:port`.
pub const HOST_PORT_DEPRECATION: &[u8] = b"Passing a URI string that starts with a host and port, such as \"example.com:8080\", is deprecated; guzzlehttp/psr7 4.0 rejects it. Start the string with a scheme or with \"//\".";

/// Absolute http and https URIs require a host per RFC 7230 section 2.7,
/// but in generic URIs the host can be empty: an empty host in an http
/// or https URI becomes this default.
const HTTP_DEFAULT_HOST: &[u8] = b"localhost";

/// `Uri::DEFAULT_PORTS`.
const DEFAULT_PORTS: [(&[u8], i64); 13] = [
    (b"http", 80),
    (b"https", 443),
    (b"ftp", 21),
    (b"gopher", 70),
    (b"nntp", 119),
    (b"news", 119),
    (b"telnet", 23),
    (b"tn3270", 23),
    (b"imap", 143),
    (b"pop", 110),
    (b"ldap", 389),
    (b"ws", 80),
    (b"wss", 443),
];

/// The default port of a scheme.
fn default_port(scheme: &[u8]) -> Option<i64> {
    DEFAULT_PORTS
        .iter()
        .find(|(s, _)| *s == scheme)
        .map(|(_, port)| *port)
}

/// A [`Uri`] as a shared handle.
pub type UriRef = PsrUri;

/// The addresses of the live [`Uri`] values, for `$uri instanceof Uri`
/// on a URI trait object.
static GUZZLE_URIS: LazyLock<Mutex<HashMap<usize, &'static str>>> = LazyLock::new(Mutex::default);

#[expect(
    clippy::disallowed_methods,
    reason = "the set holds plain addresses: a panic elsewhere cannot leave it half-updated"
)]
fn registry() -> MutexGuard<'static, HashMap<usize, &'static str>> {
    GUZZLE_URIS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `$uri instanceof Uri`: the URI is a [`Uri`], of this class or of a
/// subclass made with [`Uri::subclass`].
pub fn is_guzzle_uri(uri: &PsrUri) -> bool {
    class_of(uri).is_some()
}

/// `get_class($uri)` of a [`Uri`]; `None` for other implementations.
pub fn class_of(uri: &PsrUri) -> Option<&'static str> {
    let address = Arc::as_ptr(uri).cast::<()>() as usize;
    registry().get(&address).copied()
}

#[derive(Clone, Default, PartialEq, Eq)]
struct State {
    scheme: Vec<u8>,
    user_info: Vec<u8>,
    host: Vec<u8>,
    port: Option<i64>,
    path: Vec<u8>,
    query: Vec<u8>,
    fragment: Vec<u8>,
}

/// `GuzzleHttp\Psr7\Uri`.
pub struct Uri {
    this: Weak<Self>,
    class: &'static str,
    state: State,
}

impl fmt::Debug for Uri {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Uri")
            .field(&String::from_utf8_lossy(self.to_php_string().as_bytes()))
            .finish()
    }
}

impl Drop for Uri {
    fn drop(&mut self) {
        let address = ptr::from_ref::<Self>(self).cast::<()>() as usize;
        registry().remove(&address);
    }
}

impl Uri {
    /// `GuzzleHttp\Psr7\Uri`.
    pub const CLASS: &'static str = "GuzzleHttp\\Psr7\\Uri";

    fn make(class: &'static str, state: State) -> UriRef {
        let uri = Arc::new_cyclic(|this| Self {
            this: this.clone(),
            class,
            state,
        });
        registry().insert(Arc::as_ptr(&uri).cast::<()>() as usize, class);
        uri
    }

    /// `new Uri($uri)`: parses a URI reference; a reference that cannot be
    /// parsed or has an invalid component throws `MalformedUriException`.
    #[expect(
        clippy::new_ret_no_self,
        reason = "a Uri lives in an Arc so that with*() can return it as a PSR handle"
    )]
    pub fn new(uri: &[u8]) -> Result<UriRef, Thrown> {
        Self::subclass(Self::CLASS, uri)
    }

    /// `new $class($uri)` for a subclass `class` of `Uri` that changes no
    /// behavior: its instances keep `class` through the `with*()` methods.
    pub fn subclass(class: &'static str, uri: &[u8]) -> Result<UriRef, Thrown> {
        let mut state = State::default();
        if !uri.is_empty() {
            let Some(parts) = uri_parser::parse(uri) else {
                return Err(exception::malformed_uri(format!(
                    "Unable to parse URI: {}",
                    uri_redactor::redact_uri_string_for_message(uri)
                )));
            };
            state.apply_parts(&parts).map_err(to_malformed)?;
            if state.scheme.is_empty() && !state.host.is_empty() && !uri.starts_with(b"//") {
                trigger_deprecation(b"guzzlehttp/psr7", b"3.6", HOST_PORT_DEPRECATION);
            }
        }
        Ok(Self::make(class, state))
    }

    /// `Uri::fromParts($parts)`: a URI from the components of a
    /// `parse_url()` array.
    pub fn from_parts(parts: &PhpArray) -> Result<UriRef, Thrown> {
        let mut state = State::default();
        state.apply_parts(parts).map_err(to_malformed)?;
        state.validate().map_err(to_malformed)?;
        Ok(Self::make(Self::CLASS, state))
    }

    fn with_state(&self, state: State) -> UriRef {
        if state == self.state
            && let Some(this) = self.this.upgrade()
        {
            return this;
        }
        Self::make(self.class, state)
    }

    fn this(&self) -> UriRef {
        self.this.upgrade().map_or_else(
            || Self::make(self.class, self.state.clone()),
            |this| this as UriRef,
        )
    }

    /// `withUserInfo()`, with the final state check that can throw.
    pub fn try_with_user_info(
        &self,
        user: &[u8],
        password: Option<&[u8]>,
    ) -> Result<UriRef, Thrown> {
        let mut info = filter_user_info_component(user);
        if let Some(password) = password {
            info.push(b':');
            info.extend_from_slice(&filter_user_info_component(password));
        }
        if self.state.user_info == info {
            return Ok(self.this());
        }
        let mut new = self.state.clone();
        new.user_info = info;
        new.validate()?;
        Ok(self.with_state(new))
    }

    /// `$this->getAuthority()`.
    fn authority(&self) -> Vec<u8> {
        self.state.authority()
    }
}

fn to_malformed(e: Thrown) -> Thrown {
    if e.class == exception::MALFORMED_URI_EXCEPTION
        || !exception::instance_of(&e, "InvalidArgumentException")
    {
        e
    } else {
        exception::malformed_uri_from(e)
    }
}

impl State {
    fn authority(&self) -> Vec<u8> {
        let mut authority = Vec::new();
        if !self.user_info.is_empty() {
            authority.extend_from_slice(&self.user_info);
            authority.push(b'@');
        }
        authority.extend_from_slice(&self.host);
        if let Some(port) = self.port {
            authority.push(b':');
            authority.extend_from_slice(port.to_string().as_bytes());
        }
        authority
    }

    fn apply_parts(&mut self, parts: &PhpArray) -> Result<(), Thrown> {
        self.scheme = match string_part(parts, "scheme")? {
            Some(scheme) => filter_scheme(&scheme)?,
            None => Vec::new(),
        };
        self.user_info = string_part(parts, "user")?
            .map_or_else(Vec::new, |user| filter_user_info_component(&user));
        self.host = match string_part(parts, "host")? {
            Some(host) => filter_host(&host)?,
            None => Vec::new(),
        };
        self.port = match part(parts, "port") {
            Some(port) => filter_port_part(port)?,
            None => None,
        };
        self.path = string_part(parts, "path")?.map_or_else(Vec::new, |path| filter_path(&path));
        self.query = string_part(parts, "query")?
            .map_or_else(Vec::new, |query| filter_query_and_fragment(&query));
        self.fragment = string_part(parts, "fragment")?
            .map_or_else(Vec::new, |fragment| filter_query_and_fragment(&fragment));
        if let Some(pass) = string_part(parts, "pass")? {
            self.user_info.push(b':');
            self.user_info
                .extend_from_slice(&filter_user_info_component(&pass));
        }
        self.remove_default_port();
        Ok(())
    }

    fn remove_default_port(&mut self) {
        if self.port.is_some() && self.port == default_port(&self.scheme) {
            self.port = None;
        }
    }

    /// `validateState()`.
    fn validate(&mut self) -> Result<(), Thrown> {
        if self.host.is_empty() && (self.scheme == b"http" || self.scheme == b"https") {
            self.host = HTTP_DEFAULT_HOST.to_vec();
        }
        if self.authority().is_empty() {
            if self.path.starts_with(b"//") {
                return Err(exception::malformed_uri(
                    "The path of a URI without an authority must not start with two slashes \"//\"",
                ));
            }
            if self.scheme.is_empty() && first_segment(&self.path).contains(&b':') {
                return Err(exception::malformed_uri(
                    "A relative URI must not have a path beginning with a segment containing a colon",
                ));
            }
        }
        Ok(())
    }
}

/// `explode('/', $path, 2)[0]`.
fn first_segment(path: &[u8]) -> &[u8] {
    path.split(|&b| b == b'/').next().unwrap_or_default()
}

/// `$parts[$key]` when it is set (`isset()`: present and not null).
fn part<'a>(parts: &'a PhpArray, key: &str) -> Option<&'a Value> {
    parts
        .get(&Key::from(PhpString::from(key)))
        .filter(|v| !matches!(v, Value::Null))
}

/// A string part; any other type is the `TypeError` of the typed
/// parameter it is passed to under `strict_types`.
fn string_part(parts: &PhpArray, key: &str) -> Result<Option<Vec<u8>>, Thrown> {
    match part(parts, key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_bytes().to_vec())),
        Some(other) => Err(exception::new(
            "TypeError",
            format!(
                "Argument #1 must be of type string, {} given",
                other.debug_type()
            ),
        )),
    }
}

fn filter_scheme(scheme: &[u8]) -> Result<Vec<u8>, Thrown> {
    let scheme = utils::ascii_to_lower(scheme);
    if !rfc3986::is_valid_scheme(&scheme) {
        return Err(exception::invalid_argument(format!(
            "Invalid scheme: {}",
            diagnostic_value::escape(&scheme)
        )));
    }
    Ok(scheme)
}

/// Percent-encodes every byte that is not `allowed` and every `%` that
/// does not start a percent-encoded octet (`rawurlencode()` of the
/// matches of upstream's pattern).
fn filter_component(component: &[u8], allowed: impl Fn(u8) -> bool) -> Vec<u8> {
    let mut filtered = Vec::with_capacity(component.len());
    for (i, &b) in component.iter().enumerate() {
        if allowed(b) || (b == b'%' && starts_with_hex_octet(&component[i + 1..])) {
            filtered.push(b);
        } else {
            filtered.extend_from_slice(&url::rawurlencode(&[b]));
        }
    }
    filtered
}

fn filter_user_info_component(component: &[u8]) -> Vec<u8> {
    filter_component(component, |b| is_unreserved(b) || is_sub_delim(b))
}

fn filter_path(path: &[u8]) -> Vec<u8> {
    filter_component(path, |b| {
        is_unreserved(b) || is_sub_delim(b) || matches!(b, b':' | b'@' | b'/')
    })
}

fn filter_query_and_fragment(s: &[u8]) -> Vec<u8> {
    filter_component(s, |b| {
        is_unreserved(b) || is_sub_delim(b) || matches!(b, b':' | b'@' | b'/' | b'?')
    })
}

fn filter_host(host: &[u8]) -> Result<Vec<u8>, Thrown> {
    let host = utils::ascii_to_lower(host);
    let mut filtered = host.clone();
    for i in 0..host.len() {
        if host[i] == b'%' && starts_with_hex_octet(&host[i + 1..]) {
            filtered[i + 1] = host[i + 1].to_ascii_uppercase();
            filtered[i + 2] = host[i + 2].to_ascii_uppercase();
        }
    }
    assert_valid_host(&filtered)?;
    deprecate_non_ascii_host(&filtered);
    if filtered.starts_with(b"[")
        && !filtered.starts_with(b"[v")
        && let Some(canonical) = rfc3986::try_canonicalize_ipv6(&filtered[1..filtered.len() - 1])
    {
        filtered = format!("[{canonical}]").into_bytes();
    }
    Ok(filtered)
}

fn filter_port(port: Option<i64>) -> Result<Option<i64>, Thrown> {
    match port {
        Some(port) if !(0..=0xffff).contains(&port) => Err(exception::invalid_argument(format!(
            "Invalid port: {port}. Must be between 0 and 65535"
        ))),
        port => Ok(port),
    }
}

fn filter_port_part(port: &Value) -> Result<Option<i64>, Thrown> {
    match port {
        Value::Int(port) => filter_port(Some(*port)),
        Value::String(s)
            if !s.as_bytes().is_empty() && s.as_bytes().iter().all(u8::is_ascii_digit) =>
        {
            // A zero port is accepted here; only Rfc9112::parsePort()
            // rejects it for HTTP Host/authority parsing.
            let digits = rfc3986::trim_leading_zeros(s.as_bytes());
            if rfc3986::is_valid_port(s.as_bytes()) {
                return Ok(Some(rfc3986::parse_digits(digits)));
            }
            Err(exception::invalid_argument(format!(
                "Invalid port: {}. Must be between 0 and 65535",
                String::from_utf8_lossy(digits)
            )))
        }
        other => Err(exception::invalid_argument(format!(
            "Invalid port: {}. Must be between 0 and 65535",
            describe_invalid_port(other)
        ))),
    }
}

fn describe_invalid_port(port: &Value) -> String {
    match port {
        Value::String(s) => diagnostic_value::escape(s.as_bytes()),
        Value::Int(i) => i.to_string(),
        Value::Bool(b) => if *b { "true" } else { "false" }.to_owned(),
        Value::Null => "null".to_owned(),
        Value::Float(f) if f.is_nan() => "NAN".to_owned(),
        Value::Float(f) if f.is_infinite() => if *f > 0.0 { "INF" } else { "-INF" }.to_owned(),
        Value::Float(f) => numeric::format_g(*f, Some(14), true),
        other => other.debug_type(),
    }
}

/// `Uri::assertValidHost($host)`.
pub fn assert_valid_host(host: &[u8]) -> Result<(), Thrown> {
    if rfc3986::is_valid_host(host) {
        Ok(())
    } else {
        Err(exception::invalid_argument(format!(
            "Invalid host: {}",
            diagnostic_value::escape(host)
        )))
    }
}

/// `Uri::deprecateNonAsciiHost($host)`.
pub fn deprecate_non_ascii_host(host: &[u8]) {
    if idna::has_non_ascii_data(host) {
        trigger_deprecation(
            b"guzzlehttp/psr7",
            b"3.6",
            b"Passing a URI host with non-ASCII data, raw or percent-encoded, is deprecated; guzzlehttp/psr7 4.0 requires URI hosts to be ASCII. Convert internationalized hosts with GuzzleHttp\\Psr7\\Idna::toAscii() or GuzzleHttp\\Psr7\\Idna::uriFor() first.",
        );
    }
}

/// `Uri::composeComponents($scheme, $authority, $path, $query,
/// $fragment)`: the string form of URI components.
pub fn compose_components(
    scheme: Option<&[u8]>,
    authority: Option<&[u8]>,
    path: &[u8],
    query: Option<&[u8]>,
    fragment: Option<&[u8]>,
) -> PhpString {
    let set = |s: Option<&[u8]>| s.is_some_and(|s| !s.is_empty());
    let mut uri = Vec::new();
    if let Some(scheme) = scheme.filter(|s| !s.is_empty()) {
        uri.extend_from_slice(scheme);
        uri.push(b':');
    }
    if set(authority) || (scheme == Some(b"file") && path.starts_with(b"/")) {
        uri.extend_from_slice(b"//");
        uri.extend_from_slice(authority.unwrap_or_default());
    }
    if set(authority) && !path.is_empty() && !path.starts_with(b"/") {
        uri.push(b'/');
    }
    uri.extend_from_slice(path);
    if let Some(query) = query.filter(|s| !s.is_empty()) {
        uri.push(b'?');
        uri.extend_from_slice(query);
    }
    if let Some(fragment) = fragment.filter(|s| !s.is_empty()) {
        uri.push(b'#');
        uri.extend_from_slice(fragment);
    }
    PhpString::from(uri)
}

/// `Uri::isDefaultPort($uri)`: no port, or the scheme's default port.
pub fn is_default_port(uri: &dyn UriInterface) -> bool {
    uri.get_port()
        .is_none_or(|port| default_port(uri.get_scheme().as_bytes()) == Some(port))
}

/// `Uri::isAbsolute($uri)`: the URI has a scheme.
pub fn is_absolute(uri: &dyn UriInterface) -> bool {
    !uri.get_scheme().as_bytes().is_empty()
}

/// `Uri::isNetworkPathReference($uri)`: `//host...` without a scheme.
pub fn is_network_path_reference(uri: &dyn UriInterface) -> bool {
    uri.get_scheme().as_bytes().is_empty() && !uri.get_authority().as_bytes().is_empty()
}

/// `Uri::isAbsolutePathReference($uri)`: a path that starts with a
/// slash, without a scheme or authority.
pub fn is_absolute_path_reference(uri: &dyn UriInterface) -> bool {
    uri.get_scheme().as_bytes().is_empty()
        && uri.get_authority().as_bytes().is_empty()
        && uri.get_path().as_bytes().starts_with(b"/")
}

/// `Uri::isRelativePathReference($uri)`: a path that does not start with
/// a slash, without a scheme or authority.
pub fn is_relative_path_reference(uri: &dyn UriInterface) -> bool {
    uri.get_scheme().as_bytes().is_empty()
        && uri.get_authority().as_bytes().is_empty()
        && !uri.get_path().as_bytes().starts_with(b"/")
}

/// `Uri::isSameDocumentReference($uri, $base)`.
pub fn is_same_document_reference(uri: &PsrUri, base: Option<&PsrUri>) -> Result<bool, Thrown> {
    if let Some(base) = base {
        let uri = uri_resolver::resolve(base, uri)?;
        return Ok(uri.get_scheme().as_bytes() == base.get_scheme().as_bytes()
            && uri.get_authority().as_bytes() == base.get_authority().as_bytes()
            && raw_path(&uri) == raw_path(base)
            && uri.get_query().as_bytes() == base.get_query().as_bytes());
    }
    Ok(uri.get_scheme().as_bytes().is_empty()
        && uri.get_authority().as_bytes().is_empty()
        && uri.get_path().as_bytes().is_empty()
        && uri.get_query().as_bytes().is_empty())
}

/// `Uri::rawPath($uri)`: the path as it appears in the URI's string form
/// (`getPath()` collapses leading slashes).
pub fn raw_path(uri: &PsrUri) -> Vec<u8> {
    let string = uri.to_php_string();
    let s = string.as_bytes();
    let mut rest = s;
    if !uri.get_scheme().as_bytes().is_empty() {
        // `(?:[^:/?#]+:)?`
        let scheme = s
            .iter()
            .take_while(|b| !matches!(b, b':' | b'/' | b'?' | b'#'))
            .count();
        if scheme > 0 && s.get(scheme) == Some(&b':') {
            rest = &s[scheme + 1..];
        }
    }
    // `(?://[^/?#]*)?`
    if let Some(after) = rest.strip_prefix(b"//") {
        let authority = after
            .iter()
            .take_while(|b| !matches!(b, b'/' | b'?' | b'#'))
            .count();
        rest = &after[authority..];
    }
    let path = rest
        .iter()
        .take_while(|b| !matches!(b, b'?' | b'#'))
        .count();
    rest[..path].to_vec()
}

/// `Uri::withoutQueryValue($uri, $key)`: the URI without the query
/// values of `key`.
pub fn without_query_value(uri: &PsrUri, key: &[u8]) -> Result<PsrUri, Thrown> {
    let result = get_filtered_query_string(uri, &[key]);
    uri.with_query(&result.join(&b'&'))
}

/// `Uri::withQueryValue($uri, $key, $value)`: the URI with the query
/// value `key` (in place of any other) set to `value`.
pub fn with_query_value(uri: &PsrUri, key: &[u8], value: Option<&[u8]>) -> Result<PsrUri, Thrown> {
    let mut result = get_filtered_query_string(uri, &[key]);
    result.push(generate_query_string(key, value));
    uri.with_query(&result.join(&b'&'))
}

/// `Uri::withQueryValues($uri, $keyValueArray)`: [`with_query_value`]
/// for each pair; a value must be a string or null.
pub fn with_query_values(uri: &PsrUri, key_value_array: &PhpArray) -> Result<PsrUri, Thrown> {
    let keys: Vec<Vec<u8>> = key_value_array
        .iter()
        .map(|(key, _)| key_bytes(key))
        .collect();
    let key_refs: Vec<&[u8]> = keys.iter().map(Vec::as_slice).collect();
    let mut result = get_filtered_query_string(uri, &key_refs);
    for (key, value) in key_value_array.iter() {
        let value = match value {
            Value::Null => None,
            Value::String(s) => Some(s.as_bytes()),
            other => {
                return Err(exception::invalid_argument(format!(
                    "Query string values must be a string or null, {} given.",
                    other.debug_type()
                )));
            }
        };
        result.push(generate_query_string(&key_bytes(key), value));
    }
    uri.with_query(&result.join(&b'&'))
}

fn key_bytes(key: &Key) -> Vec<u8> {
    match Value::from(key.clone()) {
        Value::String(s) => s.as_bytes().to_vec(),
        Value::Int(i) => i.to_string().into_bytes(),
        _ => Vec::new(),
    }
}

fn get_filtered_query_string(uri: &PsrUri, keys: &[&[u8]]) -> Vec<Vec<u8>> {
    let current = uri.get_query();
    if current.as_bytes().is_empty() {
        return Vec::new();
    }
    let decoded_keys: Vec<Vec<u8>> = keys.iter().map(|k| url::rawurldecode(k)).collect();
    current
        .as_bytes()
        .split(|&b| b == b'&')
        .filter(|part| {
            let name = part.split(|&b| b == b'=').next().unwrap_or_default();
            !decoded_keys.contains(&url::rawurldecode(name))
        })
        .map(<[u8]>::to_vec)
        .collect()
}

/// `strtr($s, ['=' => '%3D', '&' => '%26', '+' => '%2B'])`.
fn encode_query_separators(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for &b in s {
        match b {
            b'=' => out.extend_from_slice(b"%3D"),
            b'&' => out.extend_from_slice(b"%26"),
            b'+' => out.extend_from_slice(b"%2B"),
            _ => out.push(b),
        }
    }
    out
}

fn generate_query_string(key: &[u8], value: Option<&[u8]>) -> Vec<u8> {
    // Query string separators ("=", "&") and literal plus signs ("+")
    // within the key or value are encoded; withQuery() encodes the rest.
    let mut query = encode_query_separators(key);
    if let Some(value) = value {
        query.push(b'=');
        query.extend_from_slice(&encode_query_separators(value));
    }
    query
}

impl UriInterface for Uri {
    fn get_scheme(&self) -> PhpString {
        PhpString::from(self.state.scheme.as_slice())
    }

    fn get_authority(&self) -> PhpString {
        PhpString::from(self.authority())
    }

    fn get_user_info(&self) -> PhpString {
        PhpString::from(self.state.user_info.as_slice())
    }

    fn get_host(&self) -> PhpString {
        PhpString::from(self.state.host.as_slice())
    }

    fn get_port(&self) -> Option<i64> {
        self.state.port
    }

    fn get_path(&self) -> PhpString {
        if self.state.path.starts_with(b"//") {
            let trimmed = self.state.path.iter().take_while(|&&b| b == b'/').count();
            let mut path = b"/".to_vec();
            path.extend_from_slice(&self.state.path[trimmed..]);
            return PhpString::from(path);
        }
        PhpString::from(self.state.path.as_slice())
    }

    fn get_query(&self) -> PhpString {
        PhpString::from(self.state.query.as_slice())
    }

    fn get_fragment(&self) -> PhpString {
        PhpString::from(self.state.fragment.as_slice())
    }

    fn with_scheme(&self, scheme: &[u8]) -> Result<UriRef, Thrown> {
        let scheme = filter_scheme(scheme)?;
        if self.state.scheme == scheme {
            return Ok(self.this());
        }
        let mut new = self.state.clone();
        new.scheme = scheme;
        new.remove_default_port();
        new.validate()?;
        Ok(self.with_state(new))
    }

    fn with_user_info(&self, user: &[u8], password: Option<&[u8]>) -> UriRef {
        // Adding user info cannot make the state invalid; removing it can
        // (a path starting with "//" then lacks an authority), and PHP
        // throws there: this keeps the URI as it is instead.
        self.try_with_user_info(user, password)
            .unwrap_or_else(|_| self.this())
    }

    fn with_host(&self, host: &[u8]) -> Result<UriRef, Thrown> {
        let host = filter_host(host)?;
        if self.state.host == host {
            return Ok(self.this());
        }
        let mut new = self.state.clone();
        new.host = host;
        new.validate()?;
        Ok(self.with_state(new))
    }

    fn with_port(&self, port: Option<i64>) -> Result<UriRef, Thrown> {
        let port = filter_port(port)?;
        if self.state.port == port {
            return Ok(self.this());
        }
        let mut new = self.state.clone();
        new.port = port;
        new.remove_default_port();
        new.validate()?;
        Ok(self.with_state(new))
    }

    fn with_path(&self, path: &[u8]) -> Result<UriRef, Thrown> {
        let path = filter_path(path);
        if self.state.path == path {
            return Ok(self.this());
        }
        let mut new = self.state.clone();
        new.path = path;
        new.validate()?;
        Ok(self.with_state(new))
    }

    fn with_query(&self, query: &[u8]) -> Result<UriRef, Thrown> {
        let query = filter_query_and_fragment(query);
        if self.state.query == query {
            return Ok(self.this());
        }
        let mut new = self.state.clone();
        new.query = query;
        Ok(self.with_state(new))
    }

    fn with_fragment(&self, fragment: &[u8]) -> UriRef {
        let fragment = filter_query_and_fragment(fragment);
        if self.state.fragment == fragment {
            return self.this();
        }
        let mut new = self.state.clone();
        new.fragment = fragment;
        self.with_state(new)
    }

    fn to_php_string(&self) -> PhpString {
        compose_components(
            Some(&self.state.scheme),
            Some(&self.authority()),
            &self.state.path,
            Some(&self.state.query),
            Some(&self.state.fragment),
        )
    }
}

/// `$uri->jsonSerialize()` when `$uri instanceof \JsonSerializable`:
/// the string form of a [`Uri`]; `None` for other implementations, which
/// `json_encode()` turns into `{}`.
pub fn json_serialize(uri: &PsrUri) -> Option<PhpString> {
    is_guzzle_uri(uri).then(|| uri.to_php_string())
}
