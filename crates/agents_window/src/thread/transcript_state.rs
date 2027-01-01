//! What a session switch takes out of the thread and puts back when the
//! switch fails: the transcript and everything that belongs to it alone.

use std::{collections::HashMap, path::PathBuf, rc::Rc};

use gpui::SharedString;

use super::{
    ChildSessions, ComputedDiff, ContextUsage, NamedImage, PendingPermission, PlanItem,
    StreamingText, ThreadEntry, ToolFailure, TurnStats, elicitation, kiro, transcript,
    transcript_tail,
};

pub(crate) struct TranscriptState {
    pub(super) entries: Vec<ThreadEntry>,
    pub(super) user_images: HashMap<usize, Vec<NamedImage>>,
    pub(super) user_image_numbers: HashMap<usize, Vec<usize>>,
    pub(super) attachments: transcript::AnswerAttachments,
    pub(super) turn_files: HashMap<usize, (PathBuf, Vec<ComputedDiff>)>,
    pub(super) plan: Vec<PlanItem>,
    pub(super) permissions: Vec<PendingPermission>,
    pub(super) elicitations: Vec<elicitation::Elicitation>,
    pub(super) children: ChildSessions,
    pub(super) context: Option<ContextUsage>,
    pub(super) context_percent: Option<f64>,
    pub(super) last_turn: Option<TurnStats>,
    pub(super) last_turn_failed: bool,
    pub(super) thoughts_may_be_open: bool,
    pub(super) streaming_text: Option<StreamingText>,
    pub(super) assistant_message_id: Option<String>,
    pub(super) reported_message: Option<(usize, Option<String>)>,
    pub(super) turn_credits: Option<f64>,
    pub(super) kiro: Option<kiro::KiroSessionSnapshot>,
    /// What the kept end of this session knows, kept until it arrived: it
    /// belongs to this session alone, and goes back with it when a switch
    /// fails.
    pub(super) kept_refusals: Vec<(SharedString, ToolFailure)>,
    pub(super) kept_marks: Vec<ThreadEntry>,
    pub(super) kept_turn_prompts: Vec<usize>,
    pub(super) kept_stopped_at: Option<usize>,
    pub(super) stored_tail: Option<Rc<[ThreadEntry]>>,
    /// The kept end as it was decoded, to be kept again unchanged while it
    /// is still showing: rebuilding it would truncate a stopped turn that
    /// was kept whole past the usual window.
    pub(super) stored_tail_as_kept: Option<transcript_tail::TranscriptTail>,
    pub(super) stored_turn_prompts: Vec<usize>,
    pub(super) stored_stopped_at: Option<usize>,
    pub(super) turn_prompt_entries: Vec<usize>,
    pub(super) replay_turn_open: bool,
}
