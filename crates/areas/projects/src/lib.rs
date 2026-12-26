//! Area `projects`. Not built yet: see crates/areas/README.md.

use twb_core::{Area, Error, Result};

pub fn area() -> Area {
    Area::new("projects")
}

/// May this person track time on this project? FIXED SIGNATURE; not built yet, it returns an error.
pub fn may_track(_c: &rusqlite::Connection, _user_id: i64, _project_id: i64) -> Result<bool> {
    Err(Error::internal("twb_projects::may_track is not built yet"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "projects");
    }
}
