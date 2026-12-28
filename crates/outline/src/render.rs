use std::ops::Range;

use gpui::{App, StyledText, TextStyle, div, relative};
use language::OutlineItem;
use picker::highlighted_match_with_paths::search_match_style;
use settings::Settings;
use theme::ActiveTheme;
use theme_settings::ThemeSettings;
use ui::prelude::*;

pub(super) fn render_item<T, M: IntoIterator<Item = Range<usize>>>(
    outline_item: &OutlineItem<T>,
    match_ranges: M,
    cx: &App,
) -> impl IntoElement + use<T, M> {
    let highlight_style = search_match_style(cx);
    let custom_highlights = match_ranges
        .into_iter()
        .map(|range| (range, highlight_style));
    let theme = cx.theme();
    let settings = ThemeSettings::get_global(cx);
    let text_style = TextStyle {
        color: theme.colors().text,
        font_family: settings.ui_font.family.clone(),
        font_features: settings.ui_font.features.clone(),
        font_fallbacks: settings.ui_font.fallbacks.clone(),
        font_size: TextSize::label_size_for(settings.ui_font_size(cx)).into(),
        font_weight: settings.ui_font.weight,
        line_height: relative(1.),
        ..Default::default()
    };
    let highlights = gpui::combine_highlights(
        custom_highlights,
        outline_item.highlight_ranges.iter().cloned(),
    );

    div().text_ui(cx).min_w_0().truncate().child(
        StyledText::new(outline_item.text.clone()).with_default_highlights(&text_style, highlights),
    )
}
