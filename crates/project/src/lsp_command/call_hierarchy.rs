use std::{ops::Range, path::Path, sync::Arc};

use anyhow::{Context as _, Result};
use async_trait::async_trait;
use client::proto::{self, PeerId};
use gpui::{App, AsyncApp, Entity, TaskExt as _};
use language::{
    Anchor, Bias, Buffer, OffsetRangeExt, PointUtf16, SymbolKind, ToPointUtf16, lsp_to_symbol_kind,
    proto::serialize_anchor, range_from_lsp, range_to_lsp, symbol_kind_to_lsp,
};
use lsp::{AdapterServerCapabilities, LanguageServer, LanguageServerId};
use text::BufferId;

use crate::{
    Location,
    lsp_command::{
        LspCommand, deserialize_anchor, deserialize_version, file_path_to_lsp_url,
        make_lsp_text_document_position, serialize_version,
    },
    lsp_store::LspStore,
};

#[derive(Debug, Clone)]
pub struct CallHierarchyItem {
    pub buffer: Entity<Buffer>,
    pub server_id: LanguageServerId,
    pub name: String,
    pub kind: lsp::SymbolKind,
    pub detail: Option<String>,
    pub range: Range<Anchor>,
    pub selection_range: Range<Anchor>,
    pub data: Option<serde_json::Value>,
}

#[derive(Debug, Clone)]
pub struct PrepareCallHierarchy {
    pub position: PointUtf16,
}

async fn call_hierarchy_item_from_lsp(
    item: lsp::CallHierarchyItem,
    server_id: LanguageServerId,
    lsp_store: &Entity<LspStore>,
    cx: &mut AsyncApp,
) -> Result<CallHierarchyItem> {
    let buffer = lsp_store
        .update(cx, |lsp_store, cx| {
            lsp_store.open_local_buffer_via_lsp(item.uri, server_id, cx)
        })
        .await?;
    let (range, selection_range) = buffer.read_with(cx, |buffer, _| {
        (
            anchor_range_from_lsp(item.range, buffer),
            anchor_range_from_lsp(item.selection_range, buffer),
        )
    });
    Ok(CallHierarchyItem {
        buffer,
        server_id,
        name: item.name,
        kind: item.kind,
        detail: item.detail,
        range,
        selection_range,
        data: item.data,
    })
}

fn anchor_range_from_lsp(range: lsp::Range, buffer: &Buffer) -> Range<Anchor> {
    let range = range_from_lsp(range);
    let start = buffer.clip_point_utf16(range.start, Bias::Left);
    let end = buffer.clip_point_utf16(range.end, Bias::Left);
    buffer.anchor_after(start)..buffer.anchor_before(end)
}

fn call_hierarchy_item_to_lsp(
    item: &CallHierarchyItem,
    path: &Path,
    buffer: &Buffer,
) -> Result<lsp::CallHierarchyItem> {
    Ok(lsp::CallHierarchyItem {
        name: item.name.clone(),
        kind: item.kind,
        tags: None,
        detail: item.detail.clone(),
        uri: file_path_to_lsp_url(path)?,
        range: range_to_lsp(item.range.to_point_utf16(buffer))?,
        selection_range: range_to_lsp(item.selection_range.to_point_utf16(buffer))?,
        data: item.data.clone(),
    })
}

fn call_hierarchy_item_to_proto(
    item: &CallHierarchyItem,
    buffer_id: BufferId,
) -> proto::CallHierarchyItem {
    proto::CallHierarchyItem {
        name: item.name.clone(),
        kind: lsp_to_symbol_kind(item.kind).to_proto(),
        detail: item.detail.clone(),
        buffer_id: buffer_id.into(),
        server_id: item.server_id.to_proto(),
        range_start: Some(serialize_anchor(&item.range.start)),
        range_end: Some(serialize_anchor(&item.range.end)),
        selection_range_start: Some(serialize_anchor(&item.selection_range.start)),
        selection_range_end: Some(serialize_anchor(&item.selection_range.end)),
        data: item.data.as_ref().map(|data| data.to_string().into_bytes()),
    }
}

fn call_hierarchy_item_response_to_proto(
    item: &CallHierarchyItem,
    lsp_store: &mut LspStore,
    peer_id: PeerId,
    cx: &mut App,
) -> proto::CallHierarchyItem {
    lsp_store
        .buffer_store()
        .update(cx, |buffer_store, cx| {
            buffer_store.create_buffer_for_peer(&item.buffer, peer_id, cx)
        })
        .detach_and_log_err(cx);
    let buffer_id = item.buffer.read(cx).remote_id();
    call_hierarchy_item_to_proto(item, buffer_id)
}

fn call_hierarchy_item_fields_from_proto(
    item: proto::CallHierarchyItem,
    buffer: Entity<Buffer>,
) -> Result<CallHierarchyItem> {
    let range = item
        .range_start
        .and_then(deserialize_anchor)
        .zip(item.range_end.and_then(deserialize_anchor))
        .context("invalid item range")?;
    let selection_range = item
        .selection_range_start
        .and_then(deserialize_anchor)
        .zip(item.selection_range_end.and_then(deserialize_anchor))
        .context("invalid item selection range")?;
    Ok(CallHierarchyItem {
        buffer,
        server_id: LanguageServerId::from_proto(item.server_id),
        name: item.name,
        kind: symbol_kind_to_lsp(SymbolKind::from_proto(item.kind)),
        detail: item.detail,
        range: range.0..range.1,
        selection_range: selection_range.0..selection_range.1,
        data: item
            .data
            .map(|data| serde_json::from_slice(&data))
            .transpose()?,
    })
}

async fn call_hierarchy_item_from_proto(
    item: proto::CallHierarchyItem,
    lsp_store: &Entity<LspStore>,
    cx: &mut AsyncApp,
) -> Result<CallHierarchyItem> {
    let buffer_id = BufferId::new(item.buffer_id)?;
    let buffer = lsp_store
        .update(cx, |lsp_store, cx| {
            lsp_store.wait_for_remote_buffer(buffer_id, cx)
        })
        .await?;
    let item = call_hierarchy_item_fields_from_proto(item, buffer)?;
    item.buffer
        .update(cx, |buffer, _| {
            buffer.wait_for_anchors([
                item.range.start,
                item.range.end,
                item.selection_range.start,
                item.selection_range.end,
            ])
        })
        .await?;
    Ok(item)
}

#[async_trait(?Send)]
impl LspCommand for PrepareCallHierarchy {
    type Response = Vec<CallHierarchyItem>;
    type LspRequest = lsp::request::CallHierarchyPrepare;
    type ProtoRequest = proto::PrepareCallHierarchy;

    fn display_name(&self) -> &str {
        "Prepare call hierarchy"
    }

    fn check_capabilities(&self, capabilities: AdapterServerCapabilities) -> bool {
        capabilities
            .server_capabilities
            .call_hierarchy_provider
            .as_ref()
            .is_some_and(|capability| match capability {
                lsp::CallHierarchyServerCapability::Simple(supported) => *supported,
                lsp::CallHierarchyServerCapability::Options(_) => true,
            })
    }

    fn to_lsp(
        &self,
        path: &Path,
        _: &Buffer,
        _: &Arc<LanguageServer>,
        _: &App,
    ) -> Result<lsp::CallHierarchyPrepareParams> {
        Ok(lsp::CallHierarchyPrepareParams {
            text_document_position_params: make_lsp_text_document_position(path, self.position)?,
            work_done_progress_params: lsp::WorkDoneProgressParams::default(),
        })
    }

    async fn response_from_lsp(
        self,
        message: Option<Vec<lsp::CallHierarchyItem>>,
        lsp_store: Entity<LspStore>,
        _buffer: Entity<Buffer>,
        server_id: LanguageServerId,
        mut cx: AsyncApp,
    ) -> Result<Vec<CallHierarchyItem>> {
        let mut items = Vec::new();
        for item in message.unwrap_or_default() {
            items.push(call_hierarchy_item_from_lsp(item, server_id, &lsp_store, &mut cx).await?);
        }
        Ok(items)
    }

    fn to_proto(&self, project_id: u64, buffer: &Buffer) -> proto::PrepareCallHierarchy {
        proto::PrepareCallHierarchy {
            project_id,
            buffer_id: buffer.remote_id().into(),
            position: Some(serialize_anchor(&buffer.anchor_before(self.position))),
            version: serialize_version(&buffer.version()),
        }
    }

    async fn from_proto(
        message: proto::PrepareCallHierarchy,
        _: Entity<LspStore>,
        buffer: Entity<Buffer>,
        mut cx: AsyncApp,
    ) -> Result<Self> {
        let position = message
            .position
            .and_then(deserialize_anchor)
            .context("invalid position")?;
        buffer
            .update(&mut cx, |buffer, _| {
                buffer.wait_for_version(deserialize_version(&message.version))
            })
            .await?;
        Ok(Self {
            position: buffer.read_with(&cx, |buffer, _| position.to_point_utf16(buffer)),
        })
    }

    fn response_to_proto(
        response: Vec<CallHierarchyItem>,
        lsp_store: &mut LspStore,
        peer_id: PeerId,
        _: &clock::Global,
        cx: &mut App,
    ) -> Result<proto::PrepareCallHierarchyResponse> {
        Ok(proto::PrepareCallHierarchyResponse {
            items: response
                .iter()
                .map(|item| call_hierarchy_item_response_to_proto(item, lsp_store, peer_id, cx))
                .collect(),
        })
    }

    async fn response_from_proto(
        self,
        message: proto::PrepareCallHierarchyResponse,
        lsp_store: Entity<LspStore>,
        _: Entity<Buffer>,
        mut cx: AsyncApp,
    ) -> Result<Vec<CallHierarchyItem>> {
        let mut items = Vec::new();
        for item in message.items {
            items.push(call_hierarchy_item_from_proto(item, &lsp_store, &mut cx).await?);
        }
        Ok(items)
    }

    fn buffer_id_from_proto(message: &proto::PrepareCallHierarchy) -> Result<BufferId> {
        BufferId::new(message.buffer_id)
    }
}

#[derive(Debug, Clone)]
pub struct IncomingCall {
    pub from: CallHierarchyItem,
    pub from_ranges: Vec<Location>,
}

#[derive(Debug, Clone)]
pub struct OutgoingCall {
    pub to: CallHierarchyItem,
    pub from_ranges: Vec<Location>,
}

#[derive(Debug, Clone)]
pub struct GetIncomingCalls {
    pub item: CallHierarchyItem,
}

fn location_to_proto(
    location: &Location,
    lsp_store: &mut LspStore,
    peer_id: PeerId,
    cx: &mut App,
) -> proto::Location {
    lsp_store
        .buffer_store()
        .update(cx, |buffer_store, cx| {
            buffer_store.create_buffer_for_peer(&location.buffer, peer_id, cx)
        })
        .detach_and_log_err(cx);
    proto::Location {
        buffer_id: location.buffer.read(cx).remote_id().into(),
        start: Some(serialize_anchor(&location.range.start)),
        end: Some(serialize_anchor(&location.range.end)),
    }
}

async fn location_from_proto(
    location: proto::Location,
    lsp_store: &Entity<LspStore>,
    cx: &mut AsyncApp,
) -> Result<Location> {
    let buffer_id = BufferId::new(location.buffer_id)?;
    let buffer = lsp_store
        .update(cx, |lsp_store, cx| {
            lsp_store.wait_for_remote_buffer(buffer_id, cx)
        })
        .await?;
    let start = location
        .start
        .and_then(deserialize_anchor)
        .context("missing location start")?;
    let end = location
        .end
        .and_then(deserialize_anchor)
        .context("missing location end")?;
    buffer
        .update(cx, |buffer, _| buffer.wait_for_anchors([start, end]))
        .await?;
    Ok(Location {
        buffer,
        range: start..end,
    })
}

#[async_trait(?Send)]
impl LspCommand for GetIncomingCalls {
    type Response = Vec<IncomingCall>;
    type LspRequest = lsp::request::CallHierarchyIncomingCalls;
    type ProtoRequest = proto::GetIncomingCalls;

    fn display_name(&self) -> &str {
        "Get incoming calls"
    }

    /// Follow-up requests operate on a server-issued item, so the server's support is
    /// already proven and no capability gate applies.
    fn check_capabilities(&self, _: AdapterServerCapabilities) -> bool {
        true
    }

    fn to_lsp(
        &self,
        path: &Path,
        buffer: &Buffer,
        _: &Arc<LanguageServer>,
        _: &App,
    ) -> Result<lsp::CallHierarchyIncomingCallsParams> {
        Ok(lsp::CallHierarchyIncomingCallsParams {
            item: call_hierarchy_item_to_lsp(&self.item, path, buffer)?,
            work_done_progress_params: lsp::WorkDoneProgressParams::default(),
            partial_result_params: lsp::PartialResultParams::default(),
        })
    }

    async fn response_from_lsp(
        self,
        message: Option<Vec<lsp::CallHierarchyIncomingCall>>,
        lsp_store: Entity<LspStore>,
        _buffer: Entity<Buffer>,
        server_id: LanguageServerId,
        mut cx: AsyncApp,
    ) -> Result<Vec<IncomingCall>> {
        let mut calls = Vec::new();
        for call in message.unwrap_or_default() {
            let from =
                call_hierarchy_item_from_lsp(call.from, server_id, &lsp_store, &mut cx).await?;
            let from_ranges = from.buffer.read_with(&cx, |buffer, _| {
                call.from_ranges
                    .into_iter()
                    .map(|range| Location {
                        buffer: from.buffer.clone(),
                        range: anchor_range_from_lsp(range, buffer),
                    })
                    .collect()
            });
            calls.push(IncomingCall { from, from_ranges });
        }
        Ok(calls)
    }

    fn to_proto(&self, project_id: u64, buffer: &Buffer) -> proto::GetIncomingCalls {
        proto::GetIncomingCalls {
            project_id,
            buffer_id: buffer.remote_id().into(),
            item: Some(call_hierarchy_item_to_proto(&self.item, buffer.remote_id())),
            version: serialize_version(&buffer.version()),
        }
    }

    async fn from_proto(
        message: proto::GetIncomingCalls,
        _lsp_store: Entity<LspStore>,
        buffer: Entity<Buffer>,
        mut cx: AsyncApp,
    ) -> Result<Self> {
        buffer
            .update(&mut cx, |buffer, _| {
                buffer.wait_for_version(deserialize_version(&message.version))
            })
            .await?;
        Ok(Self {
            item: call_hierarchy_item_fields_from_proto(
                message.item.context("missing item")?,
                buffer,
            )?,
        })
    }

    fn response_to_proto(
        response: Vec<IncomingCall>,
        lsp_store: &mut LspStore,
        peer_id: PeerId,
        _buffer_version: &clock::Global,
        cx: &mut App,
    ) -> Result<proto::GetIncomingCallsResponse> {
        Ok(proto::GetIncomingCallsResponse {
            calls: response
                .into_iter()
                .map(|call| proto::CallHierarchyIncomingCall {
                    from: Some(call_hierarchy_item_response_to_proto(
                        &call.from, lsp_store, peer_id, cx,
                    )),
                    from_ranges: call
                        .from_ranges
                        .iter()
                        .map(|location| location_to_proto(location, lsp_store, peer_id, cx))
                        .collect(),
                })
                .collect(),
        })
    }

    async fn response_from_proto(
        self,
        message: proto::GetIncomingCallsResponse,
        lsp_store: Entity<LspStore>,
        _buffer: Entity<Buffer>,
        mut cx: AsyncApp,
    ) -> Result<Vec<IncomingCall>> {
        let mut calls = Vec::new();
        for call in message.calls {
            let from = call_hierarchy_item_from_proto(
                call.from.context("missing from")?,
                &lsp_store,
                &mut cx,
            )
            .await?;
            let mut from_ranges = Vec::new();
            for location in call.from_ranges {
                from_ranges.push(location_from_proto(location, &lsp_store, &mut cx).await?);
            }
            calls.push(IncomingCall { from, from_ranges });
        }
        Ok(calls)
    }

    fn buffer_id_from_proto(message: &proto::GetIncomingCalls) -> Result<BufferId> {
        BufferId::new(message.buffer_id)
    }
}

#[derive(Debug, Clone)]
pub struct GetOutgoingCalls {
    pub item: CallHierarchyItem,
}

#[async_trait(?Send)]
impl LspCommand for GetOutgoingCalls {
    type Response = Vec<OutgoingCall>;
    type LspRequest = lsp::request::CallHierarchyOutgoingCalls;
    type ProtoRequest = proto::GetOutgoingCalls;

    fn display_name(&self) -> &str {
        "Get outgoing calls"
    }

    /// Follow-up requests operate on a server-issued item, so the server's support is
    /// already proven and no capability gate applies.
    fn check_capabilities(&self, _: AdapterServerCapabilities) -> bool {
        true
    }

    fn to_lsp(
        &self,
        path: &Path,
        buffer: &Buffer,
        _: &Arc<LanguageServer>,
        _: &App,
    ) -> Result<lsp::CallHierarchyOutgoingCallsParams> {
        Ok(lsp::CallHierarchyOutgoingCallsParams {
            item: call_hierarchy_item_to_lsp(&self.item, path, buffer)?,
            work_done_progress_params: lsp::WorkDoneProgressParams::default(),
            partial_result_params: lsp::PartialResultParams::default(),
        })
    }

    async fn response_from_lsp(
        self,
        message: Option<Vec<lsp::CallHierarchyOutgoingCall>>,
        lsp_store: Entity<LspStore>,
        buffer: Entity<Buffer>,
        server_id: LanguageServerId,
        mut cx: AsyncApp,
    ) -> Result<Vec<OutgoingCall>> {
        let mut calls = Vec::new();
        for call in message.unwrap_or_default() {
            let to = call_hierarchy_item_from_lsp(call.to, server_id, &lsp_store, &mut cx).await?;
            let from_ranges = buffer.read_with(&cx, |queried_buffer, _| {
                call.from_ranges
                    .into_iter()
                    .map(|range| Location {
                        buffer: buffer.clone(),
                        range: anchor_range_from_lsp(range, queried_buffer),
                    })
                    .collect()
            });
            calls.push(OutgoingCall { to, from_ranges });
        }
        Ok(calls)
    }

    fn to_proto(&self, project_id: u64, buffer: &Buffer) -> proto::GetOutgoingCalls {
        proto::GetOutgoingCalls {
            project_id,
            buffer_id: buffer.remote_id().into(),
            item: Some(call_hierarchy_item_to_proto(&self.item, buffer.remote_id())),
            version: serialize_version(&buffer.version()),
        }
    }

    async fn from_proto(
        message: proto::GetOutgoingCalls,
        _lsp_store: Entity<LspStore>,
        buffer: Entity<Buffer>,
        mut cx: AsyncApp,
    ) -> Result<Self> {
        buffer
            .update(&mut cx, |buffer, _| {
                buffer.wait_for_version(deserialize_version(&message.version))
            })
            .await?;
        Ok(Self {
            item: call_hierarchy_item_fields_from_proto(
                message.item.context("missing item")?,
                buffer,
            )?,
        })
    }

    fn response_to_proto(
        response: Vec<OutgoingCall>,
        lsp_store: &mut LspStore,
        peer_id: PeerId,
        _buffer_version: &clock::Global,
        cx: &mut App,
    ) -> Result<proto::GetOutgoingCallsResponse> {
        Ok(proto::GetOutgoingCallsResponse {
            calls: response
                .into_iter()
                .map(|call| proto::CallHierarchyOutgoingCall {
                    to: Some(call_hierarchy_item_response_to_proto(
                        &call.to, lsp_store, peer_id, cx,
                    )),
                    from_ranges: call
                        .from_ranges
                        .iter()
                        .map(|location| location_to_proto(location, lsp_store, peer_id, cx))
                        .collect(),
                })
                .collect(),
        })
    }

    async fn response_from_proto(
        self,
        message: proto::GetOutgoingCallsResponse,
        lsp_store: Entity<LspStore>,
        _buffer: Entity<Buffer>,
        mut cx: AsyncApp,
    ) -> Result<Vec<OutgoingCall>> {
        let mut calls = Vec::new();
        for call in message.calls {
            let to =
                call_hierarchy_item_from_proto(call.to.context("missing to")?, &lsp_store, &mut cx)
                    .await?;
            let mut from_ranges = Vec::new();
            for location in call.from_ranges {
                from_ranges.push(location_from_proto(location, &lsp_store, &mut cx).await?);
            }
            calls.push(OutgoingCall { to, from_ranges });
        }
        Ok(calls)
    }

    fn buffer_id_from_proto(message: &proto::GetOutgoingCalls) -> Result<BufferId> {
        BufferId::new(message.buffer_id)
    }
}
