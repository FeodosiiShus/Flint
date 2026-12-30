use std::future::Future;

use agent_client_protocol_schema::v1::{self as schema, AGENT_METHOD_NAMES};
use anyhow::Result;
use serde_json::Value;

use crate::acp::{self, AcpConnection};

/// `session/delete`. A session the agent no longer has is as good as deleted.
pub(crate) fn request_delete(
    connection: &AcpConnection,
    session_id: &str,
) -> impl Future<Output = Result<()>> + use<> {
    let response = connection.request::<_, Value>(
        AGENT_METHOD_NAMES.session_delete,
        schema::DeleteSessionRequest::new(session_id.to_string()),
    );
    async move {
        match response.await {
            Ok(_) => Ok(()),
            Err(error) if acp::is_resource_not_found(&error) => Ok(()),
            Err(error) => Err(error),
        }
    }
}
