use super::*;

macro_rules! git_indicator_cases {
    ($($name:ident: $status:expr, $expected:expr;)*) => {
        $(
            #[gpui::test]
            async fn $name(cx: &mut TestAppContext) {
                init_test(cx);
                cx.update(|cx| {
                    assert_eq!(git_status_indicator($status, cx), ($expected)(cx));
                });
            }
        )*
    };
}

git_indicator_cases! {
    git_indicator_empty_is_none: GitSummary::UNCHANGED, |_| None;
    git_indicator_conflict_only: status_summary(0, 1, TrackedSummary::UNCHANGED, TrackedSummary::UNCHANGED), |cx| Some(("!", ui::waiting_color(cx)));
    git_indicator_untracked_only: status_summary(1, 0, TrackedSummary::UNCHANGED, TrackedSummary::UNCHANGED), |_| Some(("U", Color::Created));
    git_indicator_worktree_added_is_none: status_summary(0, 0, TrackedSummary::ADDED, TrackedSummary::UNCHANGED), |_| None;
    git_indicator_worktree_modified: status_summary(0, 0, TrackedSummary::MODIFIED, TrackedSummary::UNCHANGED), |_| Some(("M", Color::Modified));
    git_indicator_worktree_deleted: status_summary(0, 0, TrackedSummary::DELETED, TrackedSummary::UNCHANGED), |_| Some(("D", Color::Deleted));
    git_indicator_index_added: status_summary(0, 0, TrackedSummary::UNCHANGED, TrackedSummary::ADDED), |_| Some(("A", Color::Created));
    git_indicator_index_modified: status_summary(0, 0, TrackedSummary::UNCHANGED, TrackedSummary::MODIFIED), |_| Some(("M", Color::Modified));
    git_indicator_index_deleted: status_summary(0, 0, TrackedSummary::UNCHANGED, TrackedSummary::DELETED), |_| Some(("D", Color::Deleted));
    git_indicator_conflict_beats_untracked: status_summary(2, 2, TrackedSummary::MODIFIED, TrackedSummary::ADDED), |cx| Some(("!", ui::waiting_color(cx)));
    git_indicator_untracked_beats_worktree_deleted: status_summary(1, 0, TrackedSummary::DELETED, TrackedSummary::ADDED), |_| Some(("U", Color::Created));
    git_indicator_worktree_deleted_beats_modified: status_summary(0, 0, TrackedSummary { added: 1, modified: 3, deleted: 1 }, TrackedSummary::ADDED), |_| Some(("D", Color::Deleted));
    git_indicator_worktree_modified_beats_index_deleted: status_summary(0, 0, TrackedSummary::MODIFIED, TrackedSummary::DELETED), |_| Some(("M", Color::Modified));
    git_indicator_index_deleted_beats_index_modified: status_summary(0, 0, TrackedSummary::UNCHANGED, TrackedSummary { added: 1, modified: 2, deleted: 1 }), |_| Some(("D", Color::Deleted));
    git_indicator_index_modified_beats_index_added: status_summary(0, 0, TrackedSummary::UNCHANGED, TrackedSummary { added: 3, modified: 1, deleted: 0 }), |_| Some(("M", Color::Modified));
    git_indicator_worktree_deleted_ignores_index_added: status_summary(0, 0, TrackedSummary::DELETED, TrackedSummary::ADDED), |_| Some(("D", Color::Deleted));
}
