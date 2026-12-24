//! Subagents that run as child sessions, shown the way Claude Code's terminal
//! shows its Task tool: the subagent's name and role, its latest tool uses
//! while it works, `Done (12 tool uses · 45s)` once it ends, and its whole
//! transcript on demand.

use std::time::Duration;

use gpui::{AnyElement, Context, SharedString, Window};
use ui::{Tooltip, prelude::*};

use super::{
    format::format_duration,
    named,
    timeline::{CardPart, EntryKey, Timeline, activity_line, tool_detail},
    tool_body::{ToolLook, render_sections},
};
use crate::thread::{
    ToolEntry,
    child_sessions::{ChildEntry, ChildSession, ChildState},
};

/// How many of its latest tool uses a working subagent shows, as Claude Code
/// does.
const RECENT_TOOLS: usize = 3;

/// `Done (12 tool uses · 45s)`, Claude Code's line for a finished subagent.
pub(crate) fn child_summary(child: &ChildSession, elapsed: Duration) -> String {
    let tools = match child.tool_count() {
        1 => "1 tool use".to_string(),
        count => format!("{count} tool uses"),
    };
    let duration = child
        .duration
        .or(child.timed.then_some(elapsed))
        .map(|duration| format!(" · {}", format_duration(duration)))
        .unwrap_or_default();
    let verb = if child.failed() {
        "Failed"
    } else if child.cancelled() {
        "Stopped"
    } else if child.state == ChildState::Unknown {
        "Interrupted"
    } else if child.is_running() {
        "Working"
    } else {
        "Done"
    };
    format!("{verb} ({tools}{duration})")
}

impl Timeline {
    pub(super) fn render_child_session(
        &self,
        index: usize,
        session_id: &SharedString,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let thread = self.thread.read(cx);
        let Some(child) = thread.children.get(session_id) else {
            return div().into_any_element();
        };
        let key = EntryKey::ChildSession(child.id.clone());
        let expanded = self.is_expanded(&key, false);
        let running = child.is_running();
        let (icon, icon_color) = if child.failed() {
            (IconName::XCircle, Color::Error)
        } else if child.state == ChildState::NeedsInput {
            (IconName::Warning, Color::Warning)
        } else if running {
            (IconName::ArrowCircle, Color::Accent)
        } else if child.cancelled() || child.state == ChildState::Unknown {
            (IconName::Dash, Color::Muted)
        } else {
            (IconName::Check, Color::Success)
        };
        let now = cx.background_executor().now();
        let summary = child_summary(child, now.saturating_duration_since(child.started));
        let stop = (running && child.can_cancel).then(|| {
            let weak_thread = self.thread.downgrade();
            let child_id = child.id.clone();
            named(
                format!("stop-subagent-{child_id}"),
                IconButton::new(
                    SharedString::from(format!("stop-subagent-{child_id}")),
                    IconName::Stop,
                )
                .icon_size(IconSize::XSmall)
                .icon_color(Color::Error)
                .tooltip(Tooltip::text("Stop this subagent"))
                .on_click(move |_, _, cx| {
                    weak_thread
                        .update(cx, |thread, cx| thread.cancel_child(&child_id, cx))
                        .ok();
                }),
            )
        });
        let header_selector = format!("thread-child-header-{index}-{}", child.id);
        let header = v_flex()
            .id(SharedString::from(format!("subagent-header-{}", child.id)))
            .debug_selector(move || header_selector)
            .w_full()
            .min_w_0()
            .gap_1()
            .cursor_pointer()
            .child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .gap_2()
                    .items_center()
                    .child(Icon::new(icon).size(IconSize::Small).color(icon_color))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .flex_wrap()
                            .gap_1()
                            .items_center()
                            .child(
                                Label::new(child.label())
                                    .size(LabelSize::Default)
                                    .weight(gpui::FontWeight::SEMIBOLD)
                                    .truncate(),
                            )
                            .when_some(
                                child
                                    .description
                                    .clone()
                                    .filter(|role| Some(role) != child.title.as_ref()),
                                |this, role| {
                                    this.child(
                                        Label::new(role)
                                            .size(LabelSize::Small)
                                            .color(Color::Accent)
                                            .truncate(),
                                    )
                                },
                            ),
                    )
                    .children(stop)
                    .child(
                        Icon::new(if expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .size(IconSize::Small)
                        .color(Color::Placeholder),
                    ),
            )
            .child(
                div().w_full().min_w_0().child(
                    Label::new(summary)
                        .size(LabelSize::Small)
                        .color(Color::Placeholder)
                        .truncate(),
                ),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.toggle(&key, expanded, cx)));
        let body = if expanded {
            let selector = format!("thread-child-body-{index}-{}", child.id);
            Some(
                div()
                    .debug_selector(move || selector)
                    .w_full()
                    .min_w_0()
                    .child(self.render_child_transcript(index, child, window, cx))
                    .into_any_element(),
            )
        } else if running {
            let selector = format!("thread-child-recent-{index}-{}", child.id);
            Some(
                div()
                    .debug_selector(move || selector)
                    .w_full()
                    .min_w_0()
                    .child(self.render_recent_tools(index, child, window, cx))
                    .into_any_element(),
            )
        } else {
            child.error.clone().map(|error| {
                let selector = format!("thread-child-error-{index}-{}", child.id);
                div()
                    .pl(px(24.))
                    .min_w_0()
                    .debug_selector(move || selector)
                    .child(
                        Label::new(error)
                            .size(LabelSize::Default)
                            .color(Color::Error),
                    )
                    .into_any_element()
            })
        };
        let card_selector = format!("thread-child-{index}-{}", child.id);
        ui::flat_card(ui::GLASS_RADIUS_MEDIUM, cx)
            .v_flex()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .debug_selector(move || card_selector)
            .my_1()
            .px_3()
            .py_2()
            .gap_1p5()
            .child(header)
            .children(body)
            .into_any_element()
    }

    fn render_child_transcript(
        &self,
        index: usize,
        child: &ChildSession,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let thread = self.thread.read(cx);
        let now = cx.background_executor().now();
        let card = EntryKey::ChildSession(child.id.clone());
        let said = |part| {
            let text = self.card_text(card.clone(), part, cx)?;
            let selector = format!("thread-child-said-{index}-{}-{part:?}", child.id);
            Some(
                div()
                    .debug_selector(move || selector)
                    .w_full()
                    .min_w_0()
                    .child(text)
                    .into_any_element(),
            )
        };
        let rows = child
            .entries
            .iter()
            .enumerate()
            .filter_map(|(row, entry)| match entry {
                ChildEntry::Message(_) => said(CardPart::Message(row)),
                ChildEntry::Thought(_) => said(CardPart::Thought(row)),
                ChildEntry::Received(text) => Some(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .gap_2()
                        .items_start()
                        .child(
                            Icon::new(IconName::ArrowRight)
                                .size(IconSize::Small)
                                .color(Color::Placeholder),
                        )
                        .child(
                            Label::new(text.clone())
                                .flex_1()
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        )
                        .into_any_element(),
                ),
                ChildEntry::Tool(tool) => {
                    Some(self.render_child_tool(index, &child.id, row, tool, true, window, cx))
                }
                ChildEntry::Child(id) => {
                    let label = thread
                        .children
                        .get(id)
                        .map(|grandchild| {
                            format!(
                                "{} · {}",
                                grandchild.label(),
                                child_summary(
                                    grandchild,
                                    now.saturating_duration_since(grandchild.started),
                                )
                            )
                        })
                        .unwrap_or_else(|| id.to_string());
                    Some(
                        activity_line(
                            SharedString::from(format!("subagent-{}-{row}", child.id)),
                            Icon::new(IconName::UserGroup)
                                .size(IconSize::Small)
                                .color(Color::Muted)
                                .into_any_element(),
                            label.into(),
                            None,
                            None,
                            |_, _, _| {},
                        )
                        .into_any_element(),
                    )
                }
            });
        let task_selector = format!("thread-child-task-{index}-{}", child.id);
        let task_text_selector = format!("thread-child-task-text-{index}-{}", child.id);
        let report_selector = format!("thread-child-report-{index}-{}", child.id);
        let report_text_selector = format!("thread-child-report-text-{index}-{}", child.id);
        let error_selector = format!("thread-child-transcript-error-{index}-{}", child.id);
        v_flex()
            .w_full()
            .min_w_0()
            .pl(px(24.))
            .pb_1()
            .gap_2()
            .when_some(
                self.card_text(card.clone(), CardPart::Task, cx),
                |this, task| {
                    this.child(
                        v_flex()
                            .gap_0p5()
                            .min_w_0()
                            .debug_selector(move || task_selector)
                            .child(
                                Label::new("Task")
                                    .size(LabelSize::Small)
                                    .color(Color::Placeholder),
                            )
                            .child(
                                div()
                                    .debug_selector(move || task_text_selector)
                                    .w_full()
                                    .min_w_0()
                                    .child(task),
                            ),
                    )
                },
            )
            .children(rows)
            .when_some(
                self.card_text(card.clone(), CardPart::Reply, cx),
                |this, answer| {
                    this.child(
                        v_flex()
                            .gap_1()
                            .min_w_0()
                            .debug_selector(move || report_selector)
                            .child(
                                Label::new("Report")
                                    .size(LabelSize::Small)
                                    .color(Color::Placeholder),
                            )
                            .child(
                                div()
                                    .debug_selector(move || report_text_selector)
                                    .w_full()
                                    .min_w_0()
                                    .child(answer),
                            ),
                    )
                },
            )
            .when_some(child.error.clone(), |this, error| {
                this.child(
                    div().debug_selector(move || error_selector).child(
                        Label::new(error)
                            .size(LabelSize::Default)
                            .color(Color::Error),
                    ),
                )
            })
            .into_any_element()
    }

    fn render_recent_tools(
        &self,
        index: usize,
        child: &ChildSession,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let tools = child.tools().collect::<Vec<_>>();
        let hidden = tools.len().saturating_sub(RECENT_TOOLS);
        v_flex()
            .w_full()
            .min_w_0()
            .gap_0p5()
            .pl(px(24.))
            .children(tools.iter().enumerate().skip(hidden).map(|(row, tool)| {
                self.render_child_tool(index, &child.id, row, tool, false, window, cx)
            }))
            .when(hidden > 0, |this| {
                this.child(
                    Label::new(format!("+{hidden} more tool uses"))
                        .size(LabelSize::Small)
                        .color(Color::Placeholder),
                )
            })
            .into_any_element()
    }

    fn render_child_tool(
        &self,
        index: usize,
        child_id: &SharedString,
        row: usize,
        tool: &ToolEntry,
        with_body: bool,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = match ToolLook::of(self.thread.read(cx).harness) {
            ToolLook::Kiro => ToolLook::Kiro,
            ToolLook::Plain | ToolLook::Omp => ToolLook::Plain,
        };
        let prepared = self.tools.prepare(Some(child_id), look, tool, with_body);
        let line = activity_line(
            SharedString::from(format!("subagent-tool-{child_id}-{}", tool.id)),
            self.tool_status_icon(tool, cx),
            prepared.summary.label.clone(),
            prepared.summary.detail.clone().map(tool_detail),
            None,
            |_, _, _| {},
        );
        let details = prepared
            .sections
            .as_ref()
            .filter(|sections| !sections.is_empty())
            .map(|sections| {
                v_flex()
                    .w_full()
                    .min_w_0()
                    .pl(px(24.))
                    .gap_2()
                    .children(render_sections(
                        &format!("child-{child_id}-{}", tool.id),
                        sections,
                        &self.thread.read(cx).directory,
                        window,
                        cx,
                    ))
            });
        let row_selector = format!("thread-child-tool-{index}-{child_id}-{row}");
        v_flex()
            .w_full()
            .min_w_0()
            .debug_selector(move || row_selector)
            .child(line)
            .children(details)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use agent_client_protocol_schema::v1::{ToolCallStatus, ToolKind};

    use super::*;

    fn child(state: ChildState, stop_reason: Option<&str>, tools: usize) -> ChildSession {
        ChildSession {
            id: "c".into(),
            parent: "p".into(),
            title: None,
            description: None,
            state,
            stop_reason: stop_reason.map(|reason| reason.to_string().into()),
            error: None,
            cwd: None,
            can_cancel: false,
            task: None,
            answer: None,
            entries: (0..tools)
                .map(|index| {
                    ChildEntry::Tool(ToolEntry {
                        id: index.to_string().into(),
                        title: "Tool".into(),
                        kind: ToolKind::Other,
                        status: ToolCallStatus::Completed,
                        paths: Vec::new(),
                        diffs: Vec::new(),
                        output: None,
                        raw_output: None,
                        raw_input: None,
                        tool_name: None,
                        failure: None,
                        readings: Default::default(),
                    })
                })
                .collect(),
            started: Instant::now(),
            duration: None,
            timed: true,
        }
    }

    #[test]
    fn a_finished_subagent_says_done() {
        let summary = child_summary(
            &child(ChildState::Idle, Some("end_turn"), 12),
            Duration::from_secs(45),
        );
        assert_eq!(summary, "Done (12 tool uses · 45s)");
    }

    #[test]
    fn one_tool_use_is_singular() {
        assert_eq!(
            child_summary(&child(ChildState::Idle, None, 1), Duration::ZERO),
            "Done (1 tool use · 0s)"
        );
        assert_eq!(
            child_summary(&child(ChildState::Idle, None, 0), Duration::ZERO),
            "Done (0 tool uses · 0s)"
        );
    }

    #[test]
    fn the_verb_follows_how_the_subagent_ended() {
        let verb = |state: ChildState, stop_reason: Option<&str>| {
            child_summary(&child(state, stop_reason, 0), Duration::ZERO)
                .split(' ')
                .next()
                .map(ToOwned::to_owned)
        };
        assert_eq!(
            verb(ChildState::Idle, Some("error")).as_deref(),
            Some("Failed")
        );
        assert_eq!(
            verb(ChildState::Idle, Some("cancelled")).as_deref(),
            Some("Stopped")
        );
        assert_eq!(
            verb(ChildState::Unknown, None).as_deref(),
            Some("Interrupted")
        );
        assert_eq!(verb(ChildState::Running, None).as_deref(), Some("Working"));
        assert_eq!(
            verb(ChildState::NeedsInput, None).as_deref(),
            Some("Working")
        );
        assert_eq!(
            verb(ChildState::Idle, Some("max_tokens")).as_deref(),
            Some("Done")
        );
    }

    #[test]
    fn a_subagent_of_unknown_duration_shows_none() {
        let mut replayed = child(ChildState::Idle, Some("end_turn"), 1);
        replayed.timed = false;
        assert_eq!(
            child_summary(&replayed, Duration::from_secs(5)),
            "Done (1 tool use)"
        );
    }

    #[test]
    fn a_recorded_duration_wins_over_the_time_elapsed() {
        let mut finished = child(ChildState::Idle, None, 0);
        finished.duration = Some(Duration::from_secs(90));
        assert_eq!(
            child_summary(&finished, Duration::from_secs(5)),
            "Done (0 tool uses · 1m 30s)"
        );
    }

    #[test]
    fn only_tools_count_as_tool_uses() {
        let mut working = child(ChildState::Running, None, 2);
        working.entries.push(ChildEntry::Message("text".into()));
        working.entries.push(ChildEntry::Child("grandchild".into()));
        assert_eq!(
            child_summary(&working, Duration::from_secs(3)),
            "Working (2 tool uses · 3s)"
        );
    }

    #[test]
    fn child_summary_uses_elapsed_when_duration_is_unset() {
        assert_eq!(
            child_summary(&child(ChildState::Idle, None, 0), Duration::from_secs(5)),
            "Done (0 tool uses · 5s)"
        );
    }

    #[test]
    fn child_summary_prefers_recorded_duration_over_elapsed() {
        let mut finished = child(ChildState::Idle, None, 0);
        finished.duration = Some(Duration::from_secs(2));
        assert_eq!(
            child_summary(&finished, Duration::from_secs(999)),
            "Done (0 tool uses · 2s)"
        );
    }

    #[test]
    fn child_summary_running_ignores_error_stop_reason() {
        assert_eq!(
            child_summary(
                &child(ChildState::Running, Some("error"), 1),
                Duration::ZERO
            ),
            "Working (1 tool use · 0s)"
        );
    }

    #[test]
    fn child_summary_unknown_ignores_error_stop_reason() {
        assert_eq!(
            child_summary(
                &child(ChildState::Unknown, Some("error"), 1),
                Duration::ZERO
            ),
            "Interrupted (1 tool use · 0s)"
        );
    }

    #[test]
    fn child_summary_unknown_ignores_cancelled_stop_reason() {
        assert_eq!(
            child_summary(
                &child(ChildState::Unknown, Some("cancelled"), 2),
                Duration::from_secs(1)
            ),
            "Interrupted (2 tool uses · 1s)"
        );
    }

    #[test]
    fn child_summary_unknown_state_reads_interrupted() {
        assert_eq!(
            child_summary(&child(ChildState::Unknown, None, 3), Duration::from_secs(2)),
            "Interrupted (3 tool uses · 2s)"
        );
    }

    #[test]
    fn child_summary_needs_input_reads_working() {
        assert_eq!(
            child_summary(
                &child(ChildState::NeedsInput, None, 1),
                Duration::from_secs(4)
            ),
            "Working (1 tool use · 4s)"
        );
    }

    #[test]
    fn child_summary_running_stop_reason_end_turn_reads_working() {
        assert_eq!(
            child_summary(
                &child(ChildState::Running, Some("end_turn"), 0),
                Duration::from_secs(1)
            ),
            "Working (0 tool uses · 1s)"
        );
    }

    #[test]
    fn child_summary_idle_with_error_failed() {
        assert_eq!(
            child_summary(&child(ChildState::Idle, Some("error"), 0), Duration::ZERO),
            "Failed (0 tool uses · 0s)"
        );
    }

    #[test]
    fn child_summary_idle_with_cancelled_stopped() {
        assert_eq!(
            child_summary(
                &child(ChildState::Idle, Some("cancelled"), 0),
                Duration::ZERO
            ),
            "Stopped (0 tool uses · 0s)"
        );
    }

    #[test]
    fn child_summary_idle_without_stop_reason_done() {
        assert_eq!(
            child_summary(&child(ChildState::Idle, None, 0), Duration::ZERO),
            "Done (0 tool uses · 0s)"
        );
    }

    #[test]
    fn child_summary_minutes_duration() {
        assert_eq!(
            child_summary(&child(ChildState::Idle, None, 1), Duration::from_secs(90)),
            "Done (1 tool use · 1m 30s)"
        );
    }

    #[test]
    fn child_summary_hour_duration_stays_minutes() {
        assert_eq!(
            child_summary(
                &child(ChildState::Idle, None, 1),
                Duration::from_secs(3_661)
            ),
            "Done (1 tool use · 61m 1s)"
        );
    }

    #[test]
    fn child_summary_subsecond_duration_truncates() {
        assert_eq!(
            child_summary(
                &child(ChildState::Idle, None, 0),
                Duration::from_millis(999)
            ),
            "Done (0 tool uses · 0s)"
        );
    }

    #[test]
    fn child_summary_large_tool_count_is_plural() {
        assert_eq!(
            child_summary(&child(ChildState::Idle, None, 150), Duration::from_secs(10)),
            "Done (150 tool uses · 10s)"
        );
    }

    #[test]
    fn child_summary_stopped_with_tools_and_minutes() {
        assert_eq!(
            child_summary(
                &child(ChildState::Idle, Some("cancelled"), 4),
                Duration::from_secs(125)
            ),
            "Stopped (4 tool uses · 2m 5s)"
        );
    }

    #[test]
    fn child_summary_interrupted_with_recorded_duration() {
        let mut interrupted = child(ChildState::Unknown, None, 2);
        interrupted.duration = Some(Duration::from_secs(7));
        assert_eq!(
            child_summary(&interrupted, Duration::from_secs(100)),
            "Interrupted (2 tool uses · 7s)"
        );
    }
}
