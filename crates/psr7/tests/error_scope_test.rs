//! Port of tests/ErrorScopeTest.php.
//!
//! php-value's errors have no file and line: `getErrors()` gives `''` and
//! `0` where upstream's test expects its own file and lines.
//!
//! PHP's fibers are threads that run in turn (`Fiber`): a thread has its
//! own error handlers, as a fiber's scope sees only its own call stack. A
//! destroyed fiber is an operation that unwinds.
//!
//! Upstream: guzzlehttp/psr7 tests/ErrorScopeTest.php

use std::panic::{self, AssertUnwindSafe};

use php2rs_compatibility_tools::value::error_handler::{
    E_ALL, E_USER_DEPRECATED, E_USER_NOTICE, E_USER_WARNING, Handler, restore_error_handler,
    set_error_handler, silence,
};
use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value};
use php2rs_guzzle_psr7::error_scope::ErrorScope;
use php2rs_guzzle_psr7::exception;

use crate::support::{Fiber, message, passed_on, trigger_error};

fn error(scope: &ErrorScope) -> Option<String> {
    scope
        .get_error()
        .map(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

#[test]
fn test_returns_the_operation_result() {
    let scope = ErrorScope::default();

    assert_eq!("result", scope.run(|| "result").unwrap());
    assert_eq!(None, scope.get_error());
}

#[test]
fn test_captures_errors_raised_beneath_the_call() {
    let scope = ErrorScope::default();
    let ((), passed_on) = passed_on(|| {
        scope
            .run(|| {
                trigger_error("first", E_USER_WARNING);
                trigger_error("second", E_USER_NOTICE);
            })
            .unwrap();
    });

    assert_eq!(Some("second"), error(&scope).as_deref());
    assert_eq!(passed_on, [""; 0]);
}

#[test]
fn test_returns_the_captured_errors_in_order() {
    let scope = ErrorScope::default();
    scope
        .run(|| {
            trigger_error("first", E_USER_WARNING);
            trigger_error("second", E_USER_NOTICE);
        })
        .unwrap();

    let expected = PhpArray::list(["first", "second"].map(|message| {
        let mut error = PhpArray::new();
        error.insert("message", Value::from(message));
        error.insert("file", Value::from(""));
        error.insert("line", Value::Int(0));
        Value::Array(error)
    }));
    assert!(Value::Array(expected).identical(&Value::Array(scope.get_errors())));
}

#[test]
fn test_passes_on_errors_outside_its_levels() {
    let scope = ErrorScope::new(E_ALL & !E_USER_DEPRECATED, true);
    let ((), passed_on) = passed_on(|| {
        scope
            .run(|| {
                trigger_error("deprecated", E_USER_DEPRECATED);
                trigger_error("warning", E_USER_WARNING);
            })
            .unwrap();
    });

    assert_eq!(Some("warning"), error(&scope).as_deref());
    assert_eq!(["deprecated"], passed_on.as_slice());
}

#[test]
fn test_passes_on_errors_to_an_enclosing_scope() {
    let outer = ErrorScope::new(E_USER_NOTICE, true);
    let inner = ErrorScope::new(E_USER_WARNING, true);
    outer
        .run(|| inner.run(|| trigger_error("notice", E_USER_NOTICE)))
        .unwrap()
        .unwrap();

    assert_eq!(None, inner.get_error());
    assert_eq!(Some("notice"), error(&outer).as_deref());
}

#[test]
fn test_passes_on_errors_to_a_handler_installed_inside_an_enclosing_scope() {
    let outer = ErrorScope::new(E_USER_NOTICE, true);
    let inner = ErrorScope::new(E_USER_WARNING, true);
    let (result, passed_on) = outer
        .run(|| passed_on(|| inner.run(|| trigger_error("notice", E_USER_NOTICE))))
        .unwrap();
    result.unwrap();

    assert_eq!(None, outer.get_error());
    assert_eq!(["notice"], passed_on.as_slice());
}

#[test]
fn test_captures_errors_silenced_inside_the_call_by_default() {
    let scope = ErrorScope::default();
    scope
        .run(|| silence(|| trigger_error("silenced", E_USER_WARNING)))
        .unwrap();

    assert_eq!(Some("silenced"), error(&scope).as_deref());
}

#[test]
fn test_passes_on_errors_silenced_inside_the_call_on_request() {
    let scope = ErrorScope::new(E_ALL, false);
    let ((), passed_on) = passed_on(|| {
        scope
            .run(|| silence(|| trigger_error("silenced", E_USER_WARNING)))
            .unwrap();
    });

    assert_eq!(None, scope.get_error());
    assert_eq!(["silenced"], passed_on.as_slice());
}

#[test]
fn test_captures_errors_silenced_before_the_call() {
    let scope = ErrorScope::new(E_ALL, false);
    silence(|| scope.run(|| trigger_error("silenced", E_USER_WARNING))).unwrap();

    assert_eq!(Some("silenced"), error(&scope).as_deref());
}

#[test]
fn test_cleans_up_when_the_operation_throws() {
    let scope = ErrorScope::default();
    let handler = Handler::new(|_| Ok(true));
    set_error_handler(Some(handler.clone()), E_ALL);

    let result: Result<(), Thrown> = scope.run(|| Err(exception::runtime("failed"))).unwrap();
    assert_eq!("failed", message(&result.unwrap_err()));
    assert!(current_error_handler().unwrap().same(&handler));
    restore_error_handler();

    assert_eq!("result", scope.run(|| "result").unwrap());
}

#[test]
fn test_rejects_a_second_operation_while_running() {
    let scope = ErrorScope::new(E_ALL, false);
    let ((), passed_on) = passed_on(|| {
        scope
            .run(|| {
                let rejected = silence(|| scope.run(|| ())).unwrap_err();
                assert_eq!("LogicException", rejected.class);
                assert_eq!(
                    "GuzzleHttp\\Psr7\\ErrorScope is already running an operation",
                    message(&rejected)
                );

                silence(|| trigger_error("silenced", E_USER_WARNING));
            })
            .unwrap();
    });

    assert_eq!(None, scope.get_error());
    assert_eq!(["silenced"], passed_on.as_slice());
}

/// `currentErrorHandler()`.
fn current_error_handler() -> Option<Handler> {
    let handler = set_error_handler(None, E_ALL);
    restore_error_handler();
    handler
}

#[test]
fn test_passes_on_errors_raised_on_another_call_stack() {
    let (kept, passed_on) = passed_on(|| {
        let fiber = Fiber::start(|fiber| {
            let scope = ErrorScope::default();
            scope.run(|| fiber.suspend()).unwrap();
            error(&scope)
        });
        trigger_error("unrelated", E_USER_WARNING);
        fiber.finish()
    });

    assert_eq!(None, kept);
    assert_eq!(["unrelated"], passed_on.as_slice());
}

#[test]
fn test_captures_errors_for_overlapping_scopes_that_finish_out_of_order() {
    let start = |message: &'static str| {
        Fiber::start(move |fiber| {
            let scope = ErrorScope::default();
            scope
                .run(|| {
                    fiber.suspend();
                    trigger_error(message, E_USER_WARNING);
                })
                .unwrap();
            error(&scope)
        })
    };

    let first = start("first");
    let second = start("second");

    assert_eq!(Some("first"), first.finish().as_deref());
    assert_eq!(Some("second"), second.finish().as_deref());
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test looks at the handler after the operation unwinds"
)]
fn test_restores_the_error_handler_when_its_fiber_is_destroyed() {
    let ((), passed_on) = passed_on(|| {
        let scope = ErrorScope::default();
        let destroyed = panic::catch_unwind(AssertUnwindSafe(|| {
            scope.run(|| panic::resume_unwind(Box::new("destroyed")))
        }));
        assert!(destroyed.is_err());
        trigger_error("after", E_USER_WARNING);
        assert_eq!(None, error(&scope));
    });

    assert_eq!(["after"], passed_on.as_slice());
}
