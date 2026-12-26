#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]
#![expect(
    clippy::unwrap_used,
    reason = "Older code, has to return errors instead"
)]
#[cfg(not(target_os = "windows"))]
mod install_cli_binary;
mod register_zed_scheme;

#[cfg(not(target_os = "windows"))]
pub use install_cli_binary::{InstallCliBinary, install_cli_binary};
pub use register_zed_scheme::{RegisterZedScheme, register_zed_scheme};
