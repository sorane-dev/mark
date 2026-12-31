// SPDX-License-Identifier: MIT OR Apache-2.0

#![forbid(unsafe_code)]

#[cfg(not(target_arch = "wasm32"))]
#[path = "mcp/mod.rs"]
mod mcp;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    mcp::main()
}

#[cfg(target_arch = "wasm32")]
fn main() {
    panic!("sorane-mcp needs a native host");
}
