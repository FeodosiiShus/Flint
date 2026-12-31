use gpui::{KeyContext, canvas, relative};
use settings::Settings;
use theme_settings::ThemeSettings;
use ui::{
    ActiveTheme, Color, Context, DocumentationAside, DocumentationSide, FluentBuilder,
    InteractiveElement, IntoElement, Label, LabelCommon, ParentElement, Render, ScrollAxes,
    Scrollbars, Styled, Window, WithScrollbar, div, h_flex, rems_from_px, utils::WithRemSize,
    v_flex,
};

use crate::shape::Shape;
use crate::{
    ElementContainer, Picker, PickerDelegate, PickerEditorPosition, Presentation, Preview,
    ToggleMultiSelect,
    head::Head,
    preview::Layout,
    render::window_controls::{Bottom, Left, LeftCorner, Middle, Right, RightCorner},
};
use crate::{persistence, preview};
use gpui::Action as _;
use gpui::Focusable as _;
use std::sync::Arc;
use ui::{Divider, SurfaceMotion, Tooltip, prelude::*};
use ui_input::ErasedEditor;

mod rows;
pub mod window_controls;

use super::{
    PICKER_CONTROL_GAP, PICKER_EMPTY_HEIGHT, PICKER_FOOT_HEIGHT, PICKER_HEAD_TRAILING_INSET,
    PICKER_ICON_GAP, PICKER_LIST_PADDING, PICKER_SURFACE_BORDER, PICKER_TEXT_INSET,
    SHELL_LIST_PADDING, SHELL_RADIUS, SHELL_ROW_HEIGHT, SHELL_TEXT_INSET,
};
use ui::{GLASS_RADIUS_MEDIUM, GLASS_RADIUS_SMALL};

const PANEL_PREVIEW_HEIGHT_FRACTION: f32 = 0.4;
const PANEL_PREVIEW_WIDTH_FRACTION: f32 = 0.5;

impl<D: PickerDelegate> Picker<D> {
    /// Caps the whole picker — search field, header, footer and results together —
    /// at `height` by taking the overflow from the results. In a window with room
    /// the results keep their `max_height`; the list scrolls inside what's left.
    pub fn max_total_height(mut self, height: impl Into<crate::RelativeHeight>) -> Self {
        self.size_bounds.max_total_height = Some(height.into());
        self
    }

    /// Everything drawn outside the results area: the head (the field and what
    /// the delegate draws under it), the footer line and the surface border
    /// above and below them, which the painted surface includes too.
    pub(crate) fn chrome_outside_results(&self, window: &Window) -> gpui::Pixels {
        if self.size_bounds.max_total_height.is_none() {
            return px(0.);
        }
        let head_height = self
            .delegate
            .head_height_for_window(window)
            .unwrap_or(self.head_height);
        head_height
            + if self.shell_style {
                SHELL_ROW_HEIGHT
            } else {
                PICKER_FOOT_HEIGHT
            }
            + self.surface_border() * 2.
    }

    /// The total height the picker may take in this window: its shape height,
    /// capped by the total-height cap when one is set.
    fn capped_total_height(&self, shape_height: gpui::Pixels, window: &Window) -> gpui::Pixels {
        match self.size_bounds.max_total_height {
            Some(total) => shape_height.min(total.as_pixels(window)),
            None => shape_height,
        }
    }
}

impl<D: PickerDelegate> Render for Picker<D> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.finish_any_completed_resize(window, cx);
        // toggle between BelowForced and Right based on whether it'd clamp if
        // horizontal
        let rendered_layout = self.preview_layout_rendered(window);
        let content = match &self.preview {
            Some(preview) if self.is_panel() && preview.layout != Layout::Hidden => self
                .render_panel_with_preview(preview, window, cx)
                .into_any_element(),
            Some(
                preview @ Preview {
                    layout: Layout::Below,
                    ..
                },
            ) => self
                .render_with_preview_below(preview, window, cx)
                .into_any_element(),
            // render sideways based on bounds
            Some(
                preview @ Preview {
                    layout: Layout::Right,
                    ..
                },
            ) if rendered_layout == Some(Layout::Below) => self
                .render_with_preview_below(preview, window, cx)
                .into_any_element(),
            Some(
                preview @ Preview {
                    layout: Layout::Right,
                    ..
                },
            ) => self
                .render_with_preview_right(preview, window, cx)
                .into_any_element(),
            Some(Preview {
                layout: Layout::Hidden,
                ..
            })
            | None => self
                .render_results(window, cx, true, false)
                .into_any_element(),
        };

        // The border, background and rounding wrap the whole picker (results and
        // preview together). When there's a preview, clip the contents so its
        // corners follow the rounded border. Avoid clipping otherwise, so a
        // documentation aside (which is positioned outside the picker) isn't cut
        // off.
        let has_preview = self.preview.is_some();
        let is_panel = self.is_panel();
        let content = div()
            .when(self.draws_own_container(), |this| this.popup_surface(cx))
            .when(self.draws_own_container() && self.shell_style, |this| {
                this.rounded(SHELL_RADIUS)
                    .debug_selector(|| "picker_shell_surface".into())
                    // Search Everywhere is a window of its own shade, darker than menus.
                    .when(!cx.theme().appearance().is_light(), |this| {
                        this.bg(cx.theme().colors().background)
                    })
            })
            .when(has_preview, |this| this.overflow_hidden())
            .when(is_panel, |this| this.size_full())
            .child(content);
        // The modal layer brings in the dialogs it hosts; a popover has no such host.
        let content = match self.presentation {
            Presentation::Popover => {
                SurfaceMotion::MENU.present(("picker-popover", cx.entity_id()), content, cx)
            }
            Presentation::Modal { .. } | Presentation::Panel | Presentation::Embedded => {
                content.into_any_element()
            }
        };

        let layout = self
            .preview_layout_rendered(window)
            .unwrap_or(Layout::Hidden);

        div()
            .relative()
            .when(is_panel, |this| this.size_full())
            .child(content)
            .when(self.is_resizable(), |this| {
                this.left(
                    self.shape_for_rendered_layout(rendered_layout)
                        .horizontal_offset(window),
                )
                .child(self.render_resize(Left, window, cx))
                .child(self.render_resize(Right(layout), window, cx))
                .child(self.render_resize(Bottom(layout), window, cx))
                .child(self.render_resize(LeftCorner(layout), window, cx))
                .child(self.render_resize(RightCorner(layout), window, cx))
            })
    }
}

impl<D: PickerDelegate> Picker<D> {
    fn render_editor(
        &self,
        editor: &Arc<dyn ErasedEditor>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        if let Some(custom) = self.delegate.render_editor(editor, window, cx) {
            return custom;
        }
        let editor_position = self.delegate.editor_position();
        let border = self.surface_border();

        v_flex()
            .when(editor_position == PickerEditorPosition::End, |this| {
                this.child(Divider::horizontal())
            })
            .child(
                h_flex()
                    .h(self.head_height - border)
                    .pl(PICKER_TEXT_INSET - border)
                    .pr(PICKER_HEAD_TRAILING_INSET - border)
                    .gap(PICKER_ICON_GAP)
                    .flex_none()
                    .items_center()
                    .overflow_hidden()
                    .child(
                        Icon::new(IconName::MagnifyingGlass)
                            .size(IconSize::Medium)
                            .color(Color::Placeholder),
                    )
                    .child(div().flex_1().min_w_0().child(editor.render(window, cx)))
                    .child(
                        h_flex()
                            .flex_none()
                            .items_center()
                            .gap(PICKER_CONTROL_GAP)
                            .children(self.delegate.searchbar_trailer(window, cx))
                            .when(self.delegate.supports_multi_select(), |this| {
                                this.child(self.render_multi_select_toggle(cx))
                            }),
                    ),
            )
            .when(editor_position == PickerEditorPosition::Start, |this| {
                this.child(Divider::horizontal())
            })
    }

    /// The multi-select toggle is picker-owned so it can reflect the mode,
    /// which delegates don't know about.
    fn render_multi_select_toggle(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.select_instead_of_open;
        let focus_handle = self.focus_handle(cx);
        IconButton::new("picker-multi-select-toggle", IconName::FileMultiple)
            .icon_size(IconSize::Small)
            .toggle_state(active)
            .tooltip(move |_window, cx| {
                Tooltip::for_action_in("Toggle Multi Select", &ToggleMultiSelect, &focus_handle, cx)
            })
            .on_click(cx.listener(|_, _, window, cx| {
                window.dispatch_action(ToggleMultiSelect.boxed_clone(), cx);
            }))
    }

    #[expect(clippy::too_many_lines, reason = "Has to be split")]
    pub(crate) fn render_results(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        include_footer: bool,
        has_following_preview: bool,
    ) -> impl IntoElement {
        let ui_font_size = ThemeSettings::get_global(cx).ui_font_size(cx);
        let window_size = window.viewport_size();
        let rem_size = window.rem_size();
        let is_wide_window = window_size.width / rem_size > rems_from_px(800_f32).0;

        let aside = self.delegate.documentation_aside(window, cx);

        let border = self.surface_border();
        let editor_position = self.delegate.editor_position();
        let editor_at_end =
            matches!(&self.head, Head::Editor(_)) && editor_position == PickerEditorPosition::End;
        let footer = include_footer
            .then(|| self.render_footer(window, cx))
            .flatten();
        let has_footer = footer.is_some();
        let rows_touch_border =
            !has_footer && !has_following_preview && !editor_at_end && border > px(0.);
        // The search field (head), header and footer stand outside the results
        // area; a total-height cap leaves the results only what is left under them.
        let chrome_height = if matches!(&self.head, Head::Editor(_)) {
            self.chrome_outside_results(window)
        } else {
            px(0.)
        };
        let picker_bounds = self.picker_bounds.clone();

        let mut key_context = KeyContext::default();
        key_context.add("Picker");
        if self.preview.is_some() {
            key_context.add("with_preview");
        }

        let menu = v_flex()
            .key_context(key_context)
            .relative()
            .map(|this| {
                if self.is_panel() || has_following_preview {
                    this.size_full()
                } else {
                    self.shape.apply_results_size(
                        self.preview_layout_rendered(window),
                        &self.size_bounds,
                        self.fill_height(),
                        this,
                        window,
                    )
                }
            })
            .child(
                canvas(
                    move |bounds, _window, _cx| {
                        picker_bounds.set(Some(bounds));
                    },
                    |_bounds, _state, _window, _cx| {},
                )
                .size_full()
                .absolute()
                .top_0()
                .left_0(),
            )
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::editor_move_down))
            .on_action(cx.listener(Self::editor_move_up))
            .on_action(cx.listener(Self::select_first))
            .on_action(cx.listener(Self::select_last))
            .on_action(cx.listener(Self::select_child))
            .on_action(cx.listener(Self::select_parent))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::secondary_confirm))
            .on_action(cx.listener(Self::confirm_completion))
            .on_action(cx.listener(Self::confirm_input))
            .on_action(cx.listener(Self::toggle_preview))
            .on_action(cx.listener(Self::set_preview_right))
            .on_action(cx.listener(Self::set_preview_below))
            .on_action(cx.listener(Self::set_preview_hidden))
            .on_action(cx.listener(Self::toggle_actions_menu))
            .on_action(cx.listener(Self::toggle_multi_select))
            .on_action(cx.listener(Self::multi_select_next))
            .children(match &self.head {
                Head::Editor(editor) => {
                    if editor_position == PickerEditorPosition::Start {
                        let editor = editor.clone();
                        Some(self.render_editor(&editor, window, cx))
                    } else {
                        None
                    }
                }
                Head::Empty(empty_head) => Some(h_flex().child(empty_head.clone())),
            })
            .when(self.delegate.match_count() > 0, |el| {
                el.child(
                    v_flex()
                        .id("element-container")
                        .relative()
                        .flex_grow_1()
                        .min_h_0()
                        .when_some(
                            self.shape.results_max_height(
                                &self.size_bounds,
                                self.fill_height(),
                                window,
                            ),
                            |this, max_height| {
                                this.max_h(self.size_bounds.results_room(
                                    max_height,
                                    chrome_height,
                                    window,
                                ))
                            },
                        )
                        .overflow_hidden()
                        .children(self.delegate.render_header(window, cx))
                        .child(self.render_element_container(cx, rows_touch_border))
                        .when(self.show_scrollbar, |this| {
                            let base_scrollbar_config = Scrollbars::new(ScrollAxes::Vertical);

                            this.map(|this| match &self.element_container {
                                ElementContainer::List(state) => this.custom_scrollbars(
                                    base_scrollbar_config.tracked_scroll_handle(state),
                                    window,
                                    cx,
                                ),
                                ElementContainer::UniformList(state) => this.custom_scrollbars(
                                    base_scrollbar_config.tracked_scroll_handle(state),
                                    window,
                                    cx,
                                ),
                            })
                        }),
                )
            })
            .when(self.delegate.match_count() == 0, |el| {
                el.when_some(self.delegate.no_matches_text(window, cx), |el, text| {
                    if self.shell_style {
                        return el.child(
                            v_flex().flex_grow_1().py(SHELL_LIST_PADDING).child(
                                h_flex()
                                    .debug_selector(|| "picker_shell_empty".into())
                                    .h(SHELL_ROW_HEIGHT)
                                    .flex_none()
                                    .px(SHELL_TEXT_INSET)
                                    .child(Label::new(text).color(Color::Placeholder)),
                            ),
                        );
                    }
                    let height = if rows_touch_border {
                        PICKER_EMPTY_HEIGHT - PICKER_SURFACE_BORDER
                    } else {
                        PICKER_EMPTY_HEIGHT
                    };
                    el.child(
                        h_flex()
                            .flex_none()
                            .h(height)
                            .w_full()
                            .px(PICKER_TEXT_INSET - border)
                            .items_center()
                            .child(Label::new(text).color(Color::Placeholder).truncate()),
                    )
                })
            })
            .children(footer)
            .children(match &self.head {
                Head::Editor(editor) => {
                    if editor_position == PickerEditorPosition::End {
                        let editor = editor.clone();
                        Some(self.render_editor(&editor, window, cx))
                    } else {
                        None
                    }
                }
                Head::Empty(empty_head) => Some(div().child(empty_head.clone())),
            });

        let Some(aside) = aside else {
            return menu;
        };

        let render_aside = |aside: DocumentationAside, cx: &mut Context<Self>| {
            WithRemSize::new(ui_font_size)
                .occlude()
                .popup_surface(cx)
                .w_full()
                .p(px(12.))
                .overflow_hidden()
                .when(is_wide_window, |this| this.max_w_96())
                .when(!is_wide_window, |this| this.max_w_48())
                .child((aside.render)(cx))
        };

        if is_wide_window {
            let aside_index = self.delegate.documentation_aside_index();
            let picker_bounds = self.picker_bounds.get();
            let item_bounds =
                aside_index.and_then(|ix| self.item_bounds.borrow().get(&ix).copied());

            let item_position = match (picker_bounds, item_bounds) {
                (Some(picker_bounds), Some(item_bounds)) => {
                    let relative_top = item_bounds.origin.y - picker_bounds.origin.y;
                    let height = item_bounds.size.height;
                    Some((relative_top, height))
                }
                _ => None,
            };

            div()
                .relative()
                .child(menu)
                // Only render the aside once we have bounds to avoid flicker
                .when_some(item_position, |this, (top, height)| {
                    this.child(
                        h_flex()
                            .absolute()
                            .when(aside.side == DocumentationSide::Left, |el| {
                                el.right_full().mr(px(4.))
                            })
                            .when(aside.side == DocumentationSide::Right, |el| {
                                el.left_full().ml(px(4.))
                            })
                            .top(top)
                            .h(height)
                            .child(render_aside(aside, cx)),
                    )
                })
        } else {
            v_flex()
                .w_full()
                .gap(px(4.))
                .justify_end()
                .child(render_aside(aside, cx))
                .child(menu)
        }
    }

    fn render_panel_with_preview(
        &self,
        preview: &Preview,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let preview_container = div()
            .debug_selector(|| "picker_panel_preview".into())
            .flex_none()
            .overflow_hidden();
        match preview.layout {
            Layout::Right => h_flex()
                .size_full()
                .child(
                    div()
                        .debug_selector(|| "picker_panel_results".into())
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .overflow_hidden()
                        .child(self.render_results(window, cx, true, false)),
                )
                .child(
                    preview_container
                        .w(relative(PANEL_PREVIEW_WIDTH_FRACTION))
                        .h_full()
                        .border_l_1()
                        .border_color(ui::separator_color(cx))
                        .child(preview.render(px(0.), cx)),
                )
                .into_any_element(),
            Layout::Below | Layout::Hidden => v_flex()
                .size_full()
                .child(
                    div()
                        .debug_selector(|| "picker_panel_results".into())
                        .flex_1()
                        .min_h_0()
                        .overflow_hidden()
                        .child(self.render_results(window, cx, false, true)),
                )
                .child(
                    preview_container
                        .h(relative(PANEL_PREVIEW_HEIGHT_FRACTION))
                        .w_full()
                        .border_t_1()
                        .border_color(ui::separator_color(cx))
                        .child(preview.render(px(0.), cx)),
                )
                .children(self.render_footer(window, cx))
                .into_any_element(),
        }
    }

    fn render_with_preview_below(
        &self,
        preview: &Preview,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let border = self.surface_border();
        let radius = if self.shell_style {
            GLASS_RADIUS_MEDIUM
        } else {
            GLASS_RADIUS_SMALL
        };
        let shape = self.shape_for_rendered_layout(Some(preview::Layout::Below));
        let width = shape.width(Some(preview::Layout::Below), &self.size_bounds, window);
        let total_height = self.capped_total_height(
            shape.height(Some(preview::Layout::Below), &self.size_bounds, window),
            window,
        );
        v_flex()
            .w(width)
            .h(total_height)
            .child(
                v_flex()
                    .relative()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .overflow_hidden()
                            .child(self.render_results(window, cx, false, true)),
                    )
                    .child(
                        div()
                            .debug_selector(|| "picker_preview".into())
                            .w_full()
                            .h(shape.preview_height(
                                preview::Layout::Below,
                                &self.size_bounds,
                                window,
                            ))
                            .max_h(total_height - self.chrome_outside_results(window))
                            .flex_none()
                            .px(PICKER_LIST_PADDING - border)
                            .pb(PICKER_LIST_PADDING)
                            .overflow_hidden()
                            .child(preview.render(radius, cx)),
                    )
                    .when(self.is_resizable(), |this| {
                        this.child(self.render_resize(
                            window_controls::Middle(preview::Layout::Below),
                            window,
                            cx,
                        ))
                    }),
            )
            .children(self.render_footer(window, cx))
    }

    pub(crate) fn render_with_preview_right(
        &self,
        preview: &Preview,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let border = self.surface_border();
        let radius = if self.shell_style {
            GLASS_RADIUS_MEDIUM
        } else {
            GLASS_RADIUS_SMALL
        };
        let total_height = self.capped_total_height(
            self.shape
                .height(Some(Layout::Right), &self.size_bounds, window),
            window,
        );
        v_flex()
            .relative()
            .child(
                h_flex()
                    .h(total_height)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_hidden()
                            .child(self.render_results(window, cx, true, false)),
                    )
                    .child(
                        div()
                            .debug_selector(|| "picker_preview".into())
                            .w(self
                                .shape
                                .preview_width(Layout::Right, &self.size_bounds, window))
                            .h(total_height)
                            .pl(PICKER_LIST_PADDING)
                            .pr(PICKER_LIST_PADDING - border)
                            .pt(PICKER_LIST_PADDING - border)
                            .pb(PICKER_LIST_PADDING - border)
                            .overflow_hidden()
                            .child(preview.render(radius, cx)),
                    ),
            )
            .when(self.is_resizable(), |this| {
                this.child(self.render_resize(Middle(Layout::Right), window, cx))
            })
    }

    fn finish_any_completed_resize(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Picker<D>>,
    ) {
        let rendered_layout = self.preview_layout_rendered(window);
        let configured_layout = self.preview_layout();
        let forced_below = self.is_forced_below(rendered_layout);
        let active_shape = if forced_below {
            self.forced_below_shape
        } else {
            self.shape
        };
        if let Shape::Resizing(pos) = active_shape
            && !cx.has_active_drag()
        {
            let centered = Shape::centered_and_relative(pos, rendered_layout, window);
            persistence::store_shape_for_this_layout(
                D::name(),
                rendered_layout,
                configured_layout,
                centered,
                window,
                cx,
            );
            let replacement = Shape::HorizontallyCentered(centered);
            if forced_below {
                self.forced_below_shape = replacement;
            } else {
                self.shape = replacement;
                if configured_layout == Some(preview::Layout::Below) {
                    self.forced_below_shape = replacement;
                }
            }
            if let Some(preview) = &mut self.preview {
                preview.adjust_to_new_size(window, cx);
            }
        }
    }
}
