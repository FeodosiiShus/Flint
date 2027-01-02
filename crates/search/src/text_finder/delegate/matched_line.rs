use std::{cell::RefCell, ops::Range, rc::Rc};

use gpui::{
    App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId, HighlightStyle,
    InspectorElementId, IntoElement, LayoutId, Pixels, SharedString, Size, Style, StyledText,
    TextAlign, TextOverflow, TextRun, TextStyle, TruncateFrom, Window, WrappedLine, px, relative,
};
use language::LanguageAwareStyling;
use settings::Settings as _;
use theme_settings::ThemeSettings;
use ui::ActiveTheme as _;
use util::ResultExt as _;

use super::{line_cut, matched_line_window};
use crate::text_finder::SearchMatch;

struct MatchedLineContent {
    line_text: String,
    match_start: usize,
    match_end: usize,
    font_size: Pixels,
    text_style: TextStyle,
    highlights: Vec<(Range<usize>, HighlightStyle)>,
}

fn prepare(search_match: &SearchMatch, cx: &App) -> MatchedLineContent {
    let settings = ThemeSettings::get_global(cx);
    let font_size = settings.buffer_font_size(cx);
    let text_style = TextStyle {
        color: cx.theme().colors().text,
        font_family: settings.buffer_font.family.clone(),
        font_features: settings.buffer_font.features.clone(),
        font_fallbacks: settings.buffer_font.fallbacks.clone(),
        font_size: font_size.into(),
        font_weight: settings.buffer_font.weight,
        line_height: relative(1.),
        ..Default::default()
    };
    let search_match_style = HighlightStyle {
        background_color: Some(cx.theme().colors().search_match_background),
        font_weight: Some(gpui::FontWeight::BOLD),
        ..Default::default()
    };

    let snapshot = search_match.buffer.read(cx).snapshot();
    let (match_range, match_point) = search_match.resolved_position(&snapshot);
    let line_start_abs = match_range
        .start
        .saturating_sub(match_point.column as usize);
    let window = matched_line_window(&snapshot, &match_range, match_point.column);
    let window_text: String = snapshot.text_for_range(window.clone()).collect();
    let (line_text, trim_offset) = if window.start == line_start_abs {
        let trimmed = window_text.trim_start();
        (trimmed.to_string(), window_text.len() - trimmed.len())
    } else {
        (window_text, 0)
    };
    let visible_start_abs = window.start + trim_offset;
    let visible_end_abs = window.end;

    let syntax_theme = cx.theme().syntax();
    let mut syntax_highlights: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    let mut current_offset = 0;
    for chunk in snapshot.chunks(
        visible_start_abs..visible_end_abs,
        LanguageAwareStyling {
            tree_sitter: true,
            diagnostics: false,
        },
    ) {
        let chunk_len = chunk.text.len();
        if let Some(style) = chunk
            .syntax_highlight_id
            .and_then(|id| syntax_theme.get(id).copied())
        {
            syntax_highlights.push((current_offset..current_offset + chunk_len, style));
        }
        current_offset += chunk_len;
    }

    let match_start = match_range.start.clamp(visible_start_abs, visible_end_abs);
    let match_end = match_range.end.clamp(visible_start_abs, visible_end_abs);
    let match_highlight = (
        match_start - visible_start_abs..match_end - visible_start_abs,
        search_match_style,
    );
    let highlights = gpui::combine_highlights(syntax_highlights, [match_highlight]).collect();

    MatchedLineContent {
        line_text,
        match_start: match_start - visible_start_abs,
        match_end: match_end - visible_start_abs,
        font_size,
        text_style,
        highlights,
    }
}

pub(super) fn styled_line(search_match: &SearchMatch, cx: &App) -> StyledText {
    let MatchedLineContent {
        line_text,
        text_style,
        highlights,
        ..
    } = prepare(search_match, cx);
    StyledText::new(line_text).with_default_highlights(&text_style, highlights)
}

struct ShapedMatchedLine {
    lines: Vec<WrappedLine>,
    accessibility_text: String,
    line_height: Pixels,
}

pub(super) struct MatchedLine {
    content: Rc<MatchedLineContent>,
    shaped: Rc<RefCell<Option<ShapedMatchedLine>>>,
}

impl MatchedLine {
    pub(super) fn new(search_match: &SearchMatch, cx: &App) -> Self {
        Self {
            content: Rc::new(prepare(search_match, cx)),
            shaped: Rc::new(RefCell::new(None)),
        }
    }
}

impl IntoElement for MatchedLine {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for MatchedLine {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        _cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let content = self.content.clone();
        let shaped = self.shaped.clone();
        let parent_text_style = window.text_style();
        let parent_font_size = parent_text_style.font_size.to_pixels(window.rem_size());
        let line_height = window.pixel_snap(
            parent_text_style
                .line_height
                .to_pixels(parent_font_size.into(), window.rem_size()),
        );
        let truncation = match &parent_text_style.text_overflow {
            Some(TextOverflow::Truncate(affix)) => Some((affix.clone(), TruncateFrom::End)),
            Some(TextOverflow::TruncateStart(affix)) => Some((affix.clone(), TruncateFrom::Start)),
            Some(TextOverflow::TruncateMiddle(affix)) => {
                Some((affix.clone(), TruncateFrom::Middle))
            }
            None => None,
        };
        let layout_id = window.request_measured_layout(
            Style::default(),
            move |known_dimensions, available_space, window, cx| {
                let available_width = known_dimensions.width.or(match available_space.width {
                    AvailableSpace::Definite(width) => Some(width),
                    AvailableSpace::MinContent | AvailableSpace::MaxContent => None,
                });
                let shaped_line = shape(
                    &content,
                    available_width,
                    &truncation,
                    line_height,
                    window,
                    cx,
                );
                let mut width = px(0.);
                let mut height = shaped_line.line_height;
                for line in &shaped_line.lines {
                    let line_size = line.size(shaped_line.line_height);
                    width = width.max(line_size.width);
                    height = height.max(line_size.height);
                }
                *shaped.borrow_mut() = Some(shaped_line);
                Size {
                    width: width.ceil(),
                    height,
                }
            },
        );
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
        if let Some(shaped) = self.shaped.borrow().as_ref() {
            window.add_accessible_text(&shaped.accessibility_text, bounds);
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let shaped = self.shaped.borrow();
        let Some(shaped) = shaped.as_ref() else {
            return;
        };
        for line in &shaped.lines {
            line.paint_background(
                bounds.origin,
                shaped.line_height,
                TextAlign::Left,
                Some(bounds),
                window,
                cx,
            )
            .log_err();
            line.paint(
                bounds.origin,
                shaped.line_height,
                TextAlign::Left,
                Some(bounds),
                window,
                cx,
            )
            .log_err();
        }
    }
}

fn shape(
    content: &MatchedLineContent,
    available_width: Option<Pixels>,
    truncation: &Option<(SharedString, TruncateFrom)>,
    line_height: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> ShapedMatchedLine {
    let cut = available_width.map_or(0, |width| {
        line_cut::cut_before_match(
            &content.line_text,
            content.match_start,
            content.match_end,
            width,
            &content.text_style,
            content.font_size,
            window.text_system(),
        )
    });
    let (accessibility_text, highlights, text) = cut_line(content, cut);
    let mut runs = runs_for(&text, &content.text_style, highlights);
    let mut shaped_text = SharedString::from(text);

    if let Some(width) = available_width
        && let Some((affix, from)) = truncation
    {
        let mut wrapper = cx
            .text_system()
            .line_wrapper(content.text_style.font(), content.font_size);
        let affix: &str = affix.as_ref();
        let (truncated_text, truncated_runs) =
            wrapper.truncate_line(shaped_text, width, affix, &runs, *from);
        let truncated_runs = truncated_runs.into_owned();
        shaped_text = truncated_text;
        runs = truncated_runs;
    }

    let lines: Vec<WrappedLine> = window
        .text_system()
        .shape_text(shaped_text, content.font_size, &runs, None, None)
        .map(|lines| lines.into_iter().collect())
        .unwrap_or_default();
    ShapedMatchedLine {
        lines,
        accessibility_text,
        line_height,
    }
}

fn cut_line(
    content: &MatchedLineContent,
    cut: usize,
) -> (String, Vec<(Range<usize>, HighlightStyle)>, String) {
    if cut == 0 {
        return (
            content.line_text.clone(),
            content.highlights.clone(),
            content.line_text.clone(),
        );
    }
    let ellipsis = "…";
    let highlights = content
        .highlights
        .iter()
        .filter_map(|(range, style)| {
            (range.end > cut).then(|| {
                let start = range.start.saturating_sub(cut) + ellipsis.len();
                (start..range.end - cut + ellipsis.len(), *style)
            })
        })
        .collect();
    let text = format!(
        "{ellipsis}{}",
        content.line_text.get(cut..).unwrap_or(&content.line_text)
    );
    (text.clone(), highlights, text)
}

fn runs_for(
    text: &str,
    text_style: &TextStyle,
    highlights: impl IntoIterator<Item = (Range<usize>, HighlightStyle)>,
) -> Vec<TextRun> {
    let mut runs = Vec::new();
    let mut ix = 0;
    for (range, highlight) in highlights {
        if ix < range.start {
            runs.push(text_style.to_run(range.start - ix));
        }
        runs.push(text_style.clone().highlight(highlight).to_run(range.len()));
        ix = range.end;
    }
    if ix < text.len() {
        runs.push(text_style.to_run(text.len() - ix));
    }
    runs
}

#[cfg(test)]
mod tests {
    use gpui::{AppContext as _, TestAppContext};

    use super::super::tests::init_test;
    use super::prepare;
    use crate::text_finder::SearchMatch;

    #[gpui::test]
    async fn prepare_keeps_unicode_text_after_trimming(cx: &mut TestAppContext) {
        init_test(cx);
        let buffer = cx.new(|cx| language::Buffer::local("   привет 🙂\n", cx));
        let path = project::ProjectPath {
            worktree_id: project::WorktreeId::from_usize(1),
            path: std::sync::Arc::from(util::rel_path::RelPath::from_unix_str("file.rs").unwrap()),
        };
        let start = "   привет ".len();
        let end = start + "🙂".len();
        let (anchor_range, range) = buffer.read_with(cx, |buffer, _| {
            (
                buffer.anchor_before(start)..buffer.anchor_after(end),
                start..end,
            )
        });
        let search_match = SearchMatch {
            path,
            buffer,
            anchor_range,
            range,
            match_start_byte_column: start as u32,
            line_number: 1,
        };

        let content = cx.update(|cx| prepare(&search_match, cx));
        assert_eq!(content.line_text, "привет 🙂");
        assert_eq!(content.match_start, "привет ".len());
        assert_eq!(content.match_end, "привет 🙂".len());
    }
}
