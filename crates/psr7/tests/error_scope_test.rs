//! Port of tests/ErrorScopeTest.php.
//!
//! The other tests raise `E_USER_*` errors with `trigger_error()`, use
//! `@`, chain to the previous handler or run fibers, none of which
//! php-value has.
//!
//! Upstream: guzzlehttp/psr7 tests/ErrorScopeTest.php

use guzzle_psr7::error_scope::ErrorScope;

#[test]
fn test_returns_the_operation_result() {
    let scope = ErrorScope::default();

    assert_eq!("result", scope.run(|| "result").unwrap());
    assert_eq!(None, scope.get_error());
}
