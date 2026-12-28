// SPDX-License-Identifier: MIT OR Apache-2.0

#![forbid(unsafe_code)]

#[path = "shared/mod.rs"]
mod cli_support;
#[path = "render/mod.rs"]
mod render;

fn main() -> std::process::ExitCode {
    render::main()
}
