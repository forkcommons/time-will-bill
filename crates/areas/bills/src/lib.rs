//! Area `bills`: invoices, their lines, the hours and costs on them, approval, the PDF, e-mail and
//! the private link.

pub mod approve;
pub mod calc;
pub mod create;
pub mod draft;
pub mod hours;
pub mod lines;
pub mod manage;
pub mod math;
pub mod numbering;
pub mod pdf;
pub mod send;
pub mod sent;
pub mod status;
pub mod store;
pub mod view;

pub use calc::recalculate;
pub use create::{NewBill, NewLine, create_bill};
pub use hours::{add_entries as add_unbilled, release_time};
pub use status::set as status;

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
