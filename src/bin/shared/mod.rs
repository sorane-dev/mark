// SPDX-License-Identifier: MIT OR Apache-2.0

pub(crate) type CliError = Box<dyn std::error::Error + Send + Sync>;
pub(crate) type CliResult<T> = std::result::Result<T, CliError>;

#[allow(dead_code)]
pub(crate) mod assets;
#[allow(dead_code)]
pub(crate) mod options;
#[allow(dead_code)]
pub(crate) mod paths;
#[allow(dead_code)]
pub(crate) mod project_config;
#[allow(dead_code)]
pub(crate) mod theme;
