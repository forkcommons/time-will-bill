//! Area `portal`. Not built yet: see crates/areas/README.md.
//! The client portal notices (`client_notifications`) have their one writer here.

pub mod notifications;

use twb_core::Area;

pub fn area() -> Area {
    Area::new("portal")
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "portal");
    }
}
