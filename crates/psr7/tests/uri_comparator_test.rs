//! Port of tests/UriComparatorTest.php.
//!
//! Upstream: guzzlehttp/psr7 tests/UriComparatorTest.php

use php2rs_compatibility_tools::value::{PhpString, Thrown};
use php2rs_guzzle_psr7::{Uri, UriRef, exception, uri_comparator};
use psr_http_message::{Uri as PsrUri, UriInterface};

use crate::support::provider;

const CLASS: &str = "UriComparatorTest";

fn new_uri(uri: &str) -> UriRef {
    Uri::new(uri.as_bytes()).unwrap()
}

/// `$this->createMock(UriInterface::class)` with `getHost()`,
/// `getScheme()` and `getPort()` configured; the comparator calls no
/// other method.
struct OriginMock {
    host: &'static str,
    scheme: &'static str,
    port: Option<i64>,
}

const fn mock(host: &'static str, scheme: &'static str, port: Option<i64>) -> OriginMock {
    OriginMock { host, scheme, port }
}

impl UriInterface for OriginMock {
    fn get_scheme(&self) -> PhpString {
        PhpString::from(self.scheme)
    }
    fn get_authority(&self) -> PhpString {
        PhpString::default()
    }
    fn get_user_info(&self) -> PhpString {
        PhpString::default()
    }
    fn get_host(&self) -> PhpString {
        PhpString::from(self.host)
    }
    fn get_port(&self) -> Option<i64> {
        self.port
    }
    fn get_path(&self) -> PhpString {
        PhpString::default()
    }
    fn get_query(&self) -> PhpString {
        PhpString::default()
    }
    fn get_fragment(&self) -> PhpString {
        PhpString::default()
    }
    fn with_scheme(&self, _: &[u8]) -> Result<PsrUri, Thrown> {
        Err(exception::runtime("not mocked"))
    }
    fn with_user_info(&self, _: &[u8], _: Option<&[u8]>) -> Result<PsrUri, Thrown> {
        Ok(new_uri(""))
    }
    fn with_host(&self, _: &[u8]) -> Result<PsrUri, Thrown> {
        Err(exception::runtime("not mocked"))
    }
    fn with_port(&self, _: Option<i64>) -> Result<PsrUri, Thrown> {
        Err(exception::runtime("not mocked"))
    }
    fn with_path(&self, _: &[u8]) -> Result<PsrUri, Thrown> {
        Err(exception::runtime("not mocked"))
    }
    fn with_query(&self, _: &[u8]) -> Result<PsrUri, Thrown> {
        Err(exception::runtime("not mocked"))
    }
    fn with_fragment(&self, _: &[u8]) -> PsrUri {
        new_uri("")
    }
    fn to_php_string(&self) -> PhpString {
        PhpString::default()
    }
}

#[test]
fn test_is_cross_origin() {
    for case in provider(CLASS, "getCrossOriginExamples") {
        let original = Uri::new(&case.bytes(0)).unwrap();
        let modified = Uri::new(&case.bytes(1)).unwrap();
        assert_eq!(
            case.boolean(2),
            uri_comparator::is_cross_origin(&*original, &*modified),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_foreign_non_canonical_ipv6_host_is_same_origin() {
    let foreign = mock("[0:0:0:0:0:0:0:1]", "http", None);
    assert!(!uri_comparator::is_cross_origin(
        &foreign,
        &*new_uri("http://[::1]/")
    ));
    assert!(!uri_comparator::is_cross_origin(
        &*new_uri("http://[::1]/"),
        &foreign
    ));
}

#[test]
fn test_foreign_uppercase_ipv6_host_is_same_origin() {
    let foreign = mock("[FE80::1]", "http", None);
    assert!(!uri_comparator::is_cross_origin(
        &foreign,
        &*new_uri("http://[fe80::1]/")
    ));
}

#[test]
fn test_foreign_ipv6_host_with_zone_id_compares_textually() {
    let foreign = mock("[fe80::1%25eth0]", "http", None);
    assert!(uri_comparator::is_cross_origin(
        &foreign,
        &*new_uri("http://[fe80::1]/")
    ));
}

#[test]
fn test_foreign_ipv6_host_with_zero_padded_dotted_octets_compares_textually() {
    let foreign = mock("[::ffff:192.168.001.001]", "http", None);
    let uri = new_uri("http://[::ffff:192.168.1.1]/");
    assert!(uri_comparator::is_cross_origin(&foreign, &*uri));
    assert!(uri_comparator::is_cross_origin(&*uri, &foreign));
}

#[test]
fn test_foreign_ipv_future_hosts_compare_caselessly() {
    let original = mock("[v1.ab]", "http", None);
    let modified = mock("[V1.AB]", "http", None);
    assert!(!uri_comparator::is_cross_origin(&original, &modified));
}

#[test]
fn test_non_http_scheme_missing_port_does_not_use_scheme_default() {
    let original = mock("example.com", "ftp", None);
    let modified = mock("example.com", "ftp", Some(21));
    assert!(uri_comparator::is_cross_origin(&original, &modified));
}

#[test]
fn test_ws_scheme_missing_port_uses_scheme_default() {
    let original = mock("example.com", "ws", None);
    let modified = mock("example.com", "ws", Some(80));
    assert!(!uri_comparator::is_cross_origin(&original, &modified));
}

#[test]
fn test_wss_scheme_missing_port_uses_scheme_default() {
    let original = mock("example.com", "wss", None);
    let modified = mock("example.com", "wss", Some(443));
    assert!(!uri_comparator::is_cross_origin(&original, &modified));
}
