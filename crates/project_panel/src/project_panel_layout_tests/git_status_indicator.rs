use super::*;

macro_rules! git_status_indicator_case {
    ($name:ident, $status:expr, $expected:expr) => {
        #[gpui::test]
        async fn $name(cx: &mut TestAppContext) {
            init_test(cx);
            cx.update(|cx| {
                assert_eq!(git_status_indicator($status, cx), ($expected)(cx));
            });
        }
    };
}

git_status_indicator_case!(
    git_status_indicator_reports_conflict_first,
    {
        let mut status = GitSummary::CONFLICT;
        status.untracked = 2;
        status.worktree = TrackedSummary::MODIFIED;
        status.index = TrackedSummary::DELETED;
        status
    },
    |cx| Some(("!", ui::waiting_color(cx)))
);
git_status_indicator_case!(
    git_status_indicator_reports_untracked_second,
    {
        let mut status = GitSummary::UNTRACKED;
        status.worktree = TrackedSummary::MODIFIED;
        status.index = TrackedSummary::DELETED;
        status
    },
    |_| Some(("U", Color::Created))
);
git_status_indicator_case!(
    git_status_indicator_reports_worktree_deleted,
    worktree_summary(0, 0, 1),
    |_| Some(("D", Color::Deleted))
);
git_status_indicator_case!(
    git_status_indicator_reports_worktree_modified,
    worktree_summary(0, 1, 0),
    |_| Some(("M", Color::Modified))
);
git_status_indicator_case!(
    git_status_indicator_reports_index_deleted,
    index_summary(0, 0, 1),
    |_| Some(("D", Color::Deleted))
);
git_status_indicator_case!(
    git_status_indicator_reports_index_modified,
    index_summary(0, 1, 0),
    |_| Some(("M", Color::Modified))
);
git_status_indicator_case!(
    git_status_indicator_reports_index_added,
    index_summary(1, 0, 0),
    |_| Some(("A", Color::Created))
);
git_status_indicator_case!(
    git_status_indicator_returns_none_for_clean_entry,
    GitSummary::UNCHANGED,
    |_| None
);
git_status_indicator_case!(
    git_status_indicator_worktree_deleted_beats_worktree_modified,
    worktree_summary(1, 1, 1),
    |_| Some(("D", Color::Deleted))
);
git_status_indicator_case!(
    git_status_indicator_worktree_modified_beats_index_added,
    {
        let mut status = index_summary(1, 0, 0);
        status.worktree = TrackedSummary::MODIFIED;
        status
    },
    |_| Some(("M", Color::Modified))
);
git_status_indicator_case!(
    git_status_indicator_index_deleted_beats_index_modified,
    index_summary(1, 1, 1),
    |_| Some(("D", Color::Deleted))
);
git_status_indicator_case!(
    git_status_indicator_index_modified_beats_index_added,
    index_summary(1, 1, 0),
    |_| Some(("M", Color::Modified))
);
