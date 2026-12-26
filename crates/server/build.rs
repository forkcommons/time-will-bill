//! The screens are packed in from `web/dist`. Without this, building them later would not rebuild the program.
fn main() {
    println!("cargo:rerun-if-changed=../../web/dist");
}
