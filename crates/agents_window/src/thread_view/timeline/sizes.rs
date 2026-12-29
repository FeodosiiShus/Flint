//! Reads ahead how large the pictures are that entries came with, so that their rows have the
//! right height before they are first drawn. Names in the text of an answer are only known once
//! its row is drawn, and are read with their card.

use std::collections::{HashSet, VecDeque};

use gpui::{Global, WeakEntity};
use workspace::AppState;

use super::*;
use crate::thread::FileSource;

/// The pictures that wait to be read, one at a time, and those that were tried.
#[derive(Default)]
struct SizeReads {
    tried: HashSet<u64>,
    waiting: VecDeque<(u64, FileSource, WeakEntity<Timeline>, usize)>,
    reading: Option<gpui::Task<()>>,
}

impl Global for SizeReads {}

impl Timeline {
    pub(super) fn read_picture_sizes(&mut self, event: &ThreadEvent, cx: &mut Context<Self>) {
        let count = self.thread.read(cx).shown_entries().len();
        let rows = match event {
            ThreadEvent::NewEntry(row) => row.saturating_sub(1)..row + 1,
            ThreadEvent::EntryUpdated(row) => *row..row + 1,
            ThreadEvent::EntriesReset => 0..count,
            ThreadEvent::TurnFinished => count.saturating_sub(1)..count,
            _ => return,
        };
        for row in rows.start..rows.end.min(count) {
            for file in self.written_files(row, cx) {
                if let Some(key) = file_cards::unsized_picture(&file, cx)
                    && cx.default_global::<SizeReads>().tried.insert(key)
                {
                    let waiting = (key, file.source, cx.weak_entity(), row);
                    cx.default_global::<SizeReads>().waiting.push_back(waiting);
                }
            }
        }
        start_reading(cx);
    }

    /// The files the entry came with, once they are no longer being written.
    fn written_files(&self, row: usize, cx: &App) -> Vec<AgentFile> {
        let thread = self.thread.read(cx);
        let is_typing = matches!(thread.status, ThreadStatus::Working { .. })
            && row + 1 == thread.shown_entries().len();
        let files: Vec<AgentFile> = match thread.shown_entries().get(row) {
            Some(ThreadEntry::Assistant { text, .. }) if !is_typing => {
                let mut files = thread.answer_files(row).to_vec();
                // Only a text with a dot can name a file.
                if text.contains('.') {
                    files.extend(file_cards::files_in_text(text, thread.working_directory()));
                }
                files
            }
            Some(ThreadEntry::Tool(tool))
                if !matches!(
                    tool.status,
                    ToolCallStatus::Pending | ToolCallStatus::InProgress
                ) =>
            {
                let sent = tool.reading(ToolEntry::sent_files);
                tool.files.iter().chain(sent.iter()).cloned().collect()
            }
            _ => Vec::new(),
        };
        if files.is_empty() {
            return files;
        }
        file_cards::resolved(files, thread.working_directory()).to_vec()
    }
}

fn start_reading(cx: &mut App) {
    let Some(app_state) = AppState::try_global(cx) else {
        return;
    };
    let reads = cx.default_global::<SizeReads>();
    if reads.reading.is_some() || reads.waiting.is_empty() {
        return;
    }
    let task = cx.spawn(async move |cx| {
        loop {
            let Some((key, source, timeline, row)) =
                cx.update_global(|reads: &mut SizeReads, _| {
                    let next = reads.waiting.pop_front();
                    if next.is_none() {
                        reads.reading = None;
                    }
                    next
                })
            else {
                return;
            };
            let fs = app_state.fs.clone();
            let size = cx.background_spawn(file_cards::read_size(source, fs)).await;
            if let Some(size) = size {
                cx.update(|cx| {
                    file_cards::remember_size(key, size, cx);
                    timeline
                        .update(cx, |timeline, cx| {
                            // A row that was measured with a line measures again.
                            timeline.list.remeasure_items(row..row + 1);
                            cx.notify();
                        })
                        .ok();
                });
            }
        }
    });
    cx.default_global::<SizeReads>().reading = Some(task);
}
