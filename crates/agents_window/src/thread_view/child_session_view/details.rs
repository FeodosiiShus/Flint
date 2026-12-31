use super::*;
use crate::thread_view::format::{thought_body_repeats_preview, thought_preview};

pub(super) fn subagent_role(subagent: &Subagent) -> Option<SharedString> {
    (!subagent.agent.trim().is_empty()
        && !subagent_name(subagent).eq_ignore_ascii_case(&subagent.agent))
    .then(|| subagent.agent.clone())
}

pub(super) fn child_role(child: &ChildSession) -> Option<SharedString> {
    child
        .description
        .clone()
        .filter(|role| Some(role) != child.title.as_ref() && *role != child.label())
}

pub(super) fn child_time(child: &ChildSession, now: Instant) -> Option<Duration> {
    child.duration.or_else(|| {
        child
            .timed
            .then(|| now.saturating_duration_since(child.started))
    })
}

pub(super) fn family<'a>(thread: &'a AgentThread, id: &str) -> Vec<(usize, &'a ChildSession)> {
    fn gather<'a>(
        thread: &'a AgentThread,
        id: &str,
        depth: usize,
        found: &mut Vec<(usize, &'a ChildSession)>,
    ) {
        let Some(child) = thread.children.get(id) else {
            return;
        };
        if found.iter().any(|(_, seen)| seen.id == child.id) {
            return;
        }
        found.push((depth, child));
        for entry in &child.entries {
            if let ChildEntry::Child(id) = entry {
                gather(thread, id, depth + 1, found);
            }
        }
    }
    let mut found = Vec::new();
    gather(thread, id, 0, &mut found);
    found
}

pub(super) fn numbers(tool_count: u64, time: Option<Duration>) -> String {
    let tools = match tool_count {
        0 => None,
        1 => Some("1 tool".to_string()),
        count => Some(format!("{count} tools")),
    };
    tools
        .into_iter()
        .chain(time.map(format_duration))
        .collect::<Vec<_>>()
        .join(" · ")
}

pub(super) fn holds_running_subagent(thread: &AgentThread, entry: &ThreadEntry) -> bool {
    match entry {
        ThreadEntry::Tool(tool) => tool
            .reading(ToolEntry::subagents)
            .iter()
            .any(|subagent| SubagentState::of_subagent(subagent.status).is_running()),
        ThreadEntry::Subagent(id) => family(thread, id)
            .iter()
            .any(|(_, child)| child.is_running()),
        ThreadEntry::User { .. }
        | ThreadEntry::Assistant { .. }
        | ThreadEntry::Thought { .. }
        | ThreadEntry::Notice { .. }
        | ThreadEntry::TurnEnd(_) => false,
    }
}

pub(super) fn render_child_thought(
    id: &SharedString,
    place: usize,
    thought: &str,
    text: AnyElement,
    cx: &App,
) -> AnyElement {
    let selector = format!("thread-child-said-{id}-Thought({place})");
    let preview = thought_preview(thought);
    let repeats = preview
        .as_deref()
        .is_some_and(|preview| thought_body_repeats_preview(thought, preview));
    let preview = preview.unwrap_or_else(|| "Thought".into());
    let row = h_flex()
        .w_full()
        .min_w_0()
        .min_h(px(28.))
        .gap(px(8.))
        .child(
            Icon::new(IconName::ToolThink)
                .size(IconSize::Medium)
                .color(Color::Muted),
        )
        .child(
            div().flex_1().min_w_0().child(
                Label::new(preview)
                    .size(LabelSize::Default)
                    .color(Color::Muted)
                    .when(!repeats, |label| label.truncate()),
            ),
        );
    v_flex()
        .debug_selector(move || selector)
        .w_full()
        .min_w_0()
        .child(on_rail(
            v_flex()
                .w_full()
                .min_w_0()
                .child(row)
                .when(!repeats, |this| {
                    this.child(div().w_full().min_w_0().pb(px(8.)).child(text))
                }),
            ui::separator_color(cx),
        ))
        .into_any_element()
}

pub(super) fn subagent_conversation_text(
    subject: Option<&Subject<'_>>,
    opened: &OpenedSubagent,
    entries: &[ChildEntry],
) -> String {
    use std::fmt::Write as _;

    let mut conversation = String::new();
    if let Some(task) = subject.and_then(|subject| subject.task(&opened.transcript))
        && !task.trim().is_empty()
    {
        write!(conversation, "## Task\n\n{}\n\n", task.trim()).ok();
    }
    for entry in entries {
        let text = match entry {
            ChildEntry::Message(text) | ChildEntry::Received(text) => text.trim(),
            ChildEntry::Thought(_) | ChildEntry::Tool(_) | ChildEntry::Child(_) => continue,
        };
        if !text.is_empty() {
            write!(conversation, "{text}\n\n").ok();
        }
    }
    if let Some(report) = subject.and_then(|subject| subject.report(&opened.transcript))
        && !report.trim().is_empty()
        && !report_repeats_last_message(Some(report), entries)
    {
        write!(conversation, "## Report\n\n{}\n\n", report.trim()).ok();
    }
    conversation.truncate(conversation.trim_end().len());
    conversation
}
