//! What differs between the systems. Both files have the same functions with the same promises.

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;
/// Only Windows needs these rules, but the tests check them on every system.
#[cfg(any(windows, test))]
mod windows_names;

#[cfg(unix)]
pub(crate) use unix::*;
#[cfg(windows)]
pub(crate) use windows::*;
