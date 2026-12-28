use std::ops::Range;

use gpui::{
    AnyElement, App, Bounds, Context, ElementId, MouseButton, MouseDownEvent, Pixels, SharedString,
    Window, point, px,
};
use project::git_store::CommitDataState;
use ui::{
    Chip, HighlightedLabel, SELECTED_ROW_RADIUS, Tooltip, prelude::*, strong_text, window_fills,
};

use crate::git_log::ref_labels::{self, RefLabelGroup, RefLabelKind};

use super::{
    GitGraph, PATH_HISTORY_DOT_CELL_WIDTH, QueryState, SearchState, VisibleRows, format_timestamp,
    history_path,
};

#[cfg(test)]
mod tests;

const ROW_SIDE_INSET: Pixels = px(8.);
const LABEL_MAX_WIDTH: Pixels = px(150.);
const COMMIT_DOT_SIZE: Pixels = px(8.);

const SUBJECT_MIN_WIDTH: Pixels = px(96.);

impl GitGraph {
    pub(super) fn ref_label_groups(&self, ref_names: &[SharedString]) -> Vec<RefLabelGroup> {
        let labels = ref_labels::parse_ref_labels(ref_names, &self.ref_context.remote_names);
        ref_labels::group_ref_labels(&labels, &self.ref_context, true)
    }

    fn render_chip(&self, group: &RefLabelGroup, cx: &App) -> impl IntoElement {
        let display_name = group.name.clone();
        let color = if ref_group_is_head(group, self.ref_context.current_branch.as_deref()) {
            Color::Custom(strong_text(cx))
        } else {
            Color::Muted
        };
        Chip::new(display_name.clone())
            .label_size(LabelSize::Small)
            .label_color(color)
            .icon(ref_group_icon(group))
            .icon_color(color)
            .truncate()
            .tooltip(move |_, cx| Tooltip::simple(display_name.clone(), cx))
    }

    pub(super) fn render_ref_chip(
        &self,
        group: &RefLabelGroup,
        commit_idx: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ref_names = group_ref_names(group);
        let debug_name = group.name.clone();
        let chip = self.render_chip(group, cx);
        div()
            .debug_selector(move || format!("git-graph-ref-chip-{commit_idx}-{debug_name}"))
            .min_w_0()
            .max_w(LABEL_MAX_WIDTH)
            .overflow_hidden()
            .child(chip)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.deploy_entry_context_menu(
                        event.position,
                        commit_idx,
                        ref_names.clone(),
                        window,
                        cx,
                    );
                    cx.stop_propagation();
                }),
            )
            .into_any_element()
    }

    pub(super) fn render_table_rows(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Vec<AnyElement>> {
        let repository = self.get_repository(cx);
        let row_height = Self::row_height(window, cx);
        let is_path_history = history_path(&self.log_source).is_some();

        if let Some(repository) = repository.as_ref() {
            const FETCH_RANGE: usize = 100;
            repository.update(cx, |repository, cx| {
                self.graph_data.commits[range.start.saturating_sub(FETCH_RANGE)
                    ..(range.end + FETCH_RANGE)
                        .min(self.graph_data.commits.len().saturating_sub(1))]
                    .iter()
                    .for_each(|commit| {
                        repository.fetch_commit_data(commit.data.sha, false, cx);
                    });
            });
        }

        range
            .map(|idx| {
                let Some((commit, repository)) =
                    self.graph_data.commits.get(idx).zip(repository.as_ref())
                else {
                    return vec![
                        div().h(row_height).into_any_element(),
                        div().h(row_height).into_any_element(),
                        div().h(row_height).into_any_element(),
                        div().h(row_height).into_any_element(),
                    ];
                };

                let data = repository.update(cx, |repository, cx| {
                    repository
                        .fetch_commit_data(commit.data.sha, false, cx)
                        .clone()
                });

                let short_sha = commit.data.sha.display_short();
                let mut formatted_time = String::new();
                let subject: SharedString;
                let author_name: SharedString;

                if let CommitDataState::Loaded(data) = &data {
                    subject = data.subject.clone();
                    author_name = data.author_name.clone();
                    formatted_time = format_timestamp(data.commit_timestamp);
                } else {
                    subject = "Loading…".into();
                    author_name = "".into();
                }

                let is_matched = self.search_state.matches.contains(&commit.data.sha);
                let subject_label = render_subject_label(
                    subject,
                    is_matched,
                    self.selected_entry_idx == Some(idx),
                    &self.search_state,
                    cx,
                );

                let ref_groups = self.ref_label_groups(&commit.data.ref_names);
                let path_history_dot = is_path_history.then(|| {
                    let dot_color = cx
                        .theme()
                        .accents()
                        .color_for_index(commit.color_idx as u32);
                    h_flex()
                        .w(PATH_HISTORY_DOT_CELL_WIDTH)
                        .flex_none()
                        .justify_center()
                        .child(div().size(COMMIT_DOT_SIZE).rounded_full().bg(dot_color))
                });

                vec![
                    div()
                        .id(ElementId::NamedInteger("commit-subject".into(), idx as u64))
                        .debug_selector(|| "GIT_GRAPH_CELL-Description".into())
                        .overflow_hidden()
                        .child(
                            h_flex()
                                .gap(px(8.))
                                .overflow_hidden()
                                .when_some(path_history_dot, |this, dot| this.child(dot))
                                // Chips give way before the subject is squeezed out.
                                .child(
                                    h_flex()
                                        .debug_selector(move || format!("git-graph-subject-{idx}"))
                                        .flex_1()
                                        .min_w(SUBJECT_MIN_WIDTH)
                                        .child(subject_label),
                                )
                                .when(!ref_groups.is_empty(), |this| {
                                    this.child(
                                        h_flex().min_w_0().overflow_hidden().gap(px(4.)).children(
                                            ref_groups
                                                .iter()
                                                .map(|group| self.render_ref_chip(group, idx, cx)),
                                        ),
                                    )
                                }),
                        )
                        .into_any_element(),
                    div()
                        .debug_selector(|| "GIT_GRAPH_CELL-Author".into())
                        .child(Label::new(author_name).color(Color::Muted).truncate())
                        .into_any_element(),
                    div()
                        .debug_selector(|| "GIT_GRAPH_CELL-Date".into())
                        .child(
                            Label::new(formatted_time)
                                .size(LabelSize::Small)
                                .color(Color::Placeholder)
                                .truncate(),
                        )
                        .into_any_element(),
                    div()
                        .debug_selector(|| "GIT_GRAPH_CELL-Commit".into())
                        .child(
                            Label::new(short_sha)
                                .size(LabelSize::Small)
                                .color(Color::Placeholder)
                                .buffer_font(cx)
                                .truncate(),
                        )
                        .into_any_element(),
                ]
            })
            .collect()
    }

    pub(super) fn render_row_backgrounds(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let VisibleRows {
            first_row,
            scroll_offset,
            row_height,
            row_count,
        } = self.visible_rows(window, cx);
        let last_row = (first_row + row_count + 1).min(self.graph_data.commits.len());
        let hovered_entry_idx = self.hovered_entry_idx;
        let selected_entry_idx = self.selected_entry_idx;
        let context_menu_target_index = self
            .context_menu
            .as_ref()
            .and_then(|menu| menu.target_entry_index);
        let is_focused = self.focus_handle.is_focused(window)
            || self
                .table_interaction_state
                .read(cx)
                .focus_handle
                .is_focused(window);

        gpui::canvas(
            move |_bounds, _window, _cx| {},
            move |bounds: Bounds<Pixels>, _: (), window: &mut Window, cx: &mut App| {
                let row_fills = window_fills(cx);
                let hover_bg = row_fills.hover;
                let selected_bg = if is_focused {
                    row_fills.open
                } else {
                    row_fills.hover
                };
                let fill_width = bounds.size.width - ROW_SIDE_INSET * 2.0;
                if fill_width <= px(0.) {
                    return;
                }
                for absolute_row_idx in first_row..last_row {
                    let is_hovered = hovered_entry_idx == Some(absolute_row_idx);
                    let is_selected = selected_entry_idx == Some(absolute_row_idx);
                    let is_context_menu_target =
                        context_menu_target_index == Some(absolute_row_idx);
                    if !is_selected && !is_context_menu_target && !is_hovered {
                        continue;
                    }
                    let row_y = bounds.origin.y
                        + (absolute_row_idx - first_row) as f32 * row_height
                        - scroll_offset;
                    let row_bounds = Bounds::new(
                        point(bounds.origin.x + ROW_SIDE_INSET, row_y),
                        gpui::Size {
                            width: fill_width,
                            height: row_height,
                        },
                    );
                    let bg_color = if is_selected || is_context_menu_target {
                        selected_bg
                    } else {
                        hover_bg
                    };
                    window.paint_quad(
                        gpui::fill(row_bounds, bg_color).corner_radii(SELECTED_ROW_RADIUS),
                    );
                }
            },
        )
        .size_full()
    }
}

fn render_subject_label(
    subject: SharedString,
    is_matched: bool,
    is_selected: bool,
    search_state: &SearchState,
    cx: &App,
) -> AnyElement {
    let subject_color = if is_selected {
        Color::Custom(strong_text(cx))
    } else {
        Color::Default
    };
    if !is_matched {
        return Label::new(subject)
            .color(subject_color)
            .truncate()
            .flex_1()
            .into_any_element();
    }
    let query = match &search_state.state {
        QueryState::Confirmed((query, _)) => Some(query.clone()),
        _ => None,
    };
    let highlight_ranges = query
        .and_then(|q| {
            let ranges = if search_state.case_sensitive {
                subject
                    .match_indices(q.as_str())
                    .map(|(start, matched)| start..start + matched.len())
                    .collect::<Vec<_>>()
            } else {
                let q = q.to_lowercase();
                let subject_lower = subject.to_lowercase();

                subject_lower
                    .match_indices(&q)
                    .filter_map(|(start, matched)| {
                        let end = start + matched.len();
                        subject
                            .is_char_boundary(start)
                            .then_some(())
                            .and_then(|_| subject.is_char_boundary(end).then_some(start..end))
                    })
                    .collect::<Vec<_>>()
            };

            (!ranges.is_empty()).then_some(ranges)
        })
        .unwrap_or_default();
    HighlightedLabel::from_ranges(subject, highlight_ranges)
        .marked()
        .color(subject_color)
        .truncate()
        .flex_1()
        .into_any_element()
}

fn group_ref_names(group: &RefLabelGroup) -> Vec<SharedString> {
    if group.is_detached_head {
        return Vec::new();
    }
    group
        .labels
        .iter()
        .filter(|label| label.kind != RefLabelKind::Head && !label.name.is_empty())
        .map(|label| label.name.clone())
        .collect()
}

fn ref_group_is_head(group: &RefLabelGroup, current_branch: Option<&str>) -> bool {
    current_branch.is_some_and(|current| group.name.as_ref() == current)
        || group
            .labels
            .iter()
            .any(|label| label.kind == RefLabelKind::Head)
}

fn ref_group_icon(group: &RefLabelGroup) -> IconName {
    let all_tags = !group.labels.is_empty()
        && group
            .labels
            .iter()
            .all(|label| label.kind == RefLabelKind::Tag);
    if all_tags {
        IconName::TagLabel
    } else {
        IconName::GitBranch
    }
}
