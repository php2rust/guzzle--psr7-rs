//! Port of tests/UriResolverTest.php.
//!
//! Upstream: guzzlehttp/psr7 tests/UriResolverTest.php

use std::sync::Arc;

use php2rs_guzzle_psr7::{Uri, UriRef, uri, uri_resolver};

use crate::support::provider;

const CLASS: &str = "UriResolverTest";

/// `new class($uri) extends Uri {}`.
fn custom_uri(uri: &str) -> UriRef {
    Uri::subclass("Uri@anonymous", uri.as_bytes()).unwrap()
}

fn new_uri(uri: &[u8]) -> UriRef {
    Uri::new(uri).unwrap()
}

fn string(uri: &UriRef) -> Vec<u8> {
    uri.to_php_string().as_bytes().to_vec()
}

fn same_class(a: &UriRef, b: &UriRef) {
    assert_eq!(uri::class_of(a), uri::class_of(b));
}

#[test]
fn test_remove_dot_segments() {
    for case in provider(CLASS, "getRemoveDotSegmentsTestCases") {
        assert_eq!(
            case.bytes(1),
            uri_resolver::remove_dot_segments(&case.bytes(0)),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_resolve_uri() {
    for case in provider(CLASS, "getResolveTestCases") {
        let base_uri = new_uri(&case.bytes(0));
        let target_uri = uri_resolver::resolve(&base_uri, &new_uri(&case.bytes(1))).unwrap();
        assert_eq!(case.bytes(2), string(&target_uri), "{}", case.name);
        // No test case may only work in the resolve() direction.
        let again = uri_resolver::resolve(&base_uri, &target_uri).unwrap();
        assert_eq!(case.bytes(2), string(&again), "{}", case.name);
    }
}

#[test]
fn test_resolve_returns_base_uri_when_reference_is_empty() {
    let base_uri = custom_uri("https://example.com/a/b");
    let target = uri_resolver::resolve(&base_uri, &new_uri(b"")).unwrap();
    assert!(Arc::ptr_eq(&base_uri, &target));
}

#[test]
fn test_resolve_preserves_reference_uri_implementation_when_reference_is_absolute() {
    let reference_uri = custom_uri("http://other.example/a/../b?x=y#fragment");
    let target_uri =
        uri_resolver::resolve(&new_uri(b"https://example.com/a/b"), &reference_uri).unwrap();
    same_class(&reference_uri, &target_uri);
    assert_eq!(
        b"http://other.example/b?x=y#fragment".to_vec(),
        string(&target_uri)
    );
}

#[test]
fn test_resolve_preserves_reference_uri_implementation_when_reference_has_authority() {
    let reference_uri = custom_uri("//other.example/a/../b?x=y#fragment");
    let target_uri =
        uri_resolver::resolve(&new_uri(b"https://example.com/a/b"), &reference_uri).unwrap();
    same_class(&reference_uri, &target_uri);
    assert_eq!(
        b"https://other.example/b?x=y#fragment".to_vec(),
        string(&target_uri)
    );
}

#[test]
fn test_resolve_keeps_colon_in_first_segment_of_scheme_less_reference_implementation() {
    let reference_uri = custom_uri("git@example.com:user/repo");
    let target_uri =
        uri_resolver::resolve(&new_uri(b"https://example.com/a/b"), &reference_uri).unwrap();
    assert_eq!(
        b"https://example.com/a/git@example.com:user/repo".to_vec(),
        string(&target_uri)
    );
}

#[test]
fn test_resolve_preserves_base_uri_implementation_when_reference_inherits_authority() {
    let base_uri = custom_uri("https://example.com/a/b/c?old=1#old");
    let target_uri = uri_resolver::resolve(&base_uri, &new_uri(b"../d?new=1#new")).unwrap();
    same_class(&base_uri, &target_uri);
    assert_eq!(
        b"https://example.com/a/d?new=1#new".to_vec(),
        string(&target_uri)
    );
}

#[test]
fn test_resolve_preserves_base_uri_implementation_when_reference_has_absolute_path() {
    let base_uri = custom_uri("https://example.com/a/b/c?old=1#old");
    let target_uri = uri_resolver::resolve(&base_uri, &new_uri(b"/d/e?new=1#new")).unwrap();
    same_class(&base_uri, &target_uri);
    assert_eq!(
        b"https://example.com/d/e?new=1#new".to_vec(),
        string(&target_uri)
    );
}

#[test]
fn test_resolve_preserves_base_uri_implementation_when_reference_has_no_path() {
    let base_uri = custom_uri("https://example.com/a/b/c?old=1#old");
    let with_query = uri_resolver::resolve(&base_uri, &new_uri(b"?new=1#new")).unwrap();
    same_class(&base_uri, &with_query);
    assert_eq!(
        b"https://example.com/a/b/c?new=1#new".to_vec(),
        string(&with_query)
    );

    let without_query = uri_resolver::resolve(&base_uri, &new_uri(b"#new")).unwrap();
    same_class(&base_uri, &without_query);
    assert_eq!(
        b"https://example.com/a/b/c?old=1#new".to_vec(),
        string(&without_query)
    );
}

#[test]
fn test_resolve_preserves_base_uri_implementation_when_base_has_authority_and_empty_path() {
    let base_uri = custom_uri("https://example.com");
    let target_uri = uri_resolver::resolve(&base_uri, &new_uri(b"a")).unwrap();
    same_class(&base_uri, &target_uri);
    assert_eq!(b"https://example.com/a".to_vec(), string(&target_uri));
}

#[test]
fn test_resolve_preserves_base_uri_implementation_when_base_path_has_no_slash() {
    let base_uri = custom_uri("urn:no-slash");
    let target_uri = uri_resolver::resolve(&base_uri, &new_uri(b"e")).unwrap();
    same_class(&base_uri, &target_uri);
    assert_eq!(b"urn:e".to_vec(), string(&target_uri));
}

#[test]
fn test_resolve_preserves_reference_uri_implementation_when_reference_has_authority_and_base_has_no_scheme()
 {
    let reference_uri = custom_uri("//other.example/a/../b?x=y#fragment");
    let target_uri = uri_resolver::resolve(&new_uri(b"/"), &reference_uri).unwrap();
    same_class(&reference_uri, &target_uri);
    assert_eq!(
        b"//other.example/b?x=y#fragment".to_vec(),
        string(&target_uri)
    );
}

#[test]
fn test_relativize_uri() {
    for case in provider(CLASS, "getResolveTestCases") {
        let base_uri = new_uri(&case.bytes(0));
        let target = case.bytes(2);
        let relative_uri = uri_resolver::relativize(&base_uri, &new_uri(&target)).unwrap();
        // Some references are equal ("." and "./"), so a reference that
        // resolves to the target also passes.
        let relative = string(&relative_uri);
        assert!(
            case.bytes(1) == relative
                || target == string(&uri_resolver::resolve(&base_uri, &relative_uri).unwrap()),
            "\"{}\" is not the correct relative reference as it does not resolve to the target URI from the base URI ({})",
            String::from_utf8_lossy(&relative),
            case.name
        );
    }
}

#[test]
fn test_relativize_uri_with_unique_tests() {
    for case in provider(CLASS, "getRelativizeTestCases") {
        let base_uri = new_uri(&case.bytes(0));
        let target_uri = new_uri(&case.bytes(1));
        let relative_uri = uri_resolver::relativize(&base_uri, &target_uri).unwrap();
        assert_eq!(case.bytes(2), string(&relative_uri), "{}", case.name);
        assert_eq!(
            string(&uri_resolver::resolve(&base_uri, &target_uri).unwrap()),
            string(&uri_resolver::resolve(&base_uri, &relative_uri).unwrap()),
            "{}",
            case.name
        );
    }
}

#[test]
fn test_relativize_and_resolve_with_multi_slash_base_path_round_trips() {
    let base_uri = new_uri(b"http://example.com//a/b");
    let target_uri = new_uri(b"http://example.com//a/x");
    let relative_uri = uri_resolver::relativize(&base_uri, &target_uri).unwrap();
    assert_eq!(b"x".to_vec(), string(&relative_uri));
    assert_eq!(
        string(&target_uri),
        string(&uri_resolver::resolve(&base_uri, &relative_uri).unwrap())
    );
}

#[test]
fn test_relativize_and_resolve_with_same_authority_empty_path_target_round_trips() {
    let base_uri = new_uri(b"urn://example.com/a/b");
    let target_uri = new_uri(b"urn://example.com");
    let relative_uri = uri_resolver::relativize(&base_uri, &target_uri).unwrap();
    assert_eq!(b"//example.com".to_vec(), string(&relative_uri));
    assert_eq!(
        string(&target_uri),
        string(&uri_resolver::resolve(&base_uri, &relative_uri).unwrap())
    );
}

#[test]
fn test_resolve_does_not_guard_paths_of_hostless_http_uris() {
    let target_uri = uri_resolver::resolve(&new_uri(b"http:/x"), &new_uri(b"/..//b")).unwrap();
    assert_eq!(b"http://localhost//b".to_vec(), string(&target_uri));
}
