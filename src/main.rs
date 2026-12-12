//! Thin binary shell. All logic lives in the library crate (`abrevo::run`) so
//! unit tests compile once (same layout as lql).

fn main() {
    std::process::exit(abrevo::run());
}
