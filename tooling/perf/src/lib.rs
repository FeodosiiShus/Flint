//! Some constants and datatypes used in the Zed perf profiler. Should only be
//! consumed by the crate providing the matching macros.
//!
//! For usage documentation, see the docs on this crate's binary.
#![expect(
    clippy::unwrap_used,
    reason = "Older code, has to return errors instead"
)]

mod implementation;
pub use implementation::*;
