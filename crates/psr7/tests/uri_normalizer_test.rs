//! Port of tests/UriNormalizerTest.php.
//!
//! The PHPUnit mocks of `UriInterface` are [`MockUri`]: configured getters,
//! and `expects(once())`/`expects(never())` on the withers.
//!
//! Upstream: guzzlehttp/psr7 tests/UriNormalizerTest.php

use std::sync::{Arc, Mutex, Weak};

use php2rs_compatibility_tools::value::{PhpString, Thrown};
use php2rs_guzzle_psr7::uri_normalizer::{
    self, CANONICALIZE_IPV6_HOST, CAPITALIZE_PERCENT_ENCODING, CONVERT_EMPTY_PATH,
    DECODE_UNRESERVED_CHARACTERS, PRESERVING_NORMALIZATIONS, REMOVE_DEFAULT_HOST,
    REMOVE_DEFAULT_PORT, REMOVE_DOT_SEGMENTS, REMOVE_DUPLICATE_SLASHES, SORT_QUERY_PARAMETERS,
};
use php2rs_guzzle_psr7::{Uri, exception, utils};
use psr_http_message::{Uri as PsrUri, UriInterface};

use crate::support::{assert_thrown, provider};

const CLASS: &str = "UriNormalizerTest";

fn new_uri(uri: &str) -> PsrUri {
    Uri::new(uri.as_bytes()).unwrap()
}

fn s(uri: &PsrUri) -> String {
    String::from_utf8_lossy(uri.to_php_string().as_bytes()).into_owned()
}

fn host(uri: &PsrUri) -> String {
    String::from_utf8_lossy(uri.get_host().as_bytes()).into_owned()
}

fn normalize(uri: &PsrUri, flags: i64) -> PsrUri {
    uri_normalizer::normalize(uri, flags).unwrap()
}

/// `assertSame($a, $b)` on objects: the same instance.
fn same(a: &PsrUri, b: &PsrUri) -> bool {
    Arc::as_ptr(a).cast::<()>() == Arc::as_ptr(b).cast::<()>()
}

/// The arguments a wither expectation is `->with()`.
#[derive(Debug, Clone, PartialEq)]
enum Arg {
    Str(&'static str),
    UserInfo(&'static str, Option<&'static str>),
    Port(Option<i64>),
}

/// What a wither expectation does.
enum Returns {
    Uri(PsrUri),
    SelfRef,
    Throw(Thrown),
}

/// `->expects(once())->method($method)->with($arg)->will...()`, or
/// `->expects(never())->method($method)` without `returns`.
struct Expectation {
    method: &'static str,
    arg: Option<Arg>,
    returns: Option<Returns>,
}

/// `$this->createMock(UriInterface::class)`: the configured getters
/// return their values, the others `''` (`null` for `getPort()`); a
/// wither without an expectation returns a new mock.
#[derive(Default)]
struct MockUri {
    scheme: &'static str,
    user_info: &'static str,
    host: &'static str,
    port: Option<i64>,
    path: &'static str,
    query: &'static str,
    fragment: &'static str,
    expectations: Vec<Expectation>,
    calls: Mutex<Vec<&'static str>>,
    this: Weak<Self>,
}

impl MockUri {
    fn build(self) -> Arc<Self> {
        Arc::new_cyclic(|this| Self {
            this: this.clone(),
            ..self
        })
    }

    fn once(mut self, method: &'static str, arg: Arg, returns: Returns) -> Self {
        self.expectations.push(Expectation {
            method,
            arg: Some(arg),
            returns: Some(returns),
        });
        self
    }

    fn never(mut self, method: &'static str) -> Self {
        self.expectations.push(Expectation {
            method,
            arg: None,
            returns: None,
        });
        self
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "every caller builds the argument for this call"
    )]
    fn call(&self, method: &'static str, arg: Arg) -> Result<PsrUri, Thrown> {
        self.calls.lock().unwrap().push(method);
        let Some(expectation) = self.expectations.iter().find(|e| e.method == method) else {
            return Ok(Arc::new(Self::default()));
        };
        let Some(returns) = &expectation.returns else {
            panic!("{method}() was not expected to be called");
        };
        assert_eq!(expectation.arg.as_ref(), Some(&arg), "{method}() arguments");
        match returns {
            Returns::Uri(uri) => Ok(Arc::clone(uri)),
            Returns::SelfRef => Ok(self.this.upgrade().unwrap()),
            Returns::Throw(e) => Err(e.clone()),
        }
    }

    fn call_infallible(&self, method: &'static str, arg: Arg) -> PsrUri {
        self.call(method, arg).unwrap()
    }

    /// The `once()` expectations were met.
    fn verify(&self) {
        let calls = self.calls.lock().unwrap().clone();
        for expectation in &self.expectations {
            let count = calls.iter().filter(|m| **m == expectation.method).count();
            let expected = usize::from(expectation.returns.is_some());
            assert_eq!(expected, count, "{}() call count", expectation.method);
        }
    }
}

impl UriInterface for MockUri {
    fn get_scheme(&self) -> PhpString {
        PhpString::from(self.scheme)
    }
    fn get_authority(&self) -> PhpString {
        PhpString::default()
    }
    fn get_user_info(&self) -> PhpString {
        PhpString::from(self.user_info)
    }
    fn get_host(&self) -> PhpString {
        PhpString::from(self.host)
    }
    fn get_port(&self) -> Option<i64> {
        self.port
    }
    fn get_path(&self) -> PhpString {
        PhpString::from(self.path)
    }
    fn get_query(&self) -> PhpString {
        PhpString::from(self.query)
    }
    fn get_fragment(&self) -> PhpString {
        PhpString::from(self.fragment)
    }
    fn with_scheme(&self, scheme: &[u8]) -> Result<PsrUri, Thrown> {
        self.call("withScheme", Arg::Str(leak(scheme)))
    }
    fn with_user_info(&self, user: &[u8], password: Option<&[u8]>) -> Result<PsrUri, Thrown> {
        self.call(
            "withUserInfo",
            Arg::UserInfo(leak(user), password.map(leak)),
        )
    }
    fn with_host(&self, host: &[u8]) -> Result<PsrUri, Thrown> {
        self.call("withHost", Arg::Str(leak(host)))
    }
    fn with_port(&self, port: Option<i64>) -> Result<PsrUri, Thrown> {
        self.call("withPort", Arg::Port(port))
    }
    fn with_path(&self, path: &[u8]) -> Result<PsrUri, Thrown> {
        self.call("withPath", Arg::Str(leak(path)))
    }
    fn with_query(&self, query: &[u8]) -> Result<PsrUri, Thrown> {
        self.call("withQuery", Arg::Str(leak(query)))
    }
    fn with_fragment(&self, fragment: &[u8]) -> PsrUri {
        self.call_infallible("withFragment", Arg::Str(leak(fragment)))
    }
    fn to_php_string(&self) -> PhpString {
        PhpString::default()
    }
}

/// A wither argument as a `'static` string, for comparing it with the
/// expectation.
fn leak(bytes: &[u8]) -> &'static str {
    String::from_utf8_lossy(bytes).into_owned().leak()
}

/// `UriNormalizerForeignUri`: a URI test double whose `withUserInfo()`
/// removes the userinfo when the user is empty and whose `withHost()`
/// lowercases its whole argument, mirroring behavior found in other PSR-7
/// implementations.
#[derive(Clone)]
struct ForeignUri {
    user_info: Vec<u8>,
    host: Vec<u8>,
    this: Weak<Self>,
}

impl ForeignUri {
    fn new(user_info: &str, host: &str) -> Arc<Self> {
        Self::with(user_info.as_bytes().to_vec(), host.as_bytes().to_vec())
    }

    fn with(user_info: Vec<u8>, host: Vec<u8>) -> Arc<Self> {
        Arc::new_cyclic(|this| Self {
            user_info,
            host,
            this: this.clone(),
        })
    }

    fn this(&self) -> PsrUri {
        self.this.upgrade().unwrap()
    }
}

impl UriInterface for ForeignUri {
    fn get_scheme(&self) -> PhpString {
        PhpString::from("http")
    }
    fn get_authority(&self) -> PhpString {
        let mut authority = self.user_info.clone();
        if !authority.is_empty() {
            authority.push(b'@');
        }
        authority.extend_from_slice(&self.host);
        PhpString::from(authority)
    }
    fn get_user_info(&self) -> PhpString {
        PhpString::from(self.user_info.clone())
    }
    fn get_host(&self) -> PhpString {
        PhpString::from(self.host.clone())
    }
    fn get_port(&self) -> Option<i64> {
        None
    }
    fn get_path(&self) -> PhpString {
        PhpString::from("/")
    }
    fn get_query(&self) -> PhpString {
        PhpString::default()
    }
    fn get_fragment(&self) -> PhpString {
        PhpString::default()
    }
    fn with_scheme(&self, _: &[u8]) -> Result<PsrUri, Thrown> {
        Ok(self.this())
    }
    fn with_user_info(&self, user: &[u8], password: Option<&[u8]>) -> Result<PsrUri, Thrown> {
        let mut user_info = user.to_vec();
        if !user.is_empty()
            && let Some(password) = password
        {
            user_info.push(b':');
            user_info.extend_from_slice(password);
        }
        Ok(Self::with(user_info, self.host.clone()))
    }
    fn with_host(&self, host: &[u8]) -> Result<PsrUri, Thrown> {
        Ok(Self::with(
            self.user_info.clone(),
            utils::ascii_to_lower(host),
        ))
    }
    fn with_port(&self, _: Option<i64>) -> Result<PsrUri, Thrown> {
        Ok(self.this())
    }
    fn with_path(&self, _: &[u8]) -> Result<PsrUri, Thrown> {
        Ok(self.this())
    }
    fn with_query(&self, _: &[u8]) -> Result<PsrUri, Thrown> {
        Ok(self.this())
    }
    fn with_fragment(&self, _: &[u8]) -> PsrUri {
        self.this()
    }
    fn to_php_string(&self) -> PhpString {
        let mut s = b"http://".to_vec();
        s.extend_from_slice(self.get_authority().as_bytes());
        s.extend_from_slice(self.get_path().as_bytes());
        PhpString::from(s)
    }
}

#[test]
fn test_capitalize_percent_encoding() {
    let actual_encoding = "a%c2%7A%5eb%25%fa%fA%Fa";
    let expect_encoding = "a%C2%7A%5Eb%25%FA%FA%FA";
    let uri = new_uri("")
        .with_path(format!("/{actual_encoding}").as_bytes())
        .unwrap()
        .with_query(actual_encoding.as_bytes())
        .unwrap()
        .with_fragment(actual_encoding.as_bytes());
    assert_eq!(
        format!("/{actual_encoding}?{actual_encoding}#{actual_encoding}"),
        s(&uri),
        "Not normalized automatically beforehand"
    );
    let normalized_uri = normalize(&uri, CAPITALIZE_PERCENT_ENCODING);
    assert_eq!(
        format!("/{expect_encoding}?{expect_encoding}#{expect_encoding}"),
        s(&normalized_uri)
    );
}

#[test]
fn test_capitalize_percent_encoding_in_user_info() {
    let uri = new_uri("http://us%2fer:pa%3ass@example.com/");
    assert_eq!(b"us%2fer:pa%3ass", uri.get_user_info().as_bytes());
    let normalized_uri = normalize(&uri, CAPITALIZE_PERCENT_ENCODING);
    assert_eq!("http://us%2Fer:pa%3Ass@example.com/", s(&normalized_uri));
}

#[test]
fn test_capitalize_percent_encoding_in_foreign_host() {
    let mock = MockUri {
        host: "ex%c3%a9.example",
        ..MockUri::default()
    }
    .once(
        "withHost",
        Arg::Str("ex%C3%A9.example"),
        Returns::Uri(new_uri("http://ex%C3%A9.example")),
    )
    .build();
    let uri: PsrUri = mock.clone();
    let normalized_uri = normalize(&uri, CAPITALIZE_PERCENT_ENCODING);
    assert_eq!("http://ex%C3%A9.example", s(&normalized_uri));
    mock.verify();
}

#[test]
fn test_capitalize_percent_encoding_skips_unchanged_foreign_host() {
    let mock = MockUri {
        host: "ex%C3%A9.example",
        ..MockUri::default()
    }
    .never("withHost")
    .build();
    let uri: PsrUri = mock.clone();
    normalize(&uri, CAPITALIZE_PERCENT_ENCODING);
    mock.verify();
}

#[test]
fn test_capitalize_percent_encoding_preserves_lowercasing_foreign_host() {
    let uri: PsrUri = ForeignUri::new("", "ex%c3%a9.example");
    let normalized_uri = normalize(&uri, CAPITALIZE_PERCENT_ENCODING);
    assert_eq!("ex%c3%a9.example", host(&normalized_uri));
    assert!(
        same(&uri, &normalized_uri),
        "The original representation is returned untouched"
    );
}

#[test]
fn test_decode_unreserved_characters() {
    for case in provider(CLASS, "getUnreservedCharacters") {
        let char = String::from_utf8(case.bytes(0)).unwrap();
        let percent_encoded = format!("%{:02x}", char.as_bytes()[0]);
        let encoded_chars = format!("{percent_encoded}%2F%5B{}", percent_encoded.to_uppercase());
        let uri = new_uri("")
            .with_path(format!("/{encoded_chars}").as_bytes())
            .unwrap()
            .with_query(encoded_chars.as_bytes())
            .unwrap()
            .with_fragment(encoded_chars.as_bytes());
        assert_eq!(
            format!("/{encoded_chars}?{encoded_chars}#{encoded_chars}"),
            s(&uri),
            "Not normalized automatically beforehand"
        );
        let normalized_uri = normalize(&uri, DECODE_UNRESERVED_CHARACTERS);
        assert_eq!(
            format!("/{char}%2F%5B{char}?{char}%2F%5B{char}#{char}%2F%5B{char}"),
            s(&normalized_uri),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_decode_unreserved_characters_in_user_info() {
    let uri = new_uri("http://%75ser:pa%73s@example.com/");
    assert_eq!(b"%75ser:pa%73s", uri.get_user_info().as_bytes());
    let normalized_uri = normalize(&uri, DECODE_UNRESERVED_CHARACTERS);
    assert_eq!("http://user:pass@example.com/", s(&normalized_uri));
}

#[test]
fn test_decode_unreserved_characters_in_host() {
    let uri = new_uri("http://ex%41mple%2Ecom/");
    assert_eq!("ex%41mple%2Ecom", host(&uri));
    let normalized_uri = normalize(&uri, DECODE_UNRESERVED_CHARACTERS);
    assert_eq!("http://example.com/", s(&normalized_uri));
}

#[test]
fn test_decode_unreserved_characters_keeps_reserved_octets_in_user_info() {
    let uri = new_uri("http://user:pa%3Ass@example.com/");
    let normalized_uri = normalize(&uri, DECODE_UNRESERVED_CHARACTERS);
    assert_eq!("http://user:pa%3Ass@example.com/", s(&normalized_uri));
}

#[test]
fn test_decode_unreserved_characters_in_foreign_user_info() {
    let mock = MockUri {
        user_info: "us%65r:p%61ss",
        ..MockUri::default()
    }
    .once(
        "withUserInfo",
        Arg::UserInfo("user", Some("pass")),
        Returns::Uri(new_uri("http://user:pass@example.com")),
    )
    .build();
    let uri: PsrUri = mock.clone();
    let normalized_uri = normalize(&uri, DECODE_UNRESERVED_CHARACTERS);
    assert_eq!("http://user:pass@example.com", s(&normalized_uri));
    mock.verify();
}

#[test]
fn test_decode_unreserved_characters_lowercases_decoded_foreign_host_octets() {
    let mock = MockUri {
        host: "ex%41mple%2ecom",
        ..MockUri::default()
    }
    .once(
        "withHost",
        Arg::Str("example.com"),
        Returns::Uri(new_uri("http://example.com")),
    )
    .build();
    let uri: PsrUri = mock.clone();
    let normalized_uri = normalize(&uri, DECODE_UNRESERVED_CHARACTERS);
    assert_eq!("http://example.com", s(&normalized_uri));
    mock.verify();
}

#[test]
fn test_decode_unreserved_characters_normalizes_lowercasing_foreign_host() {
    let uri: PsrUri = ForeignUri::new("", "example%2Ecom");
    let normalized_uri = normalize(&uri, DECODE_UNRESERVED_CHARACTERS);
    assert_eq!("example.com", host(&normalized_uri));
}

#[test]
fn test_decode_unreserved_characters_preserves_foreign_user_info_with_empty_user() {
    let uri: PsrUri = ForeignUri::new(":p%61ss", "example.com");
    let normalized_uri = normalize(&uri, DECODE_UNRESERVED_CHARACTERS);
    assert_eq!(b":p%61ss", normalized_uri.get_user_info().as_bytes());
}

#[test]
fn test_decode_unreserved_characters_leaves_malformed_foreign_host_untouched() {
    let uri: PsrUri = ForeignUri::new("", "example%6%31com");
    let normalized_uri = normalize(&uri, DECODE_UNRESERVED_CHARACTERS);
    let twice_normalized_uri = normalize(&normalized_uri, DECODE_UNRESERVED_CHARACTERS);
    assert_eq!("example%6%31com", host(&normalized_uri));
    assert_eq!("example%6%31com", host(&twice_normalized_uri));
}

#[test]
fn test_decode_unreserved_characters_does_not_call_setters_for_malformed_components() {
    let mock = MockUri {
        user_info: "user:%6%31",
        host: "example%6%31com",
        ..MockUri::default()
    }
    .never("withUserInfo")
    .never("withHost")
    .build();
    let uri: PsrUri = mock.clone();
    normalize(&uri, DECODE_UNRESERVED_CHARACTERS);
    mock.verify();
}

#[test]
fn test_malformed_foreign_user_info_does_not_block_host_normalization() {
    let uri: PsrUri = ForeignUri::new("user:%6%31", "example%2Ecom");
    let normalized_uri = normalize(&uri, DECODE_UNRESERVED_CHARACTERS);
    assert_eq!(b"user:%6%31", normalized_uri.get_user_info().as_bytes());
    assert_eq!("example.com", host(&normalized_uri));
}

#[test]
fn test_normalize_preserves_user_info_with_empty_user() {
    let uri = new_uri("http://:p%61ss@h/");
    assert_eq!(b":p%61ss", uri.get_user_info().as_bytes());
    let normalized_uri = normalize(&uri, PRESERVING_NORMALIZATIONS);
    assert_eq!("http://:p%61ss@h/", s(&normalized_uri));
}

#[test]
fn test_decode_unreserved_characters_skips_foreign_ip_literal_hosts() {
    let mock = MockUri {
        host: "[fe80::1%25%65th0]",
        ..MockUri::default()
    }
    .never("withHost")
    .build();
    let uri: PsrUri = mock.clone();
    normalize(&uri, DECODE_UNRESERVED_CHARACTERS);
    mock.verify();
}

#[test]
fn test_percent_encoding_normalizations_are_idempotent() {
    let uri = new_uri("http://us%65r:pa%3a%73s@ex%61mple.com/p%61th");
    let normalized_uri = normalize(&uri, PRESERVING_NORMALIZATIONS);
    assert_eq!("http://user:pa%3Ass@example.com/path", s(&normalized_uri));
    assert_eq!(
        "http://user:pa%3Ass@example.com/path",
        s(&normalize(&normalized_uri, PRESERVING_NORMALIZATIONS))
    );
}

#[test]
fn test_convert_empty_path() {
    for case in provider(CLASS, "getEmptyPathTestCases") {
        let normalized_uri = normalize(&Uri::new(&case.bytes(0)).unwrap(), CONVERT_EMPTY_PATH);
        assert_eq!(
            case.bytes(1),
            normalized_uri.to_php_string().as_bytes(),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_remove_default_host() {
    let uri = new_uri("file://localhost/myfile");
    assert_eq!("file:///myfile", s(&normalize(&uri, REMOVE_DEFAULT_HOST)));
}

#[test]
fn test_remove_default_host_with_empty_path() {
    let uri = new_uri("file://localhost");
    assert_eq!("file:", s(&normalize(&uri, REMOVE_DEFAULT_HOST)));
}

#[test]
fn test_remove_default_host_guards_stranded_path_of_file_uri() {
    let uri = new_uri("file://localhost//x");
    let normalized_uri = normalize(&uri, REMOVE_DEFAULT_HOST);
    // the path cannot begin with "//" once the authority is gone
    assert_eq!("file:///.//x", s(&normalized_uri));
    // the "/." prefix is stable under repeated normalization
    assert_eq!(
        "file:///.//x",
        s(&normalize(&normalized_uri, REMOVE_DEFAULT_HOST))
    );
    assert_eq!(
        "file:///.//x",
        s(&normalize(&uri, PRESERVING_NORMALIZATIONS))
    );
}

#[test]
fn test_remove_default_host_keeps_authority_with_user_info_or_port() {
    let user_info_uri = new_uri("file://user@localhost//x");
    let port_uri = new_uri("file://localhost:21//x");
    assert_eq!(
        "file://user@//x",
        s(&normalize(&user_info_uri, REMOVE_DEFAULT_HOST))
    );
    assert_eq!(
        "file://:21//x",
        s(&normalize(&port_uri, REMOVE_DEFAULT_HOST))
    );
}

#[test]
fn test_remove_default_port() {
    let mock = MockUri {
        scheme: "http",
        port: Some(80),
        ..MockUri::default()
    }
    .once(
        "withPort",
        Arg::Port(None),
        Returns::Uri(new_uri("http://example.org")),
    )
    .build();
    let uri: PsrUri = mock.clone();
    let normalized_uri = normalize(&uri, REMOVE_DEFAULT_PORT);
    assert_eq!(None, normalized_uri.get_port());
    mock.verify();
}

#[test]
fn test_remove_dot_segments() {
    let uri = new_uri("http://example.org/../a/b/../c/./d.html");
    assert_eq!(
        "http://example.org/a/c/d.html",
        s(&normalize(&uri, REMOVE_DOT_SEGMENTS))
    );
}

#[test]
fn test_remove_dot_segments_of_absolute_path_reference() {
    let uri = new_uri("/../a/b/../c/./d.html");
    assert_eq!("/a/c/d.html", s(&normalize(&uri, REMOVE_DOT_SEGMENTS)));
}

#[test]
fn test_remove_dot_segments_of_relative_path_reference() {
    let uri = new_uri("../c/./d.html");
    assert_eq!("../c/./d.html", s(&normalize(&uri, REMOVE_DOT_SEGMENTS)));
}

#[test]
fn test_remove_duplicate_slashes() {
    let uri = new_uri("http://example.org//foo///bar/bam.html");
    assert_eq!(
        "http://example.org/foo/bar/bam.html",
        s(&normalize(&uri, REMOVE_DUPLICATE_SLASHES))
    );
}

#[test]
fn test_remove_dot_segments_retains_duplicate_slashes() {
    let uri = new_uri("http://example.org//a/b/../c/./d.html");
    assert_eq!(
        "http://example.org//a/c/d.html",
        s(&normalize(&uri, REMOVE_DOT_SEGMENTS))
    );
}

#[test]
fn test_remove_dot_segments_above_root_retains_duplicate_slashes() {
    let uri = new_uri("http://example.org/..//a/../..//b.html");
    assert_eq!(
        "http://example.org//b.html",
        s(&normalize(&uri, REMOVE_DOT_SEGMENTS))
    );
}

#[test]
fn test_remove_dot_segments_guards_path_of_authority_less_uri() {
    let uri = new_uri("urn:/..//x");
    let normalized_uri = normalize(&uri, REMOVE_DOT_SEGMENTS);
    assert_eq!("urn:/.//x", s(&normalized_uri));
    // the "/." prefix is stable under repeated normalization
    assert_eq!(
        "urn:/.//x",
        s(&normalize(&normalized_uri, REMOVE_DOT_SEGMENTS))
    );
}

#[test]
fn test_remove_dot_segments_does_not_guard_path_of_hostless_http_uri() {
    let uri = new_uri("http:/a/..//b");
    let normalized_uri = normalize(&uri, REMOVE_DOT_SEGMENTS);
    assert_eq!("http://localhost//b", s(&normalized_uri));
    // the default host makes the path unambiguous, keeping normalization idempotent
    assert_eq!(
        "http://localhost//b",
        s(&normalize(&normalized_uri, REMOVE_DOT_SEGMENTS))
    );
}

#[test]
fn test_remove_dot_segments_and_duplicate_slashes_on_authority_less_uri() {
    let uri = new_uri("urn:/..//x");
    let normalized_uri = normalize(&uri, REMOVE_DOT_SEGMENTS | REMOVE_DUPLICATE_SLASHES);
    assert_eq!("urn:/x", s(&normalized_uri));
}

#[test]
fn test_preserving_normalizations_retain_duplicate_slashes() {
    let uri = new_uri("http://example.org//a%c2%b1b/./p%61th");
    assert_eq!(
        "http://example.org//a%C2%B1b/path",
        s(&normalize(&uri, PRESERVING_NORMALIZATIONS))
    );
}

#[test]
fn test_preserving_normalizations_guard_path_of_authority_less_uri() {
    let uri = new_uri("urn:a/..///x");
    assert_eq!("urn:/.//x", s(&normalize(&uri, PRESERVING_NORMALIZATIONS)));
}

#[test]
fn test_decode_unreserved_characters_guards_colon_in_first_segment_of_relative_path_reference() {
    let uri = new_uri("a%41:");
    let normalized_uri = normalize(&uri, DECODE_UNRESERVED_CHARACTERS);
    // "aA:" would be parsed as the scheme "aa", so the path needs the "./" prefix
    assert_eq!("./aA:", s(&normalized_uri));
    // the "./" prefix is stable under repeated normalization
    assert_eq!(
        "./aA:",
        s(&normalize(&normalized_uri, DECODE_UNRESERVED_CHARACTERS))
    );
}

#[test]
fn test_capitalize_percent_encoding_guards_colon_in_first_segment_of_relative_path_reference() {
    let uri = new_uri("a%4a:");
    assert_eq!("./a%4A:", s(&normalize(&uri, CAPITALIZE_PERCENT_ENCODING)));
}

#[test]
fn test_remove_duplicate_slashes_guards_colon_in_first_segment_of_relative_path_reference() {
    let uri = new_uri("a%41://c");
    assert_eq!("./a%41:/c", s(&normalize(&uri, REMOVE_DUPLICATE_SLASHES)));
}

#[test]
fn test_percent_encoding_normalizations_do_not_guard_unchanged_relative_path_reference() {
    let uri = new_uri("a_b:c");
    assert_eq!("a_b:c", s(&normalize(&uri, PRESERVING_NORMALIZATIONS)));
    // dot-segment and duplicate-slash removal always guard the path they write
    assert_eq!("./a_b:c", s(&normalize(&uri, REMOVE_DUPLICATE_SLASHES)));
}

#[test]
fn test_decode_unreserved_characters_guards_path_of_authority_less_uri() {
    let uri = new_uri("file:////%7e");
    assert_eq!(
        "file:///.//~",
        s(&normalize(&uri, DECODE_UNRESERVED_CHARACTERS))
    );
}

#[test]
fn test_normalize_preserves_rootless_file_uri_from_extended_instances() {
    let uri = Uri::subclass("Uri@anonymous", b"file:foo/bar").unwrap();
    assert_eq!(
        "file:foo/bar",
        s(&normalize(&uri, PRESERVING_NORMALIZATIONS))
    );
}

#[test]
fn test_normalize_preserves_colon_in_first_segment_from_extended_instances() {
    let uri = Uri::subclass("Uri@anonymous", b"git@example.com:user/repo").unwrap();
    assert_eq!(
        "git@example.com:user/repo",
        s(&normalize(&uri, PRESERVING_NORMALIZATIONS))
    );
}

#[test]
fn test_sort_query_parameters() {
    let uri = new_uri("?lang=en&article=fred");
    assert_eq!(
        "?article=fred&lang=en",
        s(&normalize(&uri, SORT_QUERY_PARAMETERS))
    );
}

#[test]
fn test_sort_query_parameters_with_same_keys() {
    let uri = new_uri("?a=b&b=c&a=a&a&b=a&b=b&a=d&a=c");
    assert_eq!(
        "?a&a=a&a=b&a=c&a=d&b=a&b=b&b=c",
        s(&normalize(&uri, SORT_QUERY_PARAMETERS))
    );
}

#[test]
fn test_canonicalize_ipv6_host() {
    let mock = MockUri {
        host: "[::0:0A]",
        ..MockUri::default()
    }
    .once(
        "withHost",
        Arg::Str("[::a]"),
        Returns::Uri(new_uri("http://[::a]")),
    )
    .build();
    let uri: PsrUri = mock.clone();
    let normalized_uri = normalize(&uri, CANONICALIZE_IPV6_HOST);
    assert_eq!("[::a]", host(&normalized_uri));
    mock.verify();
}

#[test]
fn test_canonicalize_ipv6_host_lowercases_foreign_hosts() {
    let mock = MockUri {
        host: "[FE80::1]",
        ..MockUri::default()
    }
    .once(
        "withHost",
        Arg::Str("[fe80::1]"),
        Returns::Uri(new_uri("http://[fe80::1]")),
    )
    .build();
    let uri: PsrUri = mock.clone();
    let normalized_uri = normalize(&uri, CANONICALIZE_IPV6_HOST);
    assert_eq!("[fe80::1]", host(&normalized_uri));
    mock.verify();
}

#[test]
fn test_canonicalize_ipv6_host_keeps_hosts_the_implementation_cannot_retain() {
    let result: PsrUri = MockUri {
        host: "[::0:0a]",
        ..MockUri::default()
    }
    .build();
    let mock = MockUri {
        host: "[::0:0A]",
        ..MockUri::default()
    }
    .once("withHost", Arg::Str("[::a]"), Returns::Uri(result))
    .build();
    let uri: PsrUri = mock.clone();
    let normalized_uri = normalize(&uri, CANONICALIZE_IPV6_HOST);
    assert!(same(&uri, &normalized_uri));
    mock.verify();
}

#[test]
fn test_canonicalize_ipv6_host_discards_unrelated_setter_results() {
    let result: PsrUri = MockUri {
        host: "attacker.example",
        ..MockUri::default()
    }
    .build();
    let mock = MockUri {
        host: "[::0:0A]",
        ..MockUri::default()
    }
    .once("withHost", Arg::Str("[::a]"), Returns::Uri(result))
    .build();
    let uri: PsrUri = mock.clone();
    let normalized_uri = normalize(&uri, CANONICALIZE_IPV6_HOST);
    assert!(same(&uri, &normalized_uri));
    mock.verify();
}

#[test]
fn test_canonicalize_ipv6_host_propagates_setter_exceptions() {
    let mock = MockUri {
        host: "[::0:0A]",
        ..MockUri::default()
    }
    .once(
        "withHost",
        Arg::Str("[::a]"),
        Returns::Throw(exception::runtime("setter failed")),
    )
    .build();
    let uri: PsrUri = mock.clone();
    assert_thrown(
        uri_normalizer::normalize(&uri, CANONICALIZE_IPV6_HOST),
        "RuntimeException",
        "setter failed",
    );
    mock.verify();
}

#[test]
fn test_canonicalize_ipv6_host_fallback_preserves_earlier_normalizations() {
    // CONVERT_EMPTY_PATH succeeds first; the host step is then discarded
    // because the implementation does not retain the canonical spelling.
    let with_path_mock = MockUri {
        scheme: "http",
        path: "/",
        host: "[::0:0A]",
        ..MockUri::default()
    }
    .once("withHost", Arg::Str("[::a]"), Returns::SelfRef)
    .build();
    let with_path: PsrUri = with_path_mock.clone();
    let mock = MockUri {
        scheme: "http",
        path: "",
        ..MockUri::default()
    }
    .once(
        "withPath",
        Arg::Str("/"),
        Returns::Uri(Arc::clone(&with_path)),
    )
    .build();
    let uri: PsrUri = mock.clone();
    let normalized_uri = normalize(&uri, CONVERT_EMPTY_PATH | CANONICALIZE_IPV6_HOST);
    assert!(same(&with_path, &normalized_uri));
    assert_eq!(b"/", normalized_uri.get_path().as_bytes());
    assert_eq!("[::0:0A]", host(&normalized_uri));
    mock.verify();
    with_path_mock.verify();
}

#[test]
fn test_canonicalize_ipv6_host_leaves_other_hosts_untouched() {
    for case in provider(CLASS, "getNonCanonicalizableHosts") {
        let host = leak(&case.bytes(0));
        let mock = MockUri {
            host,
            ..MockUri::default()
        }
        .never("withHost")
        .build();
        let uri: PsrUri = mock.clone();
        let normalized_uri = normalize(&uri, CANONICALIZE_IPV6_HOST);
        assert!(same(&uri, &normalized_uri), "{}", case.name);
        mock.verify();
    }
}

#[test]
fn test_is_equivalent() {
    for case in provider(CLASS, "getEquivalentTestCases") {
        let equivalent = uri_normalizer::is_equivalent(
            &Uri::new(&case.bytes(0)).unwrap(),
            &Uri::new(&case.bytes(1)).unwrap(),
            PRESERVING_NORMALIZATIONS,
        )
        .unwrap();
        assert_eq!(case.boolean(2), equivalent, "{}", case.name);
    }
}

#[test]
fn test_is_equivalent_with_remove_duplicate_slashes() {
    let uri1 = new_uri("http://example.org//foo");
    let uri2 = new_uri("http://example.org/foo");
    assert!(!uri_normalizer::is_equivalent(&uri1, &uri2, PRESERVING_NORMALIZATIONS).unwrap());
    assert!(
        uri_normalizer::is_equivalent(
            &uri1,
            &uri2,
            PRESERVING_NORMALIZATIONS | REMOVE_DUPLICATE_SLASHES
        )
        .unwrap()
    );
}
