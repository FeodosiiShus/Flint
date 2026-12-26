#![forbid(
    clippy::excessive_nesting,
    clippy::mod_module_files,
    clippy::too_many_lines
)]
#![expect(
    clippy::unwrap_used,
    reason = "Older code, has to return errors instead"
)]
pub mod bindable;
pub mod connection;
pub mod domain;
pub mod migrations;
pub mod savepoint;
pub mod statement;
pub mod thread_safe_connection;
pub mod typed_statements;
mod util;

#[cfg(test)]
mod sqlez_tests;

pub use anyhow;
