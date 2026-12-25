//! How a tool call looks in the transcript, the way Zed draws it: a quiet line for what only
//! looks things up, and a card for what changes something or needs the user's answer.

use agent_client_protocol_schema::v1::{ToolCallStatus, ToolKind};
use gpui::{AnyElement, Context, SharedString, Window};
use theme::ActiveTheme as _;
use ui::{GLASS_RADIUS_MEDIUM, GLASS_RADIUS_SMALL, Tooltip, prelude::*};
use util::paths::PathWithPosition;

use super::{
    child_session_view::SubagentState,
    format::{format_duration, line_counts, tool_icon},
    links,
    permission_prompts::{PermissionPrompts, is_in_transcript},
    timeline::{CardPart, EntryKey, Timeline, tool_detail},
    tool_body::{ToolLook, ToolSummary, render_sections},
};
use crate::thread::ToolEntry;

/// Whether a call gets a card although nobody has to answer it.
fn changes_something(tool: &ToolEntry) -> bool {
    !tool.diffs.is_empty()
        || matches!(
            tool.kind,
            ToolKind::Edit | ToolKind::Delete | ToolKind::Move | ToolKind::Execute
        )
}

impl Timeline {
    pub(super) fn render_tool(
        &self,
        index: usize,
        tool: &ToolEntry,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let thread = self.thread.read(cx);
        let colors = cx.theme().colors();
        let answers = thread
            .permissions
            .iter()
            .enumerate()
            .filter(|(_, permission)| {
                permission.tool_call_id == tool.id && is_in_transcript(thread, permission)
            })
            .map(|(card, permission)| {
                PermissionPrompts::render_placed_answers(
                    &self.permission_prompts,
                    card,
                    permission,
                    cx,
                )
            })
            .collect::<Vec<_>>();
        let needs_answer = !answers.is_empty();
        let is_card = needs_answer || changes_something(tool);
        let key = EntryKey::Tool(tool.id.clone());
        // What the user is asked to allow is in view without a click.
        let opened = self.is_expanded(&key, needs_answer);
        let prepared = self
            .tools
            .prepare(None, ToolLook::of(thread.harness), tool, opened);
        let summary = &prepared.summary;
        let started_subagent = prepared
            .subagents
            .iter()
            .find(|subagent| SubagentState::of_subagent(subagent.status).is_running())
            .or_else(|| prepared.subagents.first())
            .map(|subagent| EntryKey::Subagent {
                tool: tool.id.clone(),
                subagent: subagent.id.clone(),
            });
        let header = self.render_tool_header(
            index,
            tool,
            summary,
            (is_card, needs_answer),
            opened,
            started_subagent,
            cx,
        );
        let plan = (tool.kind == ToolKind::SwitchMode)
            .then(|| self.card_text(key, CardPart::Plan, cx))
            .flatten();
        // The subagents' own view says more than the call's body.
        let body = prepared
            .sections
            .as_ref()
            .filter(|sections| !sections.is_empty() && prepared.subagents.is_empty())
            .map(|sections| {
                v_flex()
                    .debug_selector(move || format!("thread-tool-body-{index}"))
                    .w_full()
                    .min_w_0()
                    .gap_2()
                    .map(|this| {
                        if is_card {
                            this.p_2()
                                .border_t_1()
                                .border_color(colors.border_variant.opacity(0.6))
                        } else {
                            this.ml(rems(0.4))
                                .my_1()
                                .pl_3p5()
                                .border_l_1()
                                .border_color(colors.border_variant)
                        }
                    })
                    .map(|this| match plan {
                        Some(plan) => this.child(
                            div()
                                .debug_selector(move || format!("thread-plan-{index}"))
                                .w_full()
                                .min_w_0()
                                .child(plan),
                        ),
                        None => this.children(render_sections(
                            &format!("tool-{}", tool.id),
                            sections,
                            &thread.directory,
                            window,
                            cx,
                        )),
                    })
            });
        let went_wrong = tool.status == ToolCallStatus::Failed && tool.failure.is_none();
        let card = if is_card {
            ui::flat_card(GLASS_RADIUS_MEDIUM, cx)
                .my_1()
                .overflow_hidden()
                .when(went_wrong, |this| this.border_dashed())
                .when(needs_answer, |this| {
                    this.border_color(cx.theme().status().warning_border)
                })
        } else {
            div()
        };
        card.v_flex()
            .debug_selector(move || format!("thread-tool-{index}"))
            .w_full()
            .min_w_0()
            .child(header)
            .children(body)
            .children(answers)
            .into_any_element()
    }

    fn render_tool_header(
        &self,
        index: usize,
        tool: &ToolEntry,
        summary: &ToolSummary,
        (is_card, needs_answer): (bool, bool),
        opened: bool,
        started_subagent: Option<EntryKey>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let key = EntryKey::Tool(tool.id.clone());
        let counts = summary
            .counts
            .map(|(added, removed)| line_counts(added, removed));
        let is_unfinished = tool.status == ToolCallStatus::Failed && tool.failure.is_some();
        let detail = summary
            .detail
            .clone()
            .filter(|_| counts.is_none() || is_unfinished)
            .map(|detail| {
                div()
                    .debug_selector(move || format!("thread-tool-detail-{index}"))
                    .child(tool_detail(detail))
            });
        let label = Label::new(summary.label.clone())
            .size(LabelSize::Default)
            .color(if is_card {
                Color::Default
            } else {
                Color::Muted
            })
            .truncate();
        let label = match &summary.location {
            Some(location) => self.render_location(index, location, label, cx),
            None => div().min_w_0().child(label).into_any_element(),
        };
        let background_time = tool
            .background
            .then(|| {
                let key = EntryKey::Tool(tool.id.clone());
                let elapsed = self
                    .clocks
                    .running_for(&key, cx.background_executor().now());
                (elapsed.as_secs() > 0).then(|| {
                    div()
                        .flex_none()
                        .debug_selector(move || format!("thread-tool-background-time-{index}"))
                        .child(
                            Label::new(format_duration(elapsed))
                                .size(LabelSize::Small)
                                .color(Color::Placeholder),
                        )
                })
            })
            .flatten();
        h_flex()
            .id(SharedString::from(format!("tool-{}", tool.id)))
            .debug_selector(move || format!("thread-tool-header-{index}"))
            .w_full()
            .min_w_0()
            .py_1()
            .gap_2()
            .map(|this| {
                if is_card {
                    this.px_2p5().py_1p5().rounded(GLASS_RADIUS_MEDIUM - px(1.))
                } else {
                    this.rounded(GLASS_RADIUS_SMALL)
                }
            })
            .when(summary.expandable, |this| {
                this.cursor_pointer()
                    .hover(|style| style.bg(colors.ghost_element_hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle(&key, opened, cx);
                    }))
            })
            .when_some(started_subagent.clone(), |this, subagent| {
                this.cursor_pointer()
                    .hover(|style| style.bg(colors.ghost_element_hover))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_subagent(subagent.clone(), window, cx);
                    }))
            })
            .child(self.tool_status_icon(tool, cx))
            .child(label)
            .child(div().flex_1())
            .children(detail)
            .children(background_time)
            .children(counts)
            .when(needs_answer, |this| {
                this.child(
                    Icon::new(IconName::Warning)
                        .size(IconSize::Small)
                        .color(Color::Warning),
                )
            })
            .when(summary.expandable, |this| {
                this.child(
                    Icon::new(if opened {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .size(IconSize::Small)
                    .color(Color::Placeholder),
                )
            })
            .when(started_subagent.is_some(), |this| {
                this.child(
                    Icon::new(IconName::ChevronRight)
                        .size(IconSize::Small)
                        .color(Color::Placeholder),
                )
            })
            .into_any_element()
    }

    /// The label of a call about one file, which opens that file.
    fn render_location(
        &self,
        index: usize,
        location: &PathWithPosition,
        label: Label,
        cx: &App,
    ) -> AnyElement {
        let file = PathWithPosition {
            path: self.thread.read(cx).directory.join(&location.path),
            ..location.clone()
        };
        div()
            .id(("tool-location", index))
            .debug_selector(move || format!("thread-tool-location-{index}"))
            .min_w_0()
            .cursor_pointer()
            .hover(|style| style.underline())
            .tooltip(Tooltip::text("Open File"))
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                links::open_file(file.clone(), window, cx);
            })
            .child(label)
            .into_any_element()
    }

    pub(super) fn tool_status_icon(&self, tool: &ToolEntry, cx: &App) -> AnyElement {
        if tool.background && tool.status != ToolCallStatus::Failed {
            return self
                .pulses
                .icon(tool_icon(tool.kind), IconSize::Small, Color::Muted, cx)
                .into_any_element();
        }
        match tool.status {
            ToolCallStatus::Pending | ToolCallStatus::InProgress => self
                .pulses
                .icon(tool_icon(tool.kind), IconSize::Small, Color::Muted, cx)
                .into_any_element(),
            ToolCallStatus::Failed if tool.failure.is_none() => Icon::new(IconName::XCircle)
                .size(IconSize::Small)
                .color(Color::Muted)
                .into_any_element(),
            _ => Icon::new(tool_icon(tool.kind))
                .size(IconSize::Small)
                .color(Color::Muted)
                .into_any_element(),
        }
    }
}
