//! Port of tests/IdnaTest.php.
//!
//! Upstream: guzzlehttp/psr7 tests/IdnaTest.php

use php2rs_compatibility_tools::intl::idn::IDNA_NONTRANSITIONAL_TO_ASCII;
use php2rs_guzzle_psr7::{Uri, exception, idna};
use symfony_deprecation_contracts::collect;

use crate::support::{assert_thrown, provider};

const CLASS: &str = "IdnaTest";
const INVALID_ARGUMENT: &str = "InvalidArgumentException";
const UNCONVERTIBLE: &str = "Unable to convert host to ASCII";

#[test]
fn test_to_ascii_returns_hosts_without_non_ascii_data_unchanged() {
    for case in provider(CLASS, "asciiHostProvider") {
        let host = case.bytes(0);
        assert_eq!(host, idna::to_ascii(&host, None).unwrap(), "{}", case.name);
    }
}

#[test]
fn test_to_ascii_converts_internationalized_hosts() {
    for case in provider(CLASS, "internationalizedHostProvider") {
        let ascii = idna::to_ascii(&case.bytes(0), None).unwrap();
        assert_eq!(case.bytes(1), ascii, "{}", case.name);
    }
}

#[test]
fn test_to_ascii_rejects_hosts_that_cannot_be_converted() {
    for case in provider(CLASS, "unconvertibleHostProvider") {
        let converted = idna::to_ascii(&case.bytes(0), None);
        assert!(converted.is_err(), "{}", case.name);
        assert_thrown(converted, INVALID_ARGUMENT, UNCONVERTIBLE);
    }
}

/// The ini setting `intl.use_exceptions` does not exist here: without it
/// `idn_to_ascii()` gives `false`, which upstream turns into the same
/// exception.
#[test]
fn test_to_ascii_rejects_an_overlong_label_when_intl_throws_exceptions() {
    // Maps to 1200 characters, more than ICU encodes in one label.
    let host = format!("{}.example", "\u{3316}".repeat(200));
    assert_thrown(
        idna::to_ascii(host.as_bytes(), None),
        INVALID_ARGUMENT,
        UNCONVERTIBLE,
    );
}

#[test]
fn test_to_ascii_reports_the_conversion_errors() {
    assert_thrown(
        idna::to_ascii("-яндекс-.рф".as_bytes(), None),
        INVALID_ARGUMENT,
        "Unable to convert host to ASCII: -яндекс-.рф (IDNA_ERROR_LEADING_HYPHEN, IDNA_ERROR_TRAILING_HYPHEN)",
    );
}

#[test]
fn test_to_ascii_diagnostic_escapes_control_bytes() {
    assert_thrown(
        idna::to_ascii("яндекс.рф\r\nX-Injected: yes".as_bytes(), None),
        INVALID_ARGUMENT,
        "Unable to convert host to ASCII: яндекс.рф\\x0D\\x0AX-Injected: yes",
    );
}

#[test]
fn test_to_ascii_applies_the_given_options() {
    let options = Some(IDNA_NONTRANSITIONAL_TO_ASCII);
    assert_eq!(
        b"my_bucket.xn--d1acpjx3f.xn--p1ai",
        idna::to_ascii("my_bucket.яндекс.рф".as_bytes(), options)
            .unwrap()
            .as_slice()
    );
}

#[test]
fn test_to_ascii_rejects_results_that_are_not_ascii_hosts_whatever_the_options() {
    for case in provider(CLASS, "invalidResultProvider") {
        let converted = idna::to_ascii(&case.bytes(0), Some(IDNA_NONTRANSITIONAL_TO_ASCII));
        assert!(converted.is_err(), "{}", case.name);
        assert_thrown(converted, INVALID_ARGUMENT, UNCONVERTIBLE);
    }
}

#[test]
fn test_uri_for_converts_an_internationalized_host() {
    let uri = "https://юзер@яндекс.рф:8443/путь?q=1#f";
    let uri = idna::uri_for(uri.as_bytes(), None).unwrap();
    assert_eq!(b"xn--d1acpjx3f.xn--p1ai", uri.get_host().as_bytes());
    assert_eq!(
        b"https://%D1%8E%D0%B7%D0%B5%D1%80@xn--d1acpjx3f.xn--p1ai:8443/%D0%BF%D1%83%D1%82%D1%8C?q=1#f",
        uri.to_php_string().as_bytes()
    );
}

#[test]
fn test_uri_for_converts_a_percent_encoded_host() {
    let uri = b"https://%D1%8F%D0%BD%D0%B4%D0%B5%D0%BA%D1%81.%D1%80%D1%84/";
    assert_eq!(
        b"https://xn--d1acpjx3f.xn--p1ai/",
        idna::uri_for(uri, None).unwrap().to_php_string().as_bytes()
    );
}

#[test]
fn test_uri_for_applies_the_given_options() {
    let uri = "https://my_bucket.яндекс.рф/".as_bytes();
    let uri = idna::uri_for(uri, Some(IDNA_NONTRANSITIONAL_TO_ASCII)).unwrap();
    assert_eq!(
        b"my_bucket.xn--d1acpjx3f.xn--p1ai",
        uri.get_host().as_bytes()
    );
}

#[test]
fn test_uri_for_does_not_trigger_the_host_deprecation() {
    let ((), deprecations) = collect(|| {
        for uri in ["https://яндекс.рф/", "//яндекс.рф:8080/"] {
            idna::uri_for(uri.as_bytes(), None).unwrap();
        }
    });
    assert_eq!(0, deprecations.len());
}

#[test]
fn test_uri_for_matches_the_constructor_when_the_host_is_ascii() {
    for case in provider(CLASS, "asciiHostUriProvider") {
        let uri = case.bytes(0);
        assert_eq!(
            Uri::new(&uri).unwrap().to_php_string(),
            idna::uri_for(&uri, None).unwrap().to_php_string(),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_uri_for_rejects_a_uri_that_cannot_be_parsed() {
    assert_thrown(
        idna::uri_for("http://яндекс.рф:port/".as_bytes(), None),
        exception::MALFORMED_URI_EXCEPTION,
        "Unable to parse URI",
    );
}

#[test]
fn test_uri_for_rejects_a_host_that_cannot_be_converted() {
    assert_thrown(
        idna::uri_for("https://-яндекс.рф/".as_bytes(), None),
        exception::MALFORMED_URI_EXCEPTION,
        "Unable to convert host to ASCII: -яндекс.рф (IDNA_ERROR_LEADING_HYPHEN)",
    );
}
