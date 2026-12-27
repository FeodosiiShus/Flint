#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1454 lines")
)]
use crate::{
    BackgroundImageTarget, CommonAnimationExt, DiffStat, GLASS_RADIUS_MEDIUM, GradientFade,
    HighlightedLabel, ToolbarWidgetColors, Tooltip, has_background_image, prelude::*,
};

use gpui::{
    Animation, AnimationExt, ClickEvent, ElementId, Hsla, MouseButton, SharedString,
    WindowBackgroundAppearance, pulsating_between,
};
use itertools::Itertools as _;
use std::{path::PathBuf, sync::Arc, time::Duration};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AgentThreadStatus {
    #[default]
    Completed,
    Running,
    WaitingForConfirmation,
    Error,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WorktreeKind {
    #[default]
    Main,
    Linked,
}

const ONE_LINE_ROW_HEIGHT: Pixels = px(32.);
const TWO_LINE_ROW_INSET: Pixels = px(8.);
const TWO_LINE_ROW_PADDING_Y: Pixels = px(3.);
const TWO_LINE_FIRST_LINE_HEIGHT: Pixels = px(20.);
const TWO_LINE_SECOND_LINE_HEIGHT: Pixels = px(18.);
const TWO_LINE_GAP: Pixels = px(8.);

#[derive(Clone, Default)]
pub struct ThreadItemWorktreeInfo {
    pub worktree_name: Option<SharedString>,
    pub branch_name: Option<SharedString>,
    pub full_path: SharedString,
    pub highlight_positions: Vec<usize>,
    pub kind: WorktreeKind,
}

struct ThreadTooltipState {
    title: SharedString,
    status: AgentThreadStatus,
    details: Vec<SharedString>,
    added: Option<usize>,
    removed: Option<usize>,
}

fn render_tooltip_details(
    state: &ThreadTooltipState,
    diff_stat_id: ElementId,
) -> Option<AnyElement> {
    let has_diff = state.added.is_some() || state.removed.is_some();
    if state.details.is_empty() && !has_diff {
        return None;
    }
    Some(
        h_flex()
            .debug_selector(|| "thread-item-tooltip-meta".into())
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .children(state.details.iter().enumerate().map(|(index, detail)| {
                div()
                    .debug_selector(move || format!("thread-item-tooltip-detail-{index}"))
                    .child(
                        Label::new(detail.clone())
                            .size(LabelSize::Small)
                            .color(Color::Placeholder),
                    )
                    .into_any_element()
            }))
            .when(has_diff, |this| {
                this.child(
                    div()
                        .debug_selector(|| "thread-item-tooltip-diff".into())
                        .child(DiffStat::new(
                            diff_stat_id,
                            state.added.unwrap_or(0),
                            state.removed.unwrap_or(0),
                        )),
                )
            })
            .into_any_element(),
    )
}

fn render_tooltip_status(status: AgentThreadStatus) -> Option<AnyElement> {
    match status {
        AgentThreadStatus::Error => Some(
            h_flex()
                .gap(px(4.))
                .child(
                    Icon::new(IconName::Close)
                        .size(IconSize::Small)
                        .color(Color::Error),
                )
                .child(Label::new("Thread has an Error"))
                .into_any_element(),
        ),
        AgentThreadStatus::WaitingForConfirmation => Some(
            h_flex()
                .gap(px(4.))
                .child(
                    Icon::new(IconName::Warning)
                        .size(IconSize::Small)
                        .color(Color::Warning),
                )
                .child(Label::new("Waiting for Confirmation"))
                .into_any_element(),
        ),
        AgentThreadStatus::Completed | AgentThreadStatus::Running => None,
    }
}

#[derive(IntoElement, RegisterComponent)]
pub struct ThreadItem {
    id: ElementId,
    icon: IconName,
    icon_char: Option<SharedString>,
    icon_color: Option<Color>,
    icon_visible: bool,
    custom_icon_from_external_svg: Option<SharedString>,
    title: SharedString,
    title_slot: Option<AnyElement>,
    title_label_color: Option<Color>,
    title_generating: bool,
    highlight_positions: Vec<usize>,
    timestamp: SharedString,
    notified: bool,
    status: AgentThreadStatus,
    status_slot: Option<AnyElement>,
    selected: bool,
    focused: bool,
    hovered: bool,
    rounded: bool,
    one_line: bool,
    is_truncated: bool,
    added: Option<usize>,
    removed: Option<usize>,
    project_paths: Option<Arc<[PathBuf]>>,
    project_name: Option<SharedString>,
    worktrees: Vec<ThreadItemWorktreeInfo>,
    is_remote: bool,
    archived: bool,
    on_click: Option<Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>>,
    on_hover: Box<dyn Fn(&bool, &mut Window, &mut App) + 'static>,
    action_slot: Option<AnyElement>,
    base_bg: Option<Hsla>,
    fills: Option<ToolbarWidgetColors>,
    excerpt: Option<(SharedString, Vec<usize>)>,
}

impl ThreadItem {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            icon: IconName::ZedAgent,
            icon_char: None,
            icon_color: None,
            icon_visible: true,
            custom_icon_from_external_svg: None,
            excerpt: None,
            title: title.into(),
            title_slot: None,
            title_label_color: None,
            title_generating: false,
            highlight_positions: Vec::new(),
            timestamp: SharedString::new_static(""),
            notified: false,
            status: AgentThreadStatus::default(),
            status_slot: None,
            selected: false,
            focused: false,
            hovered: false,
            rounded: false,
            one_line: false,
            is_truncated: true,
            added: None,
            removed: None,
            project_paths: None,
            project_name: None,
            worktrees: Vec::new(),
            is_remote: false,
            archived: false,
            on_click: None,
            on_hover: Box::new(|_, _, _| {}),
            action_slot: None,
            base_bg: None,
            fills: None,
        }
    }

    pub fn timestamp(mut self, timestamp: impl Into<SharedString>) -> Self {
        self.timestamp = timestamp.into();
        self
    }

    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = icon;
        self
    }

    /// Renders the given character in place of the icon. Takes precedence over
    /// [`Self::icon`] and [`Self::custom_icon_from_external_svg`].
    pub fn icon_char(mut self, icon_char: impl Into<SharedString>) -> Self {
        self.icon_char = Some(icon_char.into());
        self
    }

    pub fn icon_color(mut self, color: Color) -> Self {
        self.icon_color = Some(color);
        self
    }

    pub fn icon_visible(mut self, visible: bool) -> Self {
        self.icon_visible = visible;
        self
    }

    pub fn custom_icon_from_external_svg(mut self, svg: impl Into<SharedString>) -> Self {
        self.custom_icon_from_external_svg = Some(svg.into());
        self
    }

    pub fn notified(mut self, notified: bool) -> Self {
        self.notified = notified;
        self
    }

    pub fn status(mut self, status: AgentThreadStatus) -> Self {
        self.status = status;
        self
    }

    /// Shows `element` in place of the icon and of the icon [`Self::status`] would draw there.
    pub fn status_slot(mut self, element: impl IntoElement) -> Self {
        self.status_slot = Some(element.into_any_element());
        self
    }

    pub fn title_generating(mut self, generating: bool) -> Self {
        self.title_generating = generating;
        self
    }

    pub fn title_label_color(mut self, color: Color) -> Self {
        self.title_label_color = Some(color);
        self
    }

    pub fn title_slot(mut self, element: impl IntoElement) -> Self {
        self.title_slot = Some(element.into_any_element());
        self
    }

    /// A line under the others, such as the place where a search matched.
    pub fn excerpt(
        mut self,
        text: impl Into<SharedString>,
        highlight_positions: Vec<usize>,
    ) -> Self {
        self.excerpt = Some((text.into(), highlight_positions));
        self
    }

    pub fn highlight_positions(mut self, positions: Vec<usize>) -> Self {
        self.highlight_positions = positions;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    pub fn added(mut self, added: usize) -> Self {
        self.added = Some(added);
        self
    }

    pub fn removed(mut self, removed: usize) -> Self {
        self.removed = Some(removed);
        self
    }

    pub fn project_paths(mut self, paths: Arc<[PathBuf]>) -> Self {
        self.project_paths = Some(paths);
        self
    }

    pub fn project_name(mut self, name: impl Into<SharedString>) -> Self {
        self.project_name = Some(name.into());
        self
    }

    pub fn worktrees(mut self, worktrees: Vec<ThreadItemWorktreeInfo>) -> Self {
        self.worktrees = worktrees;
        self
    }

    pub fn is_remote(mut self, is_remote: bool) -> Self {
        self.is_remote = is_remote;
        self
    }

    pub fn archived(mut self, archived: bool) -> Self {
        self.archived = archived;
        self
    }

    pub fn hovered(mut self, hovered: bool) -> Self {
        self.hovered = hovered;
        self
    }

    pub fn rounded(mut self, rounded: bool) -> Self {
        self.rounded = rounded;
        self
    }

    pub fn one_line(mut self, one_line: bool) -> Self {
        self.one_line = one_line;
        self
    }

    pub fn is_truncated(mut self, is_truncated: bool) -> Self {
        self.is_truncated = is_truncated;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    pub fn on_hover(mut self, on_hover: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_hover = Box::new(on_hover);
        self
    }

    pub fn action_slot(mut self, element: impl IntoElement) -> Self {
        self.action_slot = Some(element.into_any_element());
        self
    }

    pub fn base_bg(mut self, color: Hsla) -> Self {
        self.base_bg = Some(color);
        self
    }

    /// Marks hover, press and selection with these fills instead of the theme's list colours.
    pub fn fills(mut self, fills: ToolbarWidgetColors) -> Self {
        self.fills = Some(fills);
        self
    }
}

impl RenderOnce for ThreadItem {
    #[expect(clippy::too_many_lines, reason = "Has to be split")]
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if self.one_line {
            return self.render_one_line(window, cx);
        }
        let title = self.title;
        let has_title_slot = self.title_slot.is_some();
        let status = self.status;

        let tooltip_state =
            window.use_keyed_state(self.id.clone(), cx, |_, _| ThreadTooltipState {
                title: title.clone(),
                status,
                details: Vec::new(),
                added: None,
                removed: None,
            });
        tooltip_state.update(cx, |state, _| {
            state.title = title.clone();
            state.status = status;
        });
        let tooltip_diff_stat_id = self.id.clone();

        let color = cx.theme().colors();
        let raw_bg = self.base_bg.unwrap_or(color.surface_background);
        let shows_background_image =
            has_background_image(BackgroundImageTarget::EditorAndTools, window, cx);
        // The fade gradient paints a solid color over the title to blend it into
        // the row background, but a transparent window has no opaque surface to
        // fade into, so it renders as a visible patch; truncate the title instead.
        let opaque_window = cx.theme().window_background_appearance()
            == WindowBackgroundAppearance::Opaque
            && raw_bg.a >= 1.0
            && !shows_background_image;
        let apparent_bg = color.background.blend(raw_bg);

        let (hover_fill, active_fill, selected_fill) = match self.fills {
            Some(fills) => (fills.hover, fills.open, fills.open),
            None => (
                color.ghost_element_hover,
                color.ghost_element_active,
                color.ghost_element_selected,
            ),
        };
        // The pointer does not change the fill of the selected row.
        let hover_fill = if self.selected {
            selected_fill
        } else {
            hover_fill
        };

        let base_bg = if self.selected {
            apparent_bg.blend(selected_fill)
        } else {
            apparent_bg
        };

        let hover_bg = apparent_bg.blend(hover_fill);
        let active_bg = apparent_bg.blend(active_fill);

        let gradient_overlay = GradientFade::new(base_bg, hover_bg, active_bg)
            .width(px(64.0))
            .right(px(-10.0))
            .gradient_stop(0.7)
            .group_name("thread-item");

        let separator_color = Color::Custom(color.text_muted.opacity(0.4));
        let dot_separator = || {
            Label::new("•")
                .size(LabelSize::Small)
                .color(separator_color)
                .flex_none()
        };

        let icon_id = format!("icon-{}", self.id);
        let icon_visible = self.icon_visible;
        let icon_container = || {
            h_flex()
                .id(icon_id.clone())
                .size(px(16.))
                .flex_none()
                .justify_center()
                .when(!icon_visible, |this| this.invisible())
        };
        let icon_color = self.icon_color.unwrap_or(Color::Muted);
        let agent_icon = if let Some(icon_char) = self.icon_char {
            Label::new(icon_char)
                .size(LabelSize::Small)
                .color(icon_color)
                .into_any_element()
        } else if let Some(custom_svg) = self.custom_icon_from_external_svg {
            Icon::from_external_svg(custom_svg)
                .color(icon_color)
                .size(IconSize::Small)
                .into_any_element()
        } else {
            Icon::new(self.icon)
                .color(icon_color)
                .size(IconSize::Small)
                .into_any_element()
        };

        let status_icon = if self.status == AgentThreadStatus::Error {
            Some(
                Icon::new(IconName::Close)
                    .size(IconSize::Small)
                    .color(Color::Error),
            )
        } else if self.status == AgentThreadStatus::WaitingForConfirmation {
            Some(
                Icon::new(IconName::Warning)
                    .size(IconSize::XSmall)
                    .color(crate::waiting_color(cx)),
            )
        } else if self.notified {
            Some(
                Icon::new(IconName::Circle)
                    .size(IconSize::Small)
                    .color(Color::Accent),
            )
        } else {
            None
        };

        let icon = if let Some(status_slot) = self.status_slot {
            icon_container().child(status_slot).into_any_element()
        } else if self.status == AgentThreadStatus::Running {
            icon_container()
                .child(
                    Icon::new(IconName::LoadCircle)
                        .size(IconSize::Small)
                        .color(Color::Muted)
                        .with_keyed_rotate_animation("thread-item-spinner", 2),
                )
                .into_any_element()
        } else if let Some(status_icon) = status_icon {
            icon_container().child(status_icon).into_any_element()
        } else {
            icon_container().child(agent_icon).into_any_element()
        };

        let highlight_positions = self.highlight_positions;

        let title_label = if let Some(title_slot) = self.title_slot {
            title_slot
        } else if self.title_generating {
            Label::new(title)
                .color(Color::Muted)
                .when(!opaque_window, |label| label.truncate())
                .with_animation(
                    "generating-title",
                    Animation::new(Duration::from_secs(2))
                        .repeat_synced()
                        .with_max_fps(crate::SPINNER_MAX_FPS)
                        .with_easing(pulsating_between(0.4, 0.8)),
                    |label, delta| label.alpha(delta),
                )
                .into_any_element()
        } else if highlight_positions.is_empty() {
            Label::new(title)
                .when_some(self.title_label_color, |label, color| label.color(color))
                .when(!opaque_window, |label| label.truncate())
                .into_any_element()
        } else {
            HighlightedLabel::new(title, highlight_positions)
                .when_some(self.title_label_color, |label, color| label.color(color))
                .when(!opaque_window, |label| label.truncate())
                .into_any_element()
        };

        let has_diff_stats = self.added.is_some() || self.removed.is_some();
        let diff_stat_id = self.id.clone();
        let added_count = self.added.unwrap_or(0);
        let removed_count = self.removed.unwrap_or(0);

        let project_paths = self.project_paths.as_ref().and_then(|paths| {
            let paths_str = paths
                .as_ref()
                .iter()
                .filter_map(|p| p.file_name())
                .filter_map(|name| name.to_str())
                .join(", ");
            if paths_str.is_empty() {
                None
            } else {
                Some(paths_str)
            }
        });

        let has_project_name = self.project_name.is_some();
        let has_project_paths = project_paths.is_some();
        let has_timestamp = !self.timestamp.is_empty();
        let timestamp = self.timestamp;

        let linked_worktrees: Vec<ThreadItemWorktreeInfo> = self
            .worktrees
            .into_iter()
            .filter(|wt| wt.kind == WorktreeKind::Linked)
            .filter(|wt| wt.worktree_name.is_some() || wt.branch_name.is_some())
            .collect();

        let has_worktree = !linked_worktrees.is_empty();
        let shows_action = self.hovered && self.action_slot.is_some();

        v_flex()
            .id(self.id.clone())
            .cursor_pointer()
            .group("thread-item")
            .relative()
            .flex_shrink_0()
            .overflow_hidden()
            .w_full()
            .py(TWO_LINE_ROW_PADDING_Y)
            .px(TWO_LINE_ROW_INSET)
            .when(self.selected, |s| s.bg(selected_fill))
            .border_1()
            .map(|s| {
                if self.rounded {
                    s.rounded(GLASS_RADIUS_MEDIUM)
                } else {
                    s.border_r_2()
                }
            })
            .border_color(gpui::transparent_black())
            .when(self.focused, |s| s.border_color(color.panel_focused_border))
            .hover(|s| s.bg(hover_fill))
            .active(|s| s.bg(active_fill))
            .on_hover(self.on_hover)
            .child(
                h_flex()
                    .min_w_0()
                    .w_full()
                    .h(TWO_LINE_FIRST_LINE_HEIGHT)
                    .gap(TWO_LINE_GAP)
                    .child(icon)
                    .child(h_flex().id("content").min_w_0().flex_1().child(title_label))
                    .when(
                        self.is_truncated && opaque_window && !shows_action,
                        |this| this.child(gradient_overlay),
                    )
                    .when(self.hovered, |this| {
                        this.when_some(self.action_slot, |this, slot| {
                            this.child(
                                h_flex()
                                    .flex_none()
                                    .relative()
                                    .when(opaque_window, |this| {
                                        this.child(
                                            GradientFade::new(base_bg, hover_bg, active_bg)
                                                .width(px(120.0))
                                                .right(px(8.))
                                                .gradient_stop(0.90)
                                                .group_name("thread-item"),
                                        )
                                    })
                                    .child(
                                        h_flex()
                                            .pr(px(6.))
                                            .child(slot)
                                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                cx.stop_propagation()
                                            }),
                                    ),
                            )
                        })
                    })
                    .when(!shows_action && has_timestamp, |this| {
                        this.child(
                            h_flex()
                                .flex_none()
                                .debug_selector(|| "thread-item-time".into())
                                .child(
                                    Label::new(timestamp)
                                        .size(LabelSize::Small)
                                        .color(Color::Muted),
                                ),
                        )
                    }),
            )
            .child(
                h_flex()
                    .min_w_0()
                    .w_full()
                    .h(TWO_LINE_SECOND_LINE_HEIGHT)
                    .gap(TWO_LINE_GAP)
                    .child(icon_container()) // Icon Spacing
                    .when(self.archived, |this| {
                        this.child(
                            Icon::new(IconName::Archive)
                                .size(IconSize::XSmall)
                                .color(Color::Custom(cx.theme().colors().icon_muted.opacity(0.5))),
                        )
                    })
                    .when(
                        has_project_name || has_project_paths || has_worktree,
                        |this| {
                            this.when_some(self.project_name, |this, name| {
                                this.child(
                                    Label::new(name)
                                        .size(LabelSize::Small)
                                        .color(Color::Muted)
                                        .truncate(),
                                )
                            })
                            .when(
                                has_project_name && (has_project_paths || has_worktree),
                                |this| this.child(dot_separator()),
                            )
                            .when_some(project_paths, |this, paths| {
                                this.child(
                                    Label::new(paths)
                                        .size(LabelSize::Small)
                                        .color(Color::Muted)
                                        .truncate(),
                                )
                            })
                            .when(has_project_paths && has_worktree, |this| {
                                this.child(dot_separator())
                            })
                            .children(
                                linked_worktrees.into_iter().map(|wt| {
                                    let worktree_label = wt.worktree_name.clone().map(|name| {
                                        if wt.highlight_positions.is_empty() {
                                            Label::new(name)
                                                .size(LabelSize::Small)
                                                .color(Color::Muted)
                                                .truncate()
                                                .into_any_element()
                                        } else {
                                            HighlightedLabel::new(
                                                name,
                                                wt.highlight_positions.clone(),
                                            )
                                            .size(LabelSize::Small)
                                            .color(Color::Muted)
                                            .truncate()
                                            .into_any_element()
                                        }
                                    });

                                    // When only the branch is shown, lead with a branch icon;
                                    // otherwise keep the worktree icon (which "covers" both the
                                    // worktree and any accompanying branch).
                                    let chip_icon =
                                        if wt.worktree_name.is_none() && wt.branch_name.is_some() {
                                            IconName::GitBranch
                                        } else {
                                            IconName::GitWorktree
                                        };

                                    let branch_label = wt.branch_name.map(|branch| {
                                        Label::new(branch)
                                            .size(LabelSize::Small)
                                            .color(Color::Muted)
                                            .truncate()
                                            .into_any_element()
                                    });

                                    let show_separator =
                                        worktree_label.is_some() && branch_label.is_some();

                                    h_flex()
                                        .min_w_0()
                                        .gap(px(4.))
                                        .child(
                                            div().flex_none().child(
                                                Icon::new(chip_icon)
                                                    .size(IconSize::XSmall)
                                                    .color(Color::Muted),
                                            ),
                                        )
                                        .when_some(worktree_label, |this, label| this.child(label))
                                        .when(show_separator, |this| {
                                            this.child(
                                                Label::new("/")
                                                    .size(LabelSize::Small)
                                                    .color(separator_color)
                                                    .flex_shrink_0(),
                                            )
                                        })
                                        .when_some(branch_label, |this, label| this.child(label))
                                }),
                            )
                        },
                    )
                    .when(
                        (has_project_name || has_project_paths || has_worktree) && has_diff_stats,
                        |this| this.child(dot_separator()),
                    )
                    .when(has_diff_stats, |this| {
                        this.child(div().flex_none().child(DiffStat::new(
                            diff_stat_id,
                            added_count,
                            removed_count,
                        )))
                    }),
            )
            .when_some(self.excerpt, |this, (text, positions)| {
                this.child(
                    h_flex()
                        .debug_selector(|| "thread-item-excerpt".into())
                        .min_w_0()
                        .h(TWO_LINE_SECOND_LINE_HEIGHT)
                        .gap(TWO_LINE_GAP)
                        .child(icon_container()) // Icon Spacing
                        .child(
                            HighlightedLabel::new(text, positions)
                                .size(LabelSize::Small)
                                .color(Color::Muted)
                                .truncate(),
                        ),
                )
            })
            .when(!has_title_slot, |this| {
                let tooltip_diff_stat_id = tooltip_diff_stat_id.clone();
                this.tooltip(Tooltip::element(move |_, cx| {
                    let state = tooltip_state.read(cx);
                    let status = render_tooltip_status(state.status);
                    let details = render_tooltip_details(state, tooltip_diff_stat_id.clone());
                    v_flex()
                        .debug_selector(|| "thread-item-tooltip".into())
                        .gap(px(4.))
                        .children(status)
                        .child(Label::new(state.title.clone()))
                        .children(details)
                        .into_any_element()
                }))
            })
            .when_some(self.on_click, |this, on_click| this.on_click(on_click))
            .into_any_element()
    }
}

impl ThreadItem {
    #[expect(clippy::too_many_lines, reason = "Has to be split")]
    fn render_one_line(self, window: &mut Window, cx: &mut App) -> AnyElement {
        let title = self.title;
        let has_title_slot = self.title_slot.is_some();
        let status = self.status;
        let timestamp = self.timestamp;
        let has_timestamp = !timestamp.is_empty();
        let linked_worktrees = self
            .worktrees
            .into_iter()
            .filter(|worktree| worktree.kind == WorktreeKind::Linked)
            .filter(|worktree| worktree.worktree_name.is_some() || worktree.branch_name.is_some())
            .collect::<Vec<_>>();
        let has_worktree = !linked_worktrees.is_empty();
        let details: Vec<SharedString> = linked_worktrees
            .iter()
            .filter_map(
                |worktree| match (&worktree.worktree_name, &worktree.branch_name) {
                    (Some(name), Some(branch)) => Some(format!("{name} / {branch}").into()),
                    (Some(name), None) => Some(name.clone()),
                    (None, Some(branch)) => Some(branch.clone()),
                    (None, None) => None,
                },
            )
            .collect::<Vec<_>>();
        let added = self.added;
        let removed = self.removed;
        let tooltip_state =
            window.use_keyed_state(self.id.clone(), cx, |_, _| ThreadTooltipState {
                title: title.clone(),
                status,
                details: Vec::new(),
                added: None,
                removed: None,
            });
        tooltip_state.update(cx, |state, _| {
            state.title = title.clone();
            state.status = status;
            state.details = details;
            state.added = added;
            state.removed = removed;
        });
        let tooltip_diff_stat_id = self.id.clone();

        let worktree_suffix = if self.highlight_positions.is_empty() {
            linked_worktrees.iter().find_map(|worktree| {
                let name = worktree.worktree_name.clone()?;
                (!worktree.highlight_positions.is_empty())
                    .then(|| (name, worktree.highlight_positions.clone()))
            })
        } else {
            None
        };

        let colors = cx.theme().colors();
        let (hover_fill, active_fill, selected_fill) = match self.fills {
            Some(fills) => (fills.hover, fills.open, fills.open),
            None => (
                colors.ghost_element_hover,
                colors.ghost_element_active,
                colors.ghost_element_selected,
            ),
        };
        let hover_fill = if self.selected {
            selected_fill
        } else {
            hover_fill
        };

        let icon_color = self.icon_color.unwrap_or(Color::Muted);
        let agent_icon = if let Some(icon_char) = self.icon_char {
            Label::new(icon_char)
                .size(LabelSize::Default)
                .color(icon_color)
                .into_any_element()
        } else if let Some(custom_svg) = self.custom_icon_from_external_svg {
            Icon::from_external_svg(custom_svg)
                .color(icon_color)
                .size(IconSize::Medium)
                .into_any_element()
        } else {
            Icon::new(self.icon)
                .color(icon_color)
                .size(IconSize::Medium)
                .into_any_element()
        };
        let icon = div()
            .flex_none()
            .size(px(16.))
            .flex()
            .items_center()
            .justify_center()
            .when(!self.icon_visible, |this| this.invisible())
            .child(agent_icon);

        let highlight_positions = self.highlight_positions;
        let title_label = if let Some(title_slot) = self.title_slot {
            title_slot
        } else if self.title_generating {
            Label::new(title.clone())
                .color(Color::Muted)
                .truncate()
                .with_animation(
                    "generating-title",
                    Animation::new(Duration::from_secs(2))
                        .repeat_synced()
                        .with_max_fps(crate::SPINNER_MAX_FPS)
                        .with_easing(pulsating_between(0.4, 0.8)),
                    |label, delta| label.alpha(delta),
                )
                .into_any_element()
        } else if highlight_positions.is_empty() {
            Label::new(title.clone())
                .when_some(self.title_label_color, |label, color| label.color(color))
                .truncate()
                .into_any_element()
        } else {
            HighlightedLabel::new(title.clone(), highlight_positions)
                .when_some(self.title_label_color, |label, color| label.color(color))
                .truncate()
                .into_any_element()
        };

        let mut title_area = h_flex()
            .flex_1()
            .min_w_0()
            .gap(px(8.))
            .items_center()
            .child(div().flex_1().min_w_0().child(title_label));
        if let Some((name, positions)) = worktree_suffix {
            title_area = title_area.child(
                div().flex_none().max_w(px(140.)).child(
                    HighlightedLabel::new(name, positions)
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .truncate(),
                ),
            );
        }

        let trailing_action = if self.hovered {
            self.action_slot.map(|slot| {
                h_flex()
                    .child(slot)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .into_any_element()
            })
        } else {
            None
        };
        let trailing = trailing_action.or(self.status_slot).or_else(|| {
            has_timestamp.then(|| {
                div()
                    .debug_selector(|| "thread-item-time".into())
                    .child(
                        Label::new(timestamp)
                            .size(LabelSize::Small)
                            .color(Color::Placeholder),
                    )
                    .into_any_element()
            })
        });
        let trailing = h_flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .when(has_worktree, |this| {
                this.child(
                    Icon::new(IconName::GitWorktree)
                        .size(IconSize::Small)
                        .color(Color::Muted),
                )
            })
            .children(trailing);

        let border_color = if self.focused {
            colors.panel_focused_border
        } else {
            gpui::transparent_black()
        };
        h_flex()
            .id(self.id)
            .cursor_pointer()
            .group("thread-item")
            .relative()
            .flex_shrink_0()
            .overflow_hidden()
            .w_full()
            .h(ONE_LINE_ROW_HEIGHT)
            .px(px(8.))
            .gap(px(8.))
            .rounded(GLASS_RADIUS_MEDIUM)
            .border_1()
            .border_color(border_color)
            .when(self.selected, |style| style.bg(selected_fill))
            .hover(|style| style.bg(hover_fill))
            .active(|style| style.bg(active_fill))
            .on_hover(self.on_hover)
            .child(icon)
            .child(title_area)
            .child(trailing)
            .when(!has_title_slot, |this| {
                this.tooltip(Tooltip::element(move |_, cx| {
                    let state = tooltip_state.read(cx);
                    let status = render_tooltip_status(state.status);
                    let details = render_tooltip_details(state, tooltip_diff_stat_id.clone());
                    v_flex()
                        .debug_selector(|| "thread-item-tooltip".into())
                        .gap(px(4.))
                        .children(status)
                        .child(Label::new(state.title.clone()))
                        .children(details)
                        .into_any_element()
                }))
            })
            .when_some(self.on_click, |this, on_click| this.on_click(on_click))
            .into_any_element()
    }
}

impl Component for ThreadItem {
    fn scope() -> ComponentScope {
        ComponentScope::Agent
    }

    fn description() -> &'static str {
        "A row representing an agent thread in a list, showing its title, status, \
        timestamp, and contextual metadata such as worktree and branch information."
    }

    #[expect(clippy::too_many_lines, reason = "Has to be split")]
    fn preview(_window: &mut Window, cx: &mut App) -> AnyElement {
        let color = cx.theme().colors();
        let bg = color.surface_background;

        let container = || {
            v_flex()
                .w(px(288.))
                .border_1()
                .border_color(color.border_variant)
                .bg(bg)
        };

        let thread_item_examples = vec![
            single_example(
                "Default",
                container()
                    .child(
                        ThreadItem::new("ti-1", "Linking to the Agent Panel Depending on Settings")
                            .icon(IconName::AiOpenAi)
                            .timestamp("15m"),
                    )
                    .into_any_element(),
            ),
            single_example(
                "Waiting for Confirmation",
                container()
                    .child(
                        ThreadItem::new("ti-2b", "Execute shell command in terminal")
                            .timestamp("2h")
                            .status(AgentThreadStatus::WaitingForConfirmation),
                    )
                    .into_any_element(),
            ),
            single_example(
                "Error",
                container()
                    .child(
                        ThreadItem::new("ti-2c", "Failed to connect to language server")
                            .timestamp("5h")
                            .status(AgentThreadStatus::Error),
                    )
                    .into_any_element(),
            ),
            single_example(
                "Running Agent",
                container()
                    .child(
                        ThreadItem::new("ti-3", "Add line numbers option to FileEditBlock")
                            .icon(IconName::AiClaude)
                            .timestamp("23h")
                            .status(AgentThreadStatus::Running),
                    )
                    .into_any_element(),
            ),
            single_example(
                "In Worktree",
                container()
                    .child(
                        ThreadItem::new("ti-4", "Add line numbers option to FileEditBlock")
                            .icon(IconName::AiClaude)
                            .timestamp("2w")
                            .worktrees(vec![ThreadItemWorktreeInfo {
                                worktree_name: Some(SharedString::new_static("link-agent-panel")),
                                full_path: SharedString::new_static("link-agent-panel"),
                                highlight_positions: Vec::new(),
                                kind: WorktreeKind::Linked,
                                branch_name: None,
                            }]),
                    )
                    .into_any_element(),
            ),
            single_example(
                "With Changes",
                container()
                    .child(
                        ThreadItem::new("ti-5", "Managing user and project settings interactions")
                            .icon(IconName::AiClaude)
                            .timestamp("1mo")
                            .added(10)
                            .removed(3),
                    )
                    .into_any_element(),
            ),
            single_example(
                "Worktree + Changes + Timestamp",
                container()
                    .child(
                        ThreadItem::new("ti-5b", "Full metadata example")
                            .icon(IconName::AiClaude)
                            .worktrees(vec![ThreadItemWorktreeInfo {
                                worktree_name: Some(SharedString::new_static("my-project")),
                                full_path: SharedString::new_static("my-project"),
                                highlight_positions: Vec::new(),
                                kind: WorktreeKind::Linked,
                                branch_name: None,
                            }])
                            .added(42)
                            .removed(17)
                            .timestamp("3w"),
                    )
                    .into_any_element(),
            ),
            single_example(
                "Worktree + Branch + Changes + Timestamp",
                container()
                    .child(
                        ThreadItem::new("ti-5c", "Full metadata with branch")
                            .icon(IconName::AiClaude)
                            .worktrees(vec![ThreadItemWorktreeInfo {
                                worktree_name: Some(SharedString::new_static("my-project")),
                                full_path: SharedString::new_static("/worktrees/my-project/zed"),
                                highlight_positions: Vec::new(),
                                kind: WorktreeKind::Linked,
                                branch_name: Some(SharedString::new_static("feature-branch")),
                            }])
                            .added(42)
                            .removed(17)
                            .timestamp("3w"),
                    )
                    .into_any_element(),
            ),
            single_example(
                "Long Branch + Changes (truncation)",
                container()
                    .child(
                        ThreadItem::new("ti-5d", "Metadata overflow with long branch name")
                            .icon(IconName::AiClaude)
                            .worktrees(vec![ThreadItemWorktreeInfo {
                                worktree_name: Some(SharedString::new_static("my-project")),
                                full_path: SharedString::new_static("/worktrees/my-project/zed"),
                                highlight_positions: Vec::new(),
                                kind: WorktreeKind::Linked,
                                branch_name: Some(SharedString::new_static(
                                    "fix-very-long-branch-name-here",
                                )),
                            }])
                            .added(108)
                            .removed(53)
                            .timestamp("2d"),
                    )
                    .into_any_element(),
            ),
            single_example(
                "Main Worktree (hidden) + Changes + Timestamp",
                container()
                    .child(
                        ThreadItem::new("ti-5e", "Main worktree branch with diff stats")
                            .icon(IconName::ZedAgent)
                            .worktrees(vec![ThreadItemWorktreeInfo {
                                worktree_name: Some(SharedString::new_static("zed")),
                                full_path: SharedString::new_static("/projects/zed"),
                                highlight_positions: Vec::new(),
                                kind: WorktreeKind::Main,
                                branch_name: Some(SharedString::new_static(
                                    "sidebar-show-branch-name",
                                )),
                            }])
                            .added(23)
                            .removed(8)
                            .timestamp("5m"),
                    )
                    .into_any_element(),
            ),
            single_example(
                "Long Worktree Name (truncation)",
                container()
                    .child(
                        ThreadItem::new("ti-5f", "Thread with a very long worktree name")
                            .icon(IconName::AiClaude)
                            .worktrees(vec![ThreadItemWorktreeInfo {
                                worktree_name: Some(SharedString::new_static(
                                    "very-long-worktree-name-that-should-truncate",
                                )),
                                full_path: SharedString::new_static(
                                    "/worktrees/very-long-worktree-name/zed",
                                ),
                                highlight_positions: Vec::new(),
                                kind: WorktreeKind::Linked,
                                branch_name: None,
                            }])
                            .timestamp("1h"),
                    )
                    .into_any_element(),
            ),
            single_example(
                "Worktree with Search Highlights",
                container()
                    .child(
                        ThreadItem::new("ti-5g", "Filtered thread with highlighted worktree")
                            .icon(IconName::AiClaude)
                            .worktrees(vec![ThreadItemWorktreeInfo {
                                worktree_name: Some(SharedString::new_static("jade-glen")),
                                full_path: SharedString::new_static("/worktrees/jade-glen/zed"),
                                highlight_positions: vec![0, 1, 2, 3],
                                kind: WorktreeKind::Linked,
                                branch_name: Some(SharedString::new_static("fix-scrolling")),
                            }])
                            .timestamp("3d"),
                    )
                    .into_any_element(),
            ),
            single_example(
                "Multiple Worktrees (no branches)",
                container()
                    .child(
                        ThreadItem::new("ti-5h", "Thread spanning multiple worktrees")
                            .icon(IconName::AiClaude)
                            .worktrees(vec![
                                ThreadItemWorktreeInfo {
                                    worktree_name: Some(SharedString::new_static("jade-glen")),
                                    full_path: SharedString::new_static("/worktrees/jade-glen/zed"),
                                    highlight_positions: Vec::new(),
                                    kind: WorktreeKind::Linked,
                                    branch_name: None,
                                },
                                ThreadItemWorktreeInfo {
                                    worktree_name: Some(SharedString::new_static("fawn-otter")),
                                    full_path: SharedString::new_static(
                                        "/worktrees/fawn-otter/zed-slides",
                                    ),
                                    highlight_positions: Vec::new(),
                                    kind: WorktreeKind::Linked,
                                    branch_name: None,
                                },
                            ])
                            .timestamp("2h"),
                    )
                    .into_any_element(),
            ),
            single_example(
                "Multiple Worktrees with Branches",
                container()
                    .child(
                        ThreadItem::new("ti-5i", "Multi-root with per-worktree branches")
                            .icon(IconName::ZedAgent)
                            .worktrees(vec![
                                ThreadItemWorktreeInfo {
                                    worktree_name: Some(SharedString::new_static("jade-glen")),
                                    full_path: SharedString::new_static("/worktrees/jade-glen/zed"),
                                    highlight_positions: Vec::new(),
                                    kind: WorktreeKind::Linked,
                                    branch_name: Some(SharedString::new_static("fix")),
                                },
                                ThreadItemWorktreeInfo {
                                    worktree_name: Some(SharedString::new_static("fawn-otter")),
                                    full_path: SharedString::new_static(
                                        "/worktrees/fawn-otter/zed-slides",
                                    ),
                                    highlight_positions: Vec::new(),
                                    kind: WorktreeKind::Linked,
                                    branch_name: Some(SharedString::new_static("main")),
                                },
                            ])
                            .timestamp("15m"),
                    )
                    .into_any_element(),
            ),
            single_example(
                "Project Name + Worktree + Branch",
                container()
                    .child(
                        ThreadItem::new("ti-5j", "Thread with project context")
                            .icon(IconName::AiClaude)
                            .project_name("my-remote-server")
                            .worktrees(vec![ThreadItemWorktreeInfo {
                                worktree_name: Some(SharedString::new_static("jade-glen")),
                                full_path: SharedString::new_static("/worktrees/jade-glen/zed"),
                                highlight_positions: Vec::new(),
                                kind: WorktreeKind::Linked,
                                branch_name: Some(SharedString::new_static("feature-branch")),
                            }])
                            .timestamp("1d"),
                    )
                    .into_any_element(),
            ),
            single_example(
                "Project Paths + Worktree (archive view)",
                container()
                    .child(
                        ThreadItem::new("ti-5k", "Archived thread with folder paths")
                            .icon(IconName::AiClaude)
                            .project_paths(Arc::from(vec![
                                PathBuf::from("/projects/zed"),
                                PathBuf::from("/projects/zed-slides"),
                            ]))
                            .worktrees(vec![ThreadItemWorktreeInfo {
                                worktree_name: Some(SharedString::new_static("jade-glen")),
                                full_path: SharedString::new_static("/worktrees/jade-glen/zed"),
                                highlight_positions: Vec::new(),
                                kind: WorktreeKind::Linked,
                                branch_name: Some(SharedString::new_static("feature")),
                            }])
                            .timestamp("2mo"),
                    )
                    .into_any_element(),
            ),
            single_example(
                "All Metadata",
                container()
                    .child(
                        ThreadItem::new("ti-5l", "Thread with every metadata field populated")
                            .icon(IconName::ZedAgent)
                            .project_name("remote-dev")
                            .worktrees(vec![ThreadItemWorktreeInfo {
                                worktree_name: Some(SharedString::new_static("my-worktree")),
                                full_path: SharedString::new_static("/worktrees/my-worktree/zed"),
                                highlight_positions: Vec::new(),
                                kind: WorktreeKind::Linked,
                                branch_name: Some(SharedString::new_static("main")),
                            }])
                            .added(15)
                            .removed(4)
                            .timestamp("8h"),
                    )
                    .into_any_element(),
            ),
            single_example(
                "Focused Item (Keyboard Selection)",
                container()
                    .child(
                        ThreadItem::new("ti-7", "Implement keyboard navigation")
                            .icon(IconName::AiClaude)
                            .timestamp("12h")
                            .focused(true),
                    )
                    .into_any_element(),
            ),
            single_example(
                "Action Slot",
                container()
                    .child(
                        ThreadItem::new("ti-9", "Hover to see action button")
                            .icon(IconName::AiClaude)
                            .timestamp("6h")
                            .hovered(true)
                            .action_slot(
                                IconButton::new("delete", IconName::Trash)
                                    .icon_size(IconSize::Small)
                                    .icon_color(Color::Muted),
                            ),
                    )
                    .into_any_element(),
            ),
        ];

        example_group(thread_item_examples)
            .vertical()
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Background, Modifiers, TestAppContext, VisualTestContext, point};

    #[gpui::test]
    fn test_thread_action_padding_preserves_row_background(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings_store = settings::SettingsStore::test(cx);
            cx.set_global(settings_store);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
        });
        let (view, cx) = cx.add_window_view(|_, _| ThreadItemTestView { clicks: 0 });
        let action_bounds = cx.debug_bounds("ACTION_SLOT").expect("action bounds");
        let position = point(action_bounds.left() + px(2.), action_bounds.center().y);
        cx.simulate_mouse_move(position, None, Modifiers::default());
        let before = painted_backgrounds(cx);
        cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::default());
        assert_eq!(painted_backgrounds(cx), before);
        cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
        assert_eq!(view.read_with(cx, |view, _| view.clicks), 0);

        let position = point(px(25.), action_bounds.center().y);
        cx.simulate_mouse_move(position, None, Modifiers::default());
        cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::default());
        let active = cx.update(|_, cx| Background::from(cx.theme().colors().ghost_element_active));
        assert_eq!(painted_backgrounds(cx).first(), Some(&active));
        cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
        assert_eq!(view.read_with(cx, |view, _| view.clicks), 1);
    }

    struct ThreadItemTestView {
        clicks: usize,
    }

    impl Render for ThreadItemTestView {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full().p(px(20.)).child(
                div().w(px(400.)).child(
                    ThreadItem::new("thread", "Thread")
                        .hovered(true)
                        .action_slot(
                            div()
                                .debug_selector(|| "ACTION_SLOT".to_owned())
                                .pl(px(16.))
                                .child(
                                    IconButton::new("action", IconName::Archive)
                                        .on_click(|_, _, _| {}),
                                ),
                        )
                        .on_click(cx.listener(|view, _, _, _| view.clicks += 1)),
                ),
            )
        }
    }

    fn painted_backgrounds(cx: &mut VisualTestContext) -> Vec<Background> {
        cx.update(|window, _| {
            window
                .painted_quads()
                .into_iter()
                .map(|quad| quad.background)
                .collect()
        })
    }
}
