//! Port of ErrorScope.php: runs an operation and keeps the PHP errors
//! raised beneath it.
//!
//! The error handlers, `error_reporting()` and the `@` operator are
//! php-value's ([`error_handler`]). Its errors have no file and line (they
//! are `''` and `0`), and it has no fibers: an error is always raised
//! beneath the scope whose handler receives it, so upstream's search of
//! the call stack for the scope comes down to the scope itself, and an
//! enclosing scope is reached through the previous handler.
//!
//! Upstream: guzzlehttp/psr7 src/ErrorScope.php

#![expect(
    clippy::disallowed_types,
    reason = "php-value's error handlers live on one thread: the scope shares its state with its handler"
)]

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

use php2rs_compatibility_tools::value::error_handler::{
    E_ALL, Error, Handler, error_reporting, restore_error_handler, set_error_handler,
};
use php2rs_compatibility_tools::value::{PhpArray, PhpString, Thrown, Value};

use crate::exception;

struct State {
    levels: i64,
    silenced: bool,
    /// `error_reporting()` as the operation started.
    reporting: Cell<i64>,
    running: Cell<bool>,
    errors: RefCell<Vec<PhpString>>,
}

impl State {
    /// `captures($errno)`: an error of the levels. One silenced inside the
    /// call, whose level was reported as the call started and is not now,
    /// only when the scope takes those.
    fn captures(&self, errno: i64) -> bool {
        self.levels & errno != 0
            && (self.silenced
                || error_reporting() & errno != 0
                || self.reporting.get() & errno == 0)
    }
}

/// The end of `run()`, also when the operation panics.
struct Running<'a>(&'a State);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.running.set(false);
        restore_error_handler();
    }
}

/// `GuzzleHttp\Psr7\ErrorScope`.
pub struct ErrorScope {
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
            state: Rc::new(State {
                levels,
                silenced,
                reporting: Cell::new(0),
                running: Cell::new(false),
                errors: RefCell::default(),
            }),
        }
    }

    /// `run($operation)`: the operation's result; the errors the scope
    /// captures are kept, the others go to the previous handler.
    pub fn run<R>(&self, operation: impl FnOnce() -> R) -> Result<R, Thrown> {
        if self.state.running.get() {
            return Err(exception::new(
                "LogicException",
                format!("{} is already running an operation", Self::CLASS),
            ));
        }
        let state = Rc::clone(&self.state);
        let previous = Rc::new(OnceCell::<Handler>::new());
        let of_handler = Rc::clone(&previous);
        let handler = move |error: &Error| {
            if state.captures(error.level.constant()) {
                state.errors.borrow_mut().push(error.message.clone());
                return Ok(true);
            }
            // Called directly, whatever levels it was installed for.
            of_handler.get().map_or(Ok(false), |p| p.call(error))
        };
        if let Some(handler) = set_error_handler(Some(Handler::new(handler)), E_ALL) {
            let _ = previous.set(handler);
        }
        self.state.reporting.set(error_reporting());
        self.state.running.set(true);
        let _running = Running(&self.state);
        Ok(operation())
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
