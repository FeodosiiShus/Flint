use gpui::App;
use language::CursorShape;
use project::project_settings::DiagnosticSeverity;
pub use settings::{
    BreadcrumbsPlacement, CodeLens, CompletionDetailAlignment, CompletionMenuItemKind,
    CurrentLineHighlight, DelayMs, DiffViewStyle, DocumentColorsRenderMode,
    DoubleClickInMultibuffer, GoToDefinitionFallback, GoToDefinitionScrollStrategy,
    MultiCursorModifier, OpenResultsIn, ScrollBeyondLastLine, ScrollbarDiagnostics,
    SeedQuerySetting, SnippetSortOrder,
};
use settings::{RegisterSetting, RelativeLineNumbers, Settings};
use ui::scrollbars::ShowScrollbar;

/// Imports from the VSCode settings at
/// https://code.visualstudio.com/docs/reference/default-settings
#[derive(Clone, RegisterSetting)]
pub struct EditorSettings {
    pub cursor_blink: bool,
    pub cursor_shape: Option<CursorShape>,
    pub cursor_animation: CursorAnimationSettings,
    pub current_line_highlight: CurrentLineHighlight,
    pub selection_highlight: bool,
    pub rounded_selection: bool,
    pub lsp_highlight_debounce: DelayMs,
    pub hover_popover_enabled: bool,
    pub hover_popover_delay: DelayMs,
    pub hover_popover_sticky: bool,
    pub hover_popover_hiding_delay: DelayMs,
    pub toolbar: Toolbar,
    pub scrollbar: Scrollbar,
    pub gutter: Gutter,
    pub scroll_beyond_last_line: ScrollBeyondLastLine,
    pub vertical_scroll_margin: f64,
    pub autoscroll_on_clicks: bool,
    pub horizontal_scroll_margin: f32,
    pub scroll_sensitivity: f32,
    pub mouse_wheel_zoom: bool,
    pub fast_scroll_sensitivity: f32,
    pub sticky_scroll: StickyScroll,
    pub relative_line_numbers: RelativeLineNumbers,
    pub seed_search_query_from_cursor: SeedQuerySetting,
    pub use_smartcase_search: bool,
    pub multi_cursor_modifier: MultiCursorModifier,
    pub redact_private_values: bool,
    pub keep_file_history: bool,
    pub expand_excerpt_lines: u32,
    pub excerpt_context_lines: u32,
    pub middle_click_paste: bool,
    pub double_click_in_multibuffer: DoubleClickInMultibuffer,
    pub search_wrap: bool,
    pub search: SearchSettings,
    pub auto_signature_help: bool,
    pub language_detection: bool,
    pub show_signature_help_after_edits: bool,
    pub show_inspection_widget: bool,
    pub go_to_definition_fallback: GoToDefinitionFallback,
    pub go_to_definition_scroll_strategy: GoToDefinitionScrollStrategy,
    pub lsp_results_location: OpenResultsIn,
    pub snippet_sort_order: SnippetSortOrder,
    pub diagnostics_max_severity: Option<DiagnosticSeverity>,
    pub inline_code_actions: bool,
    pub drag_and_drop_selection: DragAndDropSelection,
    pub code_lens: CodeLens,
    pub lsp_document_colors: DocumentColorsRenderMode,
    pub lsp_document_links: bool,
    pub minimum_contrast_for_highlights: f32,
    pub completion_menu_scrollbar: ShowScrollbar,
    pub completion_detail_alignment: CompletionDetailAlignment,
    pub completion_menu_item_kind: CompletionMenuItemKind,
    pub diff_view_style: DiffViewStyle,
    pub minimum_split_diff_width: f32,
    pub file_diff: FileDiffSettings,
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct CursorAnimationSettings {
    pub enabled: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct FileDiffSettings {
    /// Whether newly opened file diffs show the full file instead of changes only.
    ///
    /// Default: true
    pub show_full_file: bool,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct StickyScroll {
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toolbar {
    pub breadcrumbs: bool,
    pub quick_actions: bool,
    pub selections_menu: bool,
    pub code_actions: bool,
    pub breadcrumbs_placement: BreadcrumbsPlacement,
    pub breadcrumbs_file_path: bool,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Scrollbar {
    pub show: ShowScrollbar,
    pub git_diff: bool,
    pub selected_text: bool,
    pub selected_symbol: bool,
    pub search_results: bool,
    pub diagnostics: ScrollbarDiagnostics,
    pub cursors: bool,
    pub axes: ScrollbarAxes,
    pub rounded_thumb: bool,
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Gutter {
    pub min_line_number_digits: usize,
    pub line_numbers: bool,
    pub breakpoints: bool,
    pub bookmarks: bool,
    pub folds: bool,
    pub git_gutter_width: settings::GitGutterWidth,
}

/// Forcefully enable or disable the scrollbar for each axis
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ScrollbarAxes {
    /// When false, forcefully disables the horizontal scrollbar. Otherwise, obey other settings.
    ///
    /// Default: true
    pub horizontal: bool,

    /// When false, forcefully disables the vertical scrollbar. Otherwise, obey other settings.
    ///
    /// Default: true
    pub vertical: bool,
}

/// Whether to allow drag and drop text selection in buffer.
#[derive(Copy, Clone, Default, Debug, PartialEq, Eq)]
pub struct DragAndDropSelection {
    /// When true, enables drag and drop text selection in buffer.
    ///
    /// Default: true
    pub enabled: bool,

    /// The delay in milliseconds that must elapse before drag and drop is allowed. Otherwise, a new text selection is created.
    ///
    /// Default: 300
    pub delay: DelayMs,
}

/// Default options for buffer and project search items.
#[derive(Copy, Clone, Default, Debug, PartialEq, Eq)]
pub struct SearchSettings {
    /// Whether to only match on whole words.
    pub whole_word: bool,
    /// Whether to match case sensitively.
    pub case_sensitive: bool,
    /// Whether to include gitignored files in search results.
    pub include_ignored: bool,
    /// Whether to interpret the search query as a regular expression.
    pub regex: bool,
    /// Whether to center the cursor on each search match when navigating.
    pub center_on_match: bool,
    /// Start searching as you type in project search, without pressing Enter.
    pub search_on_type: bool,
}

impl Settings for EditorSettings {
    fn from_settings(content: &settings::SettingsContent) -> Self {
        let editor = content.editor.clone();
        let cursor_animation = editor.cursor_animation.expect("set in default.json");
        let gutter = editor.gutter.expect("set in default.json");
        let toolbar = editor.toolbar.expect("set in default.json");
        let search = editor.search.expect("set in default.json");
        let drag_and_drop_selection = editor.drag_and_drop_selection.expect("set in default.json");
        let sticky_scroll = editor.sticky_scroll.expect("set in default.json");
        let git = content.git.as_ref().expect("set in default.json");
        let file_diff = git.file_diff.expect("set in default.json");
        Self {
            cursor_blink: editor.cursor_blink.expect("set in default.json"),
            cursor_shape: editor.cursor_shape.map(Into::into),
            cursor_animation: CursorAnimationSettings {
                enabled: cursor_animation.enabled.expect("set in default.json"),
            },
            current_line_highlight: editor.current_line_highlight.expect("set in default.json"),
            selection_highlight: editor.selection_highlight.expect("set in default.json"),
            rounded_selection: editor.rounded_selection.expect("set in default.json"),
            lsp_highlight_debounce: editor.lsp_highlight_debounce.expect("set in default.json"),
            hover_popover_enabled: editor.hover_popover_enabled.expect("set in default.json"),
            hover_popover_delay: editor.hover_popover_delay.expect("set in default.json"),
            hover_popover_sticky: editor.hover_popover_sticky.expect("set in default.json"),
            hover_popover_hiding_delay: editor
                .hover_popover_hiding_delay
                .expect("set in default.json"),
            toolbar: Toolbar {
                breadcrumbs: toolbar.breadcrumbs.expect("set in default.json"),
                quick_actions: toolbar.quick_actions.expect("set in default.json"),
                selections_menu: toolbar.selections_menu.expect("set in default.json"),
                code_actions: toolbar.code_actions.expect("set in default.json"),
                breadcrumbs_placement: toolbar.breadcrumbs_placement.unwrap_or_default(),
                breadcrumbs_file_path: toolbar.breadcrumbs_file_path.unwrap_or(false),
            },
            scrollbar: scrollbar_from_settings(
                editor.scrollbar.expect("set in default.json"),
                git.enabled
                    .expect("set in default.json")
                    .is_git_diff_enabled(),
            ),
            gutter: Gutter {
                min_line_number_digits: gutter.min_line_number_digits.expect("set in default.json"),
                line_numbers: gutter.line_numbers.expect("set in default.json"),
                bookmarks: gutter.bookmarks.expect("set in default.json"),
                breakpoints: gutter.breakpoints.expect("set in default.json"),
                folds: gutter.folds.expect("set in default.json"),
                git_gutter_width: gutter.git_gutter_width.expect("set in default.json"),
            },
            scroll_beyond_last_line: editor.scroll_beyond_last_line.expect("set in default.json"),
            vertical_scroll_margin: editor.vertical_scroll_margin.expect("set in default.json")
                as f64,
            autoscroll_on_clicks: editor.autoscroll_on_clicks.expect("set in default.json"),
            horizontal_scroll_margin: editor
                .horizontal_scroll_margin
                .expect("set in default.json"),
            scroll_sensitivity: editor.scroll_sensitivity.expect("set in default.json"),
            mouse_wheel_zoom: editor.mouse_wheel_zoom.expect("set in default.json"),
            fast_scroll_sensitivity: editor.fast_scroll_sensitivity.expect("set in default.json"),
            sticky_scroll: StickyScroll {
                enabled: sticky_scroll.enabled.expect("set in default.json"),
            },
            relative_line_numbers: editor.relative_line_numbers.expect("set in default.json"),
            seed_search_query_from_cursor: editor
                .seed_search_query_from_cursor
                .expect("set in default.json"),
            use_smartcase_search: editor.use_smartcase_search.expect("set in default.json"),
            multi_cursor_modifier: editor.multi_cursor_modifier.expect("set in default.json"),
            redact_private_values: editor.redact_private_values.expect("set in default.json"),
            keep_file_history: content.keep_file_history.expect("set in default.json"),
            expand_excerpt_lines: editor.expand_excerpt_lines.expect("set in default.json"),
            excerpt_context_lines: editor.excerpt_context_lines.expect("set in default.json"),
            middle_click_paste: editor.middle_click_paste.expect("set in default.json"),
            double_click_in_multibuffer: editor
                .double_click_in_multibuffer
                .expect("set in default.json"),
            search_wrap: editor.search_wrap.expect("set in default.json"),
            search: SearchSettings {
                whole_word: search.whole_word.expect("set in default.json"),
                case_sensitive: search.case_sensitive.expect("set in default.json"),
                include_ignored: search.include_ignored.expect("set in default.json"),
                regex: search.regex.expect("set in default.json"),
                center_on_match: search.center_on_match.expect("set in default.json"),
                search_on_type: search.search_on_type.expect("set in default.json"),
            },
            auto_signature_help: editor.auto_signature_help.expect("set in default.json"),
            language_detection: editor.language_detection.expect("set in default.json"),
            show_signature_help_after_edits: editor
                .show_signature_help_after_edits
                .expect("set in default.json"),
            show_inspection_widget: editor.show_inspection_widget.unwrap_or(true),
            go_to_definition_fallback: editor
                .go_to_definition_fallback
                .expect("set in default.json"),
            go_to_definition_scroll_strategy: editor
                .go_to_definition_scroll_strategy
                .expect("set in default.json"),
            lsp_results_location: editor.lsp_results_location.expect("set in default.json"),
            snippet_sort_order: editor.snippet_sort_order.expect("set in default.json"),
            diagnostics_max_severity: editor.diagnostics_max_severity.map(Into::into),
            inline_code_actions: editor.inline_code_actions.expect("set in default.json"),
            drag_and_drop_selection: DragAndDropSelection {
                enabled: drag_and_drop_selection
                    .enabled
                    .expect("set in default.json"),
                delay: drag_and_drop_selection.delay.expect("set in default.json"),
            },
            code_lens: editor.code_lens.expect("set in default.json"),
            lsp_document_colors: editor.lsp_document_colors.expect("set in default.json"),
            lsp_document_links: editor.lsp_document_links.expect("set in default.json"),
            minimum_contrast_for_highlights: editor
                .minimum_contrast_for_highlights
                .expect("set in default.json")
                .0,
            completion_menu_scrollbar: editor
                .completion_menu_scrollbar
                .map(ui_scrollbar_settings_from_raw)
                .expect("set in default.json"),
            completion_detail_alignment: editor
                .completion_detail_alignment
                .expect("set in default.json"),
            completion_menu_item_kind: editor
                .completion_menu_item_kind
                .expect("set in default.json"),
            diff_view_style: editor.diff_view_style.expect("set in default.json"),
            minimum_split_diff_width: editor
                .minimum_split_diff_width
                .expect("set in default.json"),
            file_diff: FileDiffSettings {
                show_full_file: file_diff.show_full_file.expect("set in default.json"),
            },
        }
    }
}

fn scrollbar_from_settings(
    scrollbar: settings::ScrollbarContent,
    git_diff_enabled: bool,
) -> Scrollbar {
    let axes = scrollbar.axes.expect("set in default.json");
    Scrollbar {
        show: scrollbar
            .show
            .map(ui_scrollbar_settings_from_raw)
            .expect("set in default.json"),
        git_diff: scrollbar.git_diff.expect("set in default.json") && git_diff_enabled,
        selected_text: scrollbar.selected_text.expect("set in default.json"),
        selected_symbol: scrollbar.selected_symbol.expect("set in default.json"),
        search_results: scrollbar.search_results.expect("set in default.json"),
        diagnostics: scrollbar.diagnostics.expect("set in default.json"),
        cursors: scrollbar.cursors.expect("set in default.json"),
        axes: ScrollbarAxes {
            horizontal: axes.horizontal.expect("set in default.json"),
            vertical: axes.vertical.expect("set in default.json"),
        },
        rounded_thumb: scrollbar.rounded_thumb.unwrap_or(true),
    }
}

#[derive(Default)]
pub struct EditorSettingsScrollbarProxy;

impl ui::scrollbars::ScrollbarVisibility for EditorSettingsScrollbarProxy {
    fn visibility(&self, cx: &App) -> ShowScrollbar {
        EditorSettings::get_global(cx).scrollbar.show
    }
}

pub fn ui_scrollbar_settings_from_raw(
    value: settings::ShowScrollbar,
) -> ui::scrollbars::ShowScrollbar {
    match value {
        settings::ShowScrollbar::Auto => ShowScrollbar::Auto,
        settings::ShowScrollbar::System => ShowScrollbar::System,
        settings::ShowScrollbar::Always => ShowScrollbar::Always,
        settings::ShowScrollbar::Never => ShowScrollbar::Never,
    }
}
