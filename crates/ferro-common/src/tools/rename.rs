//! New names for several items at once.

use super::{Context, Next};

pub fn start(_: &Context) -> Next {
    Next::Note("This function is not ready yet.".into())
}
