//! Choosing items by a pattern.

use super::{Context, Next};

pub fn start_marking(_: &Context, _mark: bool) -> Next {
    Next::Note("This function is not ready yet.".into())
}

pub fn invert(_: &Context) -> Next {
    Next::Note("This function is not ready yet.".into())
}

pub fn start_filter(_: &Context) -> Next {
    Next::Note("This function is not ready yet.".into())
}
