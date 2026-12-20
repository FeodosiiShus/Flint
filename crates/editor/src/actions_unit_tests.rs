use crate::actions::{
    AddSelectionAbove, AddSelectionBelow, ComposeCompletion, ConfirmCodeAction, ConfirmCompletion,
    CutToEndOfLine, DeleteToBeginningOfLine, DeleteToNextSubwordEnd, DeleteToNextWordEnd,
    DeleteToPreviousSubwordStart, DeleteToPreviousWordStart, ExpandExcerpts, ExpandExcerptsDown,
    ExpandExcerptsUp, FindAllReferences, FoldAtLevel, GoToDeclaration, GoToDefinition,
    GoToDiagnostic, GoToImplementation, GoToPreviousDiagnostic, GoToTypeDefinition, HandleInput,
    InsertSnippet, MoveDownByLines, MovePageDown, MovePageUp, MoveToBeginningOfLine,
    MoveToEndOfLine, MoveUpByLines, SelectDownByLines, SelectNext, SelectPrevious,
    SelectToBeginningOfLine, SelectToEndOfLine, SelectUpByLines, ShowUsages,
    SplitSelectionIntoLines, ToggleCodeActions, ToggleComments,
};
use serde_json::{from_value, json};

macro_rules! deserializes_to_default {
    ($(($name:ident, $ty:ty)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let parsed: $ty = from_value(json!({})).unwrap();
                assert!(parsed == <$ty>::default());
            }
        )*
    };
}

deserializes_to_default! {
    (select_next_defaults, SelectNext),
    (select_previous_defaults, SelectPrevious),
    (select_to_beginning_of_line_defaults, SelectToBeginningOfLine),
    (delete_to_beginning_of_line_defaults, DeleteToBeginningOfLine),
    (move_page_up_defaults, MovePageUp),
    (move_page_down_defaults, MovePageDown),
    (select_to_end_of_line_defaults, SelectToEndOfLine),
    (confirm_completion_defaults, ConfirmCompletion),
    (compose_completion_defaults, ComposeCompletion),
    (confirm_code_action_defaults, ConfirmCodeAction),
    (toggle_comments_defaults, ToggleComments),
    (move_up_by_lines_defaults, MoveUpByLines),
    (move_down_by_lines_defaults, MoveDownByLines),
    (select_up_by_lines_defaults, SelectUpByLines),
    (select_down_by_lines_defaults, SelectDownByLines),
    (expand_excerpts_defaults, ExpandExcerpts),
    (expand_excerpts_up_defaults, ExpandExcerptsUp),
    (expand_excerpts_down_defaults, ExpandExcerptsDown),
    (delete_to_next_word_end_defaults, DeleteToNextWordEnd),
    (delete_to_previous_word_start_defaults, DeleteToPreviousWordStart),
    (delete_to_next_subword_end_defaults, DeleteToNextSubwordEnd),
    (delete_to_previous_subword_start_defaults, DeleteToPreviousSubwordStart),
    (cut_to_end_of_line_defaults, CutToEndOfLine),
    (split_selection_into_lines_defaults, SplitSelectionIntoLines),
    (go_to_diagnostic_defaults, GoToDiagnostic),
    (go_to_previous_diagnostic_defaults, GoToPreviousDiagnostic),
    (insert_snippet_defaults, InsertSnippet),
    (go_to_definition_defaults, GoToDefinition),
    (go_to_declaration_defaults, GoToDeclaration),
    (go_to_implementation_defaults, GoToImplementation),
    (go_to_type_definition_defaults, GoToTypeDefinition),
    (find_all_references_defaults, FindAllReferences),
    (show_usages_defaults, ShowUsages),
}

#[test]
fn handle_input_deserializes_string() {
    let parsed: HandleInput = from_value(json!("hello")).unwrap();
    assert_eq!(parsed.0, "hello");
}

#[test]
fn handle_input_empty_string() {
    let parsed: HandleInput = from_value(json!("")).unwrap();
    assert!(parsed == HandleInput::default());
}

#[test]
fn fold_at_level_deserializes_number() {
    let parsed: FoldAtLevel = from_value(json!(4)).unwrap();
    assert_eq!(parsed.0, 4);
}

#[test]
fn fold_at_level_zero() {
    let parsed: FoldAtLevel = from_value(json!(0)).unwrap();
    assert!(parsed == FoldAtLevel::default());
}

#[test]
fn move_to_beginning_of_line_defaults_to_stopping_at_soft_wraps() {
    let parsed: MoveToBeginningOfLine = from_value(json!({})).unwrap();
    assert!(parsed.stop_at_soft_wraps);
    assert!(!parsed.stop_at_indent);
}

#[test]
fn move_to_beginning_of_line_can_disable_soft_wrap_stop() {
    let parsed: MoveToBeginningOfLine = from_value(json!({"stop_at_soft_wraps": false})).unwrap();
    assert!(!parsed.stop_at_soft_wraps);
    assert!(!parsed.stop_at_indent);
}

#[test]
fn move_to_beginning_of_line_can_stop_at_indent() {
    let parsed: MoveToBeginningOfLine = from_value(json!({"stop_at_indent": true})).unwrap();
    assert!(parsed.stop_at_soft_wraps);
    assert!(parsed.stop_at_indent);
}

#[test]
fn move_to_end_of_line_defaults_to_stopping_at_soft_wraps() {
    let parsed: MoveToEndOfLine = from_value(json!({})).unwrap();
    assert!(parsed.stop_at_soft_wraps);
}

#[test]
fn move_to_end_of_line_can_disable_soft_wrap_stop() {
    let parsed: MoveToEndOfLine = from_value(json!({"stop_at_soft_wraps": false})).unwrap();
    assert!(!parsed.stop_at_soft_wraps);
}

#[test]
fn add_selection_above_defaults_to_skipping_soft_wraps() {
    let parsed: AddSelectionAbove = from_value(json!({})).unwrap();
    assert!(parsed.skip_soft_wrap);
}

#[test]
fn add_selection_above_can_include_soft_wraps() {
    let parsed: AddSelectionAbove = from_value(json!({"skip_soft_wrap": false})).unwrap();
    assert!(!parsed.skip_soft_wrap);
    assert!(parsed == AddSelectionAbove::default());
}

#[test]
fn add_selection_below_defaults_to_skipping_soft_wraps() {
    let parsed: AddSelectionBelow = from_value(json!({})).unwrap();
    assert!(parsed.skip_soft_wrap);
}

#[test]
fn add_selection_below_can_include_soft_wraps() {
    let parsed: AddSelectionBelow = from_value(json!({"skip_soft_wrap": false})).unwrap();
    assert!(!parsed.skip_soft_wrap);
    assert!(parsed == AddSelectionBelow::default());
}

#[test]
fn select_next_replace_newest_flag() {
    let parsed: SelectNext = from_value(json!({"replace_newest": true})).unwrap();
    assert!(parsed.replace_newest);
}

#[test]
fn select_previous_replace_newest_flag() {
    let parsed: SelectPrevious = from_value(json!({"replace_newest": true})).unwrap();
    assert!(parsed.replace_newest);
}

#[test]
fn confirm_completion_item_index() {
    let parsed: ConfirmCompletion = from_value(json!({"item_ix": 3})).unwrap();
    assert_eq!(parsed.item_ix, Some(3));
}

#[test]
fn compose_completion_item_index() {
    let parsed: ComposeCompletion = from_value(json!({"item_ix": 1})).unwrap();
    assert_eq!(parsed.item_ix, Some(1));
}

#[test]
fn confirm_code_action_item_index() {
    let parsed: ConfirmCodeAction = from_value(json!({"item_ix": 2})).unwrap();
    assert_eq!(parsed.item_ix, Some(2));
}

#[test]
fn toggle_comments_empty_lines_commenting_can_be_disabled() {
    let parsed: ToggleComments = from_value(json!({"comment_empty_lines": false})).unwrap();
    assert!(!parsed.comment_empty_lines);
    assert!(!parsed.advance_downwards);
    assert!(!parsed.ignore_indent);
}

#[test]
fn toggle_comments_advance_downwards_and_ignore_indent() {
    let parsed: ToggleComments =
        from_value(json!({"advance_downwards": true, "ignore_indent": true})).unwrap();
    assert!(parsed.advance_downwards);
    assert!(parsed.ignore_indent);
    assert!(parsed.comment_empty_lines);
}

#[test]
fn move_up_by_lines_custom_count() {
    let parsed: MoveUpByLines = from_value(json!({"lines": 8})).unwrap();
    assert_eq!(parsed.lines, 8);
}

#[test]
fn move_down_by_lines_custom_count() {
    let parsed: MoveDownByLines = from_value(json!({"lines": 12})).unwrap();
    assert_eq!(parsed.lines, 12);
}

#[test]
fn select_up_by_lines_custom_count() {
    let parsed: SelectUpByLines = from_value(json!({"lines": 5})).unwrap();
    assert_eq!(parsed.lines, 5);
}

#[test]
fn select_down_by_lines_custom_count() {
    let parsed: SelectDownByLines = from_value(json!({"lines": 9})).unwrap();
    assert_eq!(parsed.lines, 9);
}

#[test]
fn expand_excerpts_custom_count() {
    let parsed: ExpandExcerpts = from_value(json!({"lines": 6})).unwrap();
    assert_eq!(parsed.lines, 6);
}

#[test]
fn expand_excerpts_up_custom_count() {
    let parsed: ExpandExcerptsUp = from_value(json!({"lines": 2})).unwrap();
    assert_eq!(parsed.lines, 2);
}

#[test]
fn expand_excerpts_down_custom_count() {
    let parsed: ExpandExcerptsDown = from_value(json!({"lines": 10})).unwrap();
    assert_eq!(parsed.lines, 10);
}

#[test]
fn delete_to_next_word_end_flags() {
    let parsed: DeleteToNextWordEnd =
        from_value(json!({"ignore_newlines": true, "ignore_brackets": true})).unwrap();
    assert!(parsed.ignore_newlines);
    assert!(parsed.ignore_brackets);
}

#[test]
fn delete_to_previous_word_start_flags() {
    let parsed: DeleteToPreviousWordStart =
        from_value(json!({"ignore_newlines": true, "ignore_brackets": true})).unwrap();
    assert!(parsed.ignore_newlines);
    assert!(parsed.ignore_brackets);
}

#[test]
fn delete_to_next_subword_end_flags() {
    let parsed: DeleteToNextSubwordEnd =
        from_value(json!({"ignore_newlines": true, "ignore_brackets": true})).unwrap();
    assert!(parsed.ignore_newlines);
    assert!(parsed.ignore_brackets);
}

#[test]
fn delete_to_previous_subword_start_flags() {
    let parsed: DeleteToPreviousSubwordStart =
        from_value(json!({"ignore_newlines": true, "ignore_brackets": true})).unwrap();
    assert!(parsed.ignore_newlines);
    assert!(parsed.ignore_brackets);
}

#[test]
fn cut_to_end_of_line_stop_at_newlines_flag() {
    let parsed: CutToEndOfLine = from_value(json!({"stop_at_newlines": true})).unwrap();
    assert!(parsed.stop_at_newlines);
}

#[test]
fn split_selection_into_lines_keep_selections_flag() {
    let parsed: SplitSelectionIntoLines = from_value(json!({"keep_selections": true})).unwrap();
    assert!(parsed.keep_selections);
}

#[test]
fn insert_snippet_with_body() {
    let parsed: InsertSnippet =
        from_value(json!({"language": "rust", "name": "fn", "snippet": "fn $1() {}"})).unwrap();
    assert_eq!(parsed.language.as_deref(), Some("rust"));
    assert_eq!(parsed.name.as_deref(), Some("fn"));
    assert_eq!(parsed.snippet.as_deref(), Some("fn $1() {}"));
}

#[test]
fn insert_snippet_named_only() {
    let parsed: InsertSnippet = from_value(json!({"name": "todo"})).unwrap();
    assert_eq!(parsed.language, None);
    assert_eq!(parsed.name.as_deref(), Some("todo"));
    assert_eq!(parsed.snippet, None);
}

#[test]
fn find_all_references_can_always_open_in_multibuffer_false() {
    let parsed: FindAllReferences = from_value(json!({"always_open_multibuffer": false})).unwrap();
    assert!(!parsed.always_open_multibuffer);
    assert!(parsed.open_results_in.is_none());
}

#[test]
fn toggle_code_actions_deployed_from_is_skipped() {
    let parsed: ToggleCodeActions = from_value(json!({})).unwrap();
    assert!(parsed.deployed_from.is_none());
    assert!(parsed == ToggleCodeActions::default());
}

#[test]
fn select_next_rejects_unknown_fields() {
    assert!(from_value::<SelectNext>(json!({"unknown": true})).is_err());
}

#[test]
fn move_up_by_lines_rejects_unknown_fields() {
    assert!(from_value::<MoveUpByLines>(json!({"unknown": 1})).is_err());
}

#[test]
fn move_to_beginning_of_line_rejects_unknown_fields() {
    assert!(from_value::<MoveToBeginningOfLine>(json!({"unknown": true})).is_err());
}

#[test]
fn toggle_comments_rejects_unknown_fields() {
    assert!(from_value::<ToggleComments>(json!({"unknown": true})).is_err());
}

#[test]
fn insert_snippet_rejects_unknown_fields() {
    assert!(from_value::<InsertSnippet>(json!({"unknown": "x"})).is_err());
}

#[test]
fn find_all_references_rejects_unknown_fields() {
    assert!(from_value::<FindAllReferences>(json!({"unknown": true})).is_err());
}

#[test]
fn go_to_definition_rejects_unknown_fields() {
    assert!(from_value::<GoToDefinition>(json!({"unknown": true})).is_err());
}

#[test]
fn confirm_completion_rejects_unknown_fields() {
    assert!(from_value::<ConfirmCompletion>(json!({"unknown": 1})).is_err());
}

#[test]
fn split_selection_into_lines_rejects_unknown_fields() {
    assert!(from_value::<SplitSelectionIntoLines>(json!({"unknown": true})).is_err());
}

#[test]
fn delete_to_next_word_end_rejects_unknown_fields() {
    assert!(from_value::<DeleteToNextWordEnd>(json!({"unknown": true})).is_err());
}

#[test]
fn go_to_diagnostic_rejects_unknown_fields() {
    assert!(from_value::<GoToDiagnostic>(json!({"unknown": true})).is_err());
}

#[test]
fn show_usages_rejects_unknown_fields() {
    assert!(from_value::<ShowUsages>(json!({"unknown": true})).is_err());
}

#[test]
fn select_next_missing_bool_defaults_false() {
    let parsed: SelectNext = from_value(json!({})).unwrap();
    assert!(!parsed.replace_newest);
}

#[test]
fn delete_to_next_subword_end_single_flag() {
    let parsed: DeleteToNextSubwordEnd = from_value(json!({"ignore_brackets": true})).unwrap();
    assert!(!parsed.ignore_newlines);
    assert!(parsed.ignore_brackets);
}

#[test]
fn delete_to_previous_subword_start_single_flag() {
    let parsed: DeleteToPreviousSubwordStart =
        from_value(json!({"ignore_newlines": true})).unwrap();
    assert!(parsed.ignore_newlines);
    assert!(!parsed.ignore_brackets);
}

#[test]
fn move_page_up_center_cursor_flag() {
    let parsed: MovePageUp = from_value(json!({"center_cursor": true})).unwrap();
    assert!(parsed.center_cursor);
}

#[test]
fn move_page_down_center_cursor_flag() {
    let parsed: MovePageDown = from_value(json!({"center_cursor": true})).unwrap();
    assert!(parsed.center_cursor);
}
