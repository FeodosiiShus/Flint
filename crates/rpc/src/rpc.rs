#![forbid(
    clippy::excessive_nesting,
    clippy::mod_module_files,
    clippy::too_many_lines
)]
#![expect(
    clippy::unwrap_used,
    reason = "Older code, has to return errors instead"
)]
mod conn;
mod message_stream;
mod peer;

pub use conn::Connection;
pub use peer::*;
pub use proto;
pub use proto::{Receipt, TypedEnvelope, error::*};
mod macros;
#[cfg(test)]
mod rpc_tests;

#[cfg(feature = "gpui")]
mod proto_client;
#[cfg(feature = "gpui")]
pub use proto_client::*;

pub const PROTOCOL_VERSION: u32 = 68;
