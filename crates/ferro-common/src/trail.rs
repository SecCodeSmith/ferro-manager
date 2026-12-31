//! The folders that a panel has shown, for going back and forward.

use std::sync::Arc;

use ferro_remote::{Connection, Place};

#[derive(Default)]
pub struct Trail {
    earlier: Vec<Place>,
    later: Vec<Place>,
}

impl Trail {
    /// Remembers the folder that is left for a new one.
    pub fn leave(&mut self, current: Place) {
        self.earlier.push(current);
        self.later.clear();
    }

    pub fn go_back(&mut self, current: Place) -> Option<Place> {
        let place = self.earlier.pop()?;
        self.later.push(current);
        Some(place)
    }

    pub fn go_forward(&mut self, current: Place) -> Option<Place> {
        let place = self.later.pop()?;
        self.earlier.push(current);
        Some(place)
    }

    /// Forgets the folders of a closed connection.
    pub fn forget_connection(&mut self, connection: &Arc<Connection>) {
        self.earlier.retain(|place| !place.uses(connection));
        self.later.retain(|place| !place.uses(connection));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goes_back_and_forward() {
        let place = |name: &str| Place::local(name);
        let shown = |place: Option<Place>| place.map(|place| place.path);
        let mut trail = Trail::default();
        assert_eq!(shown(trail.go_back(place("/a"))), None);
        trail.leave(place("/a"));
        trail.leave(place("/b"));
        assert_eq!(shown(trail.go_back(place("/c"))), Some("/b".into()));
        assert_eq!(shown(trail.go_forward(place("/b"))), Some("/c".into()));
        assert_eq!(shown(trail.go_back(place("/c"))), Some("/b".into()));
        // A new folder ends the way forward.
        trail.leave(place("/b"));
        assert_eq!(shown(trail.go_forward(place("/d"))), None);
    }
}
