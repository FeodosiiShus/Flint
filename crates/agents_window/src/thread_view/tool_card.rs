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
    tool_body::{PreparedTool, ToolLook, ToolSummary, render_sections},
};
use crate::{design, thread::ToolEntry};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ToolHeaderStyle {
    Card { needs_answer: bool },
    TopLevel,
    Rail,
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
            if needs_answer {
                ToolHeaderStyle::Card { needs_answer }
            } else {
                ToolHeaderStyle::TopLevel
            },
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
                        if needs_answer {
                            this.p_2()
                                .border_t_1()
                                .border_color(colors.border_variant.opacity(0.6))
                        } else {
                            this.ml(px(7.))
                                .my_1()
                                .pl(px(16.))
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
        let card = if needs_answer {
            design::raised_card(design::CARD_RADIUS, cx)
                .border_color(cx.theme().status().warning_border)
                .overflow_hidden()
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

    pub(super) fn render_tool_step_row(
        &self,
        index: usize,
        tool: &ToolEntry,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let thread = self.thread.read(cx);
        let key = EntryKey::Tool(tool.id.clone());
        let opened = self.is_expanded(&key, false);
        let prepared = self
            .tools
            .prepare(None, ToolLook::of(thread.harness), tool, opened);
        let header = self.render_tool_header(
            index,
            tool,
            &prepared.summary,
            ToolHeaderStyle::Rail,
            opened,
            None,
            cx,
        );
        v_flex()
            .w_full()
            .min_w_0()
            .child(header)
            .children(self.render_tool_sections(index, tool, &prepared, window, cx))
            .into_any_element()
    }

    pub(super) fn render_tool_sections(
        &self,
        index: usize,
        tool: &ToolEntry,
        prepared: &PreparedTool,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let sections = prepared
            .sections
            .as_ref()
            .filter(|sections| !sections.is_empty())?;
        Some(
            v_flex()
                .debug_selector(move || format!("thread-tool-body-{index}"))
                .w_full()
                .min_w_0()
                .gap_2()
                .pb_2()
                .children(render_sections(
                    &format!("tool-{}", tool.id),
                    sections,
                    &self.thread.read(cx).directory,
                    window,
                    cx,
                )),
        )
    }

    pub(super) fn render_background_time(
        &self,
        index: usize,
        tool: &ToolEntry,
        cx: &App,
    ) -> Option<Div> {
        if !tool.background {
            return None;
        }
        let elapsed = self.clocks.running_for(
            &EntryKey::Tool(tool.id.clone()),
            cx.background_executor().now(),
        );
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
    }

    fn render_tool_header(
        &self,
        index: usize,
        tool: &ToolEntry,
        summary: &ToolSummary,
        style: ToolHeaderStyle,
        opened: bool,
        started_subagent: Option<EntryKey>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let key = EntryKey::Tool(tool.id.clone());
        let is_card = matches!(style, ToolHeaderStyle::Card { .. });
        let is_rail = style == ToolHeaderStyle::Rail;
        let needs_answer = matches!(style, ToolHeaderStyle::Card { needs_answer: true });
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
                    .flex_none()
                    .debug_selector(move || format!("thread-tool-detail-{index}"))
                    .child(tool_detail(detail))
            });
        let rail_command = summary
            .label
            .strip_prefix("$ ")
            .filter(|_| is_rail && tool.kind == ToolKind::Execute);
        let label = if let Some(command) = rail_command {
            Label::new(command.to_string())
                .size(LabelSize::Small)
                .buffer_font(cx)
                .color(Color::Muted)
                .truncate()
        } else {
            Label::new(summary.label.clone())
                .size(LabelSize::Default)
                .color(if is_card {
                    Color::Default
                } else {
                    Color::Muted
                })
                .truncate()
        };
        let label = match &summary.location {
            Some(location) => self.render_location(index, location, label, cx),
            None => div().min_w_0().child(label).into_any_element(),
        };
        let background_time = self.render_background_time(index, tool, cx);
        let line = h_flex()
            .id(SharedString::from(format!("tool-{}", tool.id)))
            .debug_selector(move || format!("thread-tool-header-{index}"))
            .w_full()
            .min_w_0()
            .gap_2()
            .map(|this| {
                if is_card {
                    this.px_2p5().py_1p5().rounded(GLASS_RADIUS_MEDIUM - px(1.))
                } else if is_rail {
                    this.min_h(px(28.))
                } else {
                    this.rounded(GLASS_RADIUS_SMALL)
                }
            })
            .when(summary.expandable, |this| {
                this.cursor_pointer()
                    .when(!is_rail, |this| {
                        this.hover(|style| style.bg(colors.ghost_element_hover))
                    })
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
            .child(self.tool_status_icon(tool, cx));
        let line = if is_rail {
            line.items_center()
                // A flex row, so that a file link is only as wide as its text.
                .child(h_flex().flex_1().min_w_0().child(label))
                .children(detail)
                .children(background_time)
                .children(counts)
        } else {
            line.child(label)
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
        };
        line.into_any_element()
    }

    /// The label of a call about one file, which opens that file.
    pub(super) fn render_location<E: IntoElement + 'static>(
        &self,
        index: usize,
        location: &PathWithPosition,
        label: E,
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
                .icon(tool_icon(tool.kind), IconSize::Medium, Color::Muted, cx)
                .into_any_element();
        }
        match tool.status {
            ToolCallStatus::Pending | ToolCallStatus::InProgress => self
                .pulses
                .icon(tool_icon(tool.kind), IconSize::Medium, Color::Muted, cx)
                .into_any_element(),
            ToolCallStatus::Failed if tool.failure.is_none() => Icon::new(IconName::XCircle)
                .size(IconSize::Medium)
                .color(Color::Muted)
                .into_any_element(),
            _ => Icon::new(tool_icon(tool.kind))
                .size(IconSize::Medium)
                .color(Color::Muted)
                .into_any_element(),
        }
    }
}
