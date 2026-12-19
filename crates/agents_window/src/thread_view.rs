use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    time::Duration,
};

use agent_client_protocol_schema::v1::{
    PermissionOptionKind, PlanEntryStatus, ToolCallStatus, ToolKind,
};
use editor::{Editor, EditorElement, EditorStyle};
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, Context, Entity, FocusHandle, Focusable,
    ScrollHandle, SharedString, Subscription, TextStyle, Window, pulsating_between, px,
};
use markdown::{MarkdownElement, MarkdownFont, MarkdownStyle};
use settings::Settings as _;
use theme::ActiveTheme as _;
use ui::{
    CloseButton, CloseButtonSize, ContextMenu, DropdownMenu, DropdownStyle, Tooltip, prelude::*,
};

use crate::{
    SendMessage, StopTurn, ToggleReview,
    thread::{
        AgentThread, DiffLine, FileDiff, OptionCategory, SlashCommand, ThreadEntry, ThreadEvent,
        ThreadStatus, ToolEntry,
    },
};

const TIMELINE_WIDTH: f32 = 760.;
const REVIEW_WIDTH: f32 = 460.;
/// Long tool output and diffs are cut here; the rest is in the file itself.
const MAX_SHOWN_LINES: usize = 400;
/// How close to the end the timeline has to be to keep following new output.
const FOLLOW_DISTANCE: f32 = 32.;

/// The chat for one agent: what it did, what it asks, and the box to answer.
pub struct ThreadView {
    thread: Entity<AgentThread>,
    composer: Entity<Editor>,
    branch: Option<SharedString>,
    is_linked_worktree: bool,
    scroll_handle: ScrollHandle,
    pub(crate) expanded_entries: HashSet<usize>,
    collapsed_files: HashSet<PathBuf>,
    pub(crate) review_open: bool,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl ThreadView {
    pub fn new(
        thread: Entity<AgentThread>,
        branch: Option<SharedString>,
        is_linked_worktree: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let composer = cx.new(|cx| {
            let mut editor = Editor::auto_height(1, 10, window, cx);
            editor.set_placeholder_text("Send follow-up…  / for commands", window, cx);
            editor
        });
        let scroll_handle = ScrollHandle::new();
        let subscriptions = vec![
            cx.observe(&thread, |this, _, cx| {
                if this.is_following() {
                    this.scroll_handle.scroll_to_bottom();
                }
                cx.notify();
            }),
            cx.subscribe(&thread, |_, _, _: &ThreadEvent, cx| cx.notify()),
            cx.observe(&composer, |_, _, cx| cx.notify()),
        ];
        Self {
            thread,
            composer,
            branch,
            is_linked_worktree,
            scroll_handle,
            expanded_entries: HashSet::default(),
            collapsed_files: HashSet::default(),
            review_open: false,
            focus_handle: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    #[cfg(test)]
    pub fn composer(&self) -> &Entity<Editor> {
        &self.composer
    }

    fn is_following(&self) -> bool {
        let offset = self.scroll_handle.offset().y;
        let max_offset = self.scroll_handle.max_offset().y;
        -offset >= max_offset - px(FOLLOW_DISTANCE)
    }

    pub fn send_message(&mut self, _: &SendMessage, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).text(cx);
        if text.trim().is_empty() {
            return;
        }
        self.thread.update(cx, |thread, cx| thread.send(text, cx));
        self.composer
            .update(cx, |editor, cx| editor.set_text("", window, cx));
        self.scroll_handle.scroll_to_bottom();
        cx.notify();
    }

    pub fn stop(&mut self, _: &StopTurn, _: &mut Window, cx: &mut Context<Self>) {
        if !self.thread.read(cx).status.is_running() {
            cx.propagate();
            return;
        }
        self.thread.update(cx, |thread, cx| thread.cancel(cx));
    }

    pub fn toggle_review(&mut self, _: &ToggleReview, _: &mut Window, cx: &mut Context<Self>) {
        self.review_open = !self.review_open;
        cx.notify();
    }

    /// The commands matching what is typed, while the composer holds only a
    /// command name.
    pub fn matching_commands(&self, cx: &App) -> Vec<SlashCommand> {
        let text = self.composer.read(cx).text(cx);
        let Some(query) = text.strip_prefix('/') else {
            return Vec::new();
        };
        if query.contains(char::is_whitespace) {
            return Vec::new();
        }
        self.thread
            .read(cx)
            .commands
            .iter()
            .filter(|command| command.name.starts_with(query))
            .cloned()
            .collect()
    }

    fn insert_command(&mut self, name: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.composer.update(cx, |editor, cx| {
            editor.set_text(format!("/{name} "), window, cx);
            editor.move_to_end(&editor::actions::MoveToEnd, window, cx);
        });
        window.focus(&self.composer.focus_handle(cx), cx);
    }

    fn toggle_entry(&mut self, index: usize, cx: &mut Context<Self>) {
        if !self.expanded_entries.remove(&index) {
            self.expanded_entries.insert(index);
        }
        cx.notify();
    }

    fn render_entry(
        &self,
        index: usize,
        entry: &ThreadEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let expanded = self.expanded_entries.contains(&index);
        match entry {
            ThreadEntry::User { text } => div()
                .w_full()
                .mt_3()
                .px_3()
                .py_2()
                .rounded_lg()
                .border_1()
                .border_color(colors.border_variant.opacity(0.7))
                .bg(colors.element_background.opacity(0.6))
                .child(Label::new(text.clone()))
                .into_any_element(),
            ThreadEntry::Assistant { markdown, .. } => div()
                .w_full()
                .py_1()
                .child(MarkdownElement::new(
                    markdown.clone(),
                    MarkdownStyle::themed(MarkdownFont::Preview, window, cx),
                ))
                .into_any_element(),
            ThreadEntry::Thought {
                text,
                started,
                duration,
            } => {
                let label: SharedString = match duration {
                    Some(duration) => format!("Thought {}", format_duration(*duration)).into(),
                    None => format!("Thinking {}", format_duration(started.elapsed())).into(),
                };
                let body = expanded.then(|| {
                    div().pl_6().pb_1().child(
                        Label::new(text.clone())
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                });
                v_flex()
                    .w_full()
                    .child(activity_line(
                        ("thought", index),
                        IconName::ToolThink,
                        label,
                        None,
                        duration.is_none(),
                        Some(expanded),
                        cx.listener(move |this, _, _, cx| this.toggle_entry(index, cx)),
                    ))
                    .children(body)
                    .into_any_element()
            }
            ThreadEntry::Tool(tool) => self.render_tool(index, tool, expanded, cx),
            ThreadEntry::Notice { text, is_error } => h_flex()
                .gap_2()
                .py_1()
                .child(
                    Icon::new(if *is_error {
                        IconName::XCircle
                    } else {
                        IconName::Info
                    })
                    .size(IconSize::Small)
                    .color(if *is_error {
                        Color::Error
                    } else {
                        Color::Muted
                    }),
                )
                .child(
                    Label::new(text.clone())
                        .size(LabelSize::Small)
                        .color(if *is_error {
                            Color::Error
                        } else {
                            Color::Muted
                        }),
                )
                .into_any_element(),
        }
    }

    fn render_tool(
        &self,
        index: usize,
        tool: &ToolEntry,
        expanded: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let running = matches!(
            tool.status,
            ToolCallStatus::Pending | ToolCallStatus::InProgress
        );
        let failed = tool.status == ToolCallStatus::Failed;
        let (added, removed) = tool.diffs.iter().fold((0, 0), |(added, removed), diff| {
            let (diff_added, diff_removed) = diff.line_counts();
            (added + diff_added, removed + diff_removed)
        });
        let counts = (!tool.diffs.is_empty()).then(|| line_counts(added, removed));
        let expandable = !tool.diffs.is_empty() || tool.output.is_some();
        let mut line = activity_line(
            ("tool", index),
            if failed {
                IconName::XCircle
            } else {
                tool_icon(tool.kind)
            },
            tool_label(tool),
            counts,
            running,
            expandable.then_some(expanded),
            cx.listener(move |this, _, _, cx| this.toggle_entry(index, cx)),
        );
        if failed {
            line = line.text_color(cx.theme().status().error);
        }
        let details = (expanded && expandable).then(|| {
            v_flex()
                .pl_6()
                .pb_2()
                .gap_2()
                .children(tool.diffs.iter().map(|diff| render_diff(diff, cx)))
                .children(tool.output.clone().map(|output| render_output(&output, cx)))
        });
        v_flex()
            .w_full()
            .child(line)
            .children(details)
            .into_any_element()
    }

    fn render_permissions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        if thread.permissions.is_empty() {
            return None;
        }
        let colors = cx.theme().colors();
        let cards = thread
            .permissions
            .iter()
            .enumerate()
            .map(|(index, permission)| {
                let buttons =
                    permission
                        .options
                        .iter()
                        .enumerate()
                        .map(|(option_index, option)| {
                            let request_id = permission.request_id.clone();
                            let option_id = option.option_id.clone();
                            let allows = matches!(
                                option.kind,
                                PermissionOptionKind::AllowOnce | PermissionOptionKind::AllowAlways
                            );
                            Button::new(
                                ("permission-option", index * 16 + option_index),
                                option.name.clone(),
                            )
                            .style(if allows {
                                ButtonStyle::Filled
                            } else {
                                ButtonStyle::Subtle
                            })
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    let request_id = request_id.clone();
                                    let option_id = option_id.clone();
                                    this.thread.update(cx, |thread, cx| {
                                        thread.answer_permission(&request_id, Some(option_id), cx)
                                    });
                                },
                            ))
                        });
                v_flex()
                    .gap_2()
                    .p_3()
                    .rounded_lg()
                    .border_1()
                    .border_color(cx.theme().status().warning_border)
                    .bg(colors.element_background.opacity(0.7))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Icon::new(IconName::Warning)
                                    .size(IconSize::Small)
                                    .color(Color::Warning),
                            )
                            .child(Label::new(permission.title.clone())),
                    )
                    .child(h_flex().gap_1().flex_wrap().children(buttons))
            });
        Some(v_flex().gap_2().children(cards).into_any_element())
    }

    fn render_plan(&self, cx: &App) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        if thread.plan.is_empty() || !thread.status.is_running() {
            return None;
        }
        let colors = cx.theme().colors();
        let done = thread
            .plan
            .iter()
            .filter(|item| item.status == PlanEntryStatus::Completed)
            .count();
        Some(
            v_flex()
                .gap_1()
                .px_3()
                .py_2()
                .rounded_lg()
                .border_1()
                .border_color(colors.border_variant.opacity(0.7))
                .bg(colors.element_background.opacity(0.5))
                .child(
                    Label::new(format!("Plan · {done} of {}", thread.plan.len()))
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .children(thread.plan.iter().map(|item| {
                    let (icon, color) = match item.status {
                        PlanEntryStatus::Completed => (IconName::Check, Color::Success),
                        PlanEntryStatus::InProgress => (IconName::ArrowRight, Color::Accent),
                        _ => (IconName::Circle, Color::Muted),
                    };
                    h_flex()
                        .gap_2()
                        .child(Icon::new(icon).size(IconSize::XSmall).color(color))
                        .child(
                            Label::new(item.content.clone())
                                .size(LabelSize::Small)
                                .color(if item.status == PlanEntryStatus::Completed {
                                    Color::Muted
                                } else {
                                    Color::Default
                                }),
                        )
                }))
                .into_any_element(),
        )
    }

    fn render_changes_summary(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        if thread.status.is_running() {
            return None;
        }
        let changed = thread.changed_files();
        if changed.is_empty() {
            return None;
        }
        let colors = cx.theme().colors();
        let (added, removed) = total_counts(&changed);
        Some(
            h_flex()
                .id("changes-summary")
                .mt_2()
                .px_3()
                .py_2()
                .gap_2()
                .rounded_lg()
                .border_1()
                .border_color(colors.border_variant.opacity(0.7))
                .bg(colors.element_background.opacity(0.5))
                .cursor_pointer()
                .hover(|style| style.bg(colors.element_hover.opacity(0.7)))
                .child(
                    Icon::new(IconName::FileDiff)
                        .size(IconSize::Small)
                        .color(Color::Muted),
                )
                .child(Label::new(files_changed_label(changed.len())))
                .child(line_counts(added, removed))
                .child(div().flex_1())
                .child(Label::new("Review").color(Color::Accent))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.review_open = true;
                    cx.notify();
                }))
                .into_any_element(),
        )
    }

    fn render_commands(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let commands = self.matching_commands(cx);
        if commands.is_empty() {
            return None;
        }
        let colors = cx.theme().colors();
        Some(
            v_flex()
                .id("slash-commands")
                .max_h(px(240.))
                .overflow_y_scroll()
                .p_1()
                .rounded_lg()
                .border_1()
                .border_color(colors.border_variant)
                .bg(colors.elevated_surface_background)
                .children(commands.into_iter().enumerate().map(|(index, command)| {
                    let name = command.name.clone();
                    h_flex()
                        .id(("slash-command", index))
                        .px_2()
                        .py_1()
                        .gap_2()
                        .rounded_md()
                        .cursor_pointer()
                        .hover(|style| style.bg(colors.element_hover))
                        .child(Label::new(format!("/{}", command.name)))
                        .child(
                            Label::new(command.description.clone())
                                .size(LabelSize::Small)
                                .color(Color::Muted)
                                .truncate(),
                        )
                        .when_some(command.hint, |this, hint| {
                            this.child(
                                Label::new(hint)
                                    .size(LabelSize::XSmall)
                                    .color(Color::Placeholder),
                            )
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.insert_command(name.clone(), window, cx)
                        }))
                }))
                .into_any_element(),
        )
    }

    fn render_options(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let thread = self.thread.read(cx);
        let mut options = thread.options.clone();
        options.sort_by_key(|option| match option.category {
            OptionCategory::Model => 0,
            OptionCategory::Mode => 1,
            OptionCategory::Thinking => 2,
            OptionCategory::Other => 3,
        });
        options
            .into_iter()
            .filter(|option| option.choices.len() > 1)
            .map(|option| {
                let weak_thread = self.thread.downgrade();
                let option_id = option.id.clone();
                let current = option.current.clone();
                let choices = option.choices.clone();
                let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
                    for choice in choices {
                        let weak_thread = weak_thread.clone();
                        let option_id = option_id.clone();
                        let value = choice.value.clone();
                        menu = menu.toggleable_entry(
                            choice.name.clone(),
                            choice.value == current,
                            ui::IconPosition::Start,
                            None,
                            move |_, cx| {
                                weak_thread
                                    .update(cx, |thread, cx| {
                                        thread.set_option(&option_id, value.clone(), cx)
                                    })
                                    .ok();
                            },
                        );
                    }
                    menu
                });
                DropdownMenu::new(
                    SharedString::from(format!("thread-option-{}", option.id)),
                    option.current_name(),
                    menu,
                )
                .style(DropdownStyle::Ghost)
                .trigger_size(ButtonSize::Compact)
                .trigger_tooltip(Tooltip::text(option.name))
                .into_any_element()
            })
            .collect()
    }

    fn render_composer(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let options = self.render_options(window, cx);
        let colors = cx.theme().colors();
        let thread = self.thread.read(cx);
        let running = thread.status.is_running();
        let can_send = !matches!(
            thread.status,
            ThreadStatus::Failed(_) | ThreadStatus::Closed(_)
        );
        let action_button = if running {
            IconButton::new("stop-turn", IconName::Stop)
                .style(ButtonStyle::Filled)
                .icon_color(Color::Error)
                .tooltip(Tooltip::for_action_title("Stop", &StopTurn))
                .on_click(cx.listener(|this, _, window, cx| this.stop(&StopTurn, window, cx)))
        } else {
            IconButton::new("send-message", IconName::ArrowUp)
                .style(ButtonStyle::Filled)
                .disabled(!can_send)
                .tooltip(Tooltip::for_action_title("Send", &SendMessage))
                .on_click(
                    cx.listener(|this, _, window, cx| this.send_message(&SendMessage, window, cx)),
                )
        };
        v_flex()
            .key_context("AgentComposer")
            .on_action(cx.listener(Self::send_message))
            .w_full()
            .gap_1()
            .p_2()
            .rounded_xl()
            .border_1()
            .border_color(colors.border_variant)
            .bg(colors.editor_background.opacity(0.85))
            .child(div().px_1().child(composer_editor(&self.composer, cx)))
            .child(
                h_flex()
                    .gap_1()
                    .child(h_flex().flex_1().min_w_0().gap_0p5().children(options))
                    .child(action_button),
            )
            .into_any_element()
    }

    fn render_footer(&self, cx: &App) -> AnyElement {
        let thread = self.thread.read(cx);
        let status: SharedString = match &thread.status {
            ThreadStatus::Starting => format!("Starting {}…", thread.harness.name()).into(),
            ThreadStatus::Idle => "Ready".into(),
            ThreadStatus::Working { since } => {
                format!("Working {}", format_duration(since.elapsed())).into()
            }
            ThreadStatus::NeedsApproval => "Waiting for approval".into(),
            ThreadStatus::Failed(_) => "Failed".into(),
            ThreadStatus::Closed(_) => "Stopped".into(),
        };
        let branch_label: SharedString = self.branch.clone().unwrap_or_else(|| "Local".into());
        h_flex()
            .w_full()
            .px_2()
            .gap_3()
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        Icon::new(IconName::GitBranch)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    )
                    .child(
                        Label::new(branch_label)
                            .size(LabelSize::XSmall)
                            .color(Color::Muted),
                    ),
            )
            .child(
                Label::new(if self.is_linked_worktree {
                    "Worktree"
                } else {
                    "Local"
                })
                .size(LabelSize::XSmall)
                .color(Color::Muted),
            )
            .child(div().flex_1())
            .child(
                Label::new(status)
                    .size(LabelSize::XSmall)
                    .color(Color::Muted),
            )
            .when_some(thread.context.clone(), |this, context| {
                this.child(
                    div()
                        .id("context-usage")
                        .child(
                            Label::new(format!("Context {}%", context.percent()))
                                .size(LabelSize::XSmall)
                                .color(if context.percent() >= 85 {
                                    Color::Warning
                                } else {
                                    Color::Muted
                                }),
                        )
                        .tooltip(Tooltip::text(format!(
                            "{} of {} tokens",
                            context.used, context.size
                        ))),
                )
            })
            .into_any_element()
    }

    fn render_start_state(&self, cx: &App) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let (icon, color, text): (IconName, Color, SharedString) = match &thread.status {
            ThreadStatus::Starting if thread.entries.is_empty() => (
                IconName::LoadCircle,
                Color::Muted,
                format!("Starting {}…", thread.harness.name()).into(),
            ),
            ThreadStatus::Failed(reason) => (IconName::XCircle, Color::Error, reason.clone()),
            ThreadStatus::Closed(reason) => (IconName::Info, Color::Muted, reason.clone()),
            _ => return None,
        };
        Some(
            h_flex()
                .items_start()
                .gap_2()
                .py_2()
                .child(Icon::new(icon).size(IconSize::Small).color(color))
                .child(Label::new(text).size(LabelSize::Small).color(color))
                .into_any_element(),
        )
    }

    fn render_review(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let changed = self.thread.read(cx).changed_files();
        let (added, removed) = total_counts(&changed);
        let directory = self.thread.read(cx).directory.clone();
        v_flex()
            .w(px(REVIEW_WIDTH))
            .h_full()
            .flex_none()
            .border_l_1()
            .border_color(colors.border_variant.opacity(0.6))
            .bg(colors.panel_background.opacity(0.5))
            .child(
                h_flex()
                    .px_3()
                    .py_2()
                    .gap_2()
                    .border_b_1()
                    .border_color(colors.border_variant.opacity(0.6))
                    .child(Label::new(files_changed_label(changed.len())))
                    .child(line_counts(added, removed))
                    .child(div().flex_1())
                    .child(
                        CloseButton::new("close-review", CloseButtonSize::Header)
                            .aria_label("Close review")
                            .tooltip(Tooltip::for_action_title("Close Review", &ToggleReview))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_review(&ToggleReview, window, cx)
                            })),
                    ),
            )
            .child(
                v_flex()
                    .id("review-files")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_2()
                    .gap_2()
                    .when(changed.is_empty(), |this| {
                        this.child(
                            Label::new("The agent has not changed any files yet.")
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        )
                    })
                    .children(changed.into_iter().enumerate().map(|(index, diff)| {
                        let collapsed = self.collapsed_files.contains(&diff.path);
                        let (added, removed) = diff.line_counts();
                        let path = diff.path.clone();
                        v_flex()
                            .rounded_md()
                            .border_1()
                            .border_color(colors.border_variant.opacity(0.7))
                            .child(
                                h_flex()
                                    .id(("review-file", index))
                                    .px_2()
                                    .py_1()
                                    .gap_2()
                                    .cursor_pointer()
                                    .hover(|style| style.bg(colors.element_hover.opacity(0.6)))
                                    .child(
                                        Icon::new(if collapsed {
                                            IconName::ChevronRight
                                        } else {
                                            IconName::ChevronDown
                                        })
                                        .size(IconSize::XSmall)
                                        .color(Color::Muted),
                                    )
                                    .child(
                                        Label::new(relative_path(&diff.path, &directory))
                                            .size(LabelSize::Small)
                                            .truncate(),
                                    )
                                    .child(div().flex_1())
                                    .child(line_counts(added, removed))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if !this.collapsed_files.remove(&path) {
                                            this.collapsed_files.insert(path.clone());
                                        }
                                        cx.notify();
                                    })),
                            )
                            .when(!collapsed, |this| this.child(render_diff(&diff, cx)))
                    })),
            )
            .into_any_element()
    }
}

impl Focusable for ThreadView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.composer.focus_handle(cx)
    }
}

impl Render for ThreadView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entries = self.thread.read(cx).entries.clone();
        let rendered_entries = entries
            .iter()
            .enumerate()
            .map(|(index, entry)| self.render_entry(index, entry, window, cx))
            .collect::<Vec<_>>();
        let start_state = self.render_start_state(cx);
        let changes = self.render_changes_summary(cx);
        let permissions = self.render_permissions(cx);
        let plan = self.render_plan(cx);
        let commands = self.render_commands(cx);
        let composer = self.render_composer(window, cx);
        let footer = self.render_footer(cx);
        let review = self.review_open.then(|| self.render_review(cx));

        h_flex()
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::stop))
            .on_action(cx.listener(Self::toggle_review))
            .size_full()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(
                        div()
                            .id("thread-timeline")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll_handle)
                            .child(
                                v_flex()
                                    .mx_auto()
                                    .w_full()
                                    .max_w(px(TIMELINE_WIDTH))
                                    .px_6()
                                    .pt_2()
                                    .pb_6()
                                    .gap_1()
                                    .children(rendered_entries)
                                    .children(start_state)
                                    .children(changes),
                            ),
                    )
                    .child(
                        v_flex()
                            .flex_none()
                            .mx_auto()
                            .w_full()
                            .max_w(px(TIMELINE_WIDTH))
                            .px_6()
                            .pb_3()
                            .gap_2()
                            .children(permissions)
                            .children(plan)
                            .children(commands)
                            .child(composer)
                            .child(footer),
                    ),
            )
            .children(review)
    }
}

fn activity_line(
    id: impl Into<ElementId>,
    icon: IconName,
    label: SharedString,
    trailing: Option<AnyElement>,
    running: bool,
    expanded: Option<bool>,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let id = id.into();
    let icon = Icon::new(icon).size(IconSize::Small).color(Color::Muted);
    // A repeating animation redraws the window every frame, so it only runs
    // while the step is in progress.
    let icon = if running {
        div()
            .child(icon)
            .with_animation(
                id.clone(),
                Animation::new(Duration::from_millis(1200))
                    .repeat()
                    .with_max_fps(30.)
                    .with_easing(pulsating_between(0.35, 1.)),
                |icon, delta| icon.opacity(delta),
            )
            .into_any_element()
    } else {
        icon.into_any_element()
    };
    h_flex()
        .id(id)
        .w_full()
        .py_0p5()
        .gap_2()
        .rounded_md()
        .when(expanded.is_some(), |this| {
            this.cursor_pointer().on_click(on_click)
        })
        .child(icon)
        .child(
            Label::new(label)
                .size(LabelSize::Small)
                .color(Color::Muted)
                .truncate(),
        )
        .children(trailing)
        .children(expanded.map(|expanded| {
            Icon::new(if expanded {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            })
            .size(IconSize::XSmall)
            .color(Color::Placeholder)
        }))
}

fn composer_editor(editor: &Entity<Editor>, cx: &App) -> impl IntoElement {
    let colors = cx.theme().colors();
    let settings = theme_settings::ThemeSettings::get_global(cx);
    let text_style = TextStyle {
        color: colors.text,
        font_family: settings.ui_font.family.clone(),
        font_features: settings.ui_font.features.clone(),
        font_fallbacks: settings.ui_font.fallbacks.clone(),
        font_size: rems(0.9375).into(),
        font_weight: settings.ui_font.weight,
        line_height: relative(1.45),
        ..Default::default()
    };
    EditorElement::new(
        editor,
        EditorStyle {
            background: gpui::transparent_black(),
            local_player: cx.theme().players().local(),
            text: text_style,
            ..Default::default()
        },
    )
}

fn render_diff(diff: &FileDiff, cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    let status = cx.theme().status();
    let font = theme_settings::ThemeSettings::get_global(cx)
        .buffer_font
        .family
        .clone();
    let lines = diff.lines();
    let hidden = lines.len().saturating_sub(MAX_SHOWN_LINES);
    v_flex()
        .w_full()
        .overflow_hidden()
        .rounded_b_md()
        .font_family(font)
        .text_xs()
        .children(lines.into_iter().take(MAX_SHOWN_LINES).map(|line| {
            let (prefix, text, background, color) = match line {
                DiffLine::Hunk(text) => ("", text, None, colors.text_muted),
                DiffLine::Context(text) => (" ", text, None, colors.text),
                DiffLine::Added(text) => (
                    "+",
                    text,
                    Some(status.created_background.opacity(0.6)),
                    colors.text,
                ),
                DiffLine::Removed(text) => (
                    "−",
                    text,
                    Some(status.deleted_background.opacity(0.6)),
                    colors.text,
                ),
            };
            div()
                .w_full()
                .px_2()
                .text_color(color)
                .when_some(background, |this, background| this.bg(background))
                .whitespace_nowrap()
                .child(format!("{prefix} {text}"))
        }))
        .when(hidden > 0, |this| {
            this.child(
                div()
                    .px_2()
                    .py_0p5()
                    .text_color(colors.text_muted)
                    .child(format!("… {hidden} more lines")),
            )
        })
        .into_any_element()
}

fn render_output(output: &str, cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    let font = theme_settings::ThemeSettings::get_global(cx)
        .buffer_font
        .family
        .clone();
    let lines = output.lines().collect::<Vec<_>>();
    // The end of a command's output usually says how it went.
    let skipped = lines.len().saturating_sub(MAX_SHOWN_LINES);
    let shown = lines.get(skipped..).unwrap_or_default().join("\n");
    v_flex()
        .w_full()
        .max_h(px(320.))
        .p_2()
        .rounded_md()
        .bg(colors.editor_background.opacity(0.7))
        .font_family(font)
        .text_xs()
        .text_color(colors.text_muted)
        .when(skipped > 0, |this| {
            this.child(format!("… {skipped} earlier lines"))
        })
        .child(shown)
        .into_any_element()
}

fn line_counts(added: usize, removed: usize) -> AnyElement {
    h_flex()
        .gap_1()
        .child(
            Label::new(format!("+{added}"))
                .size(LabelSize::Small)
                .color(Color::Created),
        )
        .child(
            Label::new(format!("−{removed}"))
                .size(LabelSize::Small)
                .color(Color::Deleted),
        )
        .into_any_element()
}

fn total_counts(diffs: &[FileDiff]) -> (usize, usize) {
    diffs.iter().fold((0, 0), |(added, removed), diff| {
        let (diff_added, diff_removed) = diff.line_counts();
        (added + diff_added, removed + diff_removed)
    })
}

fn files_changed_label(count: usize) -> String {
    if count == 1 {
        "1 File Changed".to_string()
    } else {
        format!("{count} Files Changed")
    }
}

fn relative_path(path: &Path, directory: &Path) -> String {
    path.strip_prefix(directory)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

pub(crate) fn tool_icon(kind: ToolKind) -> IconName {
    match kind {
        ToolKind::Read => IconName::Eye,
        ToolKind::Edit | ToolKind::Move => IconName::ToolPencil,
        ToolKind::Delete => IconName::ToolDeleteFile,
        ToolKind::Search => IconName::ToolSearch,
        ToolKind::Execute => IconName::ToolTerminal,
        ToolKind::Think => IconName::ToolThink,
        ToolKind::Fetch => IconName::ToolWeb,
        _ => IconName::ToolHammer,
    }
}

/// Reads like Grok Build's activity lines: a past-tense verb once the step is
/// done, and the agent's own title otherwise.
pub(crate) fn tool_label(tool: &ToolEntry) -> SharedString {
    let done = tool.status == ToolCallStatus::Completed;
    let files = tool
        .paths
        .iter()
        .chain(tool.diffs.iter().map(|diff| &diff.path))
        .filter_map(|path| path.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .fold(Vec::<String>::new(), |mut names, name| {
            if !names.contains(&name) {
                names.push(name);
            }
            names
        });
    let verb = match tool.kind {
        ToolKind::Read => Some("Read"),
        ToolKind::Edit => Some("Edited"),
        ToolKind::Delete => Some("Deleted"),
        ToolKind::Move => Some("Moved"),
        _ => None,
    };
    match verb {
        Some(verb) if done && !files.is_empty() => format!("{verb} {}", files.join(", ")).into(),
        _ if done && tool.kind == ToolKind::Execute => format!("Ran {}", tool.title).into(),
        _ => tool.title.clone(),
    }
}

fn format_duration(duration: Duration) -> String {
    let seconds = duration.as_secs();
    if seconds < 60 {
        format!("{seconds}s")
    } else {
        format!("{}m {}s", seconds / 60, seconds % 60)
    }
}

/// Whether a running animation or clock in this thread needs a new frame.
pub(crate) fn needs_ticks(thread: &AgentThread) -> bool {
    matches!(thread.status, ThreadStatus::Working { .. })
        || thread
            .entries
            .iter()
            .any(|entry| matches!(entry, ThreadEntry::Thought { duration: None, .. }))
}
