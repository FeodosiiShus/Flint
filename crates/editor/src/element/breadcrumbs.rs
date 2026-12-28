use gpui::{
    AnyElement, App, ClipboardItem, ElementId, Focusable as _, Font, FontWeight, IntoElement,
    ParentElement, Pixels, SharedString, Styled, TextRun, WeakEntity, Window, container_query, div,
    px,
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

#[cfg(test)]
pub(crate) static CRUMB_WIDTH_MEASUREMENTS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BreadcrumbFit {
    prefix_count: usize,
    suffix_count: usize,
    collapsed: bool,
}

struct BreadcrumbFitCache {
    names: Vec<SharedString>,
    available_width: Option<Pixels>,
    font_size: Pixels,
    first_segment_bold: bool,
    fit: BreadcrumbFit,
    has_fit: bool,
}

impl Default for BreadcrumbFitCache {
    fn default() -> Self {
        Self {
            names: Vec::new(),
            available_width: None,
            font_size: Pixels::ZERO,
            first_segment_bold: false,
            fit: BreadcrumbFit {
                prefix_count: 0,
                suffix_count: 0,
                collapsed: false,
            },
            has_fit: false,
        }
    }
}

fn breadcrumb_text_color(
    is_last: bool,
    header_variant: bool,
    hovered: bool,
    cx: &App,
) -> gpui::Hsla {
    if hovered || (is_last && !header_variant) {
        Color::Default.color(cx)
    } else if header_variant {
        Color::Muted.color(cx)
    } else {
        Color::Placeholder.color(cx)
    }
}

fn measure_crumb_width(text: &str, bold: bool, font_size: Pixels, window: &Window) -> Pixels {
    #[cfg(test)]
    CRUMB_WIDTH_MEASUREMENTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut font = Font::default();
    if bold {
        font.weight = FontWeight::BOLD;
    }
    let run = TextRun {
        len: text.len(),
        font,
        ..Default::default()
    };
    let text_width = window
        .text_system()
        .layout_line(text, font_size, &[run], None)
        .width;
    (text_width + CRUMB_PADDING_X * 2.).min(CRUMB_MAX_WIDTH)
}

fn compute_breadcrumb_fit(
    widths: &[Pixels],
    ellipsis_width: Pixels,
    available: Pixels,
) -> BreadcrumbFit {
    let total = widths.len();
    if total == 0 {
        return BreadcrumbFit {
            prefix_count: 0,
            suffix_count: 0,
            collapsed: false,
        };
    }
    if total <= MAX_SEGMENTS {
        let total_width =
            widths.iter().copied().sum::<Pixels>() + CHEVRON_SIZE * total.saturating_sub(1) as f32;
        if total_width <= available || total == 1 {
            return BreadcrumbFit {
                prefix_count: total,
                suffix_count: 0,
                collapsed: false,
            };
        }
    }
    let max_prefix = if total > MAX_SEGMENTS {
        MAX_PREFIX_SEGMENTS.min(total)
    } else {
        0
    };
    let max_suffix = if total > MAX_SEGMENTS {
        MAX_SUFFIX_SEGMENTS.min(total)
    } else {
        total.saturating_sub(1)
    };
    let collapsed_width = |prefix_count: usize, suffix_count: usize| -> Pixels {
        let mut width = ellipsis_width;
        for item in widths.iter().take(prefix_count) {
            width += *item;
        }
        for item in widths.iter().skip(total - suffix_count) {
            width += *item;
        }
        width + CHEVRON_SIZE * (prefix_count + suffix_count) as f32
    };
    for suffix_count in (1..=max_suffix).rev() {
        let max_prefix_for_suffix = max_prefix.min(total.saturating_sub(suffix_count + 1));
        for prefix_count in (0..=max_prefix_for_suffix).rev() {
            if collapsed_width(prefix_count, suffix_count) <= available {
                return BreadcrumbFit {
                    prefix_count,
                    suffix_count,
                    collapsed: true,
                };
            }
        }
    }
    BreadcrumbFit {
        prefix_count: 0,
        suffix_count: 1,
        collapsed: total > 1,
    }
}

fn breadcrumb_crumb(
    text: SharedString,
    id: impl Into<ElementId>,
    is_last: bool,
    header_variant: bool,
    bold: bool,
    debug_selector: &'static str,
    cx: &App,
) -> AnyElement {
    let fills = window_fills(cx);
    let color = breadcrumb_text_color(is_last, header_variant, false, cx);
    let hovered_color = breadcrumb_text_color(is_last, header_variant, true, cx);
    div()
        .id(id)
        .debug_selector(move || debug_selector.into())
        .flex_none()
        .min_w_0()
        .h(CRUMB_HEIGHT)
        .max_w(CRUMB_MAX_WIDTH)
        .px(CRUMB_PADDING_X)
        .rounded(GLASS_RADIUS_XSMALL)
        .text_color(color)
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
    let last_index = segments.len().saturating_sub(1);
    let texts: Vec<SharedString> = segments
        .into_iter()
        .map(|segment| segment.text.replace('\n', " ").into())
        .collect();
    let font_size = TextSize::Small.pixels(cx);
    let container = container_query(move |size, window, cx| {
        let cache =
            window.use_keyed_state("breadcrumbs-fit", cx, |_, _| BreadcrumbFitCache::default());
        let fit = cache.update(cx, |cache, _| {
            let unchanged = cache.has_fit
                && cache.names == texts
                && cache.available_width == Some(size.width)
                && cache.font_size == font_size
                && cache.first_segment_bold == first_segment_bold;
            if unchanged {
                return cache.fit;
            }
            let widths = texts
                .iter()
                .enumerate()
                .map(|(index, text)| {
                    measure_crumb_width(text, first_segment_bold && index == 0, font_size, window)
                })
                .collect::<Vec<_>>();
            let ellipsis_width = measure_crumb_width(ELLIPSIS, false, font_size, window);
            let fit = compute_breadcrumb_fit(&widths, ellipsis_width, size.width);
            cache.names = texts.clone();
            cache.available_width = Some(size.width);
            cache.font_size = font_size;
            cache.first_segment_bold = first_segment_bold;
            cache.fit = fit;
            cache.has_fit = true;
            fit
        });

        let mut visible: Vec<Option<usize>> = Vec::new();
        if fit.collapsed {
            for index in 0..fit.prefix_count {
                visible.push(Some(index));
            }
            visible.push(None);
            for index in texts.len().saturating_sub(fit.suffix_count)..texts.len() {
                visible.push(Some(index));
            }
        } else {
            for index in 0..texts.len() {
                visible.push(Some(index));
            }
        }

        let mut row = h_flex()
            .debug_selector(|| "file-head-names".into())
            .w_full()
            .min_w_0()
            .h(BREADCRUMBS_ROW_HEIGHT)
            .items_center()
            .overflow_x_hidden()
            .text_ui_sm(cx);
        for (position, item) in visible.into_iter().enumerate() {
            if position > 0 {
                row = row.child(breadcrumb_chevron(rem_size));
            }
            match item {
                Some(index) => {
                    row = row.child(breadcrumb_crumb(
                        texts[index].clone(),
                        ("breadcrumb", index),
                        index == last_index,
                        header_variant,
                        first_segment_bold && index == 0,
                        "breadcrumb_crumb",
                        cx,
                    ));
                }
                None => {
                    row = row.child(breadcrumb_crumb(
                        SharedString::new_static(ELLIPSIS),
                        "breadcrumb_ellipsis",
                        false,
                        header_variant,
                        false,
                        "breadcrumb_ellipsis",
                        cx,
                    ));
                }
            }
        }
        row
    })
    .h(BREADCRUMBS_ROW_HEIGHT)
    .flex_grow_1()
    .flex_shrink_1()
    .min_w_0();

    h_flex()
        .flex_grow_1()
        .min_w_0()
        .h(BREADCRUMBS_ROW_HEIGHT)
        .px(px(12.))
        .items_center()
        .overflow_x_hidden()
        .text_ui_sm(cx)
        .when_some(prefix, |this, prefix| {
            this.child(div().flex_none().mr(PREFIX_GAP).child(prefix))
        })
        .child(container)
        .into_any_element()
}

pub fn render_breadcrumb_text(
    segments: Vec<HighlightedText>,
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
                // In a file head the names take only what the file name leaves free.
                .map(|this| {
                    if multibuffer_header {
                        this.flex_1()
                    } else {
                        this.flex_grow_1()
                    }
                })
                .min_w_0()
                .child(
                    ButtonLike::new("toggle outline view")
                        .when(multibuffer_header, |this| {
                            // The row of names has no width of its own to give the button.
                            this.style(ButtonStyle::Transparent).full_width()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor_tests::init_test;
    use gpui::{Context, Render, TestAppContext, px};
    use std::sync::atomic::Ordering;
    use ui::Color;

    struct CrumbProbe {
        names: Vec<&'static str>,
        width: Pixels,
    }

    impl Render for CrumbProbe {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let segments = self
                .names
                .iter()
                .map(|name| HighlightedText {
                    text: (*name).into(),
                    highlights: Vec::new(),
                })
                .collect();
            div()
                .w(self.width)
                .h(BREADCRUMBS_ROW_HEIGHT)
                .flex_row()
                .child(render_breadcrumbs_row(
                    segments, None, false, false, window, cx,
                ))
        }
    }

    #[gpui::test]
    async fn file_head_shows_the_names_behind_its_line(cx: &mut TestAppContext) {
        init_test(cx, |_| {});
        let fs = project::FakeFs::new(cx.executor());
        fs.insert_tree(
            util::path!("/demo"),
            serde_json::json!({ "src": { "main.rs": format!("fn outer() {{\n{}}}\n", "    let value = 1;\n".repeat(100)) } }),
        )
        .await;
        let project = project::Project::test(fs, [util::path!("/demo").as_ref()], cx).await;
        let buffer = project
            .update(cx, |project, cx| {
                project.open_local_buffer(util::path!("/demo/src/main.rs"), cx)
            })
            .await
            .expect("the file opens");
        buffer.update(cx, |buffer, cx| {
            buffer.set_language(Some(language::rust_lang()), cx)
        });
        let multibuffer = cx.new(|cx| {
            let mut multibuffer = crate::MultiBuffer::new(language::Capability::ReadWrite);
            multibuffer.set_excerpts_for_path(
                multi_buffer::PathKey::sorted(0),
                buffer,
                [rope::Point::new(0, 0)..rope::Point::new(101, 1)],
                0,
                cx,
            );
            multibuffer
        });
        let (editor, cx) = cx.add_window_view(|window, cx| {
            Editor::new(
                crate::EditorMode::full(),
                multibuffer,
                Some(project),
                window,
                cx,
            )
        });
        editor.update_in(cx, |editor, window, cx| {
            window.focus(&editor.focus_handle(cx), cx);
            editor.change_selections(Default::default(), window, cx, |selections| {
                selections.select_ranges([rope::Point::new(1, 4)..rope::Point::new(1, 4)]);
            });
        });
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        editor.update_in(cx, |editor, window, cx| {
            editor.set_scroll_position(gpui::point(0., 20.), window, cx);
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.run_until_parked();

        let name = cx
            .debug_bounds("breadcrumb_crumb")
            .expect("the name at the cursor is in the file head");
        let row = cx
            .debug_bounds("file-head-names")
            .expect("the row of names is in the file head");
        assert!(
            row.size.width >= name.size.width && name.size.width > px(20.),
            "the name has no room: {name:?} in {row:?}"
        );

        let file_name = cx
            .debug_bounds("file-head-file-name")
            .expect("the file name is in the file head");
        cx.simulate_resize(gpui::size(px(280.), px(400.)));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let narrow_file_name = cx
            .debug_bounds("file-head-file-name")
            .expect("the file name is in the narrow file head");
        assert_eq!(
            narrow_file_name.size.width, file_name.size.width,
            "the names at the cursor push the file name away"
        );
    }

    #[gpui::test]
    fn many_crumbs_keep_a_chevron_between_each(cx: &mut TestAppContext) {
        init_test(cx, |_| {});
        let names = vec![
            "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q",
            "r", "s", "t",
        ];
        let (_, cx) = cx.add_window_view(|_, _| CrumbProbe {
            names,
            width: px(2400.),
        });
        cx.run_until_parked();
        let crumbs = cx.debug_bounds_with_prefix("breadcrumb_");
        assert_eq!(crumbs.len(), 13);
        for pair in crumbs.windows(2) {
            assert_eq!(
                pair[1].1.left() - pair[0].1.right(),
                CHEVRON_SIZE,
                "every pair of crumbs is separated by one chevron"
            );
        }
    }

    #[gpui::test]
    fn narrow_crumbs_collapse_the_first_names_and_measure_only_on_change(cx: &mut TestAppContext) {
        init_test(cx, |_| {});
        CRUMB_WIDTH_MEASUREMENTS.store(0, Ordering::Relaxed);
        let names = vec![
            "alpha-one",
            "beta-two",
            "gamma-three",
            "delta-four",
            "epsilon-five",
            "zeta-six",
            "eta-seven",
            "theta-eight",
        ];
        let (probe, cx) = cx.add_window_view(|_, _| CrumbProbe {
            names,
            width: px(260.),
        });
        cx.run_until_parked();
        let narrow = cx.debug_bounds_with_prefix("breadcrumb_");
        assert_eq!(narrow[0].0, "breadcrumb_ellipsis");
        assert!(narrow.len() < 9);
        let measured = CRUMB_WIDTH_MEASUREMENTS.load(Ordering::Relaxed);
        cx.update(|_, cx| {
            probe.update(cx, |_, cx| cx.notify());
        });
        cx.run_until_parked();
        assert_eq!(
            CRUMB_WIDTH_MEASUREMENTS.load(Ordering::Relaxed),
            measured,
            "a redraw with the same names and width measures nothing"
        );
        cx.update(|_, cx| {
            probe.update(cx, |probe, cx| {
                probe.width = px(2400.);
                cx.notify();
            });
        });
        cx.run_until_parked();
        assert!(
            CRUMB_WIDTH_MEASUREMENTS.load(Ordering::Relaxed) > measured,
            "a new width measures again"
        );
        let wide = cx.debug_bounds_with_prefix("breadcrumb_");
        assert_eq!(wide.len(), 8);
        assert!(
            wide.iter()
                .all(|(selector, _)| selector == "breadcrumb_crumb")
        );
        let after_width = CRUMB_WIDTH_MEASUREMENTS.load(Ordering::Relaxed);
        cx.update(|_, cx| {
            probe.update(cx, |probe, cx| {
                probe.names = vec!["one", "two", "three"];
                cx.notify();
            });
        });
        cx.run_until_parked();
        assert!(
            CRUMB_WIDTH_MEASUREMENTS.load(Ordering::Relaxed) > after_width,
            "new names measure again"
        );
    }

    #[gpui::test]
    fn hovered_crumb_text_takes_the_text_colour(cx: &mut TestAppContext) {
        init_test(cx, |_| {});
        cx.update(|cx| {
            assert_eq!(
                breadcrumb_text_color(false, false, true, cx),
                Color::Default.color(cx)
            );
            assert_eq!(
                breadcrumb_text_color(false, false, false, cx),
                Color::Placeholder.color(cx)
            );
            assert_eq!(
                breadcrumb_text_color(true, false, false, cx),
                Color::Default.color(cx)
            );
        });
    }
}
