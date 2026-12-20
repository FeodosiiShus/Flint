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
    ThreadView, activity_line, format_duration, render_diff_card, render_output, tool_icon,
    tool_label,
};
use crate::thread::{
    PendingPermission, ToolEntry,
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
                    .size(LabelSize::XSmall)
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
                .gap_1()
                .children(asker)
                .children(diffs.iter().map(|diff| render_diff_card(&diff.lines, cx)))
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
        let header = h_flex()
            .id(SharedString::from(format!("subagent-header-{}", child.id)))
            .w_full()
            .gap_2()
            .cursor_pointer()
            .child(Icon::new(icon).size(IconSize::Small).color(icon_color))
            .child(Label::new(child.label()).size(LabelSize::Small))
            .when_some(
                child
                    .description
                    .clone()
                    .filter(|role| Some(role) != child.title.as_ref()),
                |this, role| {
                    this.child(
                        Label::new(role)
                            .size(LabelSize::XSmall)
                            .color(Color::Accent),
                    )
                },
            )
            .child(div().flex_1())
            .child(
                Label::new(summary)
                    .size(LabelSize::XSmall)
                    .color(Color::Placeholder),
            )
            .children(stop)
            .child(
                Icon::new(if expanded {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                })
                .size(IconSize::XSmall)
                .color(Color::Placeholder),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.expanded_subagents.remove(&key) {
                    this.expanded_subagents.insert(key.clone());
                }
                cx.notify();
            }));
        let body = if expanded {
            Some(self.render_child_transcript(index, child, cx))
        } else if running {
            Some(render_recent_tools(index, child))
        } else {
            child.error.clone().map(|error| {
                div()
                    .pl_6()
                    .child(
                        Label::new(error)
                            .size(LabelSize::XSmall)
                            .color(Color::Error),
                    )
                    .into_any_element()
            })
        };
        v_flex()
            .w_full()
            .my_1()
            .px_2()
            .py_1()
            .gap_1()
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
        cx: &Context<Self>,
    ) -> AnyElement {
        let thread = self.thread.read(cx);
        let now = cx.background_executor().now();
        let rows = child
            .entries
            .iter()
            .enumerate()
            .map(|(row, entry)| match entry {
                ChildEntry::Message(text) => Label::new(text.clone())
                    .size(LabelSize::Small)
                    .into_any_element(),
                ChildEntry::Thought(text) => Label::new(text.clone())
                    .size(LabelSize::XSmall)
                    .color(Color::Muted)
                    .italic()
                    .into_any_element(),
                ChildEntry::Received(text) => h_flex()
                    .gap_1()
                    .child(
                        Icon::new(IconName::ArrowRight)
                            .size(IconSize::XSmall)
                            .color(Color::Placeholder),
                    )
                    .child(
                        Label::new(text.clone())
                            .size(LabelSize::XSmall)
                            .color(Color::Muted),
                    )
                    .into_any_element(),
                ChildEntry::Tool(tool) => child_tool_line(index, &child.id, row, tool),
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
        v_flex()
            .pl_6()
            .pb_1()
            .gap_1()
            .when_some(child.task.clone(), |this, task| {
                this.child(
                    v_flex()
                        .gap_0p5()
                        .child(
                            Label::new("Task")
                                .size(LabelSize::XSmall)
                                .color(Color::Placeholder),
                        )
                        .child(Label::new(task).size(LabelSize::XSmall).color(Color::Muted)),
                )
            })
            .children(rows)
            .when_some(child.answer.clone(), |this, answer| {
                this.child(
                    v_flex()
                        .gap_0p5()
                        .child(
                            Label::new("Report")
                                .size(LabelSize::XSmall)
                                .color(Color::Placeholder),
                        )
                        .child(render_output(&answer, cx)),
                )
            })
            .when_some(child.error.clone(), |this, error| {
                this.child(
                    Label::new(error)
                        .size(LabelSize::XSmall)
                        .color(Color::Error),
                )
            })
            .into_any_element()
    }
}

fn render_recent_tools(index: usize, child: &ChildSession) -> AnyElement {
    let tools = child.tools().collect::<Vec<_>>();
    let hidden = tools.len().saturating_sub(RECENT_TOOLS);
    v_flex()
        .pl_6()
        .children(
            tools
                .iter()
                .enumerate()
                .skip(hidden)
                .map(|(row, tool)| child_tool_line(index, &child.id, row, tool)),
        )
        .when(hidden > 0, |this| {
            this.child(
                Label::new(format!("+{hidden} more tool uses"))
                    .size(LabelSize::XSmall)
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
) -> AnyElement {
    let running = matches!(
        tool.status,
        ToolCallStatus::Pending | ToolCallStatus::InProgress
    );
    let failed = tool.status == ToolCallStatus::Failed;
    activity_line(
        SharedString::from(format!("subagent-tool-{index}-{child_id}-{row}")),
        if failed {
            IconName::XCircle
        } else {
            tool_icon(tool.kind)
        },
        tool_label(tool),
        None,
        running,
        None,
        |_, _, _| {},
    )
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
}
