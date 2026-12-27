use gpui::{
    AnyElement, App, ClipboardItem, Focusable as _, Font, FontWeight, IntoElement, ParentElement,
    Pixels, SharedString, Styled, WeakEntity, Window, div, px,
};
use language::HighlightedText;
use settings::Settings as _;
use theme::ActiveTheme as _;
use ui::{
    ButtonLike, ButtonStyle, GLASS_RADIUS_XSMALL, Icon, IconName, Tooltip, prelude::*,
    separator_color, window_fills,
};
use workspace::{TabBarSettings, ToolbarItemLocation, item::ItemHandle, shows_as_unsaved};

use super::super::{Editor, EditorSettings};

const BREADCRUMBS_ROW_HEIGHT: Pixels = px(28.);
const CRUMB_HEIGHT: Pixels = px(20.);
const CRUMB_MAX_WIDTH: Pixels = px(160.);
const CRUMB_PADDING_X: Pixels = px(4.);
const CHEVRON_SIZE: Pixels = px(12.);
const MAX_SEGMENTS: usize = 12;
const MAX_PREFIX_SEGMENTS: usize = MAX_SEGMENTS / 2;
const MAX_SUFFIX_SEGMENTS: usize = MAX_SEGMENTS / 2;
const SEPARATOR_WIDTH: Pixels = px(1.);
const SEPARATOR_HEIGHT: Pixels = px(16.);
const SEPARATOR_GAP: Pixels = px(4.);
const PREFIX_GAP: Pixels = px(4.);
const ELLIPSIS: &str = "⋯";
const CRUMB_GROUPS: [&str; MAX_SEGMENTS + 1] = [
    "breadcrumb-crumb-0",
    "breadcrumb-crumb-1",
    "breadcrumb-crumb-2",
    "breadcrumb-crumb-3",
    "breadcrumb-crumb-4",
    "breadcrumb-crumb-5",
    "breadcrumb-crumb-6",
    "breadcrumb-crumb-7",
    "breadcrumb-crumb-8",
    "breadcrumb-crumb-9",
    "breadcrumb-crumb-10",
    "breadcrumb-crumb-11",
    "breadcrumb-crumb-12",
];

fn breadcrumb_crumb(
    text: SharedString,
    index: usize,
    is_last: bool,
    header_variant: bool,
    bold: bool,
    cx: &App,
) -> AnyElement {
    let fills = window_fills(cx);
    let group = CRUMB_GROUPS[index.min(MAX_SEGMENTS)];
    let color = if is_last && !header_variant {
        Color::Default
    } else if header_variant {
        Color::Muted
    } else {
        Color::Placeholder
    };
    let hovered_color = Color::Default.color(cx);
    div()
        .flex_none()
        .min_w_0()
        .h(CRUMB_HEIGHT)
        .max_w(CRUMB_MAX_WIDTH)
        .px(CRUMB_PADDING_X)
        .rounded(GLASS_RADIUS_XSMALL)
        .group(group)
        .text_color(color.color(cx))
        .hover(move |style| style.bg(fills.hover).text_color(hovered_color))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_ui_sm(cx)
                .when(bold, |this| this.font_weight(FontWeight::BOLD))
                .child(text),
        )
        .into_any_element()
}

fn breadcrumb_chevron(rem_size: Pixels) -> AnyElement {
    Icon::new(IconName::ChevronRight)
        .size(ui::exact_icon_size(CHEVRON_SIZE, rem_size))
        .color(Color::Placeholder)
        .into_any_element()
}

fn render_breadcrumbs_row(
    segments: Vec<HighlightedText>,
    prefix: Option<AnyElement>,
    header_variant: bool,
    first_segment_bold: bool,
    window: &mut Window,
    cx: &App,
) -> AnyElement {
    let rem_size = window.rem_size();
    let mut crumbs = Vec::with_capacity(segments.len() + 1);
    let last_index = segments.len().saturating_sub(1);
    let mut prefix_crumbs = Vec::new();
    let mut suffix_crumbs = Vec::new();

    if segments.len() > MAX_SEGMENTS {
        let suffix_start = last_index + 1 - MAX_SUFFIX_SEGMENTS;
        for (index, segment) in segments.into_iter().enumerate() {
            let is_last = index == last_index;
            let crumb_index = if index < MAX_PREFIX_SEGMENTS {
                index
            } else if index >= suffix_start {
                MAX_PREFIX_SEGMENTS + 1 + (index - suffix_start)
            } else {
                continue;
            };
            let crumb = breadcrumb_crumb(
                segment.text.replace('\n', " ").into(),
                crumb_index,
                is_last,
                header_variant,
                first_segment_bold && index == 0,
                cx,
            );
            if index < MAX_PREFIX_SEGMENTS {
                prefix_crumbs.push(crumb);
            } else {
                suffix_crumbs.push(crumb);
            }
        }
        let mut row = h_flex()
            .min_w_0()
            .items_center()
            .overflow_x_hidden()
            .when_some(prefix, |this, prefix| {
                this.child(div().flex_none().mr(PREFIX_GAP).child(prefix))
            })
            .child(
                h_flex()
                    .min_w_0()
                    .flex_shrink_1()
                    .overflow_x_hidden()
                    .children(prefix_crumbs),
            )
            .child(breadcrumb_chevron(rem_size))
            .child(breadcrumb_crumb(
                SharedString::new_static(ELLIPSIS),
                MAX_PREFIX_SEGMENTS,
                false,
                header_variant,
                false,
                cx,
            ));
        if !suffix_crumbs.is_empty() {
            row = row.child(breadcrumb_chevron(rem_size));
        }
        row.children(suffix_crumbs)
            .h(BREADCRUMBS_ROW_HEIGHT)
            .px(px(12.))
            .text_ui_sm(cx)
            .into_any_element()
    } else {
        for (index, segment) in segments.into_iter().enumerate() {
            if index > 0 {
                crumbs.push(breadcrumb_chevron(rem_size));
            }
            crumbs.push(breadcrumb_crumb(
                segment.text.replace('\n', " ").into(),
                index,
                index == last_index,
                header_variant,
                first_segment_bold && index == 0,
                cx,
            ));
        }
        h_flex()
            .min_w_0()
            .items_center()
            .overflow_x_hidden()
            .when_some(prefix, |this, prefix| {
                this.child(div().flex_none().mr(PREFIX_GAP).child(prefix))
            })
            .children(crumbs)
            .h(BREADCRUMBS_ROW_HEIGHT)
            .px(px(12.))
            .text_ui_sm(cx)
            .into_any_element()
    }
}

pub fn render_breadcrumb_text(
    segments: Vec<HighlightedText>,
    _breadcrumb_font: Option<Font>,
    prefix: Option<AnyElement>,
    active_item: &dyn ItemHandle,
    multibuffer_header: bool,
    window: &mut Window,
    cx: &App,
) -> AnyElement {
    let editor = active_item
        .downcast::<Editor>()
        .map(|editor| editor.downgrade());
    let has_project_path = active_item.project_path(cx).is_some();

    if !multibuffer_header && active_item.breadcrumb_location(cx) == ToolbarItemLocation::Bottom {
        return render_bottom_breadcrumb_strip(
            segments,
            prefix,
            editor,
            has_project_path,
            window,
            cx,
        );
    }

    if segments.is_empty() && prefix.is_none() && !multibuffer_header {
        return h_flex()
            .flex_grow_1()
            .h(BREADCRUMBS_ROW_HEIGHT)
            .into_any_element();
    }

    let first_segment_bold = EditorSettings::get_global(cx).toolbar.breadcrumbs_file_path
        && !TabBarSettings::get_global(cx).show
        && shows_as_unsaved(active_item, cx);

    let breadcrumbs = render_breadcrumbs_row(
        segments,
        prefix,
        multibuffer_header,
        first_segment_bold,
        window,
        cx,
    );
    let separator = multibuffer_header.then(|| {
        div()
            .flex_none()
            .w(SEPARATOR_WIDTH)
            .h(SEPARATOR_HEIGHT)
            .mr(SEPARATOR_GAP)
            .bg(separator_color(cx))
    });

    let element = h_flex()
        .flex_grow_1()
        .min_w_0()
        .items_center()
        .text_ui(cx)
        .when_some(separator, |this, separator| this.child(separator))
        .child(breadcrumbs);

    match editor {
        Some(editor) => {
            let focus_handle = editor
                .upgrade()
                .map(|editor_entity| editor_entity.focus_handle(cx));
            h_flex()
                .id("breadcrumb_container")
                .flex_grow_1()
                .min_w_0()
                .child(
                    ButtonLike::new("toggle outline view")
                        .when(multibuffer_header, |this| {
                            this.style(ButtonStyle::Transparent)
                        })
                        .when(!multibuffer_header, |this| {
                            this.chrome_region(ui::ChromeRegion::Toolbar)
                        })
                        .when(!multibuffer_header, |this| {
                            this.when_some(focus_handle, |this, focus_handle| {
                                this.tooltip(breadcrumb_outline_tooltip(
                                    focus_handle,
                                    has_project_path,
                                ))
                            })
                            .on_click({
                                let editor = editor.clone();
                                move |_, window, cx| toggle_breadcrumb_outline(&editor, window, cx)
                            })
                            .when(has_project_path, |this| {
                                this.on_right_click({
                                    let editor = editor.clone();
                                    move |_, _, cx| copy_breadcrumb_path(&editor, cx)
                                })
                            })
                        })
                        .child(element),
                )
                .into_any_element()
        }
        None => h_flex()
            .min_w_0()
            .h(BREADCRUMBS_ROW_HEIGHT)
            .child(element)
            .into_any_element(),
    }
}

fn render_bottom_breadcrumb_strip(
    segments: Vec<HighlightedText>,
    prefix: Option<AnyElement>,
    editor: Option<WeakEntity<Editor>>,
    has_project_path: bool,
    window: &mut Window,
    cx: &App,
) -> AnyElement {
    let row = render_breadcrumbs_row(segments, prefix, false, false, window, cx);
    let crumb_row = h_flex()
        .id("breadcrumb_strip")
        .debug_selector(|| "breadcrumb_row".into())
        .w_full()
        .min_w_0()
        .when_some(editor, |this, editor| {
            let focus_handle = editor
                .upgrade()
                .map(|editor_entity| editor_entity.focus_handle(cx));
            this.cursor_pointer()
                .when_some(focus_handle, |this, focus_handle| {
                    this.tooltip(breadcrumb_outline_tooltip(focus_handle, has_project_path))
                })
                .on_click({
                    let editor = editor.clone();
                    move |_, window, cx| toggle_breadcrumb_outline(&editor, window, cx)
                })
                .when(has_project_path, |this| {
                    this.on_mouse_down(gpui::MouseButton::Right, move |_, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                        copy_breadcrumb_path(&editor, cx);
                    })
                })
        })
        .child(row);

    v_flex()
        .id("breadcrumb_strip_container")
        .debug_selector(|| "breadcrumb_strip".into())
        .relative()
        .w_full()
        .flex_none()
        .bg(cx.theme().colors().editor_background)
        .child(ui::background_image_layer(
            ui::BackgroundImageTarget::EditorAndTools,
            ui::BackgroundImageArea::Window,
            cx.theme().colors().editor_background,
            true,
            gpui::Corners::default(),
        ))
        .font_ui(cx)
        .text_ui_sm(cx)
        .child(crumb_row)
        .into_any_element()
}

fn breadcrumb_outline_tooltip(
    focus_handle: gpui::FocusHandle,
    has_project_path: bool,
) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static {
    move |_window, cx| {
        if has_project_path {
            Tooltip::with_meta_in(
                "Show Symbol Outline",
                Some(&zed_actions::outline::ToggleOutline),
                "Right-Click to Copy Path",
                &focus_handle,
                cx,
            )
        } else {
            Tooltip::for_action_in(
                "Show Symbol Outline",
                &zed_actions::outline::ToggleOutline,
                &focus_handle,
                cx,
            )
        }
    }
}

fn toggle_breadcrumb_outline(editor: &WeakEntity<Editor>, window: &mut Window, cx: &mut App) {
    if let Some((editor, callback)) = editor
        .upgrade()
        .zip(zed_actions::outline::TOGGLE_OUTLINE.get())
    {
        callback(editor.to_any_view(), window, cx);
    }
}

fn copy_breadcrumb_path(editor: &WeakEntity<Editor>, cx: &mut App) {
    if let Some(abs_path) = editor
        .upgrade()
        .and_then(|editor| editor.update(cx, |editor, cx| editor.target_file_abs_path(cx)))
        && let Some(path_str) = abs_path.to_str()
    {
        cx.write_to_clipboard(ClipboardItem::new_string(path_str.to_string()));
    }
}
