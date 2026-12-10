//! Compile-time check of the forbidden-advice list.
//!
//! The guard compiles `eval/forbidden.toml` into the binary (`include_str!`). This script
//! runs the same parser and self-test over it first, so a rule that does not compile,
//! misses its own bad example or trips a clean sentence fails the build instead of
//! leaving the guard without its rules at runtime.

#[allow(dead_code)]
#[path = "src/forbidden.rs"]
mod forbidden;

fn main() {
    let path = "../../eval/forbidden.toml";
    println!("cargo:rerun-if-changed={path}");
    println!("cargo:rerun-if-changed=src/forbidden.rs");
    let src = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => panic!("tm-guard: cannot read {path}: {e}"),
    };
    let list = match forbidden::Forbidden::parse(&src) {
        Ok(l) => l,
        Err(e) => panic!("tm-guard: {path} does not parse: {e}"),
    };
    let problems = list.self_test();
    if !problems.is_empty() {
        panic!(
            "tm-guard: {path} fails its self-test:\n  {}",
            problems.join("\n  ")
        );
    }
}
