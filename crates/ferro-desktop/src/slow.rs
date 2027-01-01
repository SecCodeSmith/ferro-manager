//! Slow work on another thread, so that the window goes on.

use std::sync::{Arc, Mutex, PoisonError};

use gtk::gio;

/// Runs the work and returns its result, or nothing if the work broke off.
pub async fn run<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let result = Arc::new(Mutex::new(None));
    let place = Arc::clone(&result);
    start(Box::new(move || {
        let done = work();
        *place.lock().unwrap_or_else(PoisonError::into_inner) = Some(done);
    }))
    .await;
    result.lock().unwrap_or_else(PoisonError::into_inner).take()
}

/// Exists only once in the program, whatever the work is.
async fn start(work: Box<dyn FnOnce() + Send>) {
    // Work that broke off leaves no result.
    let _ = gio::spawn_blocking(work).await;
}
