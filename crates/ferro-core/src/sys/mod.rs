//! The single steps on files. Each system has its own version with the same names and promises, so
//! the jobs above do not know which system they run on.

#[cfg(unix)]
mod unix;
#[cfg(unix)]
mod unix_copy;
#[cfg(unix)]
mod unix_trash;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
mod windows_copy;
#[cfg(windows)]
mod windows_error;
#[cfg(windows)]
mod windows_path;
#[cfg(windows)]
mod windows_trash;

#[cfg(unix)]
pub(crate) use unix::*;
#[cfg(windows)]
pub(crate) use windows::*;

pub(crate) mod copy {
    #[cfg(unix)]
    pub(crate) use super::unix_copy::*;
    #[cfg(windows)]
    pub(crate) use super::windows_copy::*;
}

pub(crate) mod trash {
    #[cfg(unix)]
    pub(crate) use super::unix_trash::*;
    #[cfg(windows)]
    pub(crate) use super::windows_trash::*;
}
