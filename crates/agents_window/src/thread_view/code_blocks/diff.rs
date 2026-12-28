use std::{collections::HashSet, rc::Rc, sync::Arc};

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, Entity, GlobalElementId,
    HighlightStyle, InspectorElementId, IntoElement, LayoutId, Length, Pixels, RenderOnce,
    ScrollHandle, SharedString, Style, StyledText, Window, point, relative, size,
};
use ui::{
    GLASS_RADIUS_MEDIUM, Icon, IconName, IconSize, Label, LabelSize, ScrollAxes, Scrollbars,
    WithScrollbar as _, prelude::*,
};

use super::{
    DIFF_GAP_HEIGHT, DIFF_GUTTER_WIDTH, DIFF_NUMBER_WIDTH, DIFF_SIGN_INSET, DIFF_SIGN_WIDTH,
    DiffRow, PreparedDiff, copyable, expand_tabs, hidden_note,
};
use crate::{
    text_style::{AgentText, StyledAgentText as _},
    thread::{DiffLine, FileDiff},
};

const DIFF_CARD_PADDING_Y: Pixels = px(8.);

#[derive(Default)]
struct DiffExpansion {
    expanded: HashSet<usize>,
    generation: usize,
    cached: Option<(usize, Rc<PreparedDiff>)>,
    source: Option<(Arc<[DiffLine]>, Option<Arc<FileDiff>>)>,
}

/// A diff in the timeline: a card of its own, since it sits between lines of text.
pub(crate) fn render_diff_card(
    id: impl Into<SharedString>,
    diff: &Rc<PreparedDiff>,
    _window: &Window,
    cx: &App,
) -> AnyElement {
    let id: SharedString = id.into();
    let card = ui::flat_card(GLASS_RADIUS_MEDIUM, cx)
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .debug_selector(|| "diff-card".into())
        .child(render_diff(id.clone(), diff, None));
    let diff = diff.clone();
    copyable(id, card, move |_| diff.text(), cx).into_any_element()
}

pub(crate) fn render_diff(
    id: impl Into<SharedString>,
    diff: &Rc<PreparedDiff>,
    scroll_handle: Option<&ScrollHandle>,
) -> AnyElement {
    DiffView {
        id: id.into(),
        diff: diff.clone(),
        scroll_handle: scroll_handle.cloned(),
    }
    .into_any_element()
}

fn diff_row_height(row: &DiffRow, row_height: Pixels) -> Pixels {
    if row.skipped > 0 {
        DIFF_GAP_HEIGHT
    } else {
        row_height
    }
}

struct DiffLineFills {
    diff: Rc<PreparedDiff>,
    row_height: Pixels,
}

impl IntoElement for DiffLineFills {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for DiffLineFills {
    type RequestLayoutState = ();
    type PrepaintState = Vec<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style {
            flex_shrink: 0.,
            ..Default::default()
        };
        style.size.width = relative(1.).into();
        style.size.height = Length::from(self.diff.total_height(self.row_height));
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<AnyElement> {
        let diff = self.diff.clone();
        let row_height = self.row_height;
        prepaint_rows(&diff, row_height, bounds, window, cx, |_, row, _, cx| {
            let line = diff.lines.get(row.line?)?;
            let colors = cx.theme().colors();
            let fill = match line {
                DiffLine::Added(_) => colors.version_control_added.opacity(0.13),
                DiffLine::Removed(_) => colors.version_control_deleted.opacity(0.13),
                _ => return None,
            };
            Some(
                div()
                    .w_full()
                    .h(diff_row_height(row, row_height))
                    .bg(fill)
                    .into_any_element(),
            )
        })
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        rows: &mut Vec<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) {
        paint_rows(rows, window, cx);
    }
}

#[derive(IntoElement)]
struct DiffView {
    id: SharedString,
    diff: Rc<PreparedDiff>,
    scroll_handle: Option<ScrollHandle>,
}

impl RenderOnce for DiffView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            id,
            diff: source,
            scroll_handle,
        } = self;
        let expansion = window.use_keyed_state(
            SharedString::from(format!("diff-expansion-{id}")),
            cx,
            |_, _| DiffExpansion::default(),
        );
        let source_matches = expansion
            .read(cx)
            .source
            .as_ref()
            .is_some_and(|(lines, file)| source.has_source(lines, file));
        if !source_matches {
            expansion.update(cx, |state, _| {
                state.source = Some((source.lines.clone(), source.file.clone()));
                state.expanded.clear();
                state.cached = None;
            });
        }
        let (generation, expanded) = {
            let state = expansion.read(cx);
            (state.generation, state.expanded.clone())
        };
        let diff = if expanded.is_empty() {
            source
        } else {
            let cached = expansion
                .read(cx)
                .cached
                .as_ref()
                .filter(|(cached_generation, _)| *cached_generation == generation)
                .map(|(_, diff)| diff.clone());
            cached.unwrap_or_else(|| {
                let built = source.expanded(&expanded);
                expansion.update(cx, |state, _| {
                    state.cached = Some((generation, built.clone()))
                });
                built
            })
        };
        let stored_handle = window.use_keyed_state(
            SharedString::from(format!("diff-scroll-handle-{id}")),
            cx,
            |_, _| ScrollHandle::new(),
        );
        let handle = scroll_handle.unwrap_or_else(|| stored_handle.read(cx).clone());
        let character_width = AgentText::Code.character_width(window, cx);
        let row_height = AgentText::Code.row_height(cx);
        let content_width = character_width * diff.longest_line as f32 + px(24.);
        let rows = diff.rows.clone();
        let total_height = diff.total_height(row_height);
        let hidden = diff.hidden;
        let scroll_selector = SharedString::from(format!("diff-scroll-{id}"));
        let view = v_flex()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .rounded(GLASS_RADIUS_MEDIUM)
            .agent_text(AgentText::Code, cx)
            .child(
                v_flex().w_full().min_w_0().py(DIFF_CARD_PADDING_Y).child(
                    div()
                        .relative()
                        .w_full()
                        .min_w_0()
                        .h(total_height)
                        .child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .w_full()
                                .h(total_height)
                                .child(DiffLineFills {
                                    diff: diff.clone(),
                                    row_height,
                                }),
                        )
                        .child(
                            div()
                                .id(scroll_selector)
                                .debug_selector(|| "diff-scroll".into())
                                .ml(DIFF_GUTTER_WIDTH)
                                .min_w_0()
                                .h(total_height)
                                .overflow_x_scroll()
                                .restrict_scroll_to_axis()
                                .track_scroll(&handle)
                                .child(DiffRows {
                                    diff: diff.clone(),
                                    rows: rows.clone(),
                                    row_height,
                                    content_width,
                                })
                                .custom_scrollbars(
                                    Scrollbars::new(ScrollAxes::Horizontal)
                                        .id(SharedString::from(format!("diff-scrollbars-{id}")))
                                        .tracked_scroll_handle(&handle),
                                    window,
                                    cx,
                                ),
                        )
                        .child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .w_full()
                                .h(total_height)
                                .child(DiffGutter {
                                    diff_id: id,
                                    diff,
                                    rows,
                                    row_height,
                                    expansion,
                                }),
                        ),
                ),
            );
        view.when(hidden > 0, |this| {
            this.child(
                hidden_note(format!("… {hidden} more lines"), cx)
                    .px(px(12.))
                    .py(px(4.)),
            )
        })
    }
}

struct DiffRows {
    diff: Rc<PreparedDiff>,
    rows: Arc<[DiffRow]>,
    row_height: Pixels,
    content_width: Pixels,
}

impl DiffRows {
    fn render_row(&self, index: usize, cx: &App) -> Option<AnyElement> {
        let colors = cx.theme().colors();
        let row = self.rows.get(index)?;
        let height = diff_row_height(row, self.row_height);
        let Some(line) = row.line else {
            return Some(div().w_full().h(height).into_any_element());
        };
        let line_value = self.diff.lines.get(line)?;
        let (text, color, word_fill) = match line_value {
            DiffLine::Hunk(text) => (text.as_str(), colors.text_muted, None),
            DiffLine::Context(text) => (text.as_str(), colors.text, None),
            DiffLine::Added(text) => (
                text.as_str(),
                colors.text,
                Some(colors.version_control_word_added),
            ),
            DiffLine::Removed(text) => (
                text.as_str(),
                colors.text,
                Some(colors.version_control_word_deleted),
            ),
        };
        let text = expand_tabs(text).into_owned();
        let mut highlights = Vec::new();
        if let (Some(word_fill), Some((start, end))) = (word_fill, row.word_range) {
            highlights.push((
                start..end,
                HighlightStyle {
                    background_color: Some(word_fill),
                    ..HighlightStyle::default()
                },
            ));
        }
        Some(
            h_flex()
                .debug_selector(move || format!("diff-row-{index}"))
                .w_full()
                .h(height)
                .flex_none()
                .line_height(self.row_height)
                .text_color(color)
                .whitespace_nowrap()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .whitespace_nowrap()
                        .child(StyledText::new(text).with_highlights(highlights)),
                )
                .into_any_element(),
        )
    }
}

fn prepaint_rows(
    diff: &PreparedDiff,
    row_height: Pixels,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
    mut render: impl FnMut(usize, &DiffRow, &mut Window, &mut App) -> Option<AnyElement>,
) -> Vec<AnyElement> {
    let mask = window.content_mask().bounds;
    let range = diff.visible_rows(row_height, bounds.top(), mask.top()..mask.bottom());
    let mut painted = Vec::with_capacity(range.len());
    for index in range {
        let Some(row) = diff.rows.get(index) else {
            continue;
        };
        let height = diff_row_height(row, row_height);
        let top = bounds.top() + diff.row_top(index, row_height);
        if let Some(mut element) = render(index, row, window, cx) {
            let row_size = size(
                AvailableSpace::Definite(bounds.size.width),
                AvailableSpace::Definite(height),
            );
            element.layout_as_root(row_size, window, cx);
            element.prepaint_at(point(bounds.left(), top), window, cx);
            painted.push(element);
        }
    }
    painted
}

fn paint_rows(rows: &mut Vec<AnyElement>, window: &mut Window, cx: &mut App) {
    for row in rows {
        row.paint(window, cx);
    }
}

impl IntoElement for DiffRows {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for DiffRows {
    type RequestLayoutState = ();
    type PrepaintState = Vec<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style {
            flex_shrink: 0.,
            ..Default::default()
        };
        style.size.width = relative(1.).into();
        style.size.height = Length::from(self.diff.total_height(self.row_height));
        style.min_size.width = Length::from(self.content_width);
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<AnyElement> {
        let row_height = self.row_height;
        prepaint_rows(
            &self.diff,
            row_height,
            bounds,
            window,
            cx,
            |index, _, _, cx| self.render_row(index, cx),
        )
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        rows: &mut Vec<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) {
        paint_rows(rows, window, cx);
    }
}

struct DiffGutter {
    diff_id: SharedString,
    diff: Rc<PreparedDiff>,
    rows: Arc<[DiffRow]>,
    row_height: Pixels,
    expansion: Entity<DiffExpansion>,
}

impl DiffGutter {
    fn render_row(&self, index: usize, cx: &App) -> Option<AnyElement> {
        let colors = cx.theme().colors();
        let status = cx.theme().status();
        let row = self.rows.get(index)?;
        let height = diff_row_height(row, self.row_height);
        if row.skipped > 0 {
            let gap = row.gap_index;
            let selector = format!("diff-gap-{gap}");
            let text = format!("{} unchanged lines", row.skipped);
            if row.local_start.is_none() {
                return Some(
                    h_flex()
                        .debug_selector(move || selector)
                        .w_full()
                        .h(height)
                        .flex_none()
                        .px(px(12.))
                        .gap(px(8.))
                        .items_center()
                        .child(
                            Label::new(text)
                                .size(LabelSize::Small)
                                .color(Color::Placeholder),
                        )
                        .into_any_element(),
                );
            }
            let expansion = self.expansion.clone();
            return Some(
                h_flex()
                    .id(SharedString::from(format!(
                        "diff-gap-{}-{gap}",
                        self.diff_id
                    )))
                    .debug_selector(move || selector)
                    .w_full()
                    .h(height)
                    .flex_none()
                    .px(px(12.))
                    .gap(px(8.))
                    .items_center()
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        expansion.update(cx, |state, cx| {
                            state.expanded.insert(gap);
                            state.generation += 1;
                            cx.notify();
                        });
                    })
                    .child(
                        Icon::new(IconName::ExpandVertical)
                            .size(IconSize::Medium)
                            .color(Color::Placeholder),
                    )
                    .child(
                        Label::new(text)
                            .size(LabelSize::Small)
                            .color(Color::Placeholder),
                    )
                    .into_any_element(),
            );
        }
        if row.line.is_none() {
            return Some(
                h_flex()
                    .w_full()
                    .h(height)
                    .flex_none()
                    .line_height(self.row_height)
                    .text_color(colors.text_muted)
                    .child(div().w(DIFF_GUTTER_WIDTH).flex_none())
                    .child(div().debug_selector(|| "diff-ellipsis".into()).child("⋯"))
                    .into_any_element(),
            );
        }
        let (number, sign, sign_color) = match row.line.and_then(|line| self.diff.lines.get(line)) {
            Some(DiffLine::Hunk(_)) => (row.number, "", colors.text_muted),
            Some(DiffLine::Context(_)) => (row.number, " ", colors.text),
            Some(DiffLine::Added(_)) => (row.number, "+", status.created),
            Some(DiffLine::Removed(_)) => (row.number, "−", status.deleted),
            None if row.line.is_some() => return None,
            None => (row.number, "", colors.text),
        };
        Some(
            h_flex()
                .w_full()
                .h(height)
                .flex_none()
                .line_height(self.row_height)
                .child(
                    h_flex()
                        .w(DIFF_NUMBER_WIDTH)
                        .flex_none()
                        .justify_end()
                        .text_color(colors.editor_line_number)
                        .children(number.map(|number| number.to_string())),
                )
                .child(
                    h_flex()
                        .w(DIFF_SIGN_WIDTH)
                        .flex_none()
                        .pl(DIFF_SIGN_INSET)
                        .text_color(sign_color)
                        .child(sign.to_string()),
                )
                .into_any_element(),
        )
    }
}

impl IntoElement for DiffGutter {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for DiffGutter {
    type RequestLayoutState = ();
    type PrepaintState = Vec<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style {
            flex_shrink: 0.,
            ..Default::default()
        };
        style.size.width = relative(1.).into();
        style.size.height = Length::from(self.diff.total_height(self.row_height));
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<AnyElement> {
        let row_height = self.row_height;
        prepaint_rows(
            &self.diff,
            row_height,
            bounds,
            window,
            cx,
            |index, _, _, cx| self.render_row(index, cx),
        )
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        rows: &mut Vec<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) {
        paint_rows(rows, window, cx);
    }
}
