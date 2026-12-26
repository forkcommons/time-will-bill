//! Area `bills`. Not built yet: see crates/areas/README.md.

pub mod math;

use twb_core::Area;

pub fn area() -> Area {
    Area::new("bills")
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "bills");
    }
}
