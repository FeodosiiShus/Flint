use std::sync::Arc;

use editor::{Editor, EditorElement, EditorStyle};
use gpui::{AnyElement, App, Entity, TextStyle, Window, relative};
use picker::ErasedEditor;
use settings::Settings as _;
use theme_settings::ThemeSettings;
use ui::{TextSize, prelude::*};

/// The query is set larger than a shared editor draws its text.
pub(super) fn query_text(
    editor: &Arc<dyn ErasedEditor>,
    window: &mut Window,
    cx: &App,
) -> AnyElement {
    let Some(query) = editor.as_any().downcast_ref::<Entity<Editor>>() else {
        return editor.render(window, cx);
    };
    let settings = ThemeSettings::get_global(cx);
    let colors = cx.theme().colors();
    let text = TextStyle {
        color: colors.text,
        font_family: settings.ui_font.family.clone(),
        font_features: settings.ui_font.features.clone(),
        font_fallbacks: settings.ui_font.fallbacks.clone(),
        font_weight: settings.ui_font.weight,
        font_size: TextSize::Ui.pixels(cx).into(),
        line_height: relative(1.2),
        ..Default::default()
    };
    EditorElement::new(
        query,
        EditorStyle {
            background: colors.ghost_element_background,
            local_player: cx.theme().players().local(),
            syntax: cx.theme().syntax().clone(),
            text,
            ..Default::default()
        },
    )
    .into_any_element()
}
