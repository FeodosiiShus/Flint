use std::sync::Arc;

use editor::{Editor, EditorElement, EditorStyle};
use gpui::{AnyElement, App, Entity, Pixels, TextStyle, Window, px, relative};
use picker::ErasedEditor;
use settings::Settings as _;
use theme_settings::ThemeSettings;
use ui::{Spinner, TextSize, prelude::*};

pub(super) const FIELD_HEIGHT: Pixels = px(46.);
const FIELD_GAP: Pixels = px(12.);

/// The height of the picker's head: the search field, the tabs row and the checkbox row
/// under it, and the divider under them, as `render_editor` draws them. Each header row's
/// bottom padding sits inside its `min_h`, so a row costs its `TABS_HEIGHT` (or
/// `CHECKBOX_ROW_HEIGHT`), not both. The wide layout puts tabs and checkbox on one row;
/// the narrow one (and the side panel) stacks them, which costs one more row.
pub(crate) fn head_height(stacked: bool) -> Pixels {
    let header = if stacked {
        super::CHECKBOX_ROW_HEIGHT + super::TABS_HEIGHT
    } else {
        super::TABS_HEIGHT
    };
    FIELD_HEIGHT + header + ui::utils::DIVIDER_HEIGHT
}

pub(super) fn query_row(
    editor: &Arc<dyn ErasedEditor>,
    searching: bool,
    inset: Pixels,
    window: &mut Window,
    cx: &App,
) -> Div {
    h_flex()
        .debug_selector(|| "search_everywhere_field".into())
        .h(FIELD_HEIGHT)
        .flex_none()
        .px(inset)
        .gap(FIELD_GAP)
        .overflow_hidden()
        .child(
            Icon::new(IconName::MagnifyingGlass)
                .size(IconSize::Medium)
                .color(Color::Placeholder),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(query_text(editor, window, cx)),
        )
        .when(searching, |this| {
            this.child(
                div()
                    .debug_selector(|| "search_everywhere_spinner".into())
                    .flex_none()
                    .child(Spinner::new("search-everywhere-spinner")),
            )
        })
}

/// The query is set larger than a shared editor draws its text.
fn query_text(editor: &Arc<dyn ErasedEditor>, window: &mut Window, cx: &App) -> AnyElement {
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
