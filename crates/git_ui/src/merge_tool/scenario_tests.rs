#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 2046 lines")
)]
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use editor::Editor;
use fs::RealFs;
use git::repository::repo_path;
use gpui::{
    Action, AnyWindowHandle, AppContext as _, Entity, TestAppContext, VisualTestContext,
    WindowHandle,
};
use language::Buffer;
use merge_diff::Side;
use project::{Project, git_store::Repository};
use serde_json::json;
use settings::SettingsStore;
use theme::LoadThemes;
use util::test::TempTree;
use workspace::{MultiWorkspace, Workspace};

use super::conflict_resolution::ConflictContext;
use super::conflicts_dialog::actions::ConflictsExtendSelectionDown;
use super::conflicts_dialog::test_driver::{OpenConflictsDialog, find_open_dialog};
use super::dialog_window::DialogWindowShell;
use super::merge_viewer::actions::{
    AcceptLeft, AcceptLeftSide, AcceptRight, AcceptRightSide, ApplyChanges, IgnoreLeftSide,
    IgnoreRightSide, SaveAndClose,
};
use super::single_file_merge::open_single_file_merge;
use super::{resolve_conflicts_after_pull, show_conflicts_dialog};
use crate::branch_operations::BranchContext;
use crate::branch_operations::integrate::{merge_into_current, rebase_current_onto};
use crate::branch_refs::RefTarget;
use crate::conflict_view::resolve_conflict;

const TICK: Duration = Duration::from_millis(20);
const TIMEOUT: Duration = Duration::from_secs(60);
const RENAMED_CONTENT: &str = "one\ntwo\nthree\nfour\nfive\n";

struct Versions {
    path: &'static str,
    base: Option<&'static str>,
    main: Option<&'static str>,
    feature: Option<&'static str>,
}

fn changed(
    path: &'static str,
    base: &'static str,
    main: &'static str,
    feature: &'static str,
) -> Versions {
    Versions {
        path,
        base: Some(base),
        main: Some(main),
        feature: Some(feature),
    }
}

fn versions(
    path: &'static str,
    base: Option<&'static str>,
    main: Option<&'static str>,
    feature: Option<&'static str>,
) -> Versions {
    Versions {
        path,
        base,
        main,
        feature,
    }
}

fn three_conflicts() -> [Versions; 3] {
    [
        changed("a.txt", "base a\n", "main a\n", "feature a\n"),
        changed("b.txt", "base b\n", "main b\n", "feature b\n"),
        changed("c.txt", "base c\n", "main c\n", "feature c\n"),
    ]
}

async fn git_output(directory: &Path, arguments: &[&str]) -> std::process::Output {
    util::command::new_command("git")
        .args(arguments)
        .current_dir(directory)
        .env("GIT_CONFIG_GLOBAL", "")
        .env("GIT_CONFIG_SYSTEM", "")
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_AUTHOR_DATE", "2020-01-01T00:00:00Z")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_DATE", "2020-01-01T00:00:00Z")
        .output()
        .await
        .expect("git runs")
}

async fn git_bytes(directory: &Path, arguments: &[&str]) -> Vec<u8> {
    let output = git_output(directory, arguments).await;
    assert!(
        output.status.success(),
        "git {arguments:?} failed: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

async fn git(directory: &Path, arguments: &[&str]) -> String {
    String::from_utf8_lossy(&git_bytes(directory, arguments).await)
        .trim()
        .to_string()
}

async fn git_stops_with_conflicts(directory: &Path, arguments: &[&str]) {
    let output = git_output(directory, arguments).await;
    assert!(
        !output.status.success(),
        "git {arguments:?} was expected to stop with conflicts"
    );
    assert!(!unmerged(directory).await.is_empty());
}

async fn unmerged(directory: &Path) -> Vec<String> {
    let listing = git_bytes(directory, &["ls-files", "--unmerged", "-z"]).await;
    let mut paths: Vec<String> = String::from_utf8(listing)
        .expect("the listing is UTF-8")
        .split('\0')
        .filter_map(|record| record.split_once('\t'))
        .map(|(_, path)| path.to_string())
        .collect();
    paths.dedup();
    paths
}

async fn staged(directory: &Path, path: &str) -> String {
    let revision = format!(":0:{path}");
    String::from_utf8(git_bytes(directory, &["cat-file", "blob", &revision]).await)
        .expect("the staged blob is UTF-8")
}

async fn is_tracked(directory: &Path, path: &str) -> bool {
    !git(directory, &["ls-files", "--", path]).await.is_empty()
}

async fn index_entry(directory: &Path, path: &str) -> String {
    git(directory, &["ls-files", "-s", "--", path]).await
}

fn disk(directory: &Path, path: &str) -> String {
    std::fs::read_to_string(directory.join(path)).expect("the file is readable")
}

fn write(directory: &Path, path: &str, content: &str) {
    let file = directory.join(path);
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).expect("the parent directory is created");
    }
    std::fs::write(file, content).expect("the file is written");
}

async fn assert_resolved(directory: &Path, path: &str, expected: &str) {
    assert_eq!(disk(directory, path), expected, "working tree of {path}");
    assert_eq!(staged(directory, path).await, expected, "index of {path}");
}

async fn initialize(directory: &Path) {
    std::fs::create_dir_all(directory).expect("the directory is created");
    git(directory, &["init", "-q", "-b", "main"]).await;
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.com"),
        ("commit.gpgsign", "false"),
        ("tag.gpgsign", "false"),
        ("core.hooksPath", "/dev/null"),
        ("core.autocrlf", "false"),
        ("core.symlinks", "true"),
        ("core.filemode", "true"),
        ("merge.conflictstyle", "merge"),
        ("rerere.enabled", "false"),
    ] {
        git(directory, &["config", key, value]).await;
    }
}

async fn commit_all(directory: &Path, message: &str) {
    git(directory, &["add", "-A"]).await;
    git(directory, &["commit", "-q", "--allow-empty", "-m", message]).await;
}

fn apply_version(directory: &Path, path: &str, content: Option<&str>) {
    match content {
        Some(content) => write(directory, path, content),
        None => {
            if directory.join(path).exists() {
                std::fs::remove_file(directory.join(path)).expect("the file is removed");
            }
        }
    }
}

async fn diverge(directory: &Path, files: &[Versions]) {
    initialize(directory).await;
    for file in files {
        apply_version(directory, file.path, file.base);
    }
    commit_all(directory, "base").await;
    git(directory, &["switch", "-q", "-c", "feature"]).await;
    for file in files {
        apply_version(directory, file.path, file.feature);
    }
    commit_all(directory, "feature").await;
    git(directory, &["switch", "-q", "main"]).await;
    for file in files {
        apply_version(directory, file.path, file.main);
    }
    commit_all(directory, "main").await;
}

async fn merge_conflicts(directory: &Path, files: &[Versions]) {
    diverge(directory, files).await;
    git_stops_with_conflicts(directory, &["merge", "feature"]).await;
}

fn new_directory(cx: &mut TestAppContext) -> (TempTree, PathBuf) {
    cx.executor().allow_parking();
    let directory = TempTree::new(json!({ "project": {} }));
    let root = directory.path().join("project");
    (directory, root)
}

struct Scenario {
    _directory: TempTree,
    root: PathBuf,
    window: WindowHandle<MultiWorkspace>,
    workspace: Entity<Workspace>,
    project: Entity<Project>,
    repository: Entity<Repository>,
    cx: VisualTestContext,
}

impl Scenario {
    async fn open(cx: &mut TestAppContext, directory: TempTree, root: PathBuf) -> Self {
        let roots = [root.clone()];
        Self::open_roots(cx, directory, &roots, root).await
    }

    async fn open_roots(
        cx: &mut TestAppContext,
        directory: TempTree,
        roots: &[PathBuf],
        root: PathBuf,
    ) -> Self {
        cx.update(|cx| {
            let settings_store = SettingsStore::test(cx);
            cx.set_global(settings_store);
            cx.set_global(db::AppDatabase::test_new());
            theme_settings::init(LoadThemes::JustBase, cx);
            editor::init(cx);
            crate::init(cx);
        });
        let project = Project::test(
            RealFs::new(None, cx.executor()),
            roots.iter().map(PathBuf::as_path),
            cx,
        )
        .await;
        project
            .update(cx, |project, cx| project.git_scans_complete(cx))
            .await;
        cx.run_until_parked();
        let repository = project
            .read_with(cx, |project, cx| {
                project
                    .repositories(cx)
                    .values()
                    .find(|repository| {
                        repository.read(cx).work_directory_abs_path.as_ref() == root.as_path()
                    })
                    .cloned()
            })
            .expect("the project has the repository");
        let window =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window
            .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
            .expect("the window is open");
        let visual_cx = VisualTestContext::from_window(window.into(), cx);
        Self {
            _directory: directory,
            root,
            window,
            workspace,
            project,
            repository,
            cx: visual_cx,
        }
    }

    fn conflict_context(&self) -> ConflictContext {
        ConflictContext {
            workspace: self.workspace.downgrade(),
            window: self.window.into(),
            repository: self.repository.clone(),
        }
    }

    async fn wait_until(&mut self, description: &str, mut reached: impl FnMut(&mut Self) -> bool) {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            self.cx.run_until_parked();
            if reached(self) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {description}"
            );
            let tick = self.cx.executor().timer(TICK);
            tick.await;
        }
    }

    async fn wait_until_nothing_is_unmerged(&mut self) {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            self.cx.run_until_parked();
            if unmerged(&self.root).await.is_empty() {
                return;
            }
            assert!(Instant::now() < deadline, "timed out waiting for the index");
            let tick = self.cx.executor().timer(TICK);
            tick.await;
        }
    }

    async fn wait_until_revision_is_gone(&mut self, revision: &str) {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            self.cx.run_until_parked();
            let found = git_output(&self.root, &["rev-parse", "-q", "--verify", revision]).await;
            if !found.status.success() {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {revision}"
            );
            let tick = self.cx.executor().timer(TICK);
            tick.await;
        }
    }

    fn dialog_windows(&self) -> usize {
        self.cx
            .windows()
            .into_iter()
            .filter(|window| window.downcast::<DialogWindowShell>().is_some())
            .count()
    }

    async fn wait_for_dialog(&mut self) -> OpenConflictsDialog {
        self.wait_until("the conflicts dialog", |scenario| {
            scenario.dialog_windows() == 1 && find_open_dialog(&mut scenario.cx).is_some()
        })
        .await;
        find_open_dialog(&mut self.cx).expect("the conflicts dialog is open")
    }

    async fn show_dialog(&mut self) -> OpenConflictsDialog {
        let context = self.conflict_context();
        self.cx.update(|_, cx| show_conflicts_dialog(context, cx));
        self.wait_for_dialog().await
    }

    async fn close(&mut self, dialog: &mut OpenConflictsDialog) {
        dialog.close();
        self.wait_until("the dialog to close", |scenario| {
            scenario.dialog_windows() == 0
        })
        .await;
    }

    async fn accept(&mut self, dialog: &mut OpenConflictsDialog, side: Side, resolved: &[&str]) {
        dialog.accept(side);
        self.wait_until("the accepted files", |_| {
            dialog.resolved_files() == resolved
        })
        .await;
    }

    fn dispatch_in(&mut self, window: AnyWindowHandle, action: impl Action) {
        let mut window_cx = VisualTestContext::from_window(window, &self.cx);
        window_cx.dispatch_action(action);
        window_cx.run_until_parked();
    }

    fn select_row(&mut self, dialog: &OpenConflictsDialog, row: usize) {
        let window = AnyWindowHandle::from(dialog.window);
        self.dispatch_in(window, menu::SelectFirst);
        for _ in 0..row {
            self.dispatch_in(window, menu::SelectNext);
        }
    }

    fn merge_window(&self, dialog: &OpenConflictsDialog) -> Option<AnyWindowHandle> {
        let dialog_window = AnyWindowHandle::from(dialog.window);
        self.cx.windows().into_iter().find(|window| {
            *window != dialog_window && window.downcast::<DialogWindowShell>().is_some()
        })
    }

    fn draw(&mut self, window: AnyWindowHandle) {
        let mut window_cx = VisualTestContext::from_window(window, &self.cx);
        window_cx.update(|window, cx| {
            window.simulate_next_frame(cx);
        });
        window_cx.run_until_parked();
    }

    async fn next_merge_window(
        &mut self,
        dialog: &OpenConflictsDialog,
        previous: Option<AnyWindowHandle>,
    ) -> AnyWindowHandle {
        self.wait_until("the merge window", |scenario| {
            scenario
                .merge_window(dialog)
                .is_some_and(|window| Some(window) != previous)
        })
        .await;
        let window = self.merge_window(dialog).expect("the merge window is open");
        self.draw(window);
        window
    }

    async fn open_manual_merge(&mut self, dialog: &mut OpenConflictsDialog) -> AnyWindowHandle {
        dialog.review();
        self.next_merge_window(dialog, None).await
    }

    async fn wait_until_merge_window_closes(&mut self, dialog: &OpenConflictsDialog) {
        self.wait_until("the merge window to close", |scenario| {
            scenario.merge_window(dialog).is_none()
        })
        .await;
    }

    fn start_banner_merge(&mut self, path: &str) {
        let workspace = self.workspace.downgrade();
        let repository = self.repository.clone();
        let path = repo_path(path);
        self.cx.update(|window, cx| {
            open_single_file_merge(workspace, repository, path, window, cx);
        });
    }

    async fn open_banner_merge(&mut self, path: &str) -> AnyWindowHandle {
        self.start_banner_merge(path);
        self.opened_banner_merge().await
    }

    async fn opened_banner_merge(&mut self) -> AnyWindowHandle {
        self.wait_until("the merge window", |scenario| {
            scenario.dialog_windows() == 1
        })
        .await;
        let window = self
            .cx
            .windows()
            .into_iter()
            .find(|window| window.downcast::<DialogWindowShell>().is_some())
            .expect("the merge window is open");
        self.draw(window);
        window
    }
}

async fn resolve_yours_theirs_and_both(scenario: &mut Scenario, dialog: &mut OpenConflictsDialog) {
    scenario.select_row(dialog, 1);
    scenario.accept(dialog, Side::Left, &["a.txt"]).await;
    scenario.select_row(dialog, 1);
    scenario
        .accept(dialog, Side::Right, &["a.txt", "b.txt"])
        .await;
    scenario.select_row(dialog, 1);
    let merge_window = scenario.open_manual_merge(dialog).await;
    scenario.dispatch_in(merge_window, AcceptLeftSide);
    scenario.dispatch_in(merge_window, AcceptRightSide);
    scenario.dispatch_in(merge_window, ApplyChanges);
    scenario.wait_until_merge_window_closes(dialog).await;
    scenario.close(dialog).await;
    scenario.wait_until_nothing_is_unmerged().await;
}

fn titles(yours: &str, theirs: &str) -> (String, String) {
    (yours.to_string(), theirs.to_string())
}

#[gpui::test]
async fn a_merge_resolves_yours_theirs_and_both_and_can_be_committed(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    merge_conflicts(&root, &three_conflicts()).await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;
    assert_eq!(
        dialog.column_titles(),
        titles("Yours (main)", "Theirs (feature)")
    );

    resolve_yours_theirs_and_both(&mut scenario, &mut dialog).await;

    assert_resolved(&root, "a.txt", "main a\n").await;
    assert_resolved(&root, "b.txt", "feature b\n").await;
    assert_resolved(&root, "c.txt", "main c\nfeature c\n").await;
    git(&root, &["commit", "-q", "--no-edit"]).await;
    assert_eq!(
        git(&root, &["show", "HEAD:c.txt"]).await,
        "main c\nfeature c"
    );
}

#[gpui::test]
async fn a_rebase_takes_yours_from_the_rebased_branch_and_can_be_continued(
    cx: &mut TestAppContext,
) {
    let (directory, root) = new_directory(cx);
    diverge(&root, &three_conflicts()).await;
    git(&root, &["switch", "-q", "feature"]).await;
    git_stops_with_conflicts(&root, &["rebase", "main"]).await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;
    assert_eq!(
        dialog.column_titles(),
        titles("Yours (feature)", "Theirs (main)")
    );

    resolve_yours_theirs_and_both(&mut scenario, &mut dialog).await;

    assert_resolved(&root, "a.txt", "feature a\n").await;
    assert_resolved(&root, "b.txt", "main b\n").await;
    assert_resolved(&root, "c.txt", "feature c\nmain c\n").await;
    git(&root, &["-c", "core.editor=true", "rebase", "--continue"]).await;
    assert_eq!(
        git(&root, &["symbolic-ref", "--short", "HEAD"]).await,
        "feature"
    );
    assert_eq!(git(&root, &["show", "HEAD:a.txt"]).await, "feature a");
}

#[gpui::test]
async fn a_cherry_pick_takes_yours_from_the_current_branch_and_can_be_continued(
    cx: &mut TestAppContext,
) {
    let (directory, root) = new_directory(cx);
    diverge(&root, &three_conflicts()).await;
    git_stops_with_conflicts(&root, &["cherry-pick", "feature"]).await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;
    assert_eq!(
        dialog.column_titles(),
        titles("Yours (main)", "Theirs (cherry-pick)")
    );

    resolve_yours_theirs_and_both(&mut scenario, &mut dialog).await;

    assert_resolved(&root, "a.txt", "main a\n").await;
    assert_resolved(&root, "b.txt", "feature b\n").await;
    assert_resolved(&root, "c.txt", "main c\nfeature c\n").await;
    git(
        &root,
        &["-c", "core.editor=true", "cherry-pick", "--continue"],
    )
    .await;
    assert_eq!(git(&root, &["log", "-1", "--format=%s"]).await, "feature");
}

#[gpui::test]
async fn a_revert_takes_yours_from_head_and_can_be_continued(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    initialize(&root).await;
    for version in ["base", "second", "third"] {
        for name in ["a", "b", "c"] {
            write(
                &root,
                &format!("{name}.txt"),
                &format!("{version} {name}\n"),
            );
        }
        commit_all(&root, version).await;
    }
    git_stops_with_conflicts(&root, &["revert", "--no-edit", "HEAD~1"]).await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;
    assert_eq!(dialog.column_titles(), titles("Yours (main)", "Theirs"));

    resolve_yours_theirs_and_both(&mut scenario, &mut dialog).await;

    assert_resolved(&root, "a.txt", "third a\n").await;
    assert_resolved(&root, "b.txt", "base b\n").await;
    assert_resolved(&root, "c.txt", "third c\nbase c\n").await;
    git(&root, &["-c", "core.editor=true", "revert", "--continue"]).await;
    assert_eq!(
        git(&root, &["log", "-1", "--format=%s"]).await,
        "Revert \"second\""
    );
}

#[gpui::test]
async fn a_stash_pop_takes_yours_from_the_branch_and_keeps_the_stash(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    initialize(&root).await;
    for name in ["a", "b", "c"] {
        write(&root, &format!("{name}.txt"), &format!("base {name}\n"));
    }
    commit_all(&root, "base").await;
    for name in ["a", "b", "c"] {
        write(&root, &format!("{name}.txt"), &format!("stash {name}\n"));
    }
    git(&root, &["stash", "push", "-q"]).await;
    for name in ["a", "b", "c"] {
        write(&root, &format!("{name}.txt"), &format!("main {name}\n"));
    }
    commit_all(&root, "main").await;
    git_stops_with_conflicts(&root, &["stash", "pop"]).await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;
    assert_eq!(dialog.column_titles(), titles("Yours (main)", "Theirs"));

    resolve_yours_theirs_and_both(&mut scenario, &mut dialog).await;

    assert_resolved(&root, "a.txt", "main a\n").await;
    assert_resolved(&root, "b.txt", "stash b\n").await;
    assert_resolved(&root, "c.txt", "main c\nstash c\n").await;
    assert_eq!(git(&root, &["stash", "list"]).await.lines().count(), 1);
}

#[gpui::test]
async fn a_merge_started_in_the_app_is_committed_by_accept_and_finish(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    diverge(&root, &[changed("a.txt", "base\n", "main\n", "feature\n")]).await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let context = BranchContext::new(scenario.workspace.downgrade(), scenario.repository.clone());
    scenario.cx.update(|window, cx| {
        merge_into_current(context, RefTarget::local("feature"), window, cx);
    });
    let mut dialog = scenario.wait_for_dialog().await;
    scenario.accept(&mut dialog, Side::Right, &["a.txt"]).await;

    dialog.accept_and_finish();
    scenario.wait_until_revision_is_gone("MERGE_HEAD").await;

    assert_resolved(&root, "a.txt", "feature\n").await;
    assert_eq!(
        git(&root, &["rev-list", "--parents", "-n1", "HEAD"])
            .await
            .split_whitespace()
            .count(),
        3
    );
    let message = git(&root, &["log", "-1", "--format=%B"]).await;
    assert!(message.starts_with("Merge branch"), "{message}");
    assert!(!message.contains("# Conflicts"), "{message}");
}

#[gpui::test]
async fn a_rebase_started_in_the_app_asks_at_every_stop_and_finishes(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    initialize(&root).await;
    write(&root, "a.txt", "base a\n");
    write(&root, "b.txt", "base b\n");
    commit_all(&root, "base").await;
    git(&root, &["switch", "-q", "-c", "feature"]).await;
    write(&root, "a.txt", "feature a\n");
    commit_all(&root, "first").await;
    write(&root, "b.txt", "feature b\n");
    commit_all(&root, "second").await;
    git(&root, &["switch", "-q", "main"]).await;
    write(&root, "a.txt", "main a\n");
    write(&root, "b.txt", "main b\n");
    commit_all(&root, "main").await;
    git(&root, &["switch", "-q", "feature"]).await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let context = BranchContext::new(scenario.workspace.downgrade(), scenario.repository.clone());
    scenario.cx.update(|window, cx| {
        rebase_current_onto(context, RefTarget::local("main"), window, cx);
    });
    let mut first_stop = scenario.wait_for_dialog().await;
    assert_eq!(first_stop.unresolved_files(), ["a.txt"]);
    scenario
        .accept(&mut first_stop, Side::Left, &["a.txt"])
        .await;

    first_stop.close();
    scenario
        .wait_until("the second stop", |scenario| {
            scenario.dialog_windows() == 1
                && find_open_dialog(&mut scenario.cx)
                    .is_some_and(|dialog| dialog.unresolved_files() == ["b.txt"])
        })
        .await;
    let mut second_stop = scenario.wait_for_dialog().await;
    scenario
        .accept(&mut second_stop, Side::Left, &["b.txt"])
        .await;
    scenario.close(&mut second_stop).await;
    scenario
        .wait_until("the rebase to finish", |scenario| {
            !scenario.root.join(".git/rebase-merge").exists()
        })
        .await;

    assert_eq!(
        git(&root, &["symbolic-ref", "--short", "HEAD"]).await,
        "feature"
    );
    assert_eq!(
        git(&root, &["rev-list", "--count", "main..feature"]).await,
        "2"
    );
    assert_resolved(&root, "a.txt", "feature a\n").await;
    assert_resolved(&root, "b.txt", "feature b\n").await;
}

#[gpui::test]
async fn a_file_they_deleted_is_kept_by_yours_and_removed_by_theirs(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    merge_conflicts(
        &root,
        &[
            versions("a.txt", Some("base a\n"), Some("edited a\n"), None),
            versions("b.txt", Some("base b\n"), Some("edited b\n"), None),
        ],
    )
    .await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;

    scenario.select_row(&dialog, 1);
    scenario.accept(&mut dialog, Side::Left, &["a.txt"]).await;
    scenario.select_row(&dialog, 1);
    scenario
        .accept(&mut dialog, Side::Right, &["a.txt", "b.txt"])
        .await;
    scenario.close(&mut dialog).await;
    scenario.wait_until_nothing_is_unmerged().await;

    assert_resolved(&root, "a.txt", "edited a\n").await;
    assert!(!root.join("b.txt").exists());
    assert!(!is_tracked(&root, "b.txt").await);
    git(&root, &["commit", "-q", "--no-edit"]).await;
}

#[gpui::test]
async fn a_file_you_deleted_stays_deleted_by_yours_and_returns_by_theirs(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    merge_conflicts(
        &root,
        &[
            versions("a.txt", Some("base a\n"), None, Some("edited a\n")),
            versions("b.txt", Some("base b\n"), None, Some("edited b\n")),
        ],
    )
    .await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;

    scenario.select_row(&dialog, 1);
    scenario.accept(&mut dialog, Side::Left, &["a.txt"]).await;
    scenario.select_row(&dialog, 1);
    scenario
        .accept(&mut dialog, Side::Right, &["a.txt", "b.txt"])
        .await;
    scenario.close(&mut dialog).await;
    scenario.wait_until_nothing_is_unmerged().await;

    assert!(!root.join("a.txt").exists());
    assert!(!is_tracked(&root, "a.txt").await);
    assert_resolved(&root, "b.txt", "edited b\n").await;
    git(&root, &["commit", "-q", "--no-edit"]).await;
}

#[gpui::test]
async fn files_added_on_both_sides_take_exactly_the_chosen_addition(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    merge_conflicts(
        &root,
        &[
            versions(
                "a.txt",
                None,
                Some("shared\nmain a\n"),
                Some("shared\nfeature a\n"),
            ),
            versions(
                "b.txt",
                None,
                Some("shared\nmain b\n"),
                Some("shared\nfeature b\n"),
            ),
        ],
    )
    .await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;

    scenario.select_row(&dialog, 1);
    scenario.accept(&mut dialog, Side::Left, &["a.txt"]).await;
    scenario.select_row(&dialog, 1);
    scenario
        .accept(&mut dialog, Side::Right, &["a.txt", "b.txt"])
        .await;
    scenario.close(&mut dialog).await;
    scenario.wait_until_nothing_is_unmerged().await;

    assert_resolved(&root, "a.txt", "shared\nmain a\n").await;
    assert_resolved(&root, "b.txt", "shared\nfeature b\n").await;
    git(&root, &["commit", "-q", "--no-edit"]).await;
}

#[gpui::test]
async fn renaming_one_file_two_ways_keeps_only_the_accepted_name(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    merge_conflicts(
        &root,
        &[
            versions("old.txt", Some(RENAMED_CONTENT), None, None),
            versions("main.txt", None, Some(RENAMED_CONTENT), None),
            versions("feature.txt", None, None, Some(RENAMED_CONTENT)),
        ],
    )
    .await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;
    assert_eq!(dialog.unresolved_files(), ["feature.txt", "main.txt"]);

    scenario
        .accept(&mut dialog, Side::Left, &["feature.txt", "main.txt"])
        .await;
    scenario.close(&mut dialog).await;
    scenario.wait_until_nothing_is_unmerged().await;

    assert_resolved(&root, "main.txt", RENAMED_CONTENT).await;
    assert!(!root.join("feature.txt").exists());
    git(&root, &["commit", "-q", "--no-edit"]).await;
    assert_eq!(git(&root, &["ls-files"]).await, "main.txt");
}

#[gpui::test]
async fn an_edit_of_a_renamed_file_is_accepted_under_the_new_name(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    merge_conflicts(
        &root,
        &[
            versions(
                "old.txt",
                Some(RENAMED_CONTENT),
                None,
                Some("one\nFEATURE\nthree\nfour\nfive\n"),
            ),
            versions(
                "new.txt",
                None,
                Some("one\nMAIN\nthree\nfour\nfive\n"),
                None,
            ),
        ],
    )
    .await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;
    assert_eq!(dialog.unresolved_files(), ["new.txt"]);

    scenario
        .accept(&mut dialog, Side::Right, &["new.txt"])
        .await;
    scenario.close(&mut dialog).await;
    scenario.wait_until_nothing_is_unmerged().await;

    assert_resolved(&root, "new.txt", "one\nFEATURE\nthree\nfour\nfive\n").await;
    assert!(!is_tracked(&root, "old.txt").await);
    git(&root, &["commit", "-q", "--no-edit"]).await;
}

#[gpui::test]
async fn binary_files_refuse_a_manual_merge_and_take_the_chosen_bytes(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    merge_conflicts(
        &root,
        &[
            changed("a.bin", "base\0a", "main\0a", "feature\0a"),
            changed("b.bin", "base\0b", "main\0b", "feature\0b"),
        ],
    )
    .await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;

    scenario.select_row(&dialog, 1);
    dialog.review();
    scenario
        .wait_until("the refusal", |scenario| scenario.cx.has_pending_prompt())
        .await;
    assert_eq!(
        scenario.cx.pending_prompt().map(|(title, _)| title),
        Some("Cannot Show Merge Dialog".to_string())
    );
    assert!(scenario.merge_window(&dialog).is_none());
    scenario.cx.simulate_prompt_answer("OK");
    scenario.select_row(&dialog, 1);
    dialog.accept(Side::Left);
    scenario
        .wait_until("the first file", |_| dialog.unresolved_files() == ["b.bin"])
        .await;
    scenario.select_row(&dialog, 1);
    dialog.accept(Side::Right);
    scenario
        .wait_until("the dialog to close", |scenario| {
            scenario.dialog_windows() == 0
        })
        .await;
    scenario.wait_until_nothing_is_unmerged().await;

    assert_resolved(&root, "a.bin", "main\0a").await;
    assert_resolved(&root, "b.bin", "feature\0b").await;
    git(&root, &["commit", "-q", "--no-edit"]).await;
}

#[cfg(unix)]
fn link(directory: &Path, path: &str, target: &str) {
    let link_path = directory.join(path);
    if link_path.symlink_metadata().is_ok() {
        std::fs::remove_file(&link_path).expect("the old link is removed");
    }
    std::os::unix::fs::symlink(target, link_path).expect("the link is created");
}

#[cfg(unix)]
#[gpui::test]
async fn a_symlink_conflict_retargets_the_link_and_leaves_every_target_alone(
    cx: &mut TestAppContext,
) {
    let (directory, root) = new_directory(cx);
    initialize(&root).await;
    for name in ["a", "b", "c"] {
        write(&root, &format!("{name}.txt"), &format!("{name}\n"));
    }
    link(&root, "link", "a.txt");
    commit_all(&root, "base").await;
    git(&root, &["switch", "-q", "-c", "feature"]).await;
    link(&root, "link", "c.txt");
    commit_all(&root, "feature").await;
    git(&root, &["switch", "-q", "main"]).await;
    link(&root, "link", "b.txt");
    commit_all(&root, "main").await;
    git_stops_with_conflicts(&root, &["merge", "feature"]).await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;

    dialog.accept(Side::Right);
    scenario
        .wait_until("the dialog to close", |scenario| {
            scenario.dialog_windows() == 0
        })
        .await;
    scenario.wait_until_nothing_is_unmerged().await;

    assert_eq!(
        std::fs::read_link(root.join("link")).expect("the link is readable"),
        PathBuf::from("c.txt")
    );
    assert_eq!(staged(&root, "link").await, "c.txt");
    assert!(index_entry(&root, "link").await.starts_with("120000 "));
    assert_eq!(disk(&root, "b.txt"), "b\n");
    assert_eq!(disk(&root, "c.txt"), "c\n");
}

#[cfg(unix)]
fn make_executable(directory: &Path, path: &str) {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(directory.join(path), std::fs::Permissions::from_mode(0o755))
        .expect("the mode is changed");
}

#[cfg(unix)]
async fn same_content_added_with_different_modes(directory: &Path, extra: &[Versions]) {
    initialize(directory).await;
    for file in extra {
        apply_version(directory, file.path, file.base);
    }
    commit_all(directory, "base").await;
    git(directory, &["switch", "-q", "-c", "feature"]).await;
    for file in extra {
        apply_version(directory, file.path, file.feature);
    }
    write(directory, "tool", "run\n");
    make_executable(directory, "tool");
    commit_all(directory, "feature").await;
    git(directory, &["switch", "-q", "main"]).await;
    for file in extra {
        apply_version(directory, file.path, file.main);
    }
    write(directory, "tool", "run\n");
    commit_all(directory, "main").await;
    git_stops_with_conflicts(directory, &["merge", "feature"]).await;
}

#[cfg(unix)]
#[gpui::test]
async fn accepting_content_keeps_a_mode_change_made_on_your_side(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    initialize(&root).await;
    write(&root, "tool", "base\n");
    commit_all(&root, "base").await;
    git(&root, &["switch", "-q", "-c", "feature"]).await;
    write(&root, "tool", "feature\n");
    commit_all(&root, "feature").await;
    git(&root, &["switch", "-q", "main"]).await;
    write(&root, "tool", "main\n");
    make_executable(&root, "tool");
    commit_all(&root, "main").await;
    git_stops_with_conflicts(&root, &["merge", "feature"]).await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;

    scenario.accept(&mut dialog, Side::Right, &["tool"]).await;
    scenario.close(&mut dialog).await;
    scenario.wait_until_nothing_is_unmerged().await;

    assert_resolved(&root, "tool", "feature\n").await;
    assert!(index_entry(&root, "tool").await.starts_with("100755 "));
}

#[cfg(unix)]
#[gpui::test]
async fn accepting_theirs_of_a_mode_conflict_stages_their_mode(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    same_content_added_with_different_modes(&root, &[]).await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;

    dialog.accept(Side::Right);
    scenario
        .wait_until("the dialog to close", |scenario| {
            scenario.dialog_windows() == 0
        })
        .await;
    scenario.wait_until_nothing_is_unmerged().await;

    assert_resolved(&root, "tool", "run\n").await;
    assert!(index_entry(&root, "tool").await.starts_with("100755 "));
}

#[cfg(unix)]
#[gpui::test]
async fn accepting_theirs_of_a_mode_conflict_in_the_merge_window_stages_their_mode(
    cx: &mut TestAppContext,
) {
    let (directory, root) = new_directory(cx);
    initialize(&root).await;
    write(&root, "base.txt", "base\n");
    commit_all(&root, "base").await;
    git(&root, &["switch", "-q", "-c", "feature"]).await;
    write(&root, "tool", "feature\n");
    make_executable(&root, "tool");
    commit_all(&root, "feature").await;
    git(&root, &["switch", "-q", "main"]).await;
    write(&root, "tool", "main\n");
    commit_all(&root, "main").await;
    git_stops_with_conflicts(&root, &["merge", "feature"]).await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;

    let merge_window = scenario.open_manual_merge(&mut dialog).await;
    scenario.dispatch_in(merge_window, AcceptRight);
    scenario
        .wait_until("the dialog to close", |scenario| {
            scenario.dialog_windows() == 0
        })
        .await;
    scenario.wait_until_nothing_is_unmerged().await;

    assert_resolved(&root, "tool", "feature\n").await;
    assert!(index_entry(&root, "tool").await.starts_with("100755 "));
}

#[cfg(unix)]
#[gpui::test]
async fn resolve_all_merges_word_level_conflicts_and_leaves_the_rest_to_the_user(
    cx: &mut TestAppContext,
) {
    let (directory, root) = new_directory(cx);
    same_content_added_with_different_modes(
        &root,
        &[
            changed(
                "auto.txt",
                "one\nfoo bar baz\nthree\n",
                "one\nFOO bar baz\nthree\n",
                "one\nfoo bar BAZ\nthree\n",
            ),
            changed("manual.txt", "base\n", "main\n", "feature\n"),
        ],
    )
    .await;
    let conflicted = disk(&root, "manual.txt");
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;

    dialog.resolve_all_simple_conflicts();
    scenario
        .wait_until("resolve all", |_| dialog.auto_resolve_status().is_some())
        .await;
    assert_eq!(dialog.resolved_files(), ["auto.txt"]);
    scenario.close(&mut dialog).await;

    assert_resolved(&root, "auto.txt", "one\nFOO bar BAZ\nthree\n").await;
    assert_eq!(disk(&root, "manual.txt"), conflicted);
    assert_eq!(unmerged(&root).await, ["manual.txt", "tool"]);
}

const BY_HAND: &str = "edited by hand\n";
const EDITED_FILES: [&str; 3] = ["auto.txt", "both.txt", "main.txt"];

enum HandEdit {
    SavedBeforeTheDialogOpened,
    SavedWhileTheDialogIsOpen,
    UnsavedInTheEditor,
}

/// Conflicts that "Resolve All Simple Conflicts" resolves: changed on both sides, added on both
/// sides, and added on one side by a rename.
async fn simple_conflicts(directory: &Path) {
    let simple = |path| {
        changed(
            path,
            "one\nfoo bar baz\nthree\n",
            "one\nFOO bar baz\nthree\n",
            "one\nfoo bar BAZ\nthree\n",
        )
    };
    merge_conflicts(
        directory,
        &[
            simple("auto.txt"),
            simple("untouched.txt"),
            versions("both.txt", None, Some("foo bar\n"), Some("foo  bar\n")),
            versions("old.txt", Some(RENAMED_CONTENT), None, None),
            versions("main.txt", None, Some(RENAMED_CONTENT), None),
            versions("feature.txt", None, None, Some(RENAMED_CONTENT)),
        ],
    )
    .await;
}

/// A file added on both sides is resolved automatically only while it has conflict markers, so its
/// edit leaves them in place.
fn edited_by_hand(root: &Path, path: &str) -> String {
    match path {
        "both.txt" => disk(root, path) + BY_HAND,
        _ => BY_HAND.to_string(),
    }
}

async fn edit_in_editor(scenario: &mut Scenario, path: &str, text: &str) -> Entity<Buffer> {
    let absolute_path = scenario.root.join(path);
    let buffer = scenario
        .project
        .update(&mut scenario.cx, |project, cx| {
            project.open_local_buffer(absolute_path, cx)
        })
        .await
        .expect("the file opens");
    buffer.update(&mut scenario.cx, |buffer, cx| {
        let length = buffer.len();
        buffer.edit([(0..length, text)], None, cx);
    });
    buffer
}

async fn click_resolve_all(scenario: &mut Scenario, dialog: &mut OpenConflictsDialog) {
    dialog.click_resolve_all();
    wait_for_resolve_all(scenario, dialog).await;
}

async fn wait_for_resolve_all(scenario: &mut Scenario, dialog: &OpenConflictsDialog) {
    scenario
        .wait_until("a question or the end of resolve all", |_| {
            dialog.question().is_some() || dialog.auto_resolve_status().is_some()
        })
        .await;
}

async fn resolve_all_asks_about_hand_edits(edit: HandEdit, cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    simple_conflicts(&root).await;
    let edits = EDITED_FILES.map(|path| (path, edited_by_hand(&root, path)));
    if matches!(edit, HandEdit::SavedBeforeTheDialogOpened) {
        for (path, text) in &edits {
            write(&root, path, text);
        }
    }
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;
    let dialog_window = AnyWindowHandle::from(dialog.window);
    let mut buffers = Vec::new();
    for (path, text) in &edits {
        match edit {
            HandEdit::SavedBeforeTheDialogOpened => {}
            HandEdit::SavedWhileTheDialogIsOpen => write(&root, path, text),
            HandEdit::UnsavedInTheEditor => {
                buffers.push((edit_in_editor(&mut scenario, path, text).await, text))
            }
        }
    }

    click_resolve_all(&mut scenario, &mut dialog).await;
    let question = dialog
        .question()
        .expect("the edits are not discarded without a question");
    for path in EDITED_FILES {
        assert!(question.contains(path), "{path} is not in: {question}");
    }
    assert!(!question.contains("untouched.txt"), "{question}");
    assert!(!question.contains("feature.txt"), "{question}");

    scenario.dispatch_in(dialog_window, menu::Cancel);
    wait_for_resolve_all(&mut scenario, &dialog).await;
    assert_eq!(dialog.unresolved_files(), EDITED_FILES);
    assert_eq!(disk(&root, "untouched.txt"), "one\nFOO bar BAZ\nthree\n");
    if buffers.is_empty() {
        for (path, text) in &edits {
            assert_eq!(disk(&root, path), *text, "{path}");
        }
    }
    for (buffer, text) in &buffers {
        buffer.read_with(&scenario.cx, |buffer, _| {
            assert_eq!(buffer.text(), **text);
            assert!(buffer.is_dirty());
        });
    }

    click_resolve_all(&mut scenario, &mut dialog).await;
    assert!(dialog.question().is_some());
    scenario.dispatch_in(dialog_window, menu::Confirm);
    wait_for_resolve_all(&mut scenario, &dialog).await;
    assert!(dialog.unresolved_files().is_empty());
    assert_eq!(disk(&root, "auto.txt"), "one\nFOO bar BAZ\nthree\n");
    assert_eq!(disk(&root, "main.txt"), RENAMED_CONTENT);
}

#[gpui::test]
async fn resolve_all_asks_before_it_discards_edits_saved_earlier(cx: &mut TestAppContext) {
    resolve_all_asks_about_hand_edits(HandEdit::SavedBeforeTheDialogOpened, cx).await;
}

#[gpui::test]
async fn resolve_all_asks_before_it_discards_edits_saved_meanwhile(cx: &mut TestAppContext) {
    resolve_all_asks_about_hand_edits(HandEdit::SavedWhileTheDialogIsOpen, cx).await;
}

#[gpui::test]
async fn resolve_all_asks_before_it_discards_unsaved_edits(cx: &mut TestAppContext) {
    resolve_all_asks_about_hand_edits(HandEdit::UnsavedInTheEditor, cx).await;
}

#[gpui::test]
async fn an_edit_made_while_resolve_all_asks_is_asked_about_again(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    simple_conflicts(&root).await;
    write(&root, "auto.txt", BY_HAND);
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;
    let dialog_window = AnyWindowHandle::from(dialog.window);

    click_resolve_all(&mut scenario, &mut dialog).await;
    assert!(dialog.question().is_some(), "the first edit is asked about");
    write(&root, "auto.txt", "edited once more\n");
    scenario.dispatch_in(dialog_window, menu::Confirm);
    wait_for_resolve_all(&mut scenario, &dialog).await;

    assert!(
        dialog.question().is_some(),
        "the second edit is asked about"
    );
    scenario.dispatch_in(dialog_window, menu::Cancel);
    wait_for_resolve_all(&mut scenario, &dialog).await;
    assert_eq!(disk(&root, "auto.txt"), "edited once more\n");
    assert_eq!(dialog.unresolved_files(), ["auto.txt"]);
}

#[gpui::test]
async fn edits_made_after_resolving_are_kept_and_staged_by_closing(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    simple_conflicts(&root).await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;

    click_resolve_all(&mut scenario, &mut dialog).await;
    assert_eq!(dialog.question(), None);
    assert!(dialog.unresolved_files().is_empty());
    write(&root, "auto.txt", BY_HAND);
    let buffer = edit_in_editor(&mut scenario, "main.txt", BY_HAND).await;
    scenario.close(&mut dialog).await;
    scenario.wait_until_nothing_is_unmerged().await;

    assert_resolved(&root, "auto.txt", BY_HAND).await;
    assert_resolved(&root, "main.txt", BY_HAND).await;
    assert!(!buffer.read_with(&scenario.cx, |buffer, _| buffer.is_dirty()));
    assert_resolved(&root, "untouched.txt", "one\nFOO bar BAZ\nthree\n").await;
}

/// Presses the key in the window, with the shortcuts Flint ships.
fn press(scenario: &mut Scenario, window: AnyWindowHandle, key: &str) {
    let mut window_cx = VisualTestContext::from_window(window, &scenario.cx);
    window_cx.update(|_, cx| {
        let bindings = settings::KeymapFile::load_asset_allow_partial_failure(
            "keymaps/default-macos.json",
            cx,
        )
        .expect("the default keymap loads");
        cx.clear_key_bindings();
        cx.bind_keys(bindings);
    });
    window_cx.simulate_keystrokes(key);
    window_cx.run_until_parked();
}

async fn wait_for_question(scenario: &mut Scenario, dialog: &OpenConflictsDialog) -> String {
    scenario
        .wait_until("the question", |_| dialog.question().is_some())
        .await;
    dialog.question().expect("the question is open")
}

async fn wait_until_idle(scenario: &mut Scenario, dialog: &OpenConflictsDialog) {
    scenario
        .wait_until("the dialog to finish", |_| dialog.is_idle())
        .await;
}

#[gpui::test]
async fn accepting_a_side_asks_once_about_all_hand_edited_files(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    simple_conflicts(&root).await;
    let edits = EDITED_FILES.map(|path| (path, edited_by_hand(&root, path)));
    for (path, text) in &edits {
        write(&root, path, text);
    }
    let conflicted = disk(&root, "untouched.txt");
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;
    let dialog_window = AnyWindowHandle::from(dialog.window);
    let all_files = dialog.unresolved_files();

    dialog.accept(Side::Left);
    let question = wait_for_question(&mut scenario, &dialog).await;
    for path in EDITED_FILES {
        assert!(question.contains(path), "{path} is not in: {question}");
    }
    assert!(!question.contains("untouched.txt"), "{question}");
    press(&mut scenario, dialog_window, "escape");
    wait_until_idle(&mut scenario, &dialog).await;

    assert_eq!(dialog.unresolved_files(), all_files);
    for (path, text) in &edits {
        assert_eq!(disk(&root, path), *text, "{path}");
    }
    assert_eq!(disk(&root, "untouched.txt"), conflicted);

    dialog.accept(Side::Left);
    wait_for_question(&mut scenario, &dialog).await;
    press(&mut scenario, dialog_window, "enter");
    scenario
        .wait_until("the accepted files", |_| {
            dialog.unresolved_files().is_empty()
        })
        .await;

    assert_eq!(dialog.question(), None);
    assert_eq!(disk(&root, "auto.txt"), "one\nFOO bar baz\nthree\n");
    assert_eq!(disk(&root, "both.txt"), "foo bar\n");
    assert_eq!(disk(&root, "main.txt"), RENAMED_CONTENT);
}

#[gpui::test]
async fn accepting_a_side_does_not_ask_about_a_file_that_holds_a_whole_side(
    cx: &mut TestAppContext,
) {
    let (directory, root) = new_directory(cx);
    merge_conflicts(&root, &[changed("a.txt", "base\n", "main\n", "feature\n")]).await;
    write(&root, "a.txt", "main\n");
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;

    scenario.accept(&mut dialog, Side::Right, &["a.txt"]).await;

    assert_eq!(disk(&root, "a.txt"), "feature\n");
}

#[gpui::test]
async fn a_manual_merge_asks_before_it_replaces_hand_edits(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    merge_conflicts(&root, &[changed("a.txt", "base\n", "main\n", "feature\n")]).await;
    write(&root, "a.txt", BY_HAND);
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;
    let dialog_window = AnyWindowHandle::from(dialog.window);

    dialog.review();
    assert!(
        wait_for_question(&mut scenario, &dialog)
            .await
            .contains("a.txt")
    );
    press(&mut scenario, dialog_window, "escape");
    wait_until_idle(&mut scenario, &dialog).await;
    assert!(scenario.merge_window(&dialog).is_none());

    dialog.review();
    wait_for_question(&mut scenario, &dialog).await;
    press(&mut scenario, dialog_window, "enter");
    let merge_window = scenario.next_merge_window(&dialog, None).await;
    write(&root, "a.txt", "edited while merging\n");
    scenario.dispatch_in(merge_window, AcceptLeft);
    wait_for_question(&mut scenario, &dialog).await;
    press(&mut scenario, dialog_window, "escape");
    wait_until_idle(&mut scenario, &dialog).await;

    assert_eq!(dialog.unresolved_files(), ["a.txt"]);
    scenario.close(&mut dialog).await;
    assert_eq!(disk(&root, "a.txt"), "edited while merging\n");
    assert_eq!(unmerged(&root).await, ["a.txt"]);
}

#[gpui::test]
async fn escape_right_after_a_manual_merge_closes_the_dialog_with_the_result(
    cx: &mut TestAppContext,
) {
    let (directory, root) = new_directory(cx);
    merge_conflicts(&root, &[changed("a.txt", "base\n", "main\n", "feature\n")]).await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;
    let dialog_window = AnyWindowHandle::from(dialog.window);

    let merge_window = scenario.open_manual_merge(&mut dialog).await;
    scenario.dispatch_in(merge_window, AcceptRight);
    scenario.wait_until_merge_window_closes(&dialog).await;
    press(&mut scenario, dialog_window, "escape");
    scenario
        .wait_until("the dialog to close", |scenario| {
            scenario.dialog_windows() == 0
        })
        .await;
    scenario.wait_until_nothing_is_unmerged().await;

    assert_resolved(&root, "a.txt", "feature\n").await;
}

#[gpui::test]
async fn closing_right_after_a_manual_merge_still_asks_about_hand_edits(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    merge_conflicts(&root, &[changed("a.txt", "base\n", "main\n", "feature\n")]).await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;
    let dialog_window = AnyWindowHandle::from(dialog.window);

    let merge_window = scenario.open_manual_merge(&mut dialog).await;
    write(&root, "a.txt", BY_HAND);
    scenario.dispatch_in(merge_window, AcceptRight);
    scenario.wait_until_merge_window_closes(&dialog).await;
    dialog.close();
    wait_for_question(&mut scenario, &dialog).await;

    assert_eq!(scenario.dialog_windows(), 1);
    assert_eq!(disk(&root, "a.txt"), BY_HAND);
    press(&mut scenario, dialog_window, "escape");
    wait_until_idle(&mut scenario, &dialog).await;
    assert_eq!(scenario.dialog_windows(), 1, "the request to close is void");
    assert_eq!(disk(&root, "a.txt"), BY_HAND);
    assert_eq!(unmerged(&root).await, ["a.txt"]);
}

#[gpui::test]
async fn the_banner_merge_asks_before_it_replaces_hand_edits(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    merge_conflicts(&root, &[changed("a.txt", "base\n", "main\n", "feature\n")]).await;
    write(&root, "a.txt", BY_HAND);
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;

    scenario.start_banner_merge("a.txt");
    scenario
        .wait_until("the question", |scenario| scenario.cx.has_pending_prompt())
        .await;
    scenario.cx.simulate_prompt_answer("Keep My Edits");
    scenario.cx.run_until_parked();
    assert_eq!(scenario.dialog_windows(), 0);

    scenario
        .wait_until("the next question", |scenario| {
            scenario.start_banner_merge("a.txt");
            scenario.cx.run_until_parked();
            scenario.cx.has_pending_prompt()
        })
        .await;
    scenario
        .cx
        .simulate_prompt_answer("Discard Edits and Merge");
    let merge_window = scenario.opened_banner_merge().await;
    write(&root, "a.txt", "edited while merging\n");
    scenario.dispatch_in(merge_window, AcceptRight);
    scenario
        .wait_until("the question about the later edit", |scenario| {
            scenario.cx.has_pending_prompt()
        })
        .await;
    scenario.cx.simulate_prompt_answer("Keep My Edits");
    scenario.cx.run_until_parked();

    assert_eq!(disk(&root, "a.txt"), "edited while merging\n");
    assert_eq!(unmerged(&root).await, ["a.txt"]);
}

#[gpui::test]
async fn a_submodule_conflict_stages_the_chosen_commit(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    let library = directory.path().join("library");
    initialize(&library).await;
    write(&library, "file", "one\n");
    commit_all(&library, "one").await;
    initialize(&root).await;
    git(
        &root,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            "../library",
            "library",
        ],
    )
    .await;
    commit_all(&root, "base").await;
    let submodule = root.join("library");
    git(&root, &["switch", "-q", "-c", "feature"]).await;
    write(&submodule, "file", "feature\n");
    commit_all(&submodule, "feature").await;
    commit_all(&root, "feature").await;
    git(&root, &["switch", "-q", "main"]).await;
    git(&root, &["submodule", "update", "-q"]).await;
    write(&submodule, "file", "main\n");
    commit_all(&submodule, "main").await;
    commit_all(&root, "main").await;
    let theirs = git(&root, &["rev-parse", "feature:library"]).await;
    git_stops_with_conflicts(&root, &["merge", "feature"]).await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;

    dialog.accept(Side::Right);
    scenario
        .wait_until("the dialog to close", |scenario| {
            scenario.dialog_windows() == 0
        })
        .await;
    scenario.wait_until_nothing_is_unmerged().await;

    assert_eq!(
        index_entry(&root, "library").await,
        format!("160000 {theirs} 0\tlibrary")
    );
    git(&root, &["commit", "-q", "--no-edit"]).await;
    assert_eq!(git(&root, &["rev-parse", "HEAD:library"]).await, theirs);
}

#[gpui::test]
async fn crlf_files_keep_crlf_after_accepting_and_after_a_manual_merge(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    merge_conflicts(
        &root,
        &[
            changed(
                "a.txt",
                "one\r\ntwo\r\n",
                "one\r\nmain\r\n",
                "one\r\nfeature\r\n",
            ),
            changed(
                "b.txt",
                "one\r\ntwo\r\n",
                "one\r\nmain\r\n",
                "one\r\nfeature\r\n",
            ),
        ],
    )
    .await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;

    scenario.select_row(&dialog, 1);
    scenario.accept(&mut dialog, Side::Left, &["a.txt"]).await;
    scenario.select_row(&dialog, 1);
    let merge_window = scenario.open_manual_merge(&mut dialog).await;
    scenario.dispatch_in(merge_window, AcceptLeftSide);
    scenario.dispatch_in(merge_window, AcceptRightSide);
    scenario.dispatch_in(merge_window, ApplyChanges);
    scenario.wait_until_merge_window_closes(&dialog).await;
    scenario.close(&mut dialog).await;
    scenario.wait_until_nothing_is_unmerged().await;

    assert_resolved(&root, "a.txt", "one\r\nmain\r\n").await;
    assert_resolved(&root, "b.txt", "one\r\nmain\r\nfeature\r\n").await;
}

#[gpui::test]
async fn accepting_a_side_that_changed_line_endings_takes_its_line_endings(
    cx: &mut TestAppContext,
) {
    let (directory, root) = new_directory(cx);
    merge_conflicts(
        &root,
        &[changed(
            "a.txt",
            "one\ntwo\n",
            "one\nmain\n",
            "one\r\nfeature\r\n",
        )],
    )
    .await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;

    scenario.accept(&mut dialog, Side::Right, &["a.txt"]).await;
    scenario.close(&mut dialog).await;
    scenario.wait_until_nothing_is_unmerged().await;

    assert_resolved(&root, "a.txt", "one\r\nfeature\r\n").await;
}

#[gpui::test]
async fn byte_order_marks_stay_single_and_follow_the_chosen_side(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    merge_conflicts(
        &root,
        &[
            changed(
                "a.txt",
                "\u{feff}one\ntwo\nthree\n",
                "\u{feff}one\ntwo\nmain\n",
                "\u{feff}one\ntwo\nfeature\n",
            ),
            changed(
                "b.txt",
                "one\ntwo\n",
                "one\nmain\n",
                "\u{feff}one\nfeature\n",
            ),
        ],
    )
    .await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;

    scenario
        .accept(&mut dialog, Side::Right, &["a.txt", "b.txt"])
        .await;
    scenario.close(&mut dialog).await;
    scenario.wait_until_nothing_is_unmerged().await;

    assert_resolved(&root, "a.txt", "\u{feff}one\ntwo\nfeature\n").await;
    assert_resolved(&root, "b.txt", "\u{feff}one\nfeature\n").await;
}

#[gpui::test]
async fn missing_final_newlines_are_neither_added_nor_invented(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    merge_conflicts(
        &root,
        &[
            changed("a.txt", "one\ntwo", "one\nmain", "one\nfeature"),
            changed("b.txt", "one\n", "main\n", "feature"),
            changed("c.txt", "one\n", "main", "feature\n"),
        ],
    )
    .await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;

    scenario
        .accept(&mut dialog, Side::Right, &["a.txt", "b.txt", "c.txt"])
        .await;
    scenario.close(&mut dialog).await;
    scenario.wait_until_nothing_is_unmerged().await;

    assert_resolved(&root, "a.txt", "one\nfeature").await;
    assert_resolved(&root, "b.txt", "feature").await;
    assert_resolved(&root, "c.txt", "feature\n").await;
}

#[gpui::test]
async fn an_emptied_side_is_accepted_as_an_empty_file_and_not_a_deletion(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    merge_conflicts(
        &root,
        &[
            changed("a.txt", "base\n", "main\n", ""),
            changed("b.txt", "base\n", "", "feature\n"),
        ],
    )
    .await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;

    scenario.select_row(&dialog, 1);
    scenario.accept(&mut dialog, Side::Right, &["a.txt"]).await;
    scenario.select_row(&dialog, 1);
    scenario
        .accept(&mut dialog, Side::Left, &["a.txt", "b.txt"])
        .await;
    scenario.close(&mut dialog).await;
    scenario.wait_until_nothing_is_unmerged().await;

    assert_resolved(&root, "a.txt", "").await;
    assert_resolved(&root, "b.txt", "").await;
    assert!(is_tracked(&root, "a.txt").await);
    assert!(is_tracked(&root, "b.txt").await);
}

#[gpui::test]
async fn paths_outside_ascii_are_resolved_and_staged(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    let path = "каталог/файл ü.txt";
    merge_conflicts(&root, &[changed(path, "base\n", "main\n", "feature\n")]).await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;

    scenario.accept(&mut dialog, Side::Right, &[path]).await;
    scenario.close(&mut dialog).await;
    scenario.wait_until_nothing_is_unmerged().await;

    assert_resolved(&root, path, "feature\n").await;
    git(&root, &["commit", "-q", "--no-edit"]).await;
}

#[gpui::test]
async fn undo_and_redo_in_the_merge_window_decide_what_is_written(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    merge_conflicts(
        &root,
        &[
            changed("a.txt", "base a\n", "main a\n", "feature a\n"),
            changed("b.txt", "base b\n", "main b\n", "feature b\n"),
        ],
    )
    .await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;

    let first = scenario.open_manual_merge(&mut dialog).await;
    scenario.dispatch_in(first, AcceptLeftSide);
    scenario.dispatch_in(first, editor::actions::Undo);
    scenario.dispatch_in(first, editor::actions::Redo);
    scenario.dispatch_in(first, IgnoreRightSide);
    scenario.dispatch_in(first, ApplyChanges);
    let second = scenario.next_merge_window(&dialog, Some(first)).await;
    scenario.dispatch_in(second, AcceptLeftSide);
    scenario.dispatch_in(second, editor::actions::Undo);
    scenario.dispatch_in(second, AcceptRightSide);
    scenario.dispatch_in(second, IgnoreLeftSide);
    scenario.dispatch_in(second, ApplyChanges);
    scenario.wait_until_merge_window_closes(&dialog).await;
    scenario.close(&mut dialog).await;
    scenario.wait_until_nothing_is_unmerged().await;

    assert_resolved(&root, "a.txt", "main a\n").await;
    assert_resolved(&root, "b.txt", "feature b\n").await;
}

#[gpui::test]
async fn closing_without_choosing_leaves_the_conflict_exactly_as_git_left_it(
    cx: &mut TestAppContext,
) {
    let (directory, root) = new_directory(cx);
    merge_conflicts(&root, &[changed("a.txt", "base\n", "main\n", "feature\n")]).await;
    let conflicted = disk(&root, "a.txt");
    let stages = git(&root, &["ls-files", "--unmerged"]).await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;

    let merge_window = scenario.open_manual_merge(&mut dialog).await;
    scenario.dispatch_in(merge_window, SaveAndClose);
    scenario.wait_until_merge_window_closes(&dialog).await;
    scenario.close(&mut dialog).await;

    assert_eq!(disk(&root, "a.txt"), conflicted);
    assert_eq!(git(&root, &["ls-files", "--unmerged"]).await, stages);
    assert!(root.join(".git/MERGE_HEAD").exists());
}

#[gpui::test]
async fn a_selection_of_several_rows_acts_on_exactly_those_files(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    merge_conflicts(&root, &three_conflicts()).await;
    let conflicted = disk(&root, "c.txt");
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let mut dialog = scenario.show_dialog().await;

    scenario.select_row(&dialog, 1);
    scenario.dispatch_in(dialog.window.into(), ConflictsExtendSelectionDown);
    scenario
        .accept(&mut dialog, Side::Right, &["a.txt", "b.txt"])
        .await;
    scenario.close(&mut dialog).await;

    assert_resolved(&root, "a.txt", "feature a\n").await;
    assert_resolved(&root, "b.txt", "feature b\n").await;
    assert_eq!(disk(&root, "c.txt"), conflicted);
    assert_eq!(unmerged(&root).await, ["c.txt"]);
}

async fn linked_worktree(directory: &TempTree, root: &Path) -> PathBuf {
    initialize(root).await;
    write(root, "a.txt", "base\n");
    commit_all(root, "base").await;
    let linked = directory.path().join("linked");
    git(root, &["worktree", "add", "-q", "-b", "topic", "../linked"]).await;
    write(&linked, "a.txt", "topic\n");
    commit_all(&linked, "topic").await;
    write(root, "a.txt", "main\n");
    commit_all(root, "main").await;
    linked
}

#[gpui::test]
async fn a_merge_in_a_linked_worktree_commits_there_and_leaves_the_main_one_alone(
    cx: &mut TestAppContext,
) {
    let (directory, root) = new_directory(cx);
    let linked = linked_worktree(&directory, &root).await;
    git_stops_with_conflicts(&linked, &["merge", "main"]).await;
    let main_head = git(&root, &["rev-parse", "HEAD"]).await;
    let mut scenario = Scenario::open(cx, directory, linked.clone()).await;
    let context = scenario.conflict_context();
    scenario
        .cx
        .update(|_, cx| resolve_conflicts_after_pull(context, false, cx));
    let mut dialog = scenario.wait_for_dialog().await;
    assert_eq!(
        dialog.column_titles(),
        titles("Yours (topic)", "Theirs (main)")
    );

    scenario.accept(&mut dialog, Side::Left, &["a.txt"]).await;
    scenario.close(&mut dialog).await;
    scenario.wait_until_revision_is_gone("MERGE_HEAD").await;

    assert_resolved(&linked, "a.txt", "topic\n").await;
    assert_eq!(
        git(&linked, &["rev-list", "--parents", "-n1", "HEAD"])
            .await
            .split_whitespace()
            .count(),
        3
    );
    assert_eq!(git(&root, &["rev-parse", "HEAD"]).await, main_head);
    assert_eq!(disk(&root, "a.txt"), "main\n");
    assert_eq!(git(&root, &["status", "--porcelain"]).await, "");
}

#[gpui::test]
async fn a_rebase_in_a_linked_worktree_swaps_sides_like_in_the_main_one(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    let linked = linked_worktree(&directory, &root).await;
    git_stops_with_conflicts(&linked, &["rebase", "main"]).await;
    let mut scenario = Scenario::open(cx, directory, linked.clone()).await;
    let mut dialog = scenario.show_dialog().await;
    assert_eq!(
        dialog.column_titles(),
        titles("Yours (topic)", "Theirs (main)")
    );

    scenario.accept(&mut dialog, Side::Left, &["a.txt"]).await;
    scenario.close(&mut dialog).await;
    scenario.wait_until_nothing_is_unmerged().await;

    assert_resolved(&linked, "a.txt", "topic\n").await;
    git(&linked, &["-c", "core.editor=true", "rebase", "--continue"]).await;
    assert_eq!(
        git(&linked, &["symbolic-ref", "--short", "HEAD"]).await,
        "topic"
    );
}

#[gpui::test]
async fn resolving_in_one_repository_leaves_the_other_one_conflicted(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let directory = TempTree::new(json!({ "first": {}, "second": {} }));
    let first = directory.path().join("first");
    let second = directory.path().join("second");
    for root in [&first, &second] {
        merge_conflicts(root, &[changed("a.txt", "base\n", "main\n", "feature\n")]).await;
    }
    let first_conflicted = disk(&first, "a.txt");
    let roots = [first.clone(), second.clone()];
    let mut scenario = Scenario::open_roots(cx, directory, &roots, second.clone()).await;
    let mut dialog = scenario.show_dialog().await;

    scenario.accept(&mut dialog, Side::Right, &["a.txt"]).await;
    scenario.close(&mut dialog).await;
    scenario.wait_until_nothing_is_unmerged().await;

    assert_resolved(&second, "a.txt", "feature\n").await;
    assert_eq!(disk(&first, "a.txt"), first_conflicted);
    assert_eq!(unmerged(&first).await, ["a.txt"]);
}

#[gpui::test]
async fn the_banner_merge_accepts_the_right_side_with_its_line_endings(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    merge_conflicts(
        &root,
        &[changed(
            "a.txt",
            "one\ntwo\n",
            "one\nmain\n",
            "one\r\nfeature\r\n",
        )],
    )
    .await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let merge_window = scenario.open_banner_merge("a.txt").await;

    scenario.dispatch_in(merge_window, AcceptRight);
    scenario.wait_until_nothing_is_unmerged().await;

    assert_resolved(&root, "a.txt", "one\r\nfeature\r\n").await;
}

#[cfg(unix)]
#[gpui::test]
async fn the_banner_merge_accepts_their_mode_of_a_mode_conflict(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    same_content_added_with_different_modes(&root, &[]).await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let merge_window = scenario.open_banner_merge("tool").await;

    scenario.dispatch_in(merge_window, AcceptRight);
    scenario.wait_until_nothing_is_unmerged().await;

    assert!(index_entry(&root, "tool").await.starts_with("100755 "));
}

#[gpui::test]
async fn cancelling_the_banner_merge_changes_nothing(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    merge_conflicts(&root, &[changed("a.txt", "base\n", "main\n", "feature\n")]).await;
    let conflicted = disk(&root, "a.txt");
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let merge_window = scenario.open_banner_merge("a.txt").await;

    scenario.dispatch_in(merge_window, SaveAndClose);
    scenario
        .wait_until("the merge window to close", |scenario| {
            scenario.dialog_windows() == 0
        })
        .await;

    assert_eq!(disk(&root, "a.txt"), conflicted);
    assert_eq!(unmerged(&root).await, ["a.txt"]);
}

#[gpui::test]
async fn inline_buttons_resolve_each_diff3_conflict_of_a_file_separately(cx: &mut TestAppContext) {
    let (directory, root) = new_directory(cx);
    diverge(
        &root,
        &[changed(
            "a.txt",
            "a\nx\nm\nn\no\np\nq\ny\nz\n",
            "a\nmain one\nm\nn\no\np\nq\nmain two\nz\n",
            "a\nfeature one\nm\nn\no\np\nq\nfeature two\nz\n",
        )],
    )
    .await;
    git(&root, &["config", "merge.conflictstyle", "diff3"]).await;
    git_stops_with_conflicts(&root, &["merge", "feature"]).await;
    let mut scenario = Scenario::open(cx, directory, root.clone()).await;
    let project = scenario.project.clone();
    let buffer = project
        .update(&mut scenario.cx, |project, cx| {
            project.open_local_buffer(root.join("a.txt"), cx)
        })
        .await
        .expect("the buffer opens");
    let editor = scenario.cx.update(|window, cx| {
        cx.new(|cx| Editor::for_buffer(buffer.clone(), Some(project.clone()), window, cx))
    });
    let git_store = project.read_with(&scenario.cx, |project, _| project.git_store().clone());
    let conflict_set = git_store
        .update(&mut scenario.cx, |git_store, cx| {
            git_store.open_conflict_set(buffer.clone(), cx)
        })
        .await;
    scenario
        .wait_until("both conflicts", |scenario| {
            conflict_set.read_with(&scenario.cx, |set, _| set.snapshot().conflicts.len()) == 2
        })
        .await;

    let first = conflict_set.read_with(&scenario.cx, |set, _| set.snapshot().conflicts[0].clone());
    let kept = vec![first.theirs.clone()];
    scenario
        .cx
        .update(|window, cx| resolve_conflict(editor.downgrade(), first, kept, window, cx))
        .await;
    scenario
        .wait_until("one conflict", |scenario| {
            conflict_set.read_with(&scenario.cx, |set, _| set.snapshot().conflicts.len()) == 1
        })
        .await;
    let second = conflict_set.read_with(&scenario.cx, |set, _| set.snapshot().conflicts[0].clone());
    let kept = vec![second.ours.clone(), second.theirs.clone()];
    scenario
        .cx
        .update(|window, cx| resolve_conflict(editor.downgrade(), second, kept, window, cx))
        .await;
    project
        .update(&mut scenario.cx, |project, cx| {
            project.save_buffer(buffer.clone(), cx)
        })
        .await
        .expect("the buffer saves");

    assert_eq!(
        disk(&root, "a.txt"),
        "a\nfeature one\nm\nn\no\np\nq\nmain two\nfeature two\nz\n"
    );
}
