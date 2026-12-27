use fs::Fs;
use gpui::{Action, Entity};
use settings::{DiffViewStyle, Settings as _, update_settings_file};
use ui::{Toggleable as _, Tooltip, prelude::*, render_modifiers, strong_text};
use zed_actions::OpenSettingsAt;

use super::{SplittableEditor, ToggleSplitDiff};
use crate::EditorSettings;

/// Unified/split diff view toggle buttons, shared by the toolbars of every
/// diff view (project diff, branch diff, solo diff) so they can't drift apart.
#[derive(gpui::IntoElement)]
pub struct DiffStyleControls {
    splittable_editor: Entity<SplittableEditor>,
}

impl DiffStyleControls {
    pub fn new(splittable_editor: Entity<SplittableEditor>) -> Self {
        Self { splittable_editor }
    }

    fn set_diff_view_style(
        splittable_editor: &Entity<SplittableEditor>,
        diff_view_style: DiffViewStyle,
        window: &mut Window,
        cx: &mut App,
    ) {
        update_settings_file(<dyn Fs>::global(cx), cx, move |settings, _| {
            settings.editor.diff_view_style = Some(diff_view_style);
        });

        splittable_editor.update(cx, |editor, cx| {
            if editor.diff_view_style() != diff_view_style {
                editor.toggle_split(&ToggleSplitDiff, window, cx);
            }
        });
    }
}

impl RenderOnce for DiffStyleControls {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl gpui::IntoElement {
        let editor = self.splittable_editor.read(cx);
        let diff_view_style = editor.diff_view_style();
        let is_split_set = diff_view_style == DiffViewStyle::Split;
        let is_split_pending = is_split_set && !editor.is_split();
        let min_columns = EditorSettings::get_global(cx).minimum_split_diff_width as u32;

        let split_icon = if is_split_pending {
            IconName::DiffSplitAuto
        } else {
            IconName::DiffSplit
        };

        h_flex()
            .flex_none()
            .gap(px(2.))
            .child(
                IconButton::new("diff-style-unified", IconName::DiffUnified)
                    .icon_size(IconSize::Small)
                    .icon_color(Color::Muted)
                    .selected_icon_color(Color::Custom(strong_text(cx)))
                    .toggle_state(diff_view_style == DiffViewStyle::Unified)
                    .tooltip(Tooltip::text("Unified"))
                    .on_click({
                        let splittable_editor = self.splittable_editor.clone();
                        move |_, window, cx| {
                            Self::set_diff_view_style(
                                &splittable_editor,
                                DiffViewStyle::Unified,
                                window,
                                cx,
                            );
                        }
                    }),
            )
            .child(
                IconButton::new("diff-style-split", split_icon)
                    .icon_size(IconSize::Small)
                    .icon_color(Color::Muted)
                    .selected_icon_color(Color::Custom(strong_text(cx)))
                    .toggle_state(is_split_set)
                    .tooltip(Tooltip::element(move |_, cx| {
                        let message = if is_split_pending {
                            format!("Split when wider than {} columns", min_columns).into()
                        } else {
                            SharedString::new_static("Split")
                        };

                        v_flex()
                            .gap(px(2.))
                            .child(message)
                            .child(
                                h_flex()
                                    .gap(px(2.))
                                    .text_ui_sm(cx)
                                    .text_color(Color::Placeholder.color(cx))
                                    .children(render_modifiers(
                                        &gpui::Modifiers::secondary_key(),
                                        PlatformStyle::platform(),
                                        None,
                                        Some(TextSize::Small.pixels(cx).into()),
                                        false,
                                    ))
                                    .child("click to change min width"),
                            )
                            .into_any_element()
                    }))
                    .on_click({
                        let splittable_editor = self.splittable_editor.clone();
                        move |_, window, cx| {
                            if window.modifiers().secondary() {
                                window.dispatch_action(
                                    OpenSettingsAt {
                                        path: "minimum_split_diff_width".to_string(),
                                        target: None,
                                    }
                                    .boxed_clone(),
                                    cx,
                                );
                            } else {
                                Self::set_diff_view_style(
                                    &splittable_editor,
                                    DiffViewStyle::Split,
                                    window,
                                    cx,
                                );
                            }
                        }
                    }),
            )
    }
}
