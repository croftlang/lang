//! Gives the WebAssembly build a 2 MiB stack instead of the linker's 1 MiB.
//!
//! The module keeps its own stack in its memory, apart from the engine's. With
//! 1 MiB, code nested deep enough fills the module's stack before the engine's
//! and runs off the start of memory: a trap, which crashes Node 18 outright.
//! With 2 MiB the engine's stack runs out first, so the page gets a
//! `RangeError` it can catch. It costs 1 MiB more memory when the module loads.
//! `tests/nesting.mjs` checks the size.

use std::env;

/// The module's stack size in bytes.
const STACK_SIZE: u32 = 2 * 1024 * 1024;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("wasm32") {
        return;
    }

    println!("cargo:rustc-link-arg-cdylib=-zstack-size={STACK_SIZE}");
}
