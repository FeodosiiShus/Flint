use std::time::Duration;

use gpui::Context;

use super::super::{EditorElement, SplitSide};
use super::gutter_hover;
use crate::{DisplayPoint, DisplayRow, Editor, GutterHoverButton, element::PositionMap};

impl EditorElement {
    pub(super) fn update_gutter_hover_button(
        editor: &mut Editor,
        gutter_hovered: bool,
        valid_point: DisplayPoint,
        exact_row: DisplayRow,
        position_map: &PositionMap,
        split_side: Option<SplitSide>,
        cx: &mut Context<Editor>,
    ) {
        let gutter_hover_button = if gutter_hovered
            && (split_side != Some(SplitSide::Left) || editor.custom_gutter_hover_button.is_some())
        {
            // A host's button decides for itself which lines it applies to
            // (its callback returns no button elsewhere); the file check
            // below is only for the editor's own breakpoint/bookmark button,
            // which is a no-op for buffers without a worktree file.
            let is_target = editor.custom_gutter_hover_button.is_some()
                || gutter_hover::is_gutter_hover_target(position_map, valid_point, exact_row);
            if is_target {
                let is_visible = editor
                    .gutter_hover_button
                    .0
                    .is_some_and(|indicator| indicator.is_active);

                if !is_visible {
                    editor.gutter_hover_button.1.get_or_insert_with(|| {
                        cx.spawn(async move |this, cx| {
                            cx.background_executor()
                                .timer(Duration::from_millis(200))
                                .await;

                            this.update(cx, |this, cx| {
                                if let Some(indicator) = this.gutter_hover_button.0.as_mut() {
                                    indicator.is_active = true;
                                    cx.notify();
                                }
                            })
                            .ok();
                        })
                    });
                }

                Some(GutterHoverButton {
                    display_row: valid_point.row(),
                    is_active: is_visible,
                })
            } else {
                editor.gutter_hover_button.1 = None;
                None
            }
        } else if editor.has_mouse_context_menu() {
            editor.gutter_hover_button.1 = None;
            editor.gutter_hover_button.0
        } else {
            editor.gutter_hover_button.1 = None;
            None
        };

        if &gutter_hover_button != &editor.gutter_hover_button.0 {
            editor.gutter_hover_button.0 = gutter_hover_button;
            cx.notify();
        }
    }
}
