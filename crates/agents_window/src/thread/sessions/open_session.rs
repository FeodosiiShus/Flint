use std::{future::Future, path::Path, rc::Rc};

use agent_client_protocol_schema::v1::{self as schema, AGENT_METHOD_NAMES};
use anyhow::{Context as _, Result};
use futures::FutureExt as _;
use serde_json::{Value, json};

use super::super::{retry, working_folder};
use super::{AgentFeatures, INVALID_PARAMS, OpenedSession, PastSession, PresetChoices};
use crate::{
    acp::{AcpConnection, RpcError},
    harness::Harness,
};

/// Asks for a session with the first of `presets` that the agent takes, or else without any, and
/// says which it took.
pub(super) fn request_session(
    connection: &Rc<AcpConnection>,
    method: &'static str,
    params: serde_json::Result<Value>,
    presets: PresetChoices,
) -> impl Future<Output = Result<(Value, &'static [&'static str])>> + use<> {
    let mut attempts = presets.iter().copied().chain([&[][..]]);
    let send = move |connection: &AcpConnection, params: &Value, presets: &[&str]| {
        let mut params = params.clone();
        if !presets.is_empty() {
            params["_meta"]["kiro"]["policyPreset"] = json!(presets);
        }
        connection.request::<_, Value>(method, params).boxed_local()
    };
    // Sent now, so that the answer is waited for without the connection.
    let first = params.map(|params| {
        let presets = attempts.next().unwrap_or_default();
        (send(connection, &params, presets), params, presets)
    });
    let connection = Rc::downgrade(connection);
    async move {
        let (mut response, params, mut presets) = first?;
        loop {
            let error = match response.await {
                Ok(answer) => return Ok((answer, presets)),
                Err(error) => error,
            };
            let is_refused = error
                .downcast_ref::<RpcError>()
                .is_some_and(|error| error.code == INVALID_PARAMS);
            let (Some(next), Some(connection)) =
                (attempts.next().filter(|_| is_refused), connection.upgrade())
            else {
                return Err(error);
            };
            presets = next;
            response = send(&connection, &params, presets);
        }
    }
}

pub(super) fn request_new_session(
    harness: Harness,
    shell_folder_file: Option<&Path>,
    connection: &Rc<AcpConnection>,
    directory: &Path,
    meta: Option<schema::Meta>,
    presets: PresetChoices,
) -> impl Future<Output = Result<OpenedSession>> + use<> {
    let response = request_session(
        connection,
        AGENT_METHOD_NAMES.session_new,
        serde_json::to_value(schema::NewSessionRequest::new(directory).meta(meta)).map(|params| {
            working_folder::ask_for_shell_folder(
                retry::ask_for_retries(harness, params),
                shell_folder_file,
            )
        }),
        presets,
    );
    async move {
        let (raw, granted_presets) = response.await?;
        let session: schema::NewSessionResponse =
            serde_json::from_value(raw.clone()).context("reading the session/new response")?;
        Ok(OpenedSession {
            id: session.session_id,
            config_options: session.config_options,
            modes: session.modes,
            raw,
            granted_presets,
        })
    }
}

/// `session/load`, which replays the session, or else `session/resume`. An agent that offers
/// neither, as Kiro without a login, gets the first.
pub(super) fn request_stored_session(
    harness: Harness,
    shell_folder_file: Option<&Path>,
    connection: &Rc<AcpConnection>,
    features: &AgentFeatures,
    session: &PastSession,
    presets: PresetChoices,
) -> impl Future<Output = Result<OpenedSession>> + use<> {
    let id = schema::SessionId::new(session.id.to_string());
    let (method, params) = if features.load || !features.resume {
        (
            AGENT_METHOD_NAMES.session_load,
            serde_json::to_value(schema::LoadSessionRequest::new(
                id.clone(),
                session.cwd.clone(),
            )),
        )
    } else {
        (
            AGENT_METHOD_NAMES.session_resume,
            serde_json::to_value(schema::ResumeSessionRequest::new(
                id.clone(),
                session.cwd.clone(),
            )),
        )
    };
    let params = params.map(|params| {
        working_folder::ask_for_shell_folder(
            retry::ask_for_retries(harness, params),
            shell_folder_file,
        )
    });
    let response = request_session(connection, method, params, presets);
    async move {
        let (raw, granted_presets) = response.await?;
        let config_options = raw
            .get("configOptions")
            .cloned()
            .map(serde_json::from_value)
            .transpose()
            .context("reading the session's options")?;
        let modes = raw
            .get("modes")
            .cloned()
            .map(serde_json::from_value)
            .transpose()
            .context("reading the session's modes")?;
        Ok(OpenedSession {
            id,
            config_options,
            modes,
            raw,
            granted_presets,
        })
    }
}
