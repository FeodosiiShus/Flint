#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files
)]
#![cfg_attr(
    target_os = "macos",
    expect(
        clippy::unwrap_used,
        reason = "Older code, has to return errors instead"
    )
)]
#![cfg(any(target_os = "macos", target_os = "ios"))]
//! Shared Apple rendering and task dispatch for GPUI.
//!
//! This crate renders GPUI scenes directly with Metal on Apple platforms. It
//! owns GPU resources and shaders while leaving application lifecycle,
//! windowing, and input to each platform backend.

mod backdrop_blur;
mod dispatcher;
mod metal_atlas;
pub mod metal_renderer;

pub use dispatcher::{AppleActivity, AppleDispatcher};
