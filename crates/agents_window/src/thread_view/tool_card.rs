use agent_client_protocol_schema::v1::{ToolCallStatus, ToolKind};
use gpui::{
    AnyElement, App, Context, Entity, Hsla, IntoElement, Pixels, RenderOnce, ScrollHandle,
    SharedString, Window,
};
use markdown::{Markdown, MarkdownElement, MarkdownStyle};
use theme::ActiveTheme as _;
use ui::{
    DiffStat, GLASS_RADIUS_MEDIUM, GLASS_RADIUS_SMALL, Tooltip, WithScrollbar as _, prelude::*,
};
use util::paths::PathWithPosition;

use super::{
    child_session_view::SubagentState,
    format::{format_duration, tool_icon},
    links,
    permission_prompts::{
        PermissionPrompts, command_box, is_in_transcript, question_header, question_title,
    },
    scroll_wheel,
    timeline::{CardPart, EntryKey, Timeline, tool_detail},
    tool_body::{
        BodyTexts, PreparedTool, ToolLook, ToolSection, ToolSummary, render_sections_with_texts,
        tool_running,
    },
};
use crate::{
    design,
    text_style::{AgentText, StyledAgentText as _},
    thread::ToolEntry,
};

const PLAN_MAX_HEIGHT: Pixels = px(360.);
const BODY_MAX_HEIGHT: Pixels = px(240.);

/// The command of a step row, drawn in its header where the matches ⌘F found in it are painted.
/// The row keeps it to one line, as it does the plain label it replaces.
#[derive(IntoElement)]
struct HeaderCommand {
    id: SharedString,
    markdown: Entity<Markdown>,
    color: Hsla,
}

impl RenderOnce for HeaderCommand {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.markdown
            .update(cx, |markdown, cx| markdown.parse_before_first_draw(cx));
        let mut style = MarkdownStyle {
            paragraph_spacing: gpui::px(0.),
            ..Default::default()
        };
        style.base_text_style = AgentText::Code.text_style(self.color, cx);
        style.paragraph_line_height = AgentText::Code.line_height(cx);
        style.selection_background_color = cx.theme().colors().element_selection_background;
        style.syntax = cx.theme().syntax().clone();
        div()
            .id(self.id)
            .debug_selector(|| "thread-command-header-text".into())
            .min_w_0()
            .max_h(AgentText::Code.row_height(cx))
            .overflow_hidden()
            .child(MarkdownElement::new(self.markdown, style))
    }
}

fn shows_planned_subagents(sections: &[ToolSection]) -> bool {
    sections
        .iter()
        .any(|section| matches!(section, ToolSection::Subagents(_)))
}

#[derive(IntoElement)]
struct VerticalScroll {
    id: SharedString,
    max_height: Pixels,
    content: AnyElement,
}

impl RenderOnce for VerticalScroll {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let handle = window.use_keyed_state(
            SharedString::from(format!("scroll-{}", self.id)),
            cx,
            |_, _| ScrollHandle::new(),
        );
        let handle = handle.read(cx).clone();
        div()
            .id(SharedString::from(format!("scroll-area-{}", self.id)))
            .w_full()
            .min_w_0()
            .max_h(self.max_height)
            .overflow_y_scroll()
            .track_scroll(&handle)
            .on_scroll_wheel(scroll_wheel::stop_at_end(handle.clone()))
            .vertical_scrollbar_for(&handle, window, cx)
            .child(self.content)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ToolHeaderStyle {
    TopLevel,
    Rail,
}

fn plan_card(index: usize, tool: &ToolEntry, plan: impl IntoElement, cx: &App) -> Div {
    div()
        .debug_selector(move || format!("thread-plan-{index}"))
        .w_full()
        .min_w_0()
        .rounded(GLASS_RADIUS_MEDIUM)
        .bg(cx.theme().colors().editor_background)
        .overflow_hidden()
        .child(VerticalScroll {
            id: SharedString::from(format!("plan-{}", tool.id)),
            max_height: PLAN_MAX_HEIGHT,
            content: div()
                .w_full()
                .min_w_0()
                .px(px(16.))
                .py(px(12.))
                .child(plan)
                .into_any_element(),
        })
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
        let asked = thread
            .permissions
            .iter()
            .enumerate()
            .filter(|(_, permission)| {
                permission.tool_call_id == tool.id && is_in_transcript(thread, permission)
            })
            .collect::<Vec<_>>();
        let question = asked
            .first()
            .map(|(_, permission)| question_title(thread, permission));
        let answers = asked
            .into_iter()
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
        let running = tool_running(tool);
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

        let plan = (tool.kind == ToolKind::SwitchMode)
            .then(|| self.card_text(key, CardPart::Plan, cx))
            .flatten();
        let has_plan = plan.is_some();
        // The subagents' own view says more than the call's body.
        let sections = prepared
            .sections
            .as_ref()
            .filter(|sections| !sections.is_empty() && prepared.subagents.is_empty());
        // A question says above the box what is in it, unless the box holds just the command.
        let is_shown_by_box =
            summary.command || sections.is_some_and(|sections| shows_planned_subagents(sections));
        let body = sections.map(|sections| {
            let content = v_flex()
                .debug_selector(move || format!("thread-tool-body-{index}"))
                .w_full()
                .min_w_0()
                .gap(px(12.))
                // The command of a question is opaque, so that the warmth of its card stays out.
                .when(
                    needs_answer && !cx.theme().appearance().is_light(),
                    |this| {
                        this.rounded(GLASS_RADIUS_MEDIUM)
                            .bg(colors.editor_background)
                    },
                )
                .when(!needs_answer, |this| {
                    this.ml(px(7.))
                        .my(px(4.))
                        .pl(px(16.))
                        .border_l_1()
                        .border_color(ui::separator_color(cx))
                })
                .map(|this| match plan {
                    Some(plan) => this.child(plan_card(index, tool, plan, cx)),
                    None => this.children(render_sections_with_texts(
                        &format!("tool-{}", tool.id),
                        sections,
                        thread.working_directory(),
                        None,
                        self.body_texts(tool, needs_answer).as_ref(),
                        running,
                        !needs_answer,
                        Some(&cx.weak_entity()),
                        window,
                        cx,
                    )),
                });
            if has_plan {
                content.into_any_element()
            } else {
                VerticalScroll {
                    id: SharedString::from(format!("body-{}", tool.id)),
                    max_height: BODY_MAX_HEIGHT,
                    content: content.into_any_element(),
                }
                .into_any_element()
            }
        });
        let card = match question {
            Some(title) => {
                let context = (sections.is_some() && !is_shown_by_box).then(|| {
                    let label = Label::new(summary.label.clone())
                        .color(Color::Muted)
                        .truncate();
                    match &summary.location {
                        Some(location) => self.render_location(index, location, label, cx),
                        None => div().min_w_0().child(label).into_any_element(),
                    }
                });
                let body = body.map_or_else(
                    || command_box(summary.label.clone(), cx).into_any_element(),
                    IntoElement::into_any_element,
                );
                design::approval_card(cx)
                    .child(
                        question_header(title, None, cx)
                            .debug_selector(move || format!("thread-tool-header-{index}")),
                    )
                    .children(context)
                    .child(body)
            }
            None => div()
                .child(self.render_tool_header(
                    index,
                    tool,
                    summary,
                    ToolHeaderStyle::TopLevel,
                    opened,
                    started_subagent,
                    cx,
                ))
                .children(body),
        };
        card.v_flex()
            .debug_selector(move || format!("thread-tool-{index}"))
            .w_full()
            .min_w_0()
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
            .children(
                self.render_tool_sections(
                    index,
                    tool,
                    &prepared,
                    Some(&prepared.summary.label),
                    window,
                    cx,
                )
                // Room between the line of a command and what it printed.
                .map(|sections| sections.pt(px(4.))),
            )
            .into_any_element()
    }

    pub(super) fn render_tool_sections(
        &self,
        index: usize,
        tool: &ToolEntry,
        prepared: &PreparedTool,
        title: Option<&str>,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let sections = prepared
            .sections
            .as_ref()
            .filter(|sections| !sections.is_empty())?;
        let running = tool_running(tool);
        Some(
            v_flex()
                .debug_selector(move || format!("thread-tool-body-{index}"))
                .w_full()
                .min_w_0()
                .gap(px(12.))
                .pb(px(8.))
                .children(render_sections_with_texts(
                    &format!("tool-{}", tool.id),
                    sections,
                    self.thread.read(cx).working_directory(),
                    title,
                    self.body_texts(tool, false).as_ref(),
                    running,
                    true,
                    Some(&cx.weak_entity()),
                    window,
                    cx,
                )),
        )
    }

    /// The Markdown ⌘F searches in this call's body, or none where the body is not the
    /// conversation's: a question that waits for an answer shows its command on its own
    /// card, which ⌘F does not search.
    fn body_texts(&self, tool: &ToolEntry, asked: bool) -> Option<BodyTexts> {
        if asked {
            return None;
        }
        let texts = self.tool_texts.get(&tool.id)?;
        Some(BodyTexts {
            command: texts.command.clone(),
            output: texts.output.clone(),
        })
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

    /// What one step was about, under the line that only counts it.
    pub(super) fn render_tool_title(
        &self,
        index: usize,
        tool: &ToolEntry,
        summary: &ToolSummary,
        cx: &Context<Self>,
    ) -> Div {
        let label = Label::new(summary.label.clone())
            .color(Color::Muted)
            .truncate();
        let label = match &summary.location {
            Some(location) => self.render_location(index, location, label, cx),
            None => div().min_w_0().child(label).into_any_element(),
        };
        h_flex()
            .debug_selector(move || format!("thread-tool-title-{index}"))
            .w_full()
            .min_w_0()
            .min_h(px(28.))
            .gap(px(8.))
            .child(self.tool_status_icon(tool, cx))
            .child(h_flex().flex_1().min_w_0().child(label))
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
        let is_rail = style == ToolHeaderStyle::Rail;
        let counts = summary.counts.map(|(added, removed)| {
            DiffStat::new(("tool-diff-counts", index), added, removed)
                .label_size(LabelSize::Default)
        });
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
        let text_style = if is_rail && summary.command {
            AgentText::Code
        } else {
            AgentText::Body
        };
        // In a step row whose body holds the command back because this header says it whole,
        // the header draws the searched Markdown instead of the plain label, so that its
        // matches are painted where the user reads the command and stepping reveals them here.
        let header_command = is_rail
            .then(|| self.header_command_text(tool, summary, cx))
            .flatten();
        let label = match header_command {
            Some(markdown) => HeaderCommand {
                id: format!("tool-{}-header-command", tool.id).into(),
                markdown,
                color: colors.text_muted,
            }
            .into_any_element(),
            None => div()
                .min_w_0()
                .truncate()
                .agent_text(text_style, cx)
                .child(summary.label.clone())
                .into_any_element(),
        };
        let label = match &summary.location {
            Some(location) => self.render_location(index, location, label, cx),
            None => div().min_w_0().child(label).into_any_element(),
        };
        let background_time = self.render_background_time(index, tool, cx);
        let hovers_background = started_subagent.is_some() || (summary.expandable && !is_rail);
        let hover_text = colors.text;
        let hover_background = colors.ghost_element_hover;
        let line = h_flex()
            .id(SharedString::from(format!("tool-{}", tool.id)))
            .debug_selector(move || format!("thread-tool-header-{index}"))
            .w_full()
            .min_w_0()
            .gap(px(8.))
            .text_color(colors.text_muted)
            .hover(move |style| {
                let style = style.text_color(hover_text);
                if hovers_background {
                    style.bg(hover_background)
                } else {
                    style
                }
            })
            .map(|this| {
                if is_rail {
                    this.min_h(px(28.))
                } else {
                    this.rounded(GLASS_RADIUS_SMALL)
                }
            })
            .when(summary.expandable, |this| {
                this.cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle(&key, opened, cx);
                    }))
            })
            .when_some(started_subagent.clone(), |this, subagent| {
                this.cursor_pointer()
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
                .when(summary.expandable, |this| {
                    this.child(
                        Icon::new(if opened {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .size(IconSize::Small)
                        .color(Color::Muted),
                    )
                })
                .when(started_subagent.is_some(), |this| {
                    this.child(
                        Icon::new(IconName::ChevronRight)
                            .size(IconSize::Small)
                            .color(Color::Muted),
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
        let directory = self.thread.read(cx).working_directory().to_path_buf();
        let file = PathWithPosition {
            path: directory.join(&location.path),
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
                links::open_file(file.clone(), Some(directory.clone()), window, cx);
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
                .color(Color::Custom(ui::danger_color(cx)))
                .into_any_element(),
            _ => Icon::new(tool_icon(tool.kind))
                .size(IconSize::Medium)
                .color(Color::Muted)
                .into_any_element(),
        }
    }
}
