use crate::*;
use serde_json::json;

macro_rules! enum_variant_serde_case {
    ($name:ident, $ty:ty, $variant:expr, $json:expr) => {
        #[test]
        fn $name() {
            let value: $ty = $variant;
            let serialized = serde_json::to_string(&value).expect("serializes");
            assert_eq!(serialized, $json);
            let parsed: $ty = serde_json::from_str(&serialized).expect("deserializes");
            assert_eq!(parsed, value);
        }
    };
}

macro_rules! enum_roundtrip_case {
    ($name:ident, $ty:ty, $variant:expr) => {
        #[test]
        fn $name() {
            let value: $ty = $variant;
            let serialized = serde_json::to_string(&value).expect("serializes");
            let parsed: $ty = serde_json::from_str(&serialized).expect("deserializes");
            assert_eq!(parsed, value);
        }
    };
}

macro_rules! enum_default_case {
    ($name:ident, $ty:ty, $expected:expr) => {
        #[test]
        fn $name() {
            let value: $ty = Default::default();
            assert_eq!(value, $expected);
            let serialized = serde_json::to_string(&value).expect("serializes");
            let parsed: $ty = serde_json::from_str(&serialized).expect("deserializes");
            assert_eq!(parsed, $expected);
        }
    };
}

macro_rules! enum_alias_case {
    ($name:ident, $ty:ty, $json:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let parsed: $ty = serde_json::from_str($json).expect("deserializes");
            assert_eq!(parsed, $expected);
        }
    };
}

macro_rules! enum_variant_names_case {
    ($name:ident, $ty:ty, $expected:expr) => {
        #[test]
        fn $name() {
            let names = <$ty as strum::VariantNames>::VARIANTS;
            assert_eq!(names, &$expected[..]);
            assert_eq!(names.len(), <$ty as strum::VariantArray>::VARIANTS.len());
        }
    };
}

enum_default_case!(
    hide_mouse_default,
    HideMouseMode,
    HideMouseMode::OnTypingAndAction
);
enum_variant_serde_case!(
    hide_mouse_never,
    HideMouseMode,
    HideMouseMode::Never,
    "\"never\""
);
enum_variant_serde_case!(
    hide_mouse_on_typing,
    HideMouseMode,
    HideMouseMode::OnTyping,
    "\"on_typing\""
);
enum_variant_serde_case!(
    hide_mouse_on_typing_and_action,
    HideMouseMode,
    HideMouseMode::OnTypingAndAction,
    "\"on_typing_and_action\""
);

enum_default_case!(
    reduce_motion_default,
    ReduceMotionMode,
    ReduceMotionMode::System
);
enum_variant_serde_case!(
    reduce_motion_system,
    ReduceMotionMode,
    ReduceMotionMode::System,
    "\"system\""
);
enum_variant_serde_case!(
    reduce_motion_on,
    ReduceMotionMode,
    ReduceMotionMode::On,
    "\"on\""
);
enum_variant_serde_case!(
    reduce_motion_off,
    ReduceMotionMode,
    ReduceMotionMode::Off,
    "\"off\""
);

enum_default_case!(
    base_keymap_content_default,
    BaseKeymapContent,
    BaseKeymapContent::Zed
);
enum_variant_serde_case!(
    base_keymap_content_zed,
    BaseKeymapContent,
    BaseKeymapContent::Zed,
    "\"Zed\""
);
enum_variant_serde_case!(
    base_keymap_content_vscode,
    BaseKeymapContent,
    BaseKeymapContent::VSCode,
    "\"VSCode\""
);
enum_variant_serde_case!(
    base_keymap_content_jetbrains,
    BaseKeymapContent,
    BaseKeymapContent::JetBrains,
    "\"JetBrains\""
);
enum_variant_serde_case!(
    base_keymap_content_sublime,
    BaseKeymapContent,
    BaseKeymapContent::SublimeText,
    "\"SublimeText\""
);
enum_variant_serde_case!(
    base_keymap_content_atom,
    BaseKeymapContent,
    BaseKeymapContent::Atom,
    "\"Atom\""
);
enum_variant_serde_case!(
    base_keymap_content_textmate,
    BaseKeymapContent,
    BaseKeymapContent::TextMate,
    "\"TextMate\""
);
enum_variant_serde_case!(
    base_keymap_content_emacs,
    BaseKeymapContent,
    BaseKeymapContent::Emacs,
    "\"Emacs\""
);
enum_variant_serde_case!(
    base_keymap_content_cursor,
    BaseKeymapContent,
    BaseKeymapContent::Cursor,
    "\"Cursor\""
);
enum_variant_serde_case!(
    base_keymap_content_none,
    BaseKeymapContent,
    BaseKeymapContent::None,
    "\"None\""
);
enum_variant_names_case!(
    base_keymap_content_variant_names,
    BaseKeymapContent,
    [
        "Zed",
        "VSCode",
        "JetBrains",
        "Sublime Text",
        "Atom",
        "TextMate",
        "Emacs",
        "Cursor",
        "None"
    ]
);

enum_variant_serde_case!(
    stepping_statement,
    SteppingGranularity,
    SteppingGranularity::Statement,
    "\"statement\""
);
enum_variant_serde_case!(
    stepping_line,
    SteppingGranularity,
    SteppingGranularity::Line,
    "\"line\""
);
enum_variant_serde_case!(
    stepping_instruction,
    SteppingGranularity,
    SteppingGranularity::Instruction,
    "\"instruction\""
);

enum_variant_serde_case!(
    dock_position_left,
    DockPosition,
    DockPosition::Left,
    "\"left\""
);
enum_variant_serde_case!(
    dock_position_bottom,
    DockPosition,
    DockPosition::Bottom,
    "\"bottom\""
);
enum_variant_serde_case!(
    dock_position_right,
    DockPosition,
    DockPosition::Right,
    "\"right\""
);

enum_variant_serde_case!(
    git_panel_sort_path,
    GitPanelSortBy,
    GitPanelSortBy::Path,
    "\"path\""
);
enum_variant_serde_case!(
    git_panel_sort_name,
    GitPanelSortBy,
    GitPanelSortBy::Name,
    "\"name\""
);

enum_variant_serde_case!(
    git_panel_group_none,
    GitPanelGroupBy,
    GitPanelGroupBy::None,
    "\"none\""
);
enum_variant_serde_case!(
    git_panel_group_status,
    GitPanelGroupBy,
    GitPanelGroupBy::Status,
    "\"status\""
);
enum_variant_serde_case!(
    git_panel_group_staging,
    GitPanelGroupBy,
    GitPanelGroupBy::Staging,
    "\"staging\""
);

enum_variant_serde_case!(
    status_style_icon,
    StatusStyle,
    StatusStyle::Icon,
    "\"icon\""
);
enum_variant_serde_case!(
    status_style_label_color,
    StatusStyle,
    StatusStyle::LabelColor,
    "\"label_color\""
);

enum_variant_serde_case!(
    include_ignored_all,
    IncludeIgnoredContent,
    IncludeIgnoredContent::All,
    "\"all\""
);
enum_variant_serde_case!(
    include_ignored_indexed,
    IncludeIgnoredContent,
    IncludeIgnoredContent::Indexed,
    "\"indexed\""
);
enum_variant_serde_case!(
    include_ignored_smart,
    IncludeIgnoredContent,
    IncludeIgnoredContent::Smart,
    "\"smart\""
);

enum_variant_serde_case!(
    modal_width_small,
    ModalWidthContent,
    ModalWidthContent::Small,
    "\"small\""
);
enum_variant_serde_case!(
    modal_width_medium,
    ModalWidthContent,
    ModalWidthContent::Medium,
    "\"medium\""
);
enum_variant_serde_case!(
    modal_width_large,
    ModalWidthContent,
    ModalWidthContent::Large,
    "\"large\""
);
enum_variant_serde_case!(
    modal_width_xlarge,
    ModalWidthContent,
    ModalWidthContent::XLarge,
    "\"xlarge\""
);
enum_variant_serde_case!(
    modal_width_full,
    ModalWidthContent,
    ModalWidthContent::Full,
    "\"full\""
);

#[test]
fn modal_width_to_pixels_small_is_base_width() {
    let px = gpui::px(200.);
    assert_eq!(ModalWidthContent::Small.to_pixels(px, gpui::px(1000.)), px);
}

#[test]
fn modal_width_to_pixels_full_is_window_width() {
    assert_eq!(
        ModalWidthContent::Full.to_pixels(gpui::px(200.), gpui::px(1000.)),
        gpui::px(1000.)
    );
}

#[test]
fn modal_width_to_pixels_medium_subtracts_1024() {
    assert_eq!(
        ModalWidthContent::Medium.to_pixels(gpui::px(200.), gpui::px(2000.)),
        gpui::px(976.)
    );
}

#[test]
fn modal_width_to_pixels_large_subtracts_768() {
    assert_eq!(
        ModalWidthContent::Large.to_pixels(gpui::px(200.), gpui::px(2000.)),
        gpui::px(1232.)
    );
}

#[test]
fn modal_width_to_pixels_xlarge_subtracts_512() {
    assert_eq!(
        ModalWidthContent::XLarge.to_pixels(gpui::px(200.), gpui::px(2000.)),
        gpui::px(1488.)
    );
}

#[test]
fn modal_width_to_pixels_clamps_to_base_width_for_narrow_window() {
    assert_eq!(
        ModalWidthContent::Medium.to_pixels(gpui::px(300.), gpui::px(800.)),
        gpui::px(300.)
    );
    assert_eq!(
        ModalWidthContent::Large.to_pixels(gpui::px(300.), gpui::px(800.)),
        gpui::px(300.)
    );
    assert_eq!(
        ModalWidthContent::XLarge.to_pixels(gpui::px(300.), gpui::px(800.)),
        gpui::px(300.)
    );
}

enum_variant_serde_case!(dock_side_left, DockSide, DockSide::Left, "\"left\"");
enum_variant_serde_case!(dock_side_right, DockSide, DockSide::Right, "\"right\"");
enum_variant_serde_case!(
    show_indent_guides_always,
    ShowIndentGuides,
    ShowIndentGuides::Always,
    "\"always\""
);
enum_variant_serde_case!(
    show_indent_guides_never,
    ShowIndentGuides,
    ShowIndentGuides::Never,
    "\"never\""
);

enum_variant_serde_case!(
    window_background_opaque,
    WindowBackgroundContent,
    WindowBackgroundContent::Opaque,
    "\"opaque\""
);
enum_variant_serde_case!(
    window_background_transparent,
    WindowBackgroundContent,
    WindowBackgroundContent::Transparent,
    "\"transparent\""
);
enum_variant_serde_case!(
    window_background_blurred,
    WindowBackgroundContent,
    WindowBackgroundContent::Blurred,
    "\"blurred\""
);
enum_variant_serde_case!(
    window_background_mica,
    WindowBackgroundContent,
    WindowBackgroundContent::MicaBackdrop,
    "\"mica_backdrop\""
);
enum_variant_serde_case!(
    window_background_mica_alt,
    WindowBackgroundContent,
    WindowBackgroundContent::MicaAltBackdrop,
    "\"mica_alt_backdrop\""
);

enum_variant_serde_case!(
    font_style_normal,
    FontStyleContent,
    FontStyleContent::Normal,
    "\"normal\""
);
enum_variant_serde_case!(
    font_style_italic,
    FontStyleContent,
    FontStyleContent::Italic,
    "\"italic\""
);
enum_variant_serde_case!(
    font_style_oblique,
    FontStyleContent,
    FontStyleContent::Oblique,
    "\"oblique\""
);

enum_variant_serde_case!(
    relative_line_numbers_disabled,
    RelativeLineNumbers,
    RelativeLineNumbers::Disabled,
    "\"disabled\""
);
enum_variant_serde_case!(
    relative_line_numbers_enabled,
    RelativeLineNumbers,
    RelativeLineNumbers::Enabled,
    "\"enabled\""
);
enum_variant_serde_case!(
    relative_line_numbers_wrapped,
    RelativeLineNumbers,
    RelativeLineNumbers::Wrapped,
    "\"wrapped\""
);

#[test]
fn relative_line_numbers_enabled_flags() {
    assert!(!RelativeLineNumbers::Disabled.enabled());
    assert!(RelativeLineNumbers::Enabled.enabled());
    assert!(RelativeLineNumbers::Wrapped.enabled());
}

#[test]
fn relative_line_numbers_wrapped_flags() {
    assert!(!RelativeLineNumbers::Disabled.wrapped());
    assert!(!RelativeLineNumbers::Enabled.wrapped());
    assert!(RelativeLineNumbers::Wrapped.wrapped());
}

enum_default_case!(
    completion_detail_alignment_default,
    CompletionDetailAlignment,
    CompletionDetailAlignment::Left
);
enum_variant_serde_case!(
    completion_detail_alignment_left,
    CompletionDetailAlignment,
    CompletionDetailAlignment::Left,
    "\"left\""
);
enum_variant_serde_case!(
    completion_detail_alignment_right,
    CompletionDetailAlignment,
    CompletionDetailAlignment::Right,
    "\"right\""
);

enum_default_case!(
    completion_menu_item_kind_default,
    CompletionMenuItemKind,
    CompletionMenuItemKind::Off
);
enum_variant_serde_case!(
    completion_menu_item_kind_off,
    CompletionMenuItemKind,
    CompletionMenuItemKind::Off,
    "\"off\""
);
enum_variant_serde_case!(
    completion_menu_item_kind_symbol,
    CompletionMenuItemKind,
    CompletionMenuItemKind::Symbol,
    "\"symbol\""
);

enum_variant_serde_case!(
    breadcrumbs_placement_top,
    BreadcrumbsPlacement,
    BreadcrumbsPlacement::Top,
    "\"top\""
);
enum_variant_serde_case!(
    breadcrumbs_placement_bottom,
    BreadcrumbsPlacement,
    BreadcrumbsPlacement::Bottom,
    "\"bottom\""
);
enum_default_case!(
    breadcrumbs_placement_default,
    BreadcrumbsPlacement,
    BreadcrumbsPlacement::Bottom
);

enum_variant_serde_case!(
    git_gutter_width_default,
    GitGutterWidth,
    GitGutterWidth::Default,
    "\"default\""
);
enum_variant_serde_case!(
    git_gutter_width_custom,
    GitGutterWidth,
    GitGutterWidth::Custom(PixelSetting(2.0)),
    "{\"custom\":2.0}"
);

enum_variant_serde_case!(code_lens_off, CodeLens, CodeLens::Off, "\"off\"");
enum_variant_serde_case!(code_lens_on, CodeLens, CodeLens::On, "\"on\"");
enum_variant_serde_case!(code_lens_menu, CodeLens, CodeLens::Menu, "\"menu\"");

#[test]
fn code_lens_off_is_disabled() {
    assert!(!CodeLens::Off.enabled());
    assert!(!CodeLens::Off.inline());
    assert!(!CodeLens::Off.show_in_menu());
}

#[test]
fn code_lens_on_is_enabled_inline() {
    assert!(CodeLens::On.enabled());
    assert!(CodeLens::On.inline());
    assert!(!CodeLens::On.show_in_menu());
}

#[test]
fn code_lens_menu_is_enabled_in_menu() {
    assert!(CodeLens::Menu.enabled());
    assert!(!CodeLens::Menu.inline());
    assert!(CodeLens::Menu.show_in_menu());
}

enum_variant_serde_case!(
    document_colors_none,
    DocumentColorsRenderMode,
    DocumentColorsRenderMode::None,
    "\"none\""
);
enum_variant_serde_case!(
    document_colors_inlay,
    DocumentColorsRenderMode,
    DocumentColorsRenderMode::Inlay,
    "\"inlay\""
);
enum_variant_serde_case!(
    document_colors_border,
    DocumentColorsRenderMode,
    DocumentColorsRenderMode::Border,
    "\"border\""
);
enum_variant_serde_case!(
    document_colors_background,
    DocumentColorsRenderMode,
    DocumentColorsRenderMode::Background,
    "\"background\""
);
enum_default_case!(
    document_colors_default,
    DocumentColorsRenderMode,
    DocumentColorsRenderMode::Inlay
);

enum_variant_serde_case!(
    current_line_highlight_none,
    CurrentLineHighlight,
    CurrentLineHighlight::None,
    "\"none\""
);
enum_variant_serde_case!(
    current_line_highlight_gutter,
    CurrentLineHighlight,
    CurrentLineHighlight::Gutter,
    "\"gutter\""
);
enum_variant_serde_case!(
    current_line_highlight_line,
    CurrentLineHighlight,
    CurrentLineHighlight::Line,
    "\"line\""
);
enum_variant_serde_case!(
    current_line_highlight_all,
    CurrentLineHighlight,
    CurrentLineHighlight::All,
    "\"all\""
);

enum_variant_serde_case!(
    seed_query_always,
    SeedQuerySetting,
    SeedQuerySetting::Always,
    "\"always\""
);
enum_variant_serde_case!(
    seed_query_selection,
    SeedQuerySetting,
    SeedQuerySetting::Selection,
    "\"selection\""
);
enum_variant_serde_case!(
    seed_query_never,
    SeedQuerySetting,
    SeedQuerySetting::Never,
    "\"never\""
);

enum_variant_serde_case!(
    double_click_select,
    DoubleClickInMultibuffer,
    DoubleClickInMultibuffer::Select,
    "\"select\""
);
enum_variant_serde_case!(
    double_click_open,
    DoubleClickInMultibuffer,
    DoubleClickInMultibuffer::Open,
    "\"open\""
);
enum_default_case!(
    double_click_default,
    DoubleClickInMultibuffer,
    DoubleClickInMultibuffer::Select
);

enum_variant_serde_case!(
    scrollbar_diagnostics_all,
    ScrollbarDiagnostics,
    ScrollbarDiagnostics::All,
    "\"all\""
);
enum_variant_serde_case!(
    scrollbar_diagnostics_information,
    ScrollbarDiagnostics,
    ScrollbarDiagnostics::Information,
    "\"information\""
);
enum_variant_serde_case!(
    scrollbar_diagnostics_warning,
    ScrollbarDiagnostics,
    ScrollbarDiagnostics::Warning,
    "\"warning\""
);
enum_variant_serde_case!(
    scrollbar_diagnostics_error,
    ScrollbarDiagnostics,
    ScrollbarDiagnostics::Error,
    "\"error\""
);
enum_variant_serde_case!(
    scrollbar_diagnostics_none,
    ScrollbarDiagnostics,
    ScrollbarDiagnostics::None,
    "\"none\""
);

enum_variant_serde_case!(
    multi_cursor_modifier_alt,
    MultiCursorModifier,
    MultiCursorModifier::Alt,
    "\"alt\""
);
enum_variant_serde_case!(
    multi_cursor_modifier_cmd_or_ctrl,
    MultiCursorModifier,
    MultiCursorModifier::CmdOrCtrl,
    "\"cmd_or_ctrl\""
);
enum_alias_case!(
    multi_cursor_modifier_alias_cmd,
    MultiCursorModifier,
    "\"cmd\"",
    MultiCursorModifier::CmdOrCtrl
);
enum_alias_case!(
    multi_cursor_modifier_alias_ctrl,
    MultiCursorModifier,
    "\"ctrl\"",
    MultiCursorModifier::CmdOrCtrl
);

enum_variant_serde_case!(
    scroll_beyond_off,
    ScrollBeyondLastLine,
    ScrollBeyondLastLine::Off,
    "\"off\""
);
enum_variant_serde_case!(
    scroll_beyond_one_page,
    ScrollBeyondLastLine,
    ScrollBeyondLastLine::OnePage,
    "\"one_page\""
);
enum_variant_serde_case!(
    scroll_beyond_margin,
    ScrollBeyondLastLine,
    ScrollBeyondLastLine::VerticalScrollMargin,
    "\"vertical_scroll_margin\""
);

enum_variant_serde_case!(cursor_shape_bar, CursorShape, CursorShape::Bar, "\"bar\"");
enum_variant_serde_case!(
    cursor_shape_block,
    CursorShape,
    CursorShape::Block,
    "\"block\""
);
enum_variant_serde_case!(
    cursor_shape_underline,
    CursorShape,
    CursorShape::Underline,
    "\"underline\""
);
enum_variant_serde_case!(
    cursor_shape_hollow,
    CursorShape,
    CursorShape::Hollow,
    "\"hollow\""
);
enum_default_case!(cursor_shape_default, CursorShape, CursorShape::Bar);

enum_variant_serde_case!(
    goto_definition_fallback_none,
    GoToDefinitionFallback,
    GoToDefinitionFallback::None,
    "\"none\""
);
enum_variant_serde_case!(
    goto_definition_fallback_references,
    GoToDefinitionFallback,
    GoToDefinitionFallback::FindAllReferences,
    "\"find_all_references\""
);
enum_default_case!(
    goto_definition_fallback_default,
    GoToDefinitionFallback,
    GoToDefinitionFallback::FindAllReferences
);

enum_variant_serde_case!(
    open_results_multibuffer,
    OpenResultsIn,
    OpenResultsIn::MultiBuffer,
    "\"multi_buffer\""
);
enum_variant_serde_case!(
    open_results_picker,
    OpenResultsIn,
    OpenResultsIn::Picker,
    "\"picker\""
);

enum_variant_serde_case!(
    goto_scroll_center,
    GoToDefinitionScrollStrategy,
    GoToDefinitionScrollStrategy::Center,
    "\"center\""
);
enum_variant_serde_case!(
    goto_scroll_minimum,
    GoToDefinitionScrollStrategy,
    GoToDefinitionScrollStrategy::Minimum,
    "\"minimum\""
);
enum_variant_serde_case!(
    goto_scroll_top,
    GoToDefinitionScrollStrategy,
    GoToDefinitionScrollStrategy::Top,
    "\"top\""
);
enum_variant_serde_case!(
    goto_scroll_preserve,
    GoToDefinitionScrollStrategy,
    GoToDefinitionScrollStrategy::Preserve,
    "\"preserve\""
);

enum_variant_serde_case!(
    snippet_sort_top,
    SnippetSortOrder,
    SnippetSortOrder::Top,
    "\"top\""
);
enum_variant_serde_case!(
    snippet_sort_inline,
    SnippetSortOrder,
    SnippetSortOrder::Inline,
    "\"inline\""
);
enum_variant_serde_case!(
    snippet_sort_bottom,
    SnippetSortOrder,
    SnippetSortOrder::Bottom,
    "\"bottom\""
);
enum_variant_serde_case!(
    snippet_sort_none,
    SnippetSortOrder,
    SnippetSortOrder::None,
    "\"none\""
);

enum_variant_serde_case!(
    diff_view_unified,
    DiffViewStyle,
    DiffViewStyle::Unified,
    "\"unified\""
);
enum_variant_serde_case!(
    diff_view_split,
    DiffViewStyle,
    DiffViewStyle::Split,
    "\"split\""
);
enum_default_case!(diff_view_default, DiffViewStyle, DiffViewStyle::Split);

enum_variant_serde_case!(
    auto_indent_syntax_aware,
    AutoIndentMode,
    AutoIndentMode::SyntaxAware,
    "\"syntax_aware\""
);
enum_variant_serde_case!(
    auto_indent_preserve,
    AutoIndentMode,
    AutoIndentMode::PreserveIndent,
    "\"preserve_indent\""
);
enum_variant_serde_case!(
    auto_indent_none,
    AutoIndentMode,
    AutoIndentMode::None,
    "\"none\""
);

enum_variant_serde_case!(soft_wrap_none, SoftWrap, SoftWrap::None, "\"none\"");
enum_variant_serde_case!(
    soft_wrap_prefer_line,
    SoftWrap,
    SoftWrap::PreferLine,
    "\"prefer_line\""
);
enum_variant_serde_case!(
    soft_wrap_editor_width,
    SoftWrap,
    SoftWrap::EditorWidth,
    "\"editor_width\""
);
enum_variant_serde_case!(
    soft_wrap_bounded,
    SoftWrap,
    SoftWrap::Bounded,
    "\"bounded\""
);
enum_alias_case!(
    soft_wrap_alias_preferred_line_length,
    SoftWrap,
    "\"preferred_line_length\"",
    SoftWrap::Bounded
);

enum_variant_serde_case!(
    soft_wrap_indent_none,
    SoftWrapIndent,
    SoftWrapIndent::None,
    "\"none\""
);
enum_variant_serde_case!(
    soft_wrap_indent_same,
    SoftWrapIndent,
    SoftWrapIndent::Same,
    "\"same\""
);
enum_variant_serde_case!(
    soft_wrap_indent_extra_one,
    SoftWrapIndent,
    SoftWrapIndent::ExtraOne,
    "\"extra_one\""
);
enum_variant_serde_case!(
    soft_wrap_indent_extra_two,
    SoftWrapIndent,
    SoftWrapIndent::ExtraTwo,
    "\"extra_two\""
);

enum_variant_serde_case!(
    show_whitespace_selection,
    ShowWhitespaceSetting,
    ShowWhitespaceSetting::Selection,
    "\"selection\""
);
enum_variant_serde_case!(
    show_whitespace_none,
    ShowWhitespaceSetting,
    ShowWhitespaceSetting::None,
    "\"none\""
);
enum_variant_serde_case!(
    show_whitespace_all,
    ShowWhitespaceSetting,
    ShowWhitespaceSetting::All,
    "\"all\""
);
enum_variant_serde_case!(
    show_whitespace_boundary,
    ShowWhitespaceSetting,
    ShowWhitespaceSetting::Boundary,
    "\"boundary\""
);
enum_variant_serde_case!(
    show_whitespace_trailing,
    ShowWhitespaceSetting,
    ShowWhitespaceSetting::Trailing,
    "\"trailing\""
);

enum_variant_serde_case!(
    rewrap_in_comments,
    RewrapBehavior,
    RewrapBehavior::InComments,
    "\"in_comments\""
);
enum_variant_serde_case!(
    rewrap_in_selections,
    RewrapBehavior,
    RewrapBehavior::InSelections,
    "\"in_selections\""
);
enum_variant_serde_case!(
    rewrap_anywhere,
    RewrapBehavior,
    RewrapBehavior::Anywhere,
    "\"anywhere\""
);

enum_variant_serde_case!(
    lsp_insert_insert,
    LspInsertMode,
    LspInsertMode::Insert,
    "\"insert\""
);
enum_variant_serde_case!(
    lsp_insert_replace,
    LspInsertMode,
    LspInsertMode::Replace,
    "\"replace\""
);
enum_variant_serde_case!(
    lsp_insert_replace_subsequence,
    LspInsertMode,
    LspInsertMode::ReplaceSubsequence,
    "\"replace_subsequence\""
);
enum_variant_serde_case!(
    lsp_insert_replace_suffix,
    LspInsertMode,
    LspInsertMode::ReplaceSuffix,
    "\"replace_suffix\""
);

enum_variant_serde_case!(
    words_completion_enabled,
    WordsCompletionMode,
    WordsCompletionMode::Enabled,
    "\"enabled\""
);
enum_variant_serde_case!(
    words_completion_fallback,
    WordsCompletionMode,
    WordsCompletionMode::Fallback,
    "\"fallback\""
);
enum_variant_serde_case!(
    words_completion_disabled,
    WordsCompletionMode,
    WordsCompletionMode::Disabled,
    "\"disabled\""
);

enum_variant_serde_case!(format_on_save_on, FormatOnSave, FormatOnSave::On, "\"on\"");
enum_variant_serde_case!(
    format_on_save_off,
    FormatOnSave,
    FormatOnSave::Off,
    "\"off\""
);
enum_variant_serde_case!(
    format_on_save_modifications,
    FormatOnSave,
    FormatOnSave::Modifications,
    "\"modifications\""
);
enum_variant_serde_case!(
    format_on_save_modifications_if_available,
    FormatOnSave,
    FormatOnSave::ModificationsIfAvailable,
    "\"modifications_if_available\""
);

enum_variant_serde_case!(
    line_ending_detect,
    LineEndingSetting,
    LineEndingSetting::Detect,
    "\"detect\""
);
enum_variant_serde_case!(
    line_ending_prefer_lf,
    LineEndingSetting,
    LineEndingSetting::PreferLf,
    "\"prefer_lf\""
);
enum_variant_serde_case!(
    line_ending_prefer_crlf,
    LineEndingSetting,
    LineEndingSetting::PreferCrlf,
    "\"prefer_crlf\""
);
enum_variant_serde_case!(
    line_ending_enforce_lf,
    LineEndingSetting,
    LineEndingSetting::EnforceLf,
    "\"enforce_lf\""
);
enum_variant_serde_case!(
    line_ending_enforce_crlf,
    LineEndingSetting,
    LineEndingSetting::EnforceCrlf,
    "\"enforce_crlf\""
);

#[test]
fn line_ending_rejects_unknown_string() {
    assert!(serde_json::from_value::<LineEndingSetting>(json!("detect")).is_ok());
    assert!(serde_json::from_value::<LineEndingSetting>(json!("lf")).is_err());
    assert!(serde_json::from_value::<LineEndingSetting>(json!("prefer_LF")).is_err());
    assert!(serde_json::from_value::<LineEndingSetting>(json!(1)).is_err());
}

enum_variant_serde_case!(formatter_auto, Formatter, Formatter::Auto, "\"auto\"");
enum_variant_serde_case!(formatter_none, Formatter, Formatter::None, "\"none\"");
enum_variant_serde_case!(
    formatter_prettier,
    Formatter,
    Formatter::Prettier,
    "\"prettier\""
);
enum_variant_serde_case!(
    formatter_external,
    Formatter,
    Formatter::External {
        command: "rustfmt".into(),
        arguments: Some(vec!["--emit".into(), "stdout".into()])
    },
    "{\"external\":{\"command\":\"rustfmt\",\"arguments\":[\"--emit\",\"stdout\"]}}"
);
enum_variant_serde_case!(
    formatter_code_action,
    Formatter,
    Formatter::CodeAction("quickfix".into()),
    "{\"code_action\":\"quickfix\"}"
);
enum_roundtrip_case!(
    formatter_language_server_current,
    Formatter,
    Formatter::LanguageServer(LanguageServerFormatterSpecifier::Current)
);
enum_roundtrip_case!(
    formatter_language_server_specific,
    Formatter,
    Formatter::LanguageServer(LanguageServerFormatterSpecifier::Specific {
        name: "ruff".into()
    })
);
enum_roundtrip_case!(
    formatter_list_single,
    FormatterList,
    FormatterList::Single(Formatter::Prettier)
);
enum_roundtrip_case!(
    formatter_list_vec,
    FormatterList,
    FormatterList::Vec(vec![Formatter::Auto, Formatter::Prettier])
);

#[test]
fn formatter_list_as_ref_yields_all_entries() {
    assert_eq!(FormatterList::Single(Formatter::Auto).as_ref().len(), 1);
    assert_eq!(FormatterList::default().as_ref(), &[Formatter::Auto][..]);
    let list = FormatterList::Vec(vec![Formatter::None, Formatter::Prettier]);
    assert_eq!(list.as_ref(), &[Formatter::None, Formatter::Prettier]);
}

enum_variant_serde_case!(
    indent_coloring_disabled,
    IndentGuideColoring,
    IndentGuideColoring::Disabled,
    "\"disabled\""
);
enum_variant_serde_case!(
    indent_coloring_fixed,
    IndentGuideColoring,
    IndentGuideColoring::Fixed,
    "\"fixed\""
);
enum_variant_serde_case!(
    indent_coloring_indent_aware,
    IndentGuideColoring,
    IndentGuideColoring::IndentAware,
    "\"indent_aware\""
);
enum_variant_serde_case!(
    indent_background_disabled,
    IndentGuideBackgroundColoring,
    IndentGuideBackgroundColoring::Disabled,
    "\"disabled\""
);
enum_variant_serde_case!(
    indent_background_indent_aware,
    IndentGuideBackgroundColoring,
    IndentGuideBackgroundColoring::IndentAware,
    "\"indent_aware\""
);

#[test]
fn inlay_hint_kind_name_roundtrip() {
    for kind in [InlayHintKind::Type, InlayHintKind::Parameter] {
        assert_eq!(InlayHintKind::from_name(kind.name()), Some(kind));
    }
}

#[test]
fn inlay_hint_kind_rejects_unknown_and_case_mismatch() {
    assert_eq!(InlayHintKind::from_name("Type"), None);
    assert_eq!(InlayHintKind::from_name(""), None);
    assert_eq!(InlayHintKind::from_name("parameter "), None);
}

#[test]
fn configured_language_server_from_str_and_serialize() {
    let enabled: ConfiguredLanguageServer = "rust-analyzer".into();
    assert_eq!(enabled, ConfiguredLanguageServer::new("rust-analyzer"));
    assert_eq!(
        serde_json::to_string(&enabled).unwrap(),
        "\"rust-analyzer\""
    );
    let disabled: ConfiguredLanguageServer = "!rust-analyzer".into();
    assert!(disabled.disabled);
    assert_eq!(disabled.name.as_ref(), "rust-analyzer");
    assert_eq!(
        serde_json::to_string(&disabled).unwrap(),
        "\"!rust-analyzer\""
    );
    let double_bang: ConfiguredLanguageServer = "!!x".into();
    assert!(double_bang.disabled);
    assert_eq!(double_bang.name.as_ref(), "!x");
}

enum_variant_serde_case!(
    background_fill_plain,
    BackgroundImageFill,
    BackgroundImageFill::Plain,
    "\"plain\""
);
enum_variant_serde_case!(
    background_fill_scale,
    BackgroundImageFill,
    BackgroundImageFill::Scale,
    "\"scale\""
);
enum_variant_serde_case!(
    background_fill_tile,
    BackgroundImageFill,
    BackgroundImageFill::Tile,
    "\"tile\""
);
enum_default_case!(
    background_fill_default,
    BackgroundImageFill,
    BackgroundImageFill::Scale
);

enum_variant_serde_case!(
    background_anchor_top_left,
    BackgroundImageAnchor,
    BackgroundImageAnchor::TopLeft,
    "\"top_left\""
);
enum_variant_serde_case!(
    background_anchor_top_center,
    BackgroundImageAnchor,
    BackgroundImageAnchor::TopCenter,
    "\"top_center\""
);
enum_variant_serde_case!(
    background_anchor_top_right,
    BackgroundImageAnchor,
    BackgroundImageAnchor::TopRight,
    "\"top_right\""
);
enum_variant_serde_case!(
    background_anchor_center_left,
    BackgroundImageAnchor,
    BackgroundImageAnchor::CenterLeft,
    "\"center_left\""
);
enum_variant_serde_case!(
    background_anchor_center,
    BackgroundImageAnchor,
    BackgroundImageAnchor::Center,
    "\"center\""
);
enum_variant_serde_case!(
    background_anchor_center_right,
    BackgroundImageAnchor,
    BackgroundImageAnchor::CenterRight,
    "\"center_right\""
);
enum_variant_serde_case!(
    background_anchor_bottom_left,
    BackgroundImageAnchor,
    BackgroundImageAnchor::BottomLeft,
    "\"bottom_left\""
);
enum_variant_serde_case!(
    background_anchor_bottom_center,
    BackgroundImageAnchor,
    BackgroundImageAnchor::BottomCenter,
    "\"bottom_center\""
);
enum_variant_serde_case!(
    background_anchor_bottom_right,
    BackgroundImageAnchor,
    BackgroundImageAnchor::BottomRight,
    "\"bottom_right\""
);
enum_default_case!(
    background_anchor_default,
    BackgroundImageAnchor,
    BackgroundImageAnchor::Center
);

enum_variant_serde_case!(
    scan_symlinks_always,
    ScanSymlinksSetting,
    ScanSymlinksSetting::Always,
    "\"always\""
);
enum_variant_serde_case!(
    scan_symlinks_expanded,
    ScanSymlinksSetting,
    ScanSymlinksSetting::Expanded,
    "\"expanded\""
);

enum_variant_serde_case!(
    semantic_token_weight_normal,
    SemanticTokenFontWeight,
    SemanticTokenFontWeight::Normal,
    "\"normal\""
);
enum_variant_serde_case!(
    semantic_token_weight_bold,
    SemanticTokenFontWeight,
    SemanticTokenFontWeight::Bold,
    "\"bold\""
);
enum_variant_serde_case!(
    semantic_token_style_normal,
    SemanticTokenFontStyle,
    SemanticTokenFontStyle::Normal,
    "\"normal\""
);
enum_variant_serde_case!(
    semantic_token_style_italic,
    SemanticTokenFontStyle,
    SemanticTokenFontStyle::Italic,
    "\"italic\""
);
enum_variant_serde_case!(
    semantic_token_override_bool,
    SemanticTokenColorOverride,
    SemanticTokenColorOverride::InheritForeground(true),
    "true"
);
enum_roundtrip_case!(
    semantic_token_override_replace,
    SemanticTokenColorOverride,
    SemanticTokenColorOverride::Replace(gpui::Rgba {
        r: 1.0,
        g: 0.0,
        b: 0.0,
        a: 1.0
    })
);

enum_variant_serde_case!(
    git_gutter_tracked,
    GitGutterSetting,
    GitGutterSetting::TrackedFiles,
    "\"tracked_files\""
);
enum_variant_serde_case!(
    git_gutter_hide,
    GitGutterSetting,
    GitGutterSetting::Hide,
    "\"hide\""
);
enum_variant_serde_case!(
    git_hunk_staged_hollow,
    GitHunkStyleSetting,
    GitHunkStyleSetting::StagedHollow,
    "\"staged_hollow\""
);
enum_variant_serde_case!(
    git_hunk_unstaged_hollow,
    GitHunkStyleSetting,
    GitHunkStyleSetting::UnstagedHollow,
    "\"unstaged_hollow\""
);
enum_variant_serde_case!(
    git_diff_base_head,
    GitDiffBaseSetting,
    GitDiffBaseSetting::Head,
    "\"head\""
);
enum_variant_serde_case!(
    git_diff_base_default_branch,
    GitDiffBaseSetting,
    GitDiffBaseSetting::DefaultBranch,
    "\"default_branch\""
);
enum_variant_serde_case!(
    git_path_style_file_name_first,
    GitPathStyle,
    GitPathStyle::FileNameFirst,
    "\"file_name_first\""
);
enum_variant_serde_case!(
    git_path_style_file_path_first,
    GitPathStyle,
    GitPathStyle::FilePathFirst,
    "\"file_path_first\""
);
enum_variant_serde_case!(
    diagnostic_severity_off,
    DiagnosticSeverityContent,
    DiagnosticSeverityContent::Off,
    "\"off\""
);
enum_variant_serde_case!(
    diagnostic_severity_error,
    DiagnosticSeverityContent,
    DiagnosticSeverityContent::Error,
    "\"error\""
);
enum_variant_serde_case!(
    diagnostic_severity_warning,
    DiagnosticSeverityContent,
    DiagnosticSeverityContent::Warning,
    "\"warning\""
);
enum_variant_serde_case!(
    diagnostic_severity_info,
    DiagnosticSeverityContent,
    DiagnosticSeverityContent::Info,
    "\"info\""
);
enum_variant_serde_case!(
    diagnostic_severity_hint,
    DiagnosticSeverityContent,
    DiagnosticSeverityContent::Hint,
    "\"hint\""
);
enum_variant_serde_case!(
    diagnostic_severity_all,
    DiagnosticSeverityContent,
    DiagnosticSeverityContent::All,
    "\"all\""
);
enum_variant_serde_case!(
    direnv_shell_hook,
    DirenvSettings,
    DirenvSettings::ShellHook,
    "\"shell_hook\""
);
enum_variant_serde_case!(
    direnv_direct,
    DirenvSettings,
    DirenvSettings::Direct,
    "\"direct\""
);
enum_variant_serde_case!(
    direnv_disabled,
    DirenvSettings,
    DirenvSettings::Disabled,
    "\"disabled\""
);
enum_variant_serde_case!(
    git_host_provider_github,
    GitHostingProviderKind,
    GitHostingProviderKind::Github,
    "\"github\""
);
enum_variant_serde_case!(
    git_host_provider_gitlab,
    GitHostingProviderKind,
    GitHostingProviderKind::Gitlab,
    "\"gitlab\""
);
enum_variant_serde_case!(
    git_host_provider_bitbucket,
    GitHostingProviderKind,
    GitHostingProviderKind::Bitbucket,
    "\"bitbucket\""
);
enum_variant_serde_case!(
    git_host_provider_gitea,
    GitHostingProviderKind,
    GitHostingProviderKind::Gitea,
    "\"gitea\""
);
enum_variant_serde_case!(
    git_host_provider_forgejo,
    GitHostingProviderKind,
    GitHostingProviderKind::Forgejo,
    "\"forgejo\""
);
enum_variant_serde_case!(
    git_host_provider_sourcehut,
    GitHostingProviderKind,
    GitHostingProviderKind::SourceHut,
    "\"source_hut\""
);
enum_variant_serde_case!(
    git_host_provider_tangled,
    GitHostingProviderKind,
    GitHostingProviderKind::Tangled,
    "\"tangled\""
);

#[test]
fn git_enabled_settings_defaults_enable_both() {
    let settings = GitEnabledSettings::default();
    assert!(settings.is_git_status_enabled());
    assert!(settings.is_git_diff_enabled());
}

#[test]
fn git_enabled_settings_disable_git_overrides_enable_flags() {
    let settings = GitEnabledSettings {
        disable_git: Some(true),
        enable_status: Some(true),
        enable_diff: Some(true),
    };
    assert!(!settings.is_git_status_enabled());
    assert!(!settings.is_git_diff_enabled());
}

#[test]
fn git_enabled_settings_can_disable_status_and_diff_independently() {
    let status_off = GitEnabledSettings {
        disable_git: None,
        enable_status: Some(false),
        enable_diff: None,
    };
    assert!(!status_off.is_git_status_enabled());
    assert!(status_off.is_git_diff_enabled());
    let diff_off = GitEnabledSettings {
        disable_git: Some(false),
        enable_status: None,
        enable_diff: Some(false),
    };
    assert!(diff_off.is_git_status_enabled());
    assert!(!diff_off.is_git_diff_enabled());
}

enum_variant_serde_case!(shell_system, Shell, Shell::System, "\"system\"");
enum_variant_serde_case!(
    shell_program,
    Shell,
    Shell::Program("zsh".into()),
    "{\"program\":\"zsh\"}"
);
enum_variant_serde_case!(
    shell_with_arguments,
    Shell,
    Shell::WithArguments {
        program: "zsh".into(),
        args: vec!["-l".into()],
        title_override: Some("Term".into())
    },
    "{\"with_arguments\":{\"program\":\"zsh\",\"args\":[\"-l\"],\"title_override\":\"Term\"}}"
);
enum_variant_serde_case!(
    working_directory_current_file,
    WorkingDirectory,
    WorkingDirectory::CurrentFileDirectory,
    "\"current_file_directory\""
);
enum_variant_serde_case!(
    working_directory_current_project,
    WorkingDirectory,
    WorkingDirectory::CurrentProjectDirectory,
    "\"current_project_directory\""
);
enum_variant_serde_case!(
    working_directory_first_project,
    WorkingDirectory,
    WorkingDirectory::FirstProjectDirectory,
    "\"first_project_directory\""
);
enum_variant_serde_case!(
    working_directory_home,
    WorkingDirectory,
    WorkingDirectory::AlwaysHome,
    "\"always_home\""
);
enum_variant_serde_case!(
    working_directory_always,
    WorkingDirectory,
    WorkingDirectory::Always {
        directory: "/tmp".into()
    },
    "{\"always\":{\"directory\":\"/tmp\"}}"
);
enum_variant_serde_case!(
    terminal_line_height_comfortable,
    TerminalLineHeight,
    TerminalLineHeight::Comfortable,
    "\"comfortable\""
);
enum_variant_serde_case!(
    terminal_line_height_standard,
    TerminalLineHeight,
    TerminalLineHeight::Standard,
    "\"standard\""
);
enum_variant_serde_case!(
    terminal_line_height_custom,
    TerminalLineHeight,
    TerminalLineHeight::Custom(1.5),
    "{\"custom\":1.5}"
);

#[test]
fn terminal_line_height_values() {
    assert_eq!(TerminalLineHeight::Comfortable.value(), 1.618);
    assert_eq!(TerminalLineHeight::Standard.value(), 1.3);
    assert_eq!(TerminalLineHeight::Custom(1.5).value(), 1.5);
    assert_eq!(TerminalLineHeight::Custom(0.5).value(), 1.0);
    assert_eq!(TerminalLineHeight::Custom(-2.0).value(), 1.0);
}

enum_variant_serde_case!(
    show_scrollbar_auto,
    ShowScrollbar,
    ShowScrollbar::Auto,
    "\"auto\""
);
enum_variant_serde_case!(
    show_scrollbar_system,
    ShowScrollbar,
    ShowScrollbar::System,
    "\"system\""
);
enum_variant_serde_case!(
    show_scrollbar_always,
    ShowScrollbar,
    ShowScrollbar::Always,
    "\"always\""
);
enum_variant_serde_case!(
    show_scrollbar_never,
    ShowScrollbar,
    ShowScrollbar::Never,
    "\"never\""
);
enum_variant_serde_case!(
    terminal_cursor_block,
    CursorShapeContent,
    CursorShapeContent::Block,
    "\"block\""
);
enum_variant_serde_case!(
    terminal_cursor_underline,
    CursorShapeContent,
    CursorShapeContent::Underline,
    "\"underline\""
);
enum_variant_serde_case!(
    terminal_cursor_bar,
    CursorShapeContent,
    CursorShapeContent::Bar,
    "\"bar\""
);
enum_variant_serde_case!(
    terminal_cursor_hollow,
    CursorShapeContent,
    CursorShapeContent::Hollow,
    "\"hollow\""
);
enum_variant_serde_case!(
    terminal_blink_off,
    TerminalBlink,
    TerminalBlink::Off,
    "\"off\""
);
enum_variant_serde_case!(
    terminal_blink_controlled,
    TerminalBlink,
    TerminalBlink::TerminalControlled,
    "\"terminal_controlled\""
);
enum_variant_serde_case!(
    terminal_blink_on,
    TerminalBlink,
    TerminalBlink::On,
    "\"on\""
);
enum_variant_serde_case!(
    alternate_scroll_on,
    AlternateScroll,
    AlternateScroll::On,
    "\"on\""
);
enum_variant_serde_case!(
    alternate_scroll_off,
    AlternateScroll,
    AlternateScroll::Off,
    "\"off\""
);
enum_variant_serde_case!(
    terminal_bell_system,
    TerminalBell,
    TerminalBell::System,
    "\"system\""
);
enum_variant_serde_case!(
    terminal_bell_off,
    TerminalBell,
    TerminalBell::Off,
    "\"off\""
);
enum_variant_serde_case!(
    conda_manager_auto,
    CondaManager,
    CondaManager::Auto,
    "\"auto\""
);
enum_variant_serde_case!(
    conda_manager_conda,
    CondaManager,
    CondaManager::Conda,
    "\"conda\""
);
enum_variant_serde_case!(
    conda_manager_mamba,
    CondaManager,
    CondaManager::Mamba,
    "\"mamba\""
);
enum_variant_serde_case!(
    conda_manager_micromamba,
    CondaManager,
    CondaManager::Micromamba,
    "\"micromamba\""
);
enum_variant_serde_case!(
    terminal_dock_left,
    TerminalDockPosition,
    TerminalDockPosition::Left,
    "\"left\""
);
enum_variant_serde_case!(
    terminal_dock_bottom,
    TerminalDockPosition,
    TerminalDockPosition::Bottom,
    "\"bottom\""
);
enum_variant_serde_case!(
    terminal_dock_right,
    TerminalDockPosition,
    TerminalDockPosition::Right,
    "\"right\""
);
enum_variant_serde_case!(
    activate_script_default,
    ActivateScript,
    ActivateScript::Default,
    "\"default\""
);
enum_variant_serde_case!(
    activate_script_csh,
    ActivateScript,
    ActivateScript::Csh,
    "\"csh\""
);
enum_variant_serde_case!(
    activate_script_fish,
    ActivateScript,
    ActivateScript::Fish,
    "\"fish\""
);
enum_variant_serde_case!(
    activate_script_nushell,
    ActivateScript,
    ActivateScript::Nushell,
    "\"nushell\""
);
enum_roundtrip_case!(
    activate_script_powershell,
    ActivateScript,
    ActivateScript::PowerShell
);
enum_variant_serde_case!(
    activate_script_pyenv,
    ActivateScript,
    ActivateScript::Pyenv,
    "\"pyenv\""
);
enum_roundtrip_case!(
    path_hyperlink_regex_single,
    PathHyperlinkRegex,
    PathHyperlinkRegex::SingleLine("foo".into())
);
enum_roundtrip_case!(
    path_hyperlink_regex_multi,
    PathHyperlinkRegex,
    PathHyperlinkRegex::MultiLine(vec!["a".into(), "b".into()])
);

#[test]
fn path_hyperlink_regex_untagged_deserializes_string_and_array() {
    assert_eq!(
        serde_json::from_value::<PathHyperlinkRegex>(json!("abc")).unwrap(),
        PathHyperlinkRegex::SingleLine("abc".into())
    );
    assert_eq!(
        serde_json::from_value::<PathHyperlinkRegex>(json!(["a", "b"])).unwrap(),
        PathHyperlinkRegex::MultiLine(vec!["a".into(), "b".into()])
    );
}

#[test]
fn venv_settings_off_has_no_content() {
    assert!(VenvSettings::Off.as_option().is_none());
}

#[test]
fn venv_settings_on_fills_defaults() {
    let settings = VenvSettings::On {
        activate_script: None,
        venv_name: None,
        directories: None,
        conda_manager: None,
    };
    let content = settings.as_option().expect("on has content");
    assert_eq!(content.activate_script, ActivateScript::Default);
    assert_eq!(content.venv_name, "");
    assert!(content.directories.is_empty());
    assert_eq!(content.conda_manager, CondaManager::Auto);
}

#[test]
fn venv_settings_on_preserves_explicit_values() {
    let dirs = vec![std::path::PathBuf::from(".venv")];
    let settings = VenvSettings::On {
        activate_script: Some(ActivateScript::Fish),
        venv_name: Some("env".into()),
        directories: Some(dirs.clone()),
        conda_manager: Some(CondaManager::Mamba),
    };
    let content = settings.as_option().expect("on has content");
    assert_eq!(content.activate_script, ActivateScript::Fish);
    assert_eq!(content.venv_name, "env");
    assert_eq!(content.directories, dirs.as_slice());
    assert_eq!(content.conda_manager, CondaManager::Mamba);
}

enum_variant_serde_case!(
    theme_mode_light,
    ThemeAppearanceMode,
    ThemeAppearanceMode::Light,
    "\"light\""
);
enum_variant_serde_case!(
    theme_mode_dark,
    ThemeAppearanceMode,
    ThemeAppearanceMode::Dark,
    "\"dark\""
);
enum_variant_serde_case!(
    theme_mode_system,
    ThemeAppearanceMode,
    ThemeAppearanceMode::System,
    "\"system\""
);
enum_variant_serde_case!(
    ui_density_compact,
    UiDensity,
    UiDensity::Compact,
    "\"compact\""
);
enum_variant_serde_case!(
    ui_density_default,
    UiDensity,
    UiDensity::Default,
    "\"default\""
);
enum_variant_serde_case!(
    ui_density_comfortable,
    UiDensity,
    UiDensity::Comfortable,
    "\"comfortable\""
);
enum_variant_serde_case!(
    buffer_line_height_comfortable,
    BufferLineHeight,
    BufferLineHeight::Comfortable,
    "\"comfortable\""
);
enum_variant_serde_case!(
    buffer_line_height_standard,
    BufferLineHeight,
    BufferLineHeight::Standard,
    "\"standard\""
);
enum_variant_serde_case!(
    buffer_line_height_custom,
    BufferLineHeight,
    BufferLineHeight::Custom(1.5),
    "{\"custom\":1.5}"
);

#[test]
fn buffer_line_height_rejects_sub_one_custom() {
    for value in [0.0, 0.5, 0.99, -1.0] {
        let error = serde_json::from_value::<BufferLineHeight>(json!({ "custom": value }))
            .expect_err("must reject");
        assert!(error.to_string().contains("at least 1.0"));
    }
}

#[test]
fn buffer_line_height_accepts_exactly_one() {
    assert_eq!(
        serde_json::from_value::<BufferLineHeight>(json!({ "custom": 1.0 })).unwrap(),
        BufferLineHeight::Custom(1.0)
    );
}

#[test]
fn theme_selection_static_serializes_as_string() {
    let value = ThemeSelection::Static(ThemeName(std::sync::Arc::from("One Dark")));
    assert_eq!(serde_json::to_value(&value).unwrap(), json!("One Dark"));
    assert_eq!(
        serde_json::from_value::<ThemeSelection>(json!("One Dark")).unwrap(),
        value
    );
}

#[test]
fn theme_selection_dynamic_serializes_and_defaults_mode() {
    let value = ThemeSelection::Dynamic {
        mode: ThemeAppearanceMode::System,
        light: ThemeName(std::sync::Arc::from("One Light")),
        dark: ThemeName(std::sync::Arc::from("One Dark")),
    };
    let encoded = serde_json::to_value(&value).unwrap();
    assert_eq!(
        encoded,
        json!({ "mode": "system", "light": "One Light", "dark": "One Dark" })
    );
    assert_eq!(
        serde_json::from_value::<ThemeSelection>(encoded).unwrap(),
        value
    );
    let without_mode = serde_json::from_value::<ThemeSelection>(
        json!({ "light": "One Light", "dark": "One Dark" }),
    )
    .unwrap();
    assert_eq!(without_mode, value);
}

#[test]
fn theme_selection_default_is_dynamic_system_with_standard_themes() {
    assert_eq!(
        ThemeSelection::default(),
        ThemeSelection::Dynamic {
            mode: ThemeAppearanceMode::System,
            light: ThemeName(std::sync::Arc::from(DEFAULT_LIGHT_THEME)),
            dark: ThemeName(std::sync::Arc::from(DEFAULT_DARK_THEME)),
        }
    );
}

#[test]
fn icon_theme_selection_roundtrips_static_and_dynamic() {
    let static_selection = IconThemeSelection::Static(IconThemeName(std::sync::Arc::from("Icons")));
    assert_eq!(
        serde_json::to_value(&static_selection).unwrap(),
        json!("Icons")
    );
    assert_eq!(
        serde_json::from_value::<IconThemeSelection>(json!("Icons")).unwrap(),
        static_selection
    );
    let dynamic = IconThemeSelection::Dynamic {
        mode: ThemeAppearanceMode::Dark,
        light: IconThemeName(std::sync::Arc::from("Light Icons")),
        dark: IconThemeName(std::sync::Arc::from("Dark Icons")),
    };
    assert_eq!(
        serde_json::from_value::<IconThemeSelection>(serde_json::to_value(&dynamic).unwrap())
            .unwrap(),
        dynamic
    );
}

#[test]
fn icon_theme_selection_dynamic_mode_defaults_to_system() {
    let parsed: IconThemeSelection =
        serde_json::from_value(json!({ "light": "L", "dark": "D" })).unwrap();
    assert_eq!(
        parsed,
        IconThemeSelection::Dynamic {
            mode: ThemeAppearanceMode::System,
            light: IconThemeName(std::sync::Arc::from("L")),
            dark: IconThemeName(std::sync::Arc::from("D")),
        }
    );
}

enum_variant_serde_case!(
    close_position_left,
    ClosePosition,
    ClosePosition::Left,
    "\"left\""
);
enum_variant_serde_case!(
    close_position_right,
    ClosePosition,
    ClosePosition::Right,
    "\"right\""
);
enum_variant_serde_case!(
    show_close_button_always,
    ShowCloseButton,
    ShowCloseButton::Always,
    "\"always\""
);
enum_variant_serde_case!(
    show_close_button_hover,
    ShowCloseButton,
    ShowCloseButton::Hover,
    "\"hover\""
);
enum_variant_serde_case!(
    show_close_button_hidden,
    ShowCloseButton,
    ShowCloseButton::Hidden,
    "\"hidden\""
);
enum_variant_serde_case!(
    show_diagnostics_off,
    ShowDiagnostics,
    ShowDiagnostics::Off,
    "\"off\""
);
enum_variant_serde_case!(
    show_diagnostics_errors,
    ShowDiagnostics,
    ShowDiagnostics::Errors,
    "\"errors\""
);
enum_variant_serde_case!(
    show_diagnostics_all,
    ShowDiagnostics,
    ShowDiagnostics::All,
    "\"all\""
);
enum_variant_serde_case!(
    activate_on_close_history,
    ActivateOnClose,
    ActivateOnClose::History,
    "\"history\""
);
enum_variant_serde_case!(
    activate_on_close_neighbour,
    ActivateOnClose,
    ActivateOnClose::Neighbour,
    "\"neighbour\""
);
enum_variant_serde_case!(
    activate_on_close_left_neighbour,
    ActivateOnClose,
    ActivateOnClose::LeftNeighbour,
    "\"left_neighbour\""
);
enum_variant_serde_case!(
    bottom_dock_contained,
    BottomDockLayout,
    BottomDockLayout::Contained,
    "\"contained\""
);
enum_variant_serde_case!(
    bottom_dock_full,
    BottomDockLayout,
    BottomDockLayout::Full,
    "\"full\""
);
enum_variant_serde_case!(
    bottom_dock_left_aligned,
    BottomDockLayout,
    BottomDockLayout::LeftAligned,
    "\"left_aligned\""
);
enum_variant_serde_case!(
    bottom_dock_right_aligned,
    BottomDockLayout,
    BottomDockLayout::RightAligned,
    "\"right_aligned\""
);
enum_variant_serde_case!(
    fullscreen_native,
    FullscreenMode,
    FullscreenMode::Native,
    "\"native\""
);
enum_variant_serde_case!(
    fullscreen_simple,
    FullscreenMode,
    FullscreenMode::Simple,
    "\"simple\""
);
enum_variant_serde_case!(
    window_decorations_client,
    WindowDecorations,
    WindowDecorations::Client,
    "\"client\""
);
enum_variant_serde_case!(
    window_decorations_server,
    WindowDecorations,
    WindowDecorations::Server,
    "\"server\""
);
enum_variant_serde_case!(
    close_without_items_platform,
    CloseWindowWhenNoItems,
    CloseWindowWhenNoItems::PlatformDefault,
    "\"platform_default\""
);
enum_variant_serde_case!(
    close_without_items_close,
    CloseWindowWhenNoItems,
    CloseWindowWhenNoItems::CloseWindow,
    "\"close_window\""
);
enum_variant_serde_case!(
    close_without_items_keep,
    CloseWindowWhenNoItems,
    CloseWindowWhenNoItems::KeepWindowOpen,
    "\"keep_window_open\""
);

#[test]
fn close_without_items_platform_default_matches_macos() {
    assert_eq!(
        CloseWindowWhenNoItems::PlatformDefault.should_close(),
        cfg!(target_os = "macos")
    );
    assert!(CloseWindowWhenNoItems::CloseWindow.should_close());
    assert!(!CloseWindowWhenNoItems::KeepWindowOpen.should_close());
}

enum_variant_serde_case!(
    cli_open_existing,
    CliDefaultOpenBehavior,
    CliDefaultOpenBehavior::ExistingWindow,
    "\"existing_window\""
);
enum_variant_serde_case!(
    cli_open_new,
    CliDefaultOpenBehavior,
    CliDefaultOpenBehavior::NewWindow,
    "\"new_window\""
);
enum_variant_serde_case!(
    default_open_existing,
    DefaultOpenBehavior,
    DefaultOpenBehavior::ExistingWindow,
    "\"existing_window\""
);
enum_variant_serde_case!(
    default_open_new,
    DefaultOpenBehavior,
    DefaultOpenBehavior::NewWindow,
    "\"new_window\""
);
enum_variant_serde_case!(
    restore_startup_empty,
    RestoreOnStartupBehavior,
    RestoreOnStartupBehavior::EmptyTab,
    "\"empty_tab\""
);
enum_variant_serde_case!(
    restore_startup_last_workspace,
    RestoreOnStartupBehavior,
    RestoreOnStartupBehavior::LastWorkspace,
    "\"last_workspace\""
);
enum_variant_serde_case!(
    restore_startup_last_session,
    RestoreOnStartupBehavior,
    RestoreOnStartupBehavior::LastSession,
    "\"last_session\""
);
enum_variant_serde_case!(
    restore_startup_launchpad,
    RestoreOnStartupBehavior,
    RestoreOnStartupBehavior::Launchpad,
    "\"launchpad\""
);
enum_alias_case!(
    restore_startup_alias_none,
    RestoreOnStartupBehavior,
    "\"none\"",
    RestoreOnStartupBehavior::EmptyTab
);

#[test]
fn cli_and_default_open_behavior_reject_unknown_strings() {
    assert!(serde_json::from_value::<CliDefaultOpenBehavior>(json!("existing")).is_err());
    assert!(serde_json::from_value::<DefaultOpenBehavior>(json!("new")).is_err());
    assert_eq!(
        serde_json::from_value::<CliDefaultOpenBehavior>(json!("existing_window")).unwrap(),
        CliDefaultOpenBehavior::ExistingWindow
    );
    assert_eq!(
        serde_json::from_value::<DefaultOpenBehavior>(json!("new_window")).unwrap(),
        DefaultOpenBehavior::NewWindow
    );
}

enum_variant_serde_case!(
    tool_window_icon_jetbrains,
    ToolWindowIconStyle,
    ToolWindowIconStyle::Jetbrains,
    "\"jetbrains\""
);
enum_variant_serde_case!(
    tool_window_icon_zed,
    ToolWindowIconStyle,
    ToolWindowIconStyle::Zed,
    "\"zed\""
);

#[test]
fn autosave_should_save_on_close_except_off() {
    assert!(!AutosaveSetting::Off.should_save_on_close());
    assert!(AutosaveSetting::OnFocusChange.should_save_on_close());
    assert!(AutosaveSetting::OnWindowChange.should_save_on_close());
    assert!(
        AutosaveSetting::AfterDelay {
            milliseconds: DelayMs(250)
        }
        .should_save_on_close()
    );
}

#[test]
fn autosave_after_delay_roundtrips_milliseconds() {
    let value = AutosaveSetting::AfterDelay {
        milliseconds: DelayMs(750),
    };
    assert_eq!(
        serde_json::to_value(&value).unwrap(),
        json!({ "after_delay": { "milliseconds": 750 } })
    );
    assert_eq!(
        serde_json::from_value::<AutosaveSetting>(
            json!({ "after_delay": { "milliseconds": 750 } })
        )
        .unwrap(),
        value
    );
}

enum_variant_serde_case!(
    pane_split_horizontal_up,
    PaneSplitDirectionHorizontal,
    PaneSplitDirectionHorizontal::Up,
    "\"up\""
);
enum_variant_serde_case!(
    pane_split_horizontal_down,
    PaneSplitDirectionHorizontal,
    PaneSplitDirectionHorizontal::Down,
    "\"down\""
);
enum_variant_serde_case!(
    pane_split_vertical_left,
    PaneSplitDirectionVertical,
    PaneSplitDirectionVertical::Left,
    "\"left\""
);
enum_variant_serde_case!(
    pane_split_vertical_right,
    PaneSplitDirectionVertical,
    PaneSplitDirectionVertical::Right,
    "\"right\""
);
enum_variant_serde_case!(
    on_new_window_empty,
    OnNewWindow,
    OnNewWindow::EmptyTab,
    "\"empty_tab\""
);
enum_variant_serde_case!(
    on_new_window_launchpad,
    OnNewWindow,
    OnNewWindow::Launchpad,
    "\"launchpad\""
);
enum_variant_serde_case!(
    last_window_closed_platform,
    OnLastWindowClosed,
    OnLastWindowClosed::PlatformDefault,
    "\"platform_default\""
);
enum_variant_serde_case!(
    last_window_closed_quit,
    OnLastWindowClosed,
    OnLastWindowClosed::QuitApp,
    "\"quit_app\""
);

#[test]
fn last_window_closed_platform_default_follows_documented_platform_convention() {
    assert_eq!(
        OnLastWindowClosed::PlatformDefault.is_quit_app(),
        !cfg!(target_os = "macos")
    );
    assert!(OnLastWindowClosed::QuitApp.is_quit_app());
}

enum_variant_serde_case!(
    text_rendering_platform,
    TextRenderingMode,
    TextRenderingMode::PlatformDefault,
    "\"platform_default\""
);
enum_variant_serde_case!(
    text_rendering_subpixel,
    TextRenderingMode,
    TextRenderingMode::Subpixel,
    "\"subpixel\""
);
enum_variant_serde_case!(
    text_rendering_grayscale,
    TextRenderingMode,
    TextRenderingMode::Grayscale,
    "\"grayscale\""
);

enum_variant_serde_case!(
    tooltip_delay_default,
    ProjectPanelTitleTooltipDelay,
    ProjectPanelTitleTooltipDelay::Default,
    "\"default\""
);
enum_variant_serde_case!(
    tooltip_delay_custom,
    ProjectPanelTitleTooltipDelay,
    ProjectPanelTitleTooltipDelay::Custom(DelayMs(900)),
    "{\"custom\":900}"
);
enum_variant_serde_case!(
    tooltip_delay_disabled,
    ProjectPanelTitleTooltipDelay,
    ProjectPanelTitleTooltipDelay::Disabled,
    "\"disabled\""
);

enum_variant_serde_case!(
    entry_spacing_comfortable,
    ProjectPanelEntrySpacing,
    ProjectPanelEntrySpacing::Comfortable,
    "\"comfortable\""
);
enum_variant_serde_case!(
    entry_spacing_standard,
    ProjectPanelEntrySpacing,
    ProjectPanelEntrySpacing::Standard,
    "\"standard\""
);
enum_variant_serde_case!(
    folder_indicator_icon,
    FolderIndicator,
    FolderIndicator::Icon,
    "\"icon\""
);
enum_variant_serde_case!(
    folder_indicator_chevron,
    FolderIndicator,
    FolderIndicator::Chevron,
    "\"chevron\""
);
enum_variant_serde_case!(
    folder_indicator_both,
    FolderIndicator,
    FolderIndicator::Both,
    "\"both\""
);

#[test]
fn folder_indicator_reports_visible_parts() {
    assert!(FolderIndicator::Icon.shows_icon());
    assert!(!FolderIndicator::Icon.shows_chevron());
    assert!(FolderIndicator::Chevron.shows_chevron());
    assert!(!FolderIndicator::Chevron.shows_icon());
    assert!(FolderIndicator::Both.shows_icon());
    assert!(FolderIndicator::Both.shows_chevron());
}

enum_variant_serde_case!(
    sort_mode_directories,
    ProjectPanelSortMode,
    ProjectPanelSortMode::DirectoriesFirst,
    "\"directories_first\""
);
enum_variant_serde_case!(
    sort_mode_mixed,
    ProjectPanelSortMode,
    ProjectPanelSortMode::Mixed,
    "\"mixed\""
);
enum_variant_serde_case!(
    sort_mode_files,
    ProjectPanelSortMode,
    ProjectPanelSortMode::FilesFirst,
    "\"files_first\""
);
enum_variant_serde_case!(
    sort_order_default,
    ProjectPanelSortOrder,
    ProjectPanelSortOrder::Default,
    "\"default\""
);
enum_variant_serde_case!(
    sort_order_upper,
    ProjectPanelSortOrder,
    ProjectPanelSortOrder::Upper,
    "\"upper\""
);
enum_variant_serde_case!(
    sort_order_lower,
    ProjectPanelSortOrder,
    ProjectPanelSortOrder::Lower,
    "\"lower\""
);
enum_variant_serde_case!(
    sort_order_unicode,
    ProjectPanelSortOrder,
    ProjectPanelSortOrder::Unicode,
    "\"unicode\""
);

#[test]
fn project_panel_sort_conversions_preserve_each_variant() {
    assert_eq!(
        util::paths::SortMode::from(ProjectPanelSortMode::DirectoriesFirst),
        util::paths::SortMode::DirectoriesFirst
    );
    assert_eq!(
        util::paths::SortMode::from(ProjectPanelSortMode::Mixed),
        util::paths::SortMode::Mixed
    );
    assert_eq!(
        util::paths::SortMode::from(ProjectPanelSortMode::FilesFirst),
        util::paths::SortMode::FilesFirst
    );
    assert_eq!(
        util::paths::SortOrder::from(ProjectPanelSortOrder::Default),
        util::paths::SortOrder::Default
    );
    assert_eq!(
        util::paths::SortOrder::from(ProjectPanelSortOrder::Upper),
        util::paths::SortOrder::Upper
    );
    assert_eq!(
        util::paths::SortOrder::from(ProjectPanelSortOrder::Lower),
        util::paths::SortOrder::Lower
    );
    assert_eq!(
        util::paths::SortOrder::from(ProjectPanelSortOrder::Unicode),
        util::paths::SortOrder::Unicode
    );
}

enum_variant_serde_case!(
    semantic_tokens_off,
    SemanticTokens,
    SemanticTokens::Off,
    "\"off\""
);
enum_variant_serde_case!(
    semantic_tokens_combined,
    SemanticTokens,
    SemanticTokens::Combined,
    "\"combined\""
);
enum_variant_serde_case!(
    semantic_tokens_full,
    SemanticTokens,
    SemanticTokens::Full,
    "\"full\""
);

#[test]
fn semantic_tokens_enabled_and_tree_sitter_flags() {
    assert!(!SemanticTokens::Off.enabled());
    assert!(SemanticTokens::Off.use_tree_sitter());
    assert!(SemanticTokens::Combined.enabled());
    assert!(SemanticTokens::Combined.use_tree_sitter());
    assert!(SemanticTokens::Full.enabled());
    assert!(!SemanticTokens::Full.use_tree_sitter());
}

enum_variant_serde_case!(
    folding_ranges_off,
    DocumentFoldingRanges,
    DocumentFoldingRanges::Off,
    "\"off\""
);
enum_variant_serde_case!(
    folding_ranges_on,
    DocumentFoldingRanges,
    DocumentFoldingRanges::On,
    "\"on\""
);
enum_variant_serde_case!(
    document_symbols_off,
    DocumentSymbols,
    DocumentSymbols::Off,
    "\"off\""
);
enum_variant_serde_case!(
    document_symbols_on,
    DocumentSymbols,
    DocumentSymbols::On,
    "\"on\""
);
enum_alias_case!(
    document_symbols_alias_tree_sitter,
    DocumentSymbols,
    "\"tree_sitter\"",
    DocumentSymbols::Off
);
enum_alias_case!(
    document_symbols_alias_language_server,
    DocumentSymbols,
    "\"language_server\"",
    DocumentSymbols::On
);

#[test]
fn document_folding_and_symbols_flags() {
    assert!(!DocumentFoldingRanges::Off.enabled());
    assert!(DocumentFoldingRanges::On.enabled());
    assert!(!DocumentSymbols::Off.lsp_enabled());
    assert!(DocumentSymbols::On.lsp_enabled());
}

#[test]
fn window_button_layout_content_string_roundtrip() {
    for (content, string) in [
        (
            WindowButtonLayoutContent::PlatformDefault,
            "platform_default",
        ),
        (WindowButtonLayoutContent::Standard, "standard"),
        (
            WindowButtonLayoutContent::Custom("close:minimize,maximize".into()),
            "close:minimize,maximize",
        ),
    ] {
        let encoded = String::from(content.clone());
        assert_eq!(encoded, string);
        assert_eq!(WindowButtonLayoutContent::from(encoded), content);
        let json = serde_json::to_string(&content).unwrap();
        assert_eq!(json, format!("\"{string}\""));
        assert_eq!(
            serde_json::from_str::<WindowButtonLayoutContent>(&json).unwrap(),
            content
        );
    }
}

#[test]
fn window_button_layout_into_layout_is_none_off_linux() {
    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
    {
        assert!(
            WindowButtonLayoutContent::PlatformDefault
                .into_layout()
                .is_none()
        );
        assert!(WindowButtonLayoutContent::Standard.into_layout().is_none());
        assert!(
            WindowButtonLayoutContent::Custom("close:minimize,maximize".into())
                .into_layout()
                .is_none()
        );
    }
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    {
        assert!(
            WindowButtonLayoutContent::PlatformDefault
                .into_layout()
                .is_none()
        );
        assert!(WindowButtonLayoutContent::Standard.into_layout().is_some());
        assert!(
            WindowButtonLayoutContent::Custom("close:minimize,maximize".into())
                .into_layout()
                .is_some()
        );
    }
}
