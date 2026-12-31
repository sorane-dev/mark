// SPDX-License-Identifier: MIT OR Apache-2.0

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

#[cfg(not(target_arch = "wasm32"))]
#[path = "shared/mod.rs"]
mod cli_support;
#[cfg(not(target_arch = "wasm32"))]
#[path = "preview/mod.rs"]
mod preview;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    match preview::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("sorane-preview: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn main() {
    panic!("sorane-preview needs a native host");
}
