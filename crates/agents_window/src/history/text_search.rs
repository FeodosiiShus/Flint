//! Finds sessions by what was said in them, in the ends of the conversations that
//! `thread_store` keeps. The rest of a conversation is only with its agent.

use std::sync::Arc;

use anyhow::Result;
use futures::{FutureExt as _, future::Shared};
use gpui::{AppContext as _, Context, SharedString, Task, Window};
use util::ResultExt as _;

use super::HistoryView;
use crate::{
    sidebar::fuzzy_match_positions, thread::transcript_tail::TranscriptTail, thread_store::ThreadId,
};

/// How much of a message an excerpt shows before and from the match. Little before it, since a
/// narrow list cuts the end of the line off.
const CHARACTERS_BEFORE: usize = 16;
const CHARACTERS_FROM: usize = 100;

pub(super) type LoadedTexts = Shared<Task<Result<Arc<Texts>, SharedString>>>;

#[derive(Default)]
pub(super) struct Texts {
    /// Each message on one line, the earliest first.
    sessions: Vec<(ThreadId, Vec<SharedString>)>,
    unreadable: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Excerpt {
    pub text: SharedString,
    pub highlight_positions: Vec<usize>,
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(super) fn excerpt(message: &str, query: &str) -> Option<Excerpt> {
    let positions = fuzzy_match_positions(query, message)?;
    let first = *positions.first()?;
    let start = message
        .get(..first)?
        .char_indices()
        .rev()
        .take(CHARACTERS_BEFORE)
        .last()
        .map_or(first, |(offset, _)| offset);
    let start = if start < first && message.get(start..)?.starts_with(' ') {
        start + 1
    } else {
        start
    };
    let end = message
        .get(first..)?
        .char_indices()
        .nth(CHARACTERS_FROM)
        .map_or(message.len(), |(offset, _)| first + offset);
    let ellipsis = if start > 0 { "…" } else { "" };
    Some(Excerpt {
        text: format!("{ellipsis}{}", message.get(start..end)?).into(),
        highlight_positions: positions
            .into_iter()
            .filter(|position| *position < end)
            .map(|position| position - start + ellipsis.len())
            .collect(),
    })
}

impl HistoryView {
    /// Starts looking for what is typed now, and drops the search for what was typed before.
    pub(super) fn search_texts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = one_line(&self.filter_editor.read(cx).text(cx));
        if query.is_empty() {
            self.text_search = None;
            self.text_matches.clear();
            return;
        }
        let texts = match &self.texts {
            Some(texts) => texts.clone(),
            None => self.load_texts(cx),
        };
        self.text_search = Some(cx.spawn_in(window, async move |this, cx| {
            let found = match texts.await {
                Ok(texts) => Ok(cx
                    .background_spawn(async move {
                        let mut matches = std::collections::HashMap::new();
                        for (id, messages) in &texts.sessions {
                            // A dropped search stops here.
                            smol::future::yield_now().await;
                            let latest = messages
                                .iter()
                                .rev()
                                .find_map(|message| excerpt(message, &query));
                            if let Some(latest) = latest {
                                matches.insert(*id, latest);
                            }
                        }
                        (matches, texts.unreadable)
                    })
                    .await),
                Err(problem) => Err(problem),
            };
            this.update_in(cx, |this, window, cx| {
                this.text_search = None;
                match found {
                    Ok((matches, unreadable)) => {
                        this.text_matches = matches;
                        if unreadable > 0 {
                            this.report_problem(
                                format!("Couldn't search {unreadable} saved conversations.").into(),
                                cx,
                            );
                        }
                    }
                    Err(problem) => {
                        this.texts = None;
                        this.text_matches.clear();
                        this.report_problem(problem, cx);
                    }
                }
                this.update_items(cx);
                // Unless the user has moved into the list, the first result is selected.
                if this.filter_is_focused(window, cx) {
                    let first = this.sessions().next().map(|(_, id)| id);
                    this.selection = first;
                }
            })
            .log_err();
        }));
    }

    fn load_texts(&mut self, cx: &mut Context<Self>) -> LoadedTexts {
        let stored = self.store.read(cx).transcripts(cx);
        let texts = cx
            .background_spawn(async move {
                let stored = stored.await.map_err(|error| {
                    log::error!("reading the saved conversations: {error:#}");
                    SharedString::from(format!("Couldn't search conversations: {error:#}"))
                })?;
                let mut texts = Texts::default();
                for (id, tail) in stored {
                    smol::future::yield_now().await;
                    match TranscriptTail::decode(&tail).log_err() {
                        Some(tail) => texts.sessions.push((
                            id,
                            tail.messages().map(|text| one_line(text).into()).collect(),
                        )),
                        None => texts.unreadable += 1,
                    }
                }
                Ok(Arc::new(texts))
            })
            .shared();
        self.texts = Some(texts.clone());
        texts
    }
}
