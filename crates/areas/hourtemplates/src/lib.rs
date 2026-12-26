//! Area `hourtemplates`. Not built yet: see crates/areas/README.md.

use twb_core::Area;

pub fn area() -> Area {
    Area::new("hourtemplates")
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "hourtemplates");
    }
}
