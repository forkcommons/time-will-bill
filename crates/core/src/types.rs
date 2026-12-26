//! TypeScript types from Rust. An area writes, in a test or in its `lib.rs`:
//!
//! ```ignore
//! twb_core::export_types!("goals", Goal, GoalInput);
//! ```
//!
//! `cargo test -p twb-goals export_types` writes `web/src/areas/goals/types/*.ts`.

use std::path::PathBuf;

pub fn config(area: &str) -> ts_rs::Config {
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/src/areas")
        .join(area)
        .join("types");
    // ids and counts are numbers in JSON.
    ts_rs::Config::new()
        .with_out_dir(out)
        .with_large_int("number")
}

#[macro_export]
macro_rules! export_types {
    ($area:literal, $($ty:ty),+ $(,)?) => {
        #[cfg(test)]
        #[test]
        fn export_types() {
            let config = $crate::types::config($area);
            $(<$ty as $crate::ts_rs::TS>::export_all(&config).expect("write the types");)+
        }
    };
}
