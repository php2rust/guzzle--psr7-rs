//! Locking the state of a shared PHP object.
//!
//! Upstream: none

use std::sync::{Mutex, MutexGuard, PoisonError};

/// Locks `mutex`. A panic while it was held (a failed test assertion)
/// leaves the state as PHP would after an exception: what was done stays.
#[expect(
    clippy::disallowed_methods,
    reason = "the state of a PHP object stays usable after an exception, as in PHP"
)]
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
