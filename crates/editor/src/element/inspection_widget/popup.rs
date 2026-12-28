use gpui::{Context, Render, WeakEntity, Window};
use ui::{ButtonLike, ListItem, ListItemSpacing, Popover, prelude::*};
use util::ResultExt as _;

use super::{InspectionPopupText, highlight_link_text, inspection_popup_text};
use crate::{Editor, HighlightLevel};

const POPUP_CONTENT_WIDTH: Pixels = px(296.);

pub(super) struct InspectionPopup {
    editor: WeakEntity<Editor>,
    levels_expanded: bool,
    dismissed: bool,
    status_hovered: bool,
    popup_hovered: bool,
}

impl InspectionPopup {
    pub(super) fn new(editor: WeakEntity<Editor>) -> Self {
        Self {
            editor,
            levels_expanded: false,
            dismissed: false,
            status_hovered: false,
            popup_hovered: false,
        }
    }

    pub(super) fn visible(&self) -> bool {
        !self.dismissed && (self.status_hovered || self.popup_hovered)
    }

    fn reopen(&mut self) {
        self.levels_expanded = false;
        self.dismissed = false;
    }

    pub(super) fn set_status_hovered(&mut self, hovered: bool, cx: &mut Context<Self>) {
        let was_visible = self.visible();
        self.status_hovered = hovered;
        if hovered && !was_visible {
            self.reopen();
        }
        cx.notify();
    }

    pub(super) fn set_popup_hovered(&mut self, hovered: bool, cx: &mut Context<Self>) {
        if self.popup_hovered != hovered {
            self.popup_hovered = hovered;
            cx.notify();
        }
    }

    pub(super) fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.dismissed = true;
        cx.notify();
    }

    fn toggle_levels(&mut self, cx: &mut Context<Self>) {
        self.levels_expanded = !self.levels_expanded;
        cx.notify();
    }

    fn apply_level(&mut self, level: HighlightLevel, window: &mut Window, cx: &mut Context<Self>) {
        self.levels_expanded = false;
        self.editor
            .update(cx, |editor, cx| {
                editor.set_highlight_level(level, window, cx)
            })
            .log_err();
        cx.notify();
    }

    fn render_level_choices(
        &self,
        current_level: HighlightLevel,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        v_flex().children(
            HighlightLevel::ALL
                .into_iter()
                .enumerate()
                .map(|(index, level)| {
                    ListItem::new(("inspection-popup-level", index))
                        .spacing(ListItemSpacing::Sparse)
                        .rounded()
                        .horizontal_padding(px(8.), px(8.))
                        .start_slot(h_flex().w(px(16.)).flex_none().when(
                            level == current_level,
                            |this| {
                                this.child(
                                    Icon::new(IconName::Check)
                                        .size(IconSize::Small)
                                        .color(Color::Accent),
                                )
                            },
                        ))
                        .child(
                            v_flex().child(Label::new(level.name())).child(
                                Label::new(level.description())
                                    .size(LabelSize::Small)
                                    .color(Color::Muted),
                            ),
                        )
                        .on_click(cx.listener(move |popup, _, window, cx| {
                            popup.apply_level(level, window, cx);
                        }))
                }),
        )
    }
}

impl Render for InspectionPopup {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.visible() {
            return div().into_any_element();
        }
        let Some(editor) = self.editor.upgrade() else {
            return div().into_any_element();
        };
        let (level, counts) = {
            let editor = editor.read(cx);
            (editor.highlight_level(), editor.diagnostic_counts(cx))
        };
        let InspectionPopupText { title, details } = inspection_popup_text(level, counts);
        let has_title = title.is_some();
        let summary = v_flex()
            .when_some(title, |this, title| this.child(Label::new(title)))
            .when_some(details, |this, details| {
                this.child(if has_title {
                    Label::new(details)
                        .size(LabelSize::Small)
                        .color(Color::Placeholder)
                } else {
                    Label::new(details)
                })
            });

        Popover::new()
            .child(
                v_flex()
                    .font_ui(cx)
                    .min_w(POPUP_CONTENT_WIDTH)
                    .gap(px(8.))
                    .child(summary)
                    .child(
                        ButtonLike::new("inspection-popup-highlight-level")
                            .style(ButtonStyle::Transparent)
                            .hug_content()
                            .height(px(20.).into())
                            .aria_label(highlight_link_text(level))
                            .child(
                                h_flex()
                                    .gap(px(4.))
                                    .child(
                                        Label::new(highlight_link_text(level))
                                            .color(Color::Custom(ui::link_color(cx))),
                                    )
                                    .child(
                                        Icon::new(IconName::ChevronDown)
                                            .size(IconSize::XSmall)
                                            .color(Color::Custom(ui::link_color(cx))),
                                    ),
                            )
                            .on_click(cx.listener(|popup, _, _, cx| popup.toggle_levels(cx))),
                    )
                    .when(self.levels_expanded, |this| {
                        this.child(self.render_level_choices(level, cx))
                    }),
            )
            .into_any_element()
    }
}
