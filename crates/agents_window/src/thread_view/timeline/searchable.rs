use super::*;

impl Timeline {
    /// The command and shown output of an open call, as Markdown. The text is the text of the
    /// sections the body draws; a call that is not open gets none, so ⌘F counts only what is
    /// on the screen. A question that waits for an answer keeps its own surface and gets
    /// none here.
    pub(super) fn sync_tool_texts(&mut self, row: usize, cx: &mut Context<Self>) {
        let thread = self.thread.read(cx);
        let Some(ThreadEntry::Tool(tool)) = thread.shown_entries().get(row) else {
            return;
        };
        let key = EntryKey::Tool(tool.id.clone());
        let asked = thread.permissions.iter().any(|permission| {
            permission.tool_call_id == tool.id && is_in_transcript(&thread, permission)
        });
        let opened = self.is_expanded(&key, asked);
        // What the body does not draw ⌘F must not count, wherever the call has meanwhile gone:
        // a question keeps its own surface, a plan is its card, and once a call has subagents
        // their view replaces its body. Drop the stored texts in those states instead of
        // leaving the ones from when the body was drawn.
        // A plan is shown as the plan card instead of the sections below, with the same text:
        // searching both would count every match in it twice.
        if !opened || asked || tool.kind == ToolKind::SwitchMode {
            self.tool_texts.clear_for(&tool.id);
            return;
        }
        let prepared = self
            .tools
            .prepare(None, ToolLook::of(thread.harness), tool, true);
        if !prepared.subagents.is_empty() {
            self.tool_texts.clear_for(&tool.id);
            return;
        }
        let Some(sections) = prepared.sections.as_ref() else {
            self.tool_texts.clear_for(&tool.id);
            return;
        };
        let mut command = None;
        let mut output = None;
        for section in sections.iter() {
            match section {
                ToolSection::Command {
                    command: shown,
                    output: shown_output,
                    ..
                } => {
                    command = Some(shown.clone());
                    output = shown_output
                        .as_ref()
                        .map(|shown_output| shown_output.shown.clone());
                }
                ToolSection::Output(shown_output) => {
                    output = Some(shown_output.shown.clone());
                }
                ToolSection::Diff { .. }
                | ToolSection::Lines { .. }
                | ToolSection::Todo(_)
                | ToolSection::Answers(_)
                | ToolSection::Sources(_)
                | ToolSection::Subagents(_)
                | ToolSection::Pictures(_) => {}
            }
        }
        if command.is_none() && output.is_none() {
            self.tool_texts.clear_for(&tool.id);
            return;
        }
        let texts = self.tool_texts.entry(tool.id.clone()).or_insert(ToolTexts {
            command: None,
            output: None,
        });
        let sync = |cx: &mut Context<Self>,
                    stored: &mut Option<Entity<Markdown>>,
                    shown: &Option<SharedString>| {
            match (stored.as_ref(), shown) {
                (Some(markdown), Some(shown)) => {
                    if markdown.read(cx).source() != shown {
                        markdown.update(cx, |markdown, cx| markdown.replace(shown.clone(), cx));
                    }
                }
                (None, Some(shown)) => {
                    *stored = Some(cx.new(|cx| Markdown::new_text(shown.clone(), cx)));
                }
                (_, None) => *stored = None,
            }
        };
        sync(cx, &mut texts.command, &command);
        sync(cx, &mut texts.output, &output);
        let watched = (texts.command.clone(), texts.output.clone());
        if let Some(markdown) = &watched.0 {
            self.watch_parsed(row, markdown, cx);
        }
        if let Some(markdown) = &watched.1 {
            self.watch_parsed(row, markdown, cx);
        }
    }

    pub(in crate::thread_view) fn searchable_texts(
        &self,
        cx: &App,
    ) -> Vec<(usize, Entity<Markdown>)> {
        if let Some(opened) = &self.opened {
            let mut texts = Vec::new();
            if let Some(task) = opened.texts.get(&CardPart::Task) {
                texts.push((
                    super::super::child_session_view::TASK_ROW,
                    task.markdown.clone(),
                ));
            }
            let mut messages = opened
                .texts
                .iter()
                .filter_map(|(part, text)| match part {
                    CardPart::Message(place) => Some((
                        super::super::child_session_view::TASK_ROW + 1 + *place,
                        text.markdown.clone(),
                    )),
                    CardPart::Plan | CardPart::Task | CardPart::Reply | CardPart::Thought(_) => {
                        None
                    }
                })
                .collect::<Vec<_>>();
            messages.sort_by_key(|(row, _)| *row);
            texts.extend(messages);
            if let Some(reply) = opened.texts.get(&CardPart::Reply) {
                texts.push((
                    super::super::child_session_view::TASK_ROW + 1 + opened.entry_count + 1,
                    reply.markdown.clone(),
                ));
            }
            return texts;
        }
        let thread = self.thread.read(cx);
        let waited = waited_tools(thread);
        let entries = thread.shown_entries();
        let mut texts = Vec::new();
        for (row, entry) in entries.iter().enumerate() {
            match entry {
                ThreadEntry::User { .. } => {
                    if let Some(message) = self.messages.get(row).and_then(Option::as_ref) {
                        texts.push((row, message.markdown.clone()));
                    }
                }
                ThreadEntry::Assistant { markdown, .. } => {
                    let markdown = if report::is_plain_report(entries, thread.harness, row) {
                        self.report_texts.get(row).and_then(Option::as_ref).cloned()
                    } else {
                        Some(markdown.clone())
                    };
                    if let Some(markdown) = markdown {
                        texts.push((row, markdown));
                    }
                }
                ThreadEntry::Tool(tool) => {
                    if let Some(markdown) = self
                        .card_texts
                        .get(&(EntryKey::Tool(tool.id.clone()), CardPart::Plan))
                    {
                        texts.push((row, markdown.clone()));
                    }
                    // The same states as in `sync_tool_texts`, in case a row was not synced
                    // again since the call went into one of them.
                    if tool.kind != ToolKind::SwitchMode
                        && !waited.contains(&tool.id)
                        && tool.reading(ToolEntry::subagents).is_empty()
                        && self.is_step_visible(row)
                        && let Some(texts_of_tool) = self.tool_texts.get(&tool.id)
                    {
                        if let Some(markdown) = &texts_of_tool.command {
                            texts.push((row, markdown.clone()));
                        }
                        if let Some(markdown) = &texts_of_tool.output {
                            texts.push((row, markdown.clone()));
                        }
                    }
                }
                ThreadEntry::Thought { text, .. } => {
                    // Only the body is searched. The preview above it is plain text, which
                    // ⌘F cannot paint or reveal, so a word that is only in the preview of a
                    // folded thought is not found, and the first line of an open one counts
                    // once, through the body alone.
                    if self.is_step_visible(row)
                        && let Some(markdown) = self
                            .row_key(row)
                            .and_then(|key| self.thoughts.get(&key).cloned())
                        && !(self.in_open_run_row(row)
                            && super::super::format::thought_preview(text)
                                .as_deref()
                                .is_some_and(|preview| {
                                    super::super::format::thought_body_repeats_preview(
                                        text, preview,
                                    )
                                }))
                    {
                        texts.push((row, markdown));
                    }
                }
                ThreadEntry::Notice { .. } | ThreadEntry::TurnEnd(_) | ThreadEntry::Subagent(_) => {
                }
            }
        }
        texts
    }

    /// Whether the entry is on the screen: its own step open, and the run of steps around it
    /// open too. ⌘F counts only what is shown.
    fn is_step_visible(&self, row: usize) -> bool {
        let own_open = self
            .row_key(row)
            .is_some_and(|key| self.is_expanded(&key, false));
        if !own_open {
            return false;
        }
        if let Some((_, key)) = self.folded_run_at(row) {
            return self.is_expanded(&key, false);
        }
        true
    }

    fn in_open_run_row(&self, row: usize) -> bool {
        self.folded_run_at(row)
            .is_some_and(|(_, key)| self.is_expanded(&key, false))
    }

    /// The command Markdown to draw in the header of a step row, where the body holds it back
    /// because the header already says it whole: then the header is where its matches are
    /// painted and revealed. `None` wherever the body draws the command itself, or nowhere.
    pub(in crate::thread_view) fn header_command_text(
        &self,
        tool: &ToolEntry,
        summary: &super::super::tool_body::ToolSummary,
        cx: &App,
    ) -> Option<Entity<Markdown>> {
        if !summary.command {
            return None;
        }
        let markdown = self.tool_texts.get(&tool.id)?.command.clone()?;
        let said_by_label = super::super::tool_body::is_said_by(
            Some(summary.label.as_ref()),
            markdown.read(cx).source().as_ref(),
        );
        said_by_label.then_some(markdown)
    }

    /// Whether `markdown` is one of the texts ⌘F searches in `row` now.
    pub(in crate::thread_view) fn searches_in_row(
        &self,
        row: usize,
        markdown: &Entity<Markdown>,
        cx: &App,
    ) -> bool {
        self.searchable_texts(cx)
            .iter()
            .any(|(text_row, text)| *text_row == row && text == markdown)
    }
}
