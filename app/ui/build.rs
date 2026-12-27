//! Compilation de l'interface Slint (`main.slint`) en Rust.

fn main() {
    slint_build::compile("main.slint").expect("compilation de main.slint");
}
