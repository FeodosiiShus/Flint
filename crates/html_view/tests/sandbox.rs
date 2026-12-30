//! Loads a page that tries everything it must not do into a real window, against a local server
//! and local files. The test platform of GPUI has no web view, so only this shows that it holds.
//!
//! AppKit needs the main thread, so this binary has no libtest harness. It speaks the part of
//! libtest's command line that nextest and `cargo test` use, and runs every test in a process of
//! its own.
#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]

use std::process::ExitCode;

#[cfg(target_os = "macos")]
#[path = "sandbox/macos.rs"]
mod macos;

fn main() -> ExitCode {
    #[cfg(target_os = "macos")]
    return macos::run();
    #[cfg(not(target_os = "macos"))]
    ExitCode::SUCCESS
}
