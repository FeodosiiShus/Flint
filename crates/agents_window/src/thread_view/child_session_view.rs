//! Subagents that run as child sessions, shown the way Claude Code's terminal
//! shows its Task tool: the subagent's name and role, its latest tool uses
//! while it works, `Done (12 tool uses · 45s)` once it ends, and its whole
//! transcript on demand.

use std::time::Duration;

use agent_client_protocol_schema::v1::ToolCallStatus;
use gpui::{AnyElement, App, Context, SharedString};
use theme::ActiveTheme as _;
use ui::{Tooltip, prelude::*};

use super::{
    ThreadView, activity_line, format_duration, kiro_fallback_label, kiro_tool_view,
    render_diff_card, render_kiro_tool_details, render_output, tool_icon, tool_label,
};
use crate::{
    harness::Harness,
    thread::{
        PendingPermission, ToolEntry,
        child_sessions::{ChildEntry, ChildSession, ChildState},
    },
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
    let duration = format_duration(child.duration.unwrap_or(elapsed));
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
    format!("{verb} ({tools} · {duration})")
}

impl ThreadView {
    /// What a permission is asked for, as the terminal's prompt shows it: the
    /// plan Claude Code's ExitPlanMode wants approved, the edit or the
    /// command; and the subagent that asks.
    pub(super) fn render_permission_details(
        &self,
        permission: &PendingPermission,
        cx: &App,
    ) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let asker = permission
            .child_session
            .as_ref()
            .and_then(|child| thread.children.get(child))
            .map(|child| {
                Label::new(format!("Asked by the {} subagent", child.label()))
                    .size(LabelSize::Small)
                    .color(Color::Muted)
            });
        let tool = thread.permission_tool(permission);
        let diffs = tool.map(|tool| tool.diffs.as_slice()).unwrap_or_default();
        let output = tool.and_then(|tool| tool.output.clone());
        if asker.is_none() && diffs.is_empty() && output.is_none() {
            return None;
        }
        Some(
            v_flex()
                .gap_2()
                .min_w_0()
                .children(asker)
                .children(diffs.iter().enumerate().map(|(diff_index, diff)| {
                    render_diff_card(
                        format!("permission-diff-{}-{diff_index}", permission.request_id),
                        &diff.lines,
                        cx,
                    )
                }))
                .children(output.map(|output| render_output(&output, cx)))
                .into_any_element(),
        )
    }

    pub(super) fn render_child_session(
        &self,
        index: usize,
        session_id: &SharedString,
        cx: &Context<Self>,
    ) -> AnyElement {
        let thread = self.thread.read(cx);
        let Some(child) = thread.children.get(session_id) else {
            return div().into_any_element();
        };
        let kiro = thread.harness == Harness::KiroCli;
        let colors = cx.theme().colors();
        let key = (index, child.id.clone());
        let expanded = self.expanded_subagents.contains(&key);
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
            })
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
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.expanded_subagents.remove(&key) {
                    this.expanded_subagents.insert(key.clone());
                }
                cx.notify();
            }));
        let body = if expanded {
            let selector = format!("thread-child-body-{index}-{}", child.id);
            Some(
                div()
                    .debug_selector(move || selector)
                    .w_full()
                    .min_w_0()
                    .child(self.render_child_transcript(index, child, kiro, cx))
                    .into_any_element(),
            )
        } else if running {
            let selector = format!("thread-child-recent-{index}-{}", child.id);
            Some(
                div()
                    .debug_selector(move || selector)
                    .w_full()
                    .min_w_0()
                    .child(render_recent_tools(index, child, kiro, cx))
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
        v_flex()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .debug_selector(move || card_selector)
            .my_1()
            .px_3()
            .py_2()
            .gap_1p5()
            .rounded_md()
            .border_1()
            .border_color(colors.border_variant.opacity(0.5))
            .bg(colors.element_background.opacity(0.35))
            .child(header)
            .children(body)
            .into_any_element()
    }

    fn render_child_transcript(
        &self,
        index: usize,
        child: &ChildSession,
        kiro: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let thread = self.thread.read(cx);
        let colors = cx.theme().colors();
        let now = cx.background_executor().now();
        let rows = child
            .entries
            .iter()
            .enumerate()
            .map(|(row, entry)| match entry {
                ChildEntry::Message(text) => Label::new(text.clone())
                    .size(LabelSize::Default)
                    .into_any_element(),
                ChildEntry::Thought(text) => div()
                    .w_full()
                    .min_w_0()
                    .text_size(px(14.))
                    .line_height(relative(1.5))
                    .text_color(colors.text_muted)
                    .whitespace_normal()
                    .italic()
                    .child(text.clone())
                    .into_any_element(),
                ChildEntry::Received(text) => h_flex()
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
                ChildEntry::Tool(tool) => {
                    child_tool_line(index, &child.id, row, tool, kiro, true, cx)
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
                    activity_line(
                        SharedString::from(format!("subagent-{}-{row}", child.id)),
                        IconName::UserGroup,
                        label.into(),
                        None,
                        false,
                        None,
                        |_, _, _| {},
                    )
                    .into_any_element()
                }
            });
        let task_selector = format!("thread-child-task-{index}-{}", child.id);
        let report_selector = format!("thread-child-report-{index}-{}", child.id);
        let error_selector = format!("thread-child-transcript-error-{index}-{}", child.id);
        v_flex()
            .w_full()
            .min_w_0()
            .pl(px(24.))
            .pb_1()
            .gap_2()
            .when_some(child.task.clone(), |this, task| {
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
                            Label::new(task)
                                .size(LabelSize::Default)
                                .color(Color::Muted),
                        ),
                )
            })
            .children(rows)
            .when_some(child.answer.clone(), |this, answer| {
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
                        .child(render_output(&answer, cx)),
                )
            })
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
}

fn render_recent_tools(index: usize, child: &ChildSession, kiro: bool, cx: &App) -> AnyElement {
    let tools = child.tools().collect::<Vec<_>>();
    let hidden = tools.len().saturating_sub(RECENT_TOOLS);
    v_flex()
        .w_full()
        .min_w_0()
        .gap_0p5()
        .pl(px(24.))
        .children(
            tools
                .iter()
                .enumerate()
                .skip(hidden)
                .map(|(row, tool)| child_tool_line(index, &child.id, row, tool, kiro, false, cx)),
        )
        .when(hidden > 0, |this| {
            this.child(
                Label::new(format!("+{hidden} more tool uses"))
                    .size(LabelSize::Small)
                    .color(Color::Placeholder),
            )
        })
        .into_any_element()
}

fn child_tool_line(
    index: usize,
    child_id: &SharedString,
    row: usize,
    tool: &ToolEntry,
    kiro: bool,
    with_body: bool,
    cx: &App,
) -> AnyElement {
    let running = matches!(
        tool.status,
        ToolCallStatus::Pending | ToolCallStatus::InProgress
    );
    let failed = tool.status == ToolCallStatus::Failed;
    let kiro_view = kiro.then(|| kiro_tool_view(tool)).flatten();
    let summary = kiro_view.as_ref().and_then(|view| {
        view.summary.clone().map(|summary| {
            Label::new(summary)
                .size(LabelSize::Small)
                .color(Color::Muted)
                .into_any_element()
        })
    });
    let label = kiro_view
        .as_ref()
        .map(|view| view.label.clone())
        .unwrap_or_else(|| {
            if kiro {
                kiro_fallback_label(tool)
            } else {
                tool_label(tool)
            }
        });
    let line = activity_line(
        SharedString::from(format!("subagent-tool-{index}-{child_id}-{row}")),
        if failed {
            IconName::XCircle
        } else {
            tool_icon(tool.kind)
        },
        label,
        summary,
        running,
        None,
        |_, _, _| {},
    );
    let row_selector = format!("thread-child-tool-{index}-{child_id}-{row}");
    let prefix = SharedString::from(format!("child-{index}-{child_id}-{row}"));
    let has_details = match &kiro_view {
        Some(view) => super::kiro_tool_has_details(view, tool),
        None => {
            !tool.diffs.is_empty()
                || tool
                    .output
                    .as_deref()
                    .is_some_and(|output| !output.trim().is_empty())
        }
    };
    let details = (with_body && has_details).then(|| {
        let body = if let Some(kiro_view) = &kiro_view {
            v_flex()
                .pl(px(24.))
                .gap_2()
                .min_w_0()
                .children(render_kiro_tool_details(kiro_view, tool, prefix, cx))
        } else {
            v_flex()
                .pl(px(24.))
                .gap_2()
                .min_w_0()
                .children(tool.diffs.iter().enumerate().map(|(diff_index, diff)| {
                    render_diff_card(
                        format!("child-diff-{index}-{child_id}-{row}-{diff_index}"),
                        &diff.lines,
                        cx,
                    )
                }))
                .children(
                    tool.output
                        .as_deref()
                        .filter(|output| !output.trim().is_empty())
                        .map(|output| render_output(output, cx)),
                )
        };
        div().w_full().min_w_0().child(body)
    });
    v_flex()
        .w_full()
        .min_w_0()
        .debug_selector(move || row_selector)
        .child(line)
        .children(details)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use agent_client_protocol_schema::v1::ToolKind;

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
