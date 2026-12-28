// SPDX-License-Identifier: MIT OR Apache-2.0

#![forbid(unsafe_code)]

#[cfg(not(target_arch = "wasm32"))]
#[path = "shared/mod.rs"]
mod cli_support;
#[cfg(not(target_arch = "wasm32"))]
#[path = "lsp/mod.rs"]
mod lsp;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    lsp::main()
}

#[cfg(target_arch = "wasm32")]
fn main() {
    panic!("sorane-lsp needs a native host");
}
