//! Area `approvals`. Not built yet: see crates/areas/README.md.

use twb_core::{Area, Date, Error, Result};

pub fn area() -> Area {
    Area::new("approvals")
}

/// Why hours of a day cannot be changed.
#[derive(Debug, Clone, PartialEq)]
pub struct Lock {
    /// A text for the person, for example "The week of March 2 is approved."
    pub reason: String,
    pub period_id: Option<i64>,
}

/// Is this day closed for this person? FIXED SIGNATURE; not built yet, it returns an error.
pub fn is_locked(_c: &rusqlite::Connection, _user_id: i64, _day: Date) -> Result<Option<Lock>> {
    Err(Error::internal("twb_approvals::is_locked is not built yet"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "approvals");
    }
}
