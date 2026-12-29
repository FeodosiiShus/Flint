use gpui::App;

use crate::{QueryHistory, normalize_action_query};

#[test]
fn spaces_around_a_query_are_ignored() {
    assert_eq!(normalize_action_query("  editor \t "), "editor");
}

#[gpui::test]
fn a_repeated_query_is_recalled_once_as_the_newest(cx: &mut App) {
    let mut history = QueryHistory {
        history: Some(["alpha", "beta"].map(str::to_string).into()),
        cursor: None,
        prefix: None,
    };
    history.add("alpha".to_string(), cx);
    assert_eq!(history.previous("", cx), Some("alpha"));
    assert_eq!(history.previous("alpha", cx), Some("beta"));
    assert_eq!(history.previous("beta", cx), None);
}
