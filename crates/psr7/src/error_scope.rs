//! Port of ErrorScope.php: runs an operation and keeps the PHP errors
//! raised beneath it.
//!
//! The handler is php-value's `set_error_handler()`
//! ([`error_handler::with_handler`]), which knows `E_WARNING`, `E_NOTICE`
//! and `E_DEPRECATED`. php-value has no `@` operator and no
//! `error_reporting()` (every level is reported), no file and line of an
//! error (they are `''` and `0`), and never asks the previous handler: an
//! error this scope does not capture gets PHP's standard handling, which
//! here does nothing.
//!
//! Upstream: guzzlehttp/psr7 src/ErrorScope.php

#![expect(
    clippy::disallowed_types,
    reason = "php-value's error handlers live on one thread: the scope shares its state with its handler"
)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use php_value::error_handler::{self, E_ALL};
use php_value::{PhpArray, PhpString, Thrown, Value};

use crate::exception;

#[derive(Default)]
struct State {
    running: Cell<bool>,
    errors: RefCell<Vec<PhpString>>,
}

/// Clears `running` when the operation returns or panics.
struct Running<'a>(&'a Cell<bool>);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

/// `GuzzleHttp\Psr7\ErrorScope`.
pub struct ErrorScope {
    levels: i64,
    silenced: bool,
    state: Rc<State>,
}

impl Default for ErrorScope {
    /// `new ErrorScope()`: every level, silenced errors included.
    fn default() -> Self {
        Self::new(E_ALL, true)
    }
}

impl ErrorScope {
    /// `GuzzleHttp\Psr7\ErrorScope`.
    pub const CLASS: &'static str = "GuzzleHttp\\Psr7\\ErrorScope";

    /// `new ErrorScope($levels, $silenced)`.
    #[must_use]
    pub fn new(levels: i64, silenced: bool) -> Self {
        Self {
            levels,
            silenced,
            state: Rc::default(),
        }
    }

    /// `run($operation)`: the operation's result; the errors of the
    /// scope's levels it raises are kept, not passed on.
    pub fn run<R>(&self, operation: impl FnOnce() -> R) -> Result<R, Thrown> {
        if self.state.running.get() {
            return Err(exception::new(
                "LogicException",
                format!("{} is already running an operation", Self::CLASS),
            ));
        }
        let (levels, silenced, state) = (self.levels, self.silenced, Rc::clone(&self.state));
        let handler = move |error: &error_handler::Error| {
            if captures(levels, silenced, error.level.constant()) {
                state.errors.borrow_mut().push(error.message.clone());
                return Ok(true);
            }
            Ok(false)
        };
        self.state.running.set(true);
        let _running = Running(&self.state.running);
        Ok(error_handler::with_handler(E_ALL, handler, operation))
    }

    /// `getError()`: the message of the last error kept.
    #[must_use]
    pub fn get_error(&self) -> Option<PhpString> {
        self.state.errors.borrow().last().cloned()
    }

    /// `getErrors()`: the errors kept, each `['message' => ..., 'file' =>
    /// '', 'line' => 0]`.
    #[must_use]
    pub fn get_errors(&self) -> PhpArray {
        PhpArray::list(self.state.errors.borrow().iter().map(|message| {
            let mut error = PhpArray::new();
            error.insert("message", Value::String(message.clone()));
            error.insert("file", Value::from(""));
            error.insert("line", Value::Int(0));
            Value::Array(error)
        }))
    }
}

/// `error_reporting()`: php-value reports every level.
const ERROR_REPORTING: i64 = E_ALL;

/// `captures($errno)`: an error of the levels, unless the call silenced
/// it (with `@`, which php-value does not have) and the scope passes on
/// silenced errors.
const fn captures(levels: i64, silenced: bool, errno: i64) -> bool {
    if levels & errno == 0 {
        return false;
    }
    silenced || ERROR_REPORTING & errno != 0
}
