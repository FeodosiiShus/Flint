#![forbid(clippy::excessive_nesting, clippy::mod_module_files)]
#![expect(
    clippy::unwrap_used,
    reason = "Older code, has to return errors instead"
)]
#![cfg(any(target_os = "linux", target_os = "freebsd"))]
mod linux;

pub use linux::{current_platform, linux_platform};
