//! What a clicked web link leads to, shown in its menu.

use std::sync::Arc;

use gpui::Global;
use http_client::HttpClient;

/// The client previews are fetched with, where it is not the guarded one.
pub(crate) struct PreviewClient(pub(crate) Arc<dyn HttpClient>);

impl Global for PreviewClient {}
