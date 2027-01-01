//! A user message the agent reports — replayed, sent from elsewhere, or an
//! echo of one that shows already.

use std::sync::Arc;

use agent_client_protocol_schema::v1::{self as schema, ContentBlock};
use base64::Engine as _;
use gpui::{Image, ImageFormat};
use serde_json::Value;
use util::ResultExt as _;

use super::{
    super::{AgentThread, ThreadEntry, message_queue::NamedImage, text_of},
    COMPACTED_NOTICE, STOPPED_NOTICE,
};
use crate::{
    harness::Harness,
    thread::claude::{self, ReplayedText},
};

pub(super) fn user_image(content: &ContentBlock) -> Option<Arc<Image>> {
    let ContentBlock::Image(image) = content else {
        return None;
    };
    let format = ImageFormat::from_mime_type(&image.mime_type)?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(image.data.as_bytes())
        .log_err()?;
    Some(Arc::new(Image::from_bytes(format, bytes)))
}

impl AgentThread {
    /// Shows a user message the agent reports: replayed, sent from
    /// elsewhere, or an echo of one that shows already.
    pub(in crate::thread) fn apply_user_message(&mut self, chunk: schema::ContentChunk) {
        if let Some(text) = text_of(&chunk.content)
            && text.trim().is_empty()
        {
            return;
        }
        let id = chunk
            .message_id
            .as_ref()
            .map(|id| id.0.to_string())
            .or_else(|| super::super::kiro::message_id_of(chunk.meta.as_ref()));
        let continues_echo = id.is_some() && self.echoed_message_id == id;
        let echoed = self
            .sent_messages
            .iter()
            .find(|sent| sent.holds(&chunk.content))
            .map(|sent| sent.entry);
        if continues_echo || echoed.is_some() {
            self.echoed_message_id = id;
            self.note_kiro_user_message(chunk.meta.as_ref(), echoed.flatten());
            return;
        }
        let is_background_report = self.harness == Harness::Omp
            && !self.omp.in_terminal
            && (self.loading.is_none()
                || text_of(&chunk.content).is_some_and(|text| self.reports_omp_job(&text)));
        if is_background_report {
            if let Some(text) = text_of(&chunk.content) {
                self.settle_reported_subagents(&text);
                self.settle_reported_job(&text);
                self.push_notice(text.trim().to_string(), false);
            }
            return;
        }
        if let Some(image) = user_image(&chunk.content) {
            if self.continues_reported_message(&id) {
                if let Some(ThreadEntry::User { .. }) = self.entries.last() {
                    let index = self.entries.len().saturating_sub(1);
                    let mut images = self
                        .entries
                        .user_images(index)
                        .map(<[_]>::to_vec)
                        .unwrap_or_default();
                    images.push(NamedImage::new(image));
                    self.entries.set_user_pictures(index, images);
                }
            } else {
                self.reported_message = Some((self.entries.len(), id));
                self.push_user_entry("");
                let index = self.entries.len().saturating_sub(1);
                if !Self::is_steered_user_chunk(chunk.meta.as_ref()) {
                    self.note_replayed_prompt(index);
                }
                self.entries
                    .set_user_pictures(index, vec![NamedImage::new(image)]);
            }
            self.note_kiro_user_message(chunk.meta.as_ref(), None);
            return;
        }
        if let Some(text) = text_of(&chunk.content) {
            if self.harness == Harness::ClaudeCode && self.loading.is_some() {
                self.apply_replayed_claude_message(&text, id, chunk.meta.as_ref());
            } else {
                self.add_reported_message(&text, id, chunk.meta.as_ref());
            }
        }
        self.note_kiro_user_message(chunk.meta.as_ref(), None);
    }

    fn apply_replayed_claude_message(
        &mut self,
        text: &str,
        id: Option<String>,
        meta: Option<&serde_json::Map<String, Value>>,
    ) {
        let typed_before = if let Some(ThreadEntry::User { text }) = self.entries.last()
            && self.continues_reported_message(&id)
        {
            text.as_ref()
        } else {
            ""
        };
        match claude::replayed_text(text, &self.directory, typed_before) {
            ReplayedText::Typed(typed) if typed.is_empty() => {}
            ReplayedText::Typed(typed) => self.add_reported_message(&typed, id, meta),
            ReplayedText::Interrupted => self.push_notice(STOPPED_NOTICE, false),
            ReplayedText::CompactionSummary => self.push_notice(COMPACTED_NOTICE, false),
        }
    }

    fn continues_reported_message(&self, id: &Option<String>) -> bool {
        let last = self.entries.len().checked_sub(1);
        self.reported_message
            .as_ref()
            .is_some_and(|(entry, reported)| Some(*entry) == last && reported == id)
    }

    fn add_reported_message(
        &mut self,
        text: &str,
        id: Option<String>,
        meta: Option<&serde_json::Map<String, Value>>,
    ) {
        if self.continues_reported_message(&id)
            && let Some(ThreadEntry::User { text: existing }) = self.entries.last_mut()
        {
            *existing = format!("{existing}{text}").into();
        } else {
            self.reported_message = Some((self.entries.len(), id));
            self.push_user_entry(text.to_string());
            // A replayed message starts a turn here, in the replayed
            // entries, so the next kept end knows it — unless a turn is
            // still open in the replay, into which it was steered, or the
            // agent marks the message itself as steering.
            if !Self::is_steered_user_chunk(meta) {
                self.note_replayed_prompt(self.entries.len().saturating_sub(1));
            }
        }
    }
}
