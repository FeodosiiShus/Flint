use std::path::Path;

use git::status::{FileStatus, StatusCode, TrackedStatus, UnmergedStatus, UnmergedStatusCode};
use gpui::{
    Bounds, Modifiers, ScrollDelta, ScrollWheelEvent, TestAppContext, VisualTestContext, point, px,
};
use project::{FakeFs, Fs as _};
use serde_json::json;
use settings::{DiffViewStyle, SettingsStore};
use ui::Color;
use util::path;
use workspace::MultiWorkspace;

use super::*;
use crate::project_diff::ProjectDiff;

const LARGE_CHANGE_COUNT: usize = 200;
const ROW_SELECTOR_PREFIX: &str = "git_changes_entry_";

fn init_test(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let store = SettingsStore::test(cx);
        cx.set_global(store);
        cx.update_global::<SettingsStore, _>(|store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.editor.diff_view_style = Some(DiffViewStyle::Unified);
            });
        });
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        editor::init(cx);
        crate::init(cx);
    });
}

async fn open_changes_panel<'a>(
    file_names: &[String],
    cx: &'a mut TestAppContext,
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    let mut tree = serde_json::Map::new();
    tree.insert(".git".to_string(), json!({}));
    for file_name in file_names {
        tree.insert(file_name.clone(), json!("after\n"));
    }
    fs.insert_tree(path!("/project"), serde_json::Value::Object(tree))
        .await;
    let head = file_names
        .iter()
        .map(|file_name| (file_name.as_str(), "before\n".to_string()))
        .collect::<Vec<_>>();
    fs.set_head_and_index_for_repo(Path::new(path!("/project/.git")), &head);
    let project = Project::test(fs, [Path::new(path!("/project"))], cx).await;
    project
        .update(cx, |project, cx| project.git_scans_complete(cx))
        .await;

    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace =
        multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
    workspace.update_in(cx, |workspace, window, cx| {
        let panel = ChangesPanel::new(workspace, window, cx);
        workspace.add_panel(panel, window, cx);
        workspace.open_panel::<ChangesPanel>(window, cx);
    });
    cx.run_until_parked();
    (workspace, cx)
}

fn rendered_rows(cx: &mut VisualTestContext) -> Vec<(String, Bounds<Pixels>)> {
    let mut rows = cx.debug_bounds_with_prefix(ROW_SELECTOR_PREFIX);
    rows.sort_by(|(_, first), (_, second)| {
        f32::from(first.top()).total_cmp(&f32::from(second.top()))
    });
    rows
}

fn click_row(file_name: &str, cx: &mut VisualTestContext) {
    let selector = format!("{ROW_SELECTOR_PREFIX}{file_name}");
    let rows = rendered_rows(cx);
    let (_, bounds) = rows
        .iter()
        .find(|(name, _)| *name == selector)
        .unwrap_or_else(|| panic!("{selector} is rendered; found {rows:?}"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

fn file_shown_in_diff(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    workspace.read_with(cx, |workspace, cx| {
        let item = workspace.active_item(cx)?;
        item.act_as::<ProjectDiff>(cx)?;
        item.project_path(cx)
            .map(|project_path| project_path.path.as_unix_str().to_string())
    })
}

fn numbered_file_names(count: usize) -> Vec<String> {
    (0..count)
        .map(|index| format!("file-{index:04}.txt"))
        .collect()
}

#[test]
fn the_list_is_ordered_as_designed() {
    use git::status::StatusCode::{Added, Deleted, Modified};
    let entry = |path: &str, status_code: git::status::StatusCode| StatusEntry {
        repo_path: RepoPath::new(path).expect("a relative path"),
        status: FileStatus::Tracked(git::status::TrackedStatus {
            index_status: status_code,
            worktree_status: git::status::StatusCode::Unmodified,
        }),
        diff_stat: None,
        staged_diff_stat: None,
        unstaged_diff_stat: None,
    };
    let mut entries = [
        entry(".agents/references/variables.md", Modified),
        entry("packages/ui/src/button.module.css", Modified),
        entry("packages/ui/src/button.test.tsx", Added),
        entry("packages/ui/src/button.tsx", Modified),
        entry("packages/ui/src/old-button.css", Deleted),
    ];
    entries.sort_by(|first, second| list_order(first).cmp(&list_order(second)));
    let names = entries
        .iter()
        .filter_map(|entry| entry.repo_path.as_unix_str().rsplit('/').next())
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        [
            "button.tsx",
            "button.module.css",
            "button.test.tsx",
            "variables.md",
            "old-button.css"
        ]
    );
}

#[gpui::test]
async fn numbers_in_file_names_and_folders_are_ordered_by_value(cx: &mut TestAppContext) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        path!("/project"),
        json!({
            ".git": {},
            "f10.txt": "after\n",
            "f2.txt": "after\n",
            "f1.txt": "after\n",
            "v10": {
                "f10.txt": "after\n",
                "f2.txt": "after\n",
                "f1.txt": "after\n",
            },
            "v2": {
                "f10.txt": "after\n",
                "f2.txt": "after\n",
                "f1.txt": "after\n",
            },
        }),
    )
    .await;
    let head = [
        "f1.txt",
        "f2.txt",
        "f10.txt",
        "v2/f1.txt",
        "v2/f2.txt",
        "v2/f10.txt",
        "v10/f1.txt",
        "v10/f2.txt",
        "v10/f10.txt",
    ]
    .iter()
    .map(|file_name| (*file_name, "before\n".to_string()))
    .collect::<Vec<_>>();
    fs.set_head_and_index_for_repo(Path::new(path!("/project/.git")), &head);
    let project = Project::test(fs, [Path::new(path!("/project"))], cx).await;
    project
        .update(cx, |project, cx| project.git_scans_complete(cx))
        .await;

    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace =
        multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
    workspace.update_in(cx, |workspace, window, cx| {
        let panel = ChangesPanel::new(workspace, window, cx);
        workspace.add_panel(panel, window, cx);
        workspace.open_panel::<ChangesPanel>(window, cx);
    });
    cx.run_until_parked();

    let listed = rendered_rows(cx)
        .iter()
        .map(|(name, _)| {
            name.strip_prefix(ROW_SELECTOR_PREFIX)
                .unwrap_or(name)
                .to_string()
        })
        .collect::<Vec<_>>();
    assert_eq!(
        listed,
        [
            "f1.txt",
            "f2.txt",
            "f10.txt",
            "v2/f1.txt",
            "v2/f2.txt",
            "v2/f10.txt",
            "v10/f1.txt",
            "v10/f2.txt",
            "v10/f10.txt",
        ]
    );
}

#[test]
fn folder_labels_keep_at_most_two_short_folders() {
    assert_eq!(folder_label(""), "");
    assert_eq!(folder_label("src"), "src");
    assert_eq!(folder_label("packages/ui/src"), "ui/src");
    assert_eq!(
        folder_label(".agents/skills/css-best-practices/references"),
        "references"
    );
}

#[gpui::test]
async fn the_options_menu_offers_no_side_the_window_cannot_go_to(cx: &mut TestAppContext) {
    let (_workspace, cx) = open_changes_panel(&numbered_file_names(1), cx).await;

    let options = cx
        .debug_bounds("tool_window_options_left")
        .expect("Changes has the options button in the row of its side");
    cx.simulate_click(options.center(), Modifiers::none());
    cx.run_until_parked();

    assert!(cx.debug_bounds("MENU_ITEM-Hide").is_some());
    assert!(cx.debug_bounds("MENU_ITEM-Dock Left").is_some());
    for entry in ["MENU_ITEM-Dock Right", "MENU_ITEM-Dock Bottom"] {
        assert_eq!(cx.debug_bounds(entry), None, "{entry} would do nothing");
    }
}

#[gpui::test]
async fn clicking_a_file_row_opens_its_diff(cx: &mut TestAppContext) {
    let file_names = numbered_file_names(3);
    let (workspace, cx) = open_changes_panel(&file_names, cx).await;
    assert_eq!(file_shown_in_diff(&workspace, cx), None);

    click_row("file-0002.txt", cx);
    assert_eq!(
        file_shown_in_diff(&workspace, cx).as_deref(),
        Some("file-0002.txt")
    );

    click_row("file-0001.txt", cx);
    assert_eq!(
        file_shown_in_diff(&workspace, cx).as_deref(),
        Some("file-0001.txt")
    );
}

fn selected_file(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    workspace.read_with(cx, |workspace, cx| {
        let panel = workspace.panel::<ChangesPanel>(cx)?;
        panel
            .read(cx)
            .selected
            .as_ref()
            .map(|repo_path| repo_path.as_unix_str().to_string())
    })
}

#[gpui::test]
async fn clicking_a_file_without_changed_lines_goes_to_its_row_and_keeps_it_selected(
    cx: &mut TestAppContext,
) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        path!("/project"),
        json!({
            ".git": {},
            "crlf.txt": "one\ntwo\n",
            "empty.txt": "new line\n",
        }),
    )
    .await;
    fs.set_head_and_index_for_repo(
        Path::new(path!("/project/.git")),
        &[
            ("crlf.txt", "one\r\ntwo\r\n".to_string()),
            ("empty.txt", String::new()),
        ],
    );
    let project = Project::test(fs.clone(), [Path::new(path!("/project"))], cx).await;
    project
        .update(cx, |project, cx| project.git_scans_complete(cx))
        .await;
    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace =
        multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
    workspace.update_in(cx, |workspace, window, cx| {
        let panel = ChangesPanel::new(workspace, window, cx);
        workspace.add_panel(panel, window, cx);
        workspace.open_panel::<ChangesPanel>(window, cx);
    });
    cx.run_until_parked();

    // crlf.txt has no lines to show, and empty.txt is the first file with
    // changed lines, so a click that misses crlf.txt ends up there.
    click_row("crlf.txt", cx);
    assert_eq!(
        file_shown_in_diff(&workspace, cx).as_deref(),
        Some("crlf.txt"),
        "a click on a file without changed lines goes to its row"
    );
    assert_eq!(
        selected_file(&workspace, cx).as_deref(),
        Some("crlf.txt"),
        "the clicked file stays selected in the list"
    );

    // A second click on another file with lines to show still works.
    click_row("empty.txt", cx);
    assert_eq!(
        file_shown_in_diff(&workspace, cx).as_deref(),
        Some("empty.txt")
    );
    assert_eq!(selected_file(&workspace, cx).as_deref(), Some("empty.txt"));
}

#[gpui::test]
async fn a_long_change_list_renders_only_the_rows_in_view_and_stays_clickable(
    cx: &mut TestAppContext,
) {
    let file_names = numbered_file_names(LARGE_CHANGE_COUNT);
    let last_file = file_names.last().expect("there are changed files").clone();
    let (workspace, cx) = open_changes_panel(&file_names, cx).await;
    let window_height = cx.update(|window, _| window.viewport_size().height);

    let rows = rendered_rows(cx);
    let (first_name, first_bounds) = rows.first().expect("rows are rendered");
    assert_eq!(first_name, &format!("{ROW_SELECTOR_PREFIX}file-0000.txt"));
    let visible_capacity = (window_height / first_bounds.size.height).ceil() as usize + 1;
    assert!(
        rows.len() <= visible_capacity,
        "{} rows are rendered where {visible_capacity} fit",
        rows.len()
    );
    assert!(rows.iter().all(|(_, bounds)| bounds.top() < window_height));

    cx.simulate_event(ScrollWheelEvent {
        position: first_bounds.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-1_000_000.))),
        ..Default::default()
    });
    cx.run_until_parked();

    let rows = rendered_rows(cx);
    assert!(rows.len() <= visible_capacity, "{}", rows.len());
    let (last_name, _) = rows.last().expect("rows are rendered after scrolling");
    assert_eq!(last_name, &format!("{ROW_SELECTOR_PREFIX}{last_file}"));

    click_row(&last_file, cx);
    assert_eq!(
        file_shown_in_diff(&workspace, cx).as_deref(),
        Some(last_file.as_str())
    );
}

fn tracked(index_status: StatusCode, worktree_status: StatusCode) -> FileStatus {
    FileStatus::Tracked(TrackedStatus {
        index_status,
        worktree_status,
    })
}

fn unmerged() -> FileStatus {
    FileStatus::Unmerged(UnmergedStatus {
        first_head: UnmergedStatusCode::Added,
        second_head: UnmergedStatusCode::Updated,
    })
}

#[test]
fn a_status_has_the_letter_and_color_of_its_kind() {
    use StatusCode::{Added, Copied, Deleted, Modified, Renamed, TypeChanged, Unmodified};
    let cases = [
        (FileStatus::Untracked, "U", Color::Success),
        (unmerged(), "!", Color::Error),
        (tracked(Added, Unmodified), "A", Color::Success),
        (tracked(Unmodified, Added), "A", Color::Success),
        (tracked(Deleted, Unmodified), "D", Color::Deleted),
        (tracked(Unmodified, Deleted), "D", Color::Deleted),
        (tracked(Modified, Unmodified), "M", Color::Modified),
        (tracked(Unmodified, Modified), "M", Color::Modified),
        (tracked(Renamed, Unmodified), "M", Color::Modified),
        (tracked(Unmodified, Copied), "M", Color::Modified),
        (tracked(TypeChanged, Unmodified), "M", Color::Modified),
        // A file added to the index and deleted again is still new.
        (tracked(Added, Deleted), "A", Color::Success),
    ];
    for (status, letter, color) in cases {
        assert_eq!(status_letter(status), letter, "{status:?}");
        assert_eq!(status_color(status), color, "{status:?}");
    }
}

#[gpui::test]
async fn a_file_that_the_project_scan_excludes_leaves_the_list_when_it_is_removed(
    cx: &mut TestAppContext,
) {
    let (workspace, cx) = open_changes_panel(&numbered_file_names(1), cx).await;
    let fs = workspace.read_with(cx, |workspace, cx| {
        workspace.project().read(cx).fs().as_fake()
    });
    let row = format!("{ROW_SELECTOR_PREFIX}.DS_Store");
    let listed =
        |cx: &mut VisualTestContext| rendered_rows(cx).iter().any(|(name, _)| *name == row);

    fs.insert_file(path!("/project/.DS_Store"), b"\0\0\0\x01Bud1".to_vec())
        .await;
    cx.run_until_parked();
    assert!(listed(cx), "{:?}", rendered_rows(cx));

    fs.remove_file(Path::new(path!("/project/.DS_Store")), Default::default())
        .await
        .expect("the file is removed");
    cx.run_until_parked();
    assert!(!listed(cx), "{:?}", rendered_rows(cx));
}

#[gpui::test]
async fn a_binary_file_alone_does_not_make_the_diff_say_that_nothing_changed(
    cx: &mut TestAppContext,
) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(path!("/project"), json!({ ".git": {} }))
        .await;
    fs.insert_file(path!("/project/.DS_Store"), b"\0\0\0\x01Bud1".to_vec())
        .await;
    fs.set_head_and_index_for_repo(Path::new(path!("/project/.git")), &[]);
    let project = Project::test(fs, [Path::new(path!("/project"))], cx).await;
    project
        .update(cx, |project, cx| project.git_scans_complete(cx))
        .await;
    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace =
        multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
    workspace.update_in(cx, |workspace, window, cx| {
        let panel = ChangesPanel::new(workspace, window, cx);
        workspace.add_panel(panel, window, cx);
        workspace.open_panel::<ChangesPanel>(window, cx);
    });
    cx.run_until_parked();

    click_row(".DS_Store", cx);

    assert!(cx.debug_bounds("diff_changes_not_shown").is_some());
    assert_eq!(cx.debug_bounds("diff_no_changes"), None);
}

const CHANGED_FILE: &str = "file-0000.txt";

#[gpui::test]
async fn the_loading_state_ends_when_a_clean_repository_finishes_its_first_scan(
    cx: &mut TestAppContext,
) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        path!("/project"),
        json!({
            ".git": {},
            "file.txt": "same\n",
        }),
    )
    .await;
    fs.set_head_and_index_for_repo(
        Path::new(path!("/project/.git")),
        &[("file.txt", "same\n".to_string())],
    );
    let project = Project::test(fs, [Path::new(path!("/project"))], cx).await;
    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace =
        multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
    let panel = workspace.update_in(cx, |workspace, window, cx| {
        let panel = ChangesPanel::new(workspace, window, cx);
        workspace.add_panel(panel.clone(), window, cx);
        workspace.open_panel::<ChangesPanel>(window, cx);
        panel
    });

    project
        .update(cx, |project, cx| project.git_scans_complete(cx))
        .await;
    cx.run_until_parked();

    assert!(!panel.read_with(cx, |panel, _| panel.loading));
    assert!(cx.debug_bounds("git-changes-loading-view").is_none());
}

#[gpui::test]
async fn an_index_write_error_leaves_the_changes_list_alone(cx: &mut TestAppContext) {
    let file_names = numbered_file_names(1);
    let (workspace, cx) = open_changes_panel(&file_names, cx).await;
    assert_eq!(rendered_rows(cx).len(), 1);
    let git_store = workspace.read_with(cx, |workspace, cx| {
        workspace.project().read(cx).git_store().clone()
    });
    git_store.update(cx, |_, cx| {
        cx.emit(GitStoreEvent::IndexWriteError(anyhow::anyhow!(
            "could not write the index"
        )));
    });
    cx.run_until_parked();
    assert_eq!(rendered_rows(cx).len(), 1);
}

#[gpui::test]
async fn a_scan_error_is_reported_and_the_list_returns_when_scanning_recovers(
    cx: &mut TestAppContext,
) {
    let file_names = numbered_file_names(1);
    let (workspace, cx) = open_changes_panel(&file_names, cx).await;
    let repository = repository_of(
        &workspace.read_with(cx, |workspace, _| workspace.project().clone()),
        cx,
    );
    repository.update(cx, |_, cx| {
        cx.emit(RepositoryEvent::ScanError(Some(
            "index file smaller than expected".into(),
        )));
    });
    cx.run_until_parked();
    assert!(rendered_rows(cx).is_empty());

    repository.update(cx, |_, cx| cx.emit(RepositoryEvent::ScanError(None)));
    cx.run_until_parked();
    assert_eq!(rendered_rows(cx).len(), 1);
}

#[gpui::test]
async fn a_scan_error_goes_away_with_the_repository_it_came_from(cx: &mut TestAppContext) {
    let file_names = numbered_file_names(1);
    let (workspace, cx) = open_changes_panel(&file_names, cx).await;
    let project = workspace.read_with(cx, |workspace, _| workspace.project().clone());
    let repository = repository_of(&project, cx);
    repository.update(cx, |_, cx| {
        cx.emit(RepositoryEvent::ScanError(Some(
            "index file smaller than expected".into(),
        )));
    });
    cx.run_until_parked();

    let fs = project.read_with(cx, |project, _| project.fs().clone());
    fs.remove_dir(
        Path::new(path!("/project/.git")),
        fs::RemoveOptions {
            recursive: true,
            ignore_if_not_exists: false,
        },
    )
    .await
    .expect("the git directory is removed");
    cx.run_until_parked();

    workspace.read_with(cx, |workspace, cx| {
        let panel = workspace
            .panel::<ChangesPanel>(cx)
            .expect("the panel is added");
        let panel = panel.read(cx);
        assert!(panel.repository.is_none());
        assert_eq!(panel.scan_error, None);
    });
}

/// The Changes panel over one modified file, in a project that gets no more file events, as
/// when the system drops those of the git directory.
async fn open_one_change_without_file_events(
    cx: &mut TestAppContext,
) -> (Entity<project::Project>, &mut VisualTestContext) {
    let (workspace, cx) = open_changes_panel(&numbered_file_names(1), cx).await;
    click_row(CHANGED_FILE, cx);
    let project = workspace.read_with(cx, |workspace, _| workspace.project().clone());
    project
        .read_with(cx, |project, _| project.fs().as_fake())
        .pause_events();
    (project, cx)
}

fn repository_of(
    project: &Entity<project::Project>,
    cx: &mut VisualTestContext,
) -> Entity<project::git_store::Repository> {
    project
        .read_with(cx, |project, cx| project.active_repository(cx))
        .expect("the project has a repository")
}

fn staging_of_changed_file(
    project: &Entity<project::Project>,
    cx: &mut VisualTestContext,
) -> Option<git::status::StageStatus> {
    repository_of(project, cx).read_with(cx, |repository, _| {
        let path = git::repository::repo_path(CHANGED_FILE);
        repository
            .status_for_path(&path)
            .map(|entry| entry.status.staging())
    })
}

async fn committed_side_of_changed_file(
    project: &Entity<project::Project>,
    cx: &mut VisualTestContext,
) -> Entity<buffer_diff::BufferDiff> {
    let buffer = project
        .update(cx, |project, cx| {
            project.open_local_buffer(path!("/project/file-0000.txt"), cx)
        })
        .await
        .expect("the file opens");
    project
        .update(cx, |project, cx| project.open_uncommitted_diff(buffer, cx))
        .await
        .expect("the diff opens")
}

async fn stage_and_commit(project: &Entity<project::Project>, cx: &mut VisualTestContext) {
    let repository = repository_of(project, cx);
    repository
        .update(cx, |repository, cx| {
            let path = git::repository::repo_path(CHANGED_FILE);
            repository.stage_entries(vec![path], cx)
        })
        .await
        .expect("the file is staged");
    repository
        .update(cx, |repository, cx| {
            repository.commit(
                "change".into(),
                None,
                Default::default(),
                askpass::AskPassDelegate::new(&mut cx.to_async(), |_, _, _| {}),
                cx,
            )
        })
        .await
        .expect("the commit job runs")
        .expect("the file is committed");
    cx.run_until_parked();
}

#[gpui::test]
async fn staging_a_hunk_in_the_diff_updates_the_list_without_file_events(cx: &mut TestAppContext) {
    let (project, cx) = open_one_change_without_file_events(cx).await;

    cx.dispatch_action(git::StageAndNext);
    cx.run_until_parked();

    assert_eq!(
        staging_of_changed_file(&project, cx),
        Some(git::status::StageStatus::Staged)
    );
}

#[gpui::test]
async fn staging_a_file_updates_the_list_without_file_events(cx: &mut TestAppContext) {
    let (project, cx) = open_one_change_without_file_events(cx).await;

    repository_of(&project, cx)
        .update(cx, |repository, cx| {
            let path = git::repository::repo_path(CHANGED_FILE);
            repository.stage_entries(vec![path], cx)
        })
        .await
        .expect("the file is staged");
    cx.run_until_parked();

    assert_eq!(
        staging_of_changed_file(&project, cx),
        Some(git::status::StageStatus::Staged)
    );
}

#[gpui::test]
async fn a_commit_moves_the_diff_base_without_file_events(cx: &mut TestAppContext) {
    let (project, cx) = open_one_change_without_file_events(cx).await;
    let diff = committed_side_of_changed_file(&project, cx).await;

    stage_and_commit(&project, cx).await;

    let base = diff.read_with(cx, |diff, cx| diff.base_text_string(cx));
    assert_eq!(base.as_deref(), Some("after\n"));
}

#[gpui::test]
async fn a_reset_moves_the_diff_base_back_without_file_events(cx: &mut TestAppContext) {
    let (project, cx) = open_one_change_without_file_events(cx).await;
    let diff = committed_side_of_changed_file(&project, cx).await;
    let fs = project.read_with(cx, |project, _| project.fs().as_fake());
    fs.unpause_events_and_flush();
    stage_and_commit(&project, cx).await;
    let base = diff.read_with(cx, |diff, cx| diff.base_text_string(cx));
    assert_eq!(base.as_deref(), Some("after\n"));
    fs.pause_events();

    repository_of(&project, cx)
        .update(cx, |repository, cx| {
            repository.reset("HEAD~1".into(), git::repository::ResetMode::Soft, cx)
        })
        .await
        .expect("the reset job runs")
        .expect("the commit is undone");
    cx.run_until_parked();

    let base = diff.read_with(cx, |diff, cx| diff.base_text_string(cx));
    assert_eq!(base.as_deref(), Some("before\n"));
}
