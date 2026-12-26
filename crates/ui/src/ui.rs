//! # UI – Zed UI Primitives & Components
//!
//! This crate provides a set of UI primitives and components that are used to build all of the elements in Zed's UI.
//!
//! ## Related Crates:
//!
//! - [`ui_macros`] - proc_macros support for this crate
//! - `ui_input` - the single line input component
#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files
)]
#![expect(
    clippy::unwrap_used,
    reason = "Older code, has to return errors instead"
)]

pub mod component_prelude;
mod components;
pub mod prelude;
#[cfg(any(test, feature = "test-support"))]
pub mod standard_conformance;
mod styles;
mod traits;
pub mod utils;

pub use components::*;
pub use prelude::*;
pub use styles::*;
pub use traits::animation_ext::*;

#[cfg(test)]
mod coverage_tests;
