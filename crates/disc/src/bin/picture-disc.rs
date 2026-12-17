//! `picture-disc-rs`: the Rust build of `picture-disc`, side by side with the Python one
//! until cutover (docs/rust.md, "How the two live side by side").

fn main() {
    std::process::exit(disc::cli::main());
}
