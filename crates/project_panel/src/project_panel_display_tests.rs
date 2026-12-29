mod drag_to_blank_area;
mod removal_prompt;

use super::*;
use crate::project_panel_behavior_tests::{open_panel_with_tree, select_entry, simple_tree};
use crate::project_panel_tests::init_test;
use git::status::TrackedSummary;
use gpui::{TestAppContext, VisualTestContext, hsla};
use serde_json::json;
use settings::{ProjectPanelSortOrder, SettingsStore};
use ui::Color;
use util::rel_path::rel_path;

fn summary(
    index: TrackedSummary,
    worktree: TrackedSummary,
    conflict: usize,
    untracked: usize,
) -> GitSummary {
    GitSummary {
        index,
        worktree,
        conflict,
        untracked,
        count: 0,
    }
}

fn update_panel_settings(
    cx: &mut VisualTestContext,
    update: impl FnOnce(&mut settings::ProjectPanelSettingsContent),
) {
    cx.update_global::<SettingsStore, _>(|store, cx| {
        store.update_user_settings(cx, |settings| {
            update(settings.project_panel.get_or_insert_default())
        });
    });
    cx.run_until_parked();
}

#[gpui::test]
fn the_git_letter_shows_the_most_urgent_change(cx: &mut TestAppContext) {
    init_test(cx);
    let clean = TrackedSummary::UNCHANGED;
    let added = TrackedSummary::ADDED;
    let modified = TrackedSummary::MODIFIED;
    let deleted = TrackedSummary::DELETED;
    let both = TrackedSummary {
        added: 1,
        modified: 1,
        deleted: 1,
    };
    cx.update(|cx| {
        let waiting = ui::waiting_color(cx);
        for (status, expected) in [
            (summary(clean, clean, 0, 0), None),
            (summary(both, both, 1, 1), Some(("!", waiting))),
            (
                summary(deleted, modified, 0, 1),
                Some(("U", Color::Created)),
            ),
            (summary(clean, both, 0, 0), Some(("D", Color::Deleted))),
            (
                summary(deleted, modified, 0, 0),
                Some(("M", Color::Modified)),
            ),
            (summary(added, modified, 0, 0), Some(("M", Color::Modified))),
            (summary(clean, added, 0, 0), None),
            (summary(both, clean, 0, 0), Some(("D", Color::Deleted))),
            (
                summary(
                    TrackedSummary {
                        added: 1,
                        modified: 1,
                        deleted: 0,
                    },
                    clean,
                    0,
                    0,
                ),
                Some(("M", Color::Modified)),
            ),
            (summary(added, clean, 0, 0), Some(("A", Color::Created))),
        ] {
            assert_eq!(git_status_indicator(status, cx), expected, "{status:?}");
        }
    });
}

#[gpui::test]
fn a_directory_shows_changes_only_while_it_is_closed(cx: &mut TestAppContext) {
    init_test(cx);
    let changed = TrackedSummary {
        added: 1,
        modified: 1,
        deleted: 1,
    };
    let status = summary(TrackedSummary::UNCHANGED, changed, 1, 1);
    let open = directory_label_status(status, true);
    assert_eq!(open.worktree, TrackedSummary::UNCHANGED);
    assert_eq!(open.untracked, 0);
    assert_eq!(
        open.conflict, 1,
        "a conflict stays visible on the way to it"
    );

    let deleted_only = summary(TrackedSummary::UNCHANGED, TrackedSummary::DELETED, 0, 0);
    cx.update(|cx| {
        for (status, expected) in [
            (status, ui::waiting_color(cx)),
            (deleted_only, Color::Modified),
        ] {
            let closed = directory_label_status(status, false);
            assert_eq!(
                entry_git_aware_label_color(closed, false, false, cx),
                expected
            );
        }
    });
}

#[test]
fn diagnostic_counts_are_capped_at_99() {
    for (error_count, warning_count, errors, warnings) in [
        (0, 99, "0", "99"),
        (100, 3, "99+", "3"),
        (8, usize::MAX, "8", "99+"),
    ] {
        let count = DiagnosticCount {
            error_count,
            warning_count,
        };
        assert_eq!(count.capped_error_count(), errors);
        assert_eq!(count.capped_warning_count(), warnings);
    }
}

#[test]
fn the_selected_part_of_a_folded_path_stays_within_it() {
    let folded = |depth| FoldedAncestors {
        current_ancestor_depth: depth,
        ancestors: (1..=3).map(ProjectEntryId::from_usize).collect(),
    };
    for (depth, component) in [(0, "c"), (1, "b"), (2, "a"), (99, "a")] {
        assert_eq!(
            folded(depth).active_component("a/b/c").as_deref(),
            Some(component),
            "depth {depth}"
        );
    }
    assert_eq!(folded(0).active_component("only"), None);

    for (index, depth) in [(0, 2), (1, 1), (2, 0), (usize::MAX, 0)] {
        let mut ancestors = folded(1);
        assert_eq!(ancestors.set_active_index(index), depth != 1, "{index}");
        assert_eq!(ancestors.current_ancestor_depth, depth, "{index}");
    }
}

#[test]
fn a_drag_target_is_filled_over_marks_and_focus() {
    let colors = ItemColors {
        default: hsla(0.1, 0.2, 0.3, 1.),
        hover: hsla(0.2, 0.3, 0.4, 1.),
        drag_over: hsla(0.3, 0.4, 0.5, 1.),
        marked: hsla(0.4, 0.5, 0.6, 1.),
        focused: hsla(0.6, 0.7, 0.8, 1.),
    };
    let none = gpui::transparent_black();
    let border = Some(colors.focused);
    for (marked, dragged, border, fill, hover, outline) in [
        (false, true, None, colors.drag_over, colors.drag_over, none),
        (true, true, border, colors.drag_over, colors.drag_over, none),
        (false, false, None, none, colors.hover, none),
        (false, false, border, none, colors.hover, colors.focused),
        (
            true,
            false,
            border,
            colors.marked,
            colors.marked,
            colors.focused,
        ),
    ] {
        let pill = selection_pill_colors(&colors, marked, dragged, border);
        assert_eq!(
            (pill.background, pill.hover_background, pill.border),
            (fill, hover, outline),
            "marked: {marked}, dragged: {dragged}"
        );
    }
}

#[gpui::test]
async fn only_cut_entries_are_drawn_as_cut(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    let cut_paths = |cx: &mut VisualTestContext| {
        let mut paths = Vec::new();
        panel.update_in(cx, |panel, window, cx| {
            panel.for_each_visible_entry(0..100, window, cx, &mut |_, details, _, _| {
                if details.is_cut {
                    paths.push(details.filename);
                }
            });
        });
        paths
    };
    select_entry(&panel, "a.txt", cx);
    panel.update_in(cx, |panel, window, cx| panel.copy(&Copy, window, cx));
    assert!(cut_paths(cx).is_empty());
    panel.update_in(cx, |panel, window, cx| panel.cut(&Cut, window, cx));
    assert_eq!(cut_paths(cx), ["a.txt"]);
}

#[gpui::test]
async fn the_sort_order_setting_decides_how_letter_case_is_sorted(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(
        json!({"a.txt": "", "A.txt": "", "b.txt": "", "B.txt": ""}),
        cx,
    )
    .await;
    for (order, expected) in [
        (
            ProjectPanelSortOrder::Upper,
            ["A.txt", "B.txt", "a.txt", "b.txt"],
        ),
        (
            ProjectPanelSortOrder::Lower,
            ["a.txt", "b.txt", "A.txt", "B.txt"],
        ),
        (
            ProjectPanelSortOrder::Unicode,
            ["A.txt", "B.txt", "a.txt", "b.txt"],
        ),
    ] {
        update_panel_settings(cx, |settings| settings.sort_order = Some(order));
        let paths = panel.read_with(cx, |panel, _| {
            panel.state.visible_entries[0]
                .entries
                .iter()
                .skip(1)
                .map(|entry| entry.path.as_unix_str().to_string())
                .collect::<Vec<_>>()
        });
        assert_eq!(paths, expected, "{order:?}");
    }
}

#[test]
fn folders_that_are_not_loaded_yet_sort_with_folders() {
    let entry = |path: &str, kind| GitEntry {
        entry: Entry {
            id: ProjectEntryId::from_usize(0),
            kind,
            path: rel_path(path).into(),
            inode: 0,
            mtime: None,
            canonical_path: None,
            is_ignored: false,
            is_hidden: false,
            is_always_included: false,
            is_external: false,
            is_private: false,
            size: 0,
            char_bag: Default::default(),
            is_fifo: false,
        },
        git_summary: Default::default(),
    };
    let mut entries = vec![
        entry("a_file", EntryKind::File),
        entry("c_pending", EntryKind::PendingDir),
        entry("d_unloaded", EntryKind::UnloadedDir),
        entry("b_loaded", EntryKind::Dir),
    ];
    sort_worktree_entries(
        &mut entries,
        settings::ProjectPanelSortMode::DirectoriesFirst,
        ProjectPanelSortOrder::Default,
    );
    assert_eq!(
        entries
            .iter()
            .map(|entry| entry.path.as_unix_str())
            .collect::<Vec<_>>(),
        ["b_loaded", "c_pending", "d_unloaded", "a_file"]
    );
}

#[gpui::test]
async fn the_dock_settings_apply_to_the_panel(cx: &mut TestAppContext) {
    let (panel, _fs, cx) = open_panel_with_tree(simple_tree(), cx).await;
    let dock_state = |cx: &mut VisualTestContext| {
        panel.update_in(cx, |panel, window, cx| {
            (
                panel.position(window, cx),
                panel.icon(window, cx),
                panel.starts_open(window, cx),
            )
        })
    };
    let island = cx
        .debug_bounds("tool_window_left")
        .expect("the project panel is open in the left dock");
    assert_eq!(island.size.width, ui::SIDEBAR_WIDTH);
    assert_eq!(
        dock_state(cx),
        (DockPosition::Left, Some(IconName::FileTree), true)
    );
    panel.read_with(cx, |panel, _| {
        assert!(panel.position_is_valid(DockPosition::Right));
        assert!(!panel.position_is_valid(DockPosition::Bottom));
    });

    update_panel_settings(cx, |settings| {
        settings.dock = Some(DockSide::Right);
        settings.button = Some(false);
        settings.starts_open = Some(false);
    });
    assert_eq!(dock_state(cx), (DockPosition::Right, None, false));
}
