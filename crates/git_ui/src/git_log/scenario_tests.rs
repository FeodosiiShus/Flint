#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 2291 lines")
)]
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, Instant};

use editor::Editor;
use fs::RealFs;
use git::repository::{LogFilter, LogOrder, LogSource};
use gpui::{
    App, ClipboardItem, Context, Entity, EventEmitter, FocusHandle, Focusable, IntoElement,
    Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, PlatformInput, Point, Render,
    SharedString, TestAppContext, VisualTestContext, Window,
};
use project::Project;
use project::git_store::Repository;
use serde_json::json;
use settings::SettingsStore;
use ui::prelude::*;
use util::test::TempTree;
use workspace::{MultiWorkspace, Workspace};

use crate::branch_operations::branch_notification::BranchNotification;
use crate::commit_view::CommitView;
use crate::git_graph::GitGraph;
use crate::git_log::changes_browser::{ShowDiff, ShowHistory};
use crate::git_log::commit_table::{CopyRevisionNumber, SelectAll};
use crate::git_log::log_tab::{FocusTextFilter, GitLogTab};
use crate::git_log::properties::{LogFilterState, MAIN_LOG_TAB_ID, USER_FILTER_ME};
use crate::git_panel::GitPanel;

const TICK: Duration = Duration::from_millis(20);
const TIMEOUT: Duration = Duration::from_secs(60);
const FIRST_COMMIT_TIMESTAMP: i64 = 1_700_000_000;
const SECONDS_BETWEEN_COMMITS: i64 = 60;

static NEXT_COMMIT_TIMESTAMP: AtomicI64 = AtomicI64::new(FIRST_COMMIT_TIMESTAMP);

#[allow(clippy::disallowed_methods)]
fn git_output(directory: &Path, arguments: &[&str], timestamp: i64) -> std::process::Output {
    let date = format!("@{timestamp} +0000");
    std::process::Command::new("git")
        .args(arguments)
        .current_dir(directory)
        .env("GIT_CONFIG_GLOBAL", "")
        .env("GIT_CONFIG_SYSTEM", "")
        .env("GIT_AUTHOR_DATE", &date)
        .env("GIT_COMMITTER_DATE", &date)
        .env("GIT_MERGE_AUTOEDIT", "no")
        .output()
        .expect("git runs")
}

#[track_caller]
fn git(directory: &Path, arguments: &[&str]) -> String {
    let timestamp = NEXT_COMMIT_TIMESTAMP.fetch_add(SECONDS_BETWEEN_COMMITS, Ordering::SeqCst);
    git_at(directory, arguments, timestamp)
}

#[track_caller]
fn git_at(directory: &Path, arguments: &[&str], timestamp: i64) -> String {
    let output = git_output(directory, arguments, timestamp);
    assert!(
        output.status.success(),
        "git {arguments:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn git_succeeds(directory: &Path, arguments: &[&str]) -> bool {
    git_output(directory, arguments, FIRST_COMMIT_TIMESTAMP)
        .status
        .success()
}

fn head(directory: &Path) -> String {
    git(directory, &["rev-parse", "HEAD"])
}

fn checked_out_branch(directory: &Path) -> String {
    git(directory, &["rev-parse", "--abbrev-ref", "HEAD"])
}

fn read(directory: &Path, name: &str) -> String {
    std::fs::read_to_string(directory.join(name)).expect("the file is readable")
}

fn write(directory: &Path, name: &str, content: &str) {
    let path = directory.join(name);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("the parent directory is created");
    }
    std::fs::write(path, content).expect("the file is written");
}

fn commit_file(directory: &Path, name: &str, content: &str, message: &str) -> String {
    write(directory, name, content);
    git(directory, &["add", "--", name]);
    git(directory, &["commit", "-q", "-m", message]);
    head(directory)
}

fn configure(directory: &Path, name: &str, email: &str) {
    for (key, value) in [
        ("user.name", name),
        ("user.email", email),
        ("commit.gpgsign", "false"),
        ("tag.gpgsign", "false"),
        ("core.hooksPath", "/dev/null"),
        ("core.autocrlf", "false"),
        ("branch.autoSetupMerge", "true"),
    ] {
        git(directory, &["config", key, value]);
    }
}

fn new_repository(parent: &Path, name: &str) -> PathBuf {
    let directory = parent.join(name);
    std::fs::create_dir_all(&directory).expect("the repository directory is created");
    git(&directory, &["init", "-q", "-b", "main"]);
    configure(&directory, "Test", "test@example.com");
    directory
}

struct Sandbox {
    directory: TempTree,
    root: PathBuf,
}

impl Sandbox {
    fn new(cx: &mut TestAppContext) -> Self {
        cx.executor().allow_parking();
        let directory = TempTree::new(json!({}));
        let root = directory
            .path()
            .canonicalize()
            .expect("the temporary directory is canonical");
        Self { directory, root }
    }
}

struct History {
    repository: PathBuf,
    first: String,
    second: String,
    third: String,
    feature_first: String,
    feature_second: String,
}

fn branched_history(sandbox: &Sandbox) -> History {
    let repository = new_repository(&sandbox.root, "project");
    let first = commit_file(&repository, "a.txt", "one\n", "add a");
    git(&repository, &["checkout", "-q", "-b", "feature"]);
    let feature_first = commit_file(&repository, "f.txt", "feature one\n", "start feature");
    let feature_second = commit_file(&repository, "f.txt", "feature two\n", "extend feature");
    git(&repository, &["checkout", "-q", "main"]);
    let second = commit_file(&repository, "a.txt", "two\n", "change a");
    let third = commit_file(&repository, "b.txt", "three\n", "add b");
    History {
        repository,
        first,
        second,
        third,
        feature_first,
        feature_second,
    }
}

struct LogItem {
    tab: Entity<GitLogTab>,
}

impl EventEmitter<()> for LogItem {}

impl Focusable for LogItem {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.tab.focus_handle(cx)
    }
}

impl Render for LogItem {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.tab.clone())
    }
}

impl workspace::Item for LogItem {
    type Event = ();

    fn tab_content_text(&self, _detail: usize, _cx: &App) -> SharedString {
        "Log".into()
    }
}

struct Scenario {
    _directory: TempTree,
    project: Entity<Project>,
    workspace: Entity<Workspace>,
    tab: Entity<GitLogTab>,
    cx: VisualTestContext,
}

impl Scenario {
    async fn open(cx: &mut TestAppContext, sandbox: Sandbox, roots: &[&Path]) -> Self {
        cx.update(|cx| {
            let settings_store = SettingsStore::test(cx);
            cx.set_global(settings_store);
            cx.set_global(db::AppDatabase::test_new());
            theme_settings::init(theme::LoadThemes::JustBase, cx);
            editor::init(cx);
            crate::init(cx);
        });
        let project =
            Project::test(RealFs::new(None, cx.executor()), roots.iter().copied(), cx).await;
        project
            .update(cx, |project, cx| project.git_scans_complete(cx))
            .await;
        cx.run_until_parked();
        let window =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window
            .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
            .expect("the window is open");
        let mut visual_cx = VisualTestContext::from_window(window.into(), cx);
        let tab = visual_cx.new_window_entity(|window, cx| {
            GitLogTab::new(
                MAIN_LOG_TAB_ID.into(),
                workspace.downgrade(),
                project.clone(),
                window,
                cx,
            )
        });
        let item = visual_cx.new_window_entity(|_, _| LogItem { tab: tab.clone() });
        workspace.update_in(&mut visual_cx, |workspace, window, cx| {
            workspace.add_item_to_active_pane(Box::new(item), None, true, window, cx);
        });
        visual_cx.run_until_parked();
        Self {
            _directory: sandbox.directory,
            project,
            workspace,
            tab,
            cx: visual_cx,
        }
    }

    async fn wait_for(&mut self, description: &str, mut reached: impl FnMut(&mut Self) -> bool) {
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

    fn bounds_center(&mut self, selector: &str) -> Option<Point<Pixels>> {
        self.cx
            .debug_bounds_with_prefix(selector)
            .into_iter()
            .find(|(name, _)| name == selector)
            .map(|(_, bounds)| bounds.center())
    }

    async fn center_of(&mut self, selector: &str) -> Point<Pixels> {
        let mut center = None;
        self.wait_for(selector, |scenario| {
            center = scenario.bounds_center(selector);
            center.is_some()
        })
        .await;
        center.expect("the element has bounds")
    }

    async fn click(&mut self, selector: &str, modifiers: Modifiers) {
        let center = self.center_of(selector).await;
        self.cx.simulate_click(center, modifiers);
        self.cx.run_until_parked();
    }

    async fn double_click(&mut self, selector: &str) {
        let center = self.center_of(selector).await;
        self.cx.simulate_click(center, Modifiers::none());
        self.cx.simulate_event(MouseDownEvent {
            position: center,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count: 2,
            first_mouse: false,
        });
        self.cx
            .simulate_mouse_up(center, MouseButton::Left, Modifiers::none());
        self.cx.run_until_parked();
    }

    async fn right_click(&mut self, selector: &str) {
        let center = self.center_of(selector).await;
        self.cx
            .simulate_mouse_down(center, MouseButton::Right, Modifiers::none());
        self.cx
            .simulate_mouse_up(center, MouseButton::Right, Modifiers::none());
        self.cx.run_until_parked();
    }

    async fn click_commit(&mut self, sha: &str, modifiers: Modifiers) {
        self.click(&format!("COMMIT_ROW-{sha}"), modifiers).await;
    }

    async fn right_click_commit(&mut self, sha: &str) {
        self.right_click(&format!("COMMIT_ROW-{sha}")).await;
    }

    async fn choose(&mut self, label: &str) {
        self.click(&format!("MENU_ITEM-{label}"), Modifiers::none())
            .await;
    }

    async fn choose_starting_with(&mut self, label: &str) {
        let prefix = format!("MENU_ITEM-{label}");
        let mut center = None;
        self.wait_for(&prefix, |scenario| {
            center = scenario
                .cx
                .debug_bounds_with_prefix(&prefix)
                .first()
                .map(|(_, bounds)| bounds.center());
            center.is_some()
        })
        .await;
        let center = center.expect("the menu entry has bounds");
        self.cx.simulate_click(center, Modifiers::none());
        self.cx.run_until_parked();
    }

    async fn hover_menu_entry(&mut self, label: &str) {
        let center = self.center_of(&format!("MENU_ITEM-{label}")).await;
        self.cx.simulate_mouse_move(center, None, Modifiers::none());
        self.cx.run_until_parked();
    }

    fn selected(&mut self) -> Vec<String> {
        self.cx
            .write_to_clipboard(ClipboardItem::new_string(String::new()));
        self.cx.dispatch_action(CopyRevisionNumber);
        self.cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default()
            .split_whitespace()
            .rev()
            .map(String::from)
            .collect()
    }

    fn focus_log(&mut self) {
        let tab = self.tab.clone();
        self.cx.update(|window, cx| {
            let focus_handle = tab.focus_handle(cx);
            window.focus(&focus_handle, cx);
        });
        self.cx.run_until_parked();
    }

    fn activate_log(&mut self) {
        let item = self
            .workspace
            .read_with(&self.cx, |workspace, cx| {
                workspace.items_of_type::<LogItem>(cx).next()
            })
            .expect("the log item is open");
        self.workspace
            .update_in(&mut self.cx, |workspace, window, cx| {
                workspace.activate_item(&item, true, true, window, cx);
            });
        self.cx.run_until_parked();
    }

    fn log(&mut self) -> Vec<String> {
        self.focus_log();
        self.cx.dispatch_action(SelectAll);
        self.selected()
    }

    async fn expect_log(&mut self, expected: &[&str]) {
        let expected: Vec<String> = expected.iter().map(|sha| sha.to_string()).collect();
        let deadline = Instant::now() + TIMEOUT;
        loop {
            self.cx.run_until_parked();
            let shown = self.log();
            if shown == expected {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "the log shows {shown:?} instead of {expected:?}"
            );
            let tick = self.cx.executor().timer(TICK);
            tick.await;
        }
    }

    async fn filter(&mut self, filters: LogFilterState) {
        let tab = self.tab.clone();
        self.cx
            .update(|window, cx| tab.update(cx, |tab, cx| tab.set_filters(filters, window, cx)));
        self.cx.run_until_parked();
    }

    async fn search_text(&mut self, text: &str) {
        self.focus_log();
        self.cx.dispatch_action(FocusTextFilter);
        self.cx.simulate_input(text);
        self.cx.dispatch_action(menu::Confirm);
        self.cx.run_until_parked();
    }

    fn modal_is_open(&mut self) -> bool {
        self.workspace
            .update_in(&mut self.cx, |workspace, window, cx| {
                workspace.has_active_modal(window, cx)
            })
    }

    async fn wait_for_modal(&mut self) {
        self.wait_for("a dialog", Self::modal_is_open).await;
    }

    fn reported(&mut self, title: &str) -> bool {
        self.workspace.read_with(&self.cx, |workspace, cx| {
            workspace
                .notification_views()
                .into_iter()
                .filter_map(|view| view.downcast::<BranchNotification>().ok())
                .any(|notification| notification.read(cx).notice().title.as_deref() == Some(title))
        })
    }

    async fn remember_reset_mode(&mut self, mode: &str) {
        let store = self.cx.update(|_, cx| db::kvp::KeyValueStore::global(cx));
        store
            .write_kvp("git_reset_mode".to_string(), mode.to_string())
            .await
            .expect("the reset mode is stored");
    }

    async fn reset_to(&mut self, sha: &str, mode: &str) {
        self.remember_reset_mode(mode).await;
        self.right_click_commit(sha).await;
        self.choose("Reset Current Branch to Here…").await;
        self.wait_for_modal().await;
        self.cx.dispatch_action(menu::Confirm);
        self.cx.run_until_parked();
    }

    fn repository_at(&mut self, path: &Path) -> Entity<Repository> {
        self.project.read_with(&self.cx, |project, cx| {
            project
                .repositories(cx)
                .values()
                .find(|repository| repository.read(cx).work_directory_abs_path.as_ref() == path)
                .cloned()
                .expect("the project has the repository")
        })
    }

    async fn activate(&mut self, path: &Path) {
        let repository = self.repository_at(path);
        repository.update(&mut self.cx, |repository, cx| {
            repository.set_as_active_repository(cx)
        });
        self.cx.run_until_parked();
    }

    fn shown_diff_base(&mut self) -> Option<String> {
        self.workspace.read_with(&self.cx, |workspace, cx| {
            let item = workspace.active_item(cx)?;
            item.act_as::<CommitView>(cx)?;
            let editor = item.act_as::<Editor>(cx)?;
            let multibuffer = editor.read(cx).buffer().read(cx);
            let buffer = multibuffer.all_buffers().into_iter().next()?;
            let diff = multibuffer.diff_for(buffer.read(cx).remote_id())?;
            diff.read(cx).base_text_string(cx)
        })
    }

    async fn expect_diff_base(&mut self, expected: &str) {
        self.wait_for("the diff", |scenario| {
            scenario.shown_diff_base().as_deref() == Some(expected)
        })
        .await;
    }

    fn active_item_title(&mut self) -> Option<SharedString> {
        self.workspace.read_with(&self.cx, |workspace, cx| {
            workspace
                .active_item(cx)
                .map(|item| item.tab_content_text(0, cx))
        })
    }
}

async fn open_branched(cx: &mut TestAppContext) -> (Scenario, History) {
    let sandbox = Sandbox::new(cx);
    let history = branched_history(&sandbox);
    let repository = history.repository.clone();
    let scenario = Scenario::open(cx, sandbox, &[&repository]).await;
    (scenario, history)
}

fn branches(names: &[&str]) -> LogFilterState {
    LogFilterState {
        branches: names.iter().map(|name| name.to_string()).collect(),
        ..LogFilterState::default()
    }
}

fn paths(names: &[&str]) -> LogFilterState {
    LogFilterState {
        paths: names.iter().map(|name| name.to_string()).collect(),
        ..LogFilterState::default()
    }
}

fn users(names: &[&str]) -> LogFilterState {
    LogFilterState {
        users: names.iter().map(|name| name.to_string()).collect(),
        ..LogFilterState::default()
    }
}

#[gpui::test]
async fn checking_out_a_commit_from_its_menu_detaches_head_there(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_branched(cx).await;

    scenario.right_click_commit(&history.second).await;
    scenario.choose_starting_with("Checkout Revision").await;

    let repository = history.repository.clone();
    scenario
        .wait_for("the checkout", |_| head(&repository) == history.second)
        .await;
    assert_eq!(checked_out_branch(&repository), "HEAD");
}

#[gpui::test]
async fn checking_out_a_branch_from_the_commit_menu_switches_to_that_branch(
    cx: &mut TestAppContext,
) {
    let (mut scenario, history) = open_branched(cx).await;

    scenario.right_click_commit(&history.feature_second).await;
    scenario.hover_menu_entry("Checkout").await;
    scenario.choose("feature").await;

    let repository = history.repository.clone();
    scenario
        .wait_for("the branch checkout", |_| {
            checked_out_branch(&repository) == "feature"
        })
        .await;
    assert_eq!(head(&repository), history.feature_second);
}

#[gpui::test]
async fn a_checkout_that_would_overwrite_local_changes_keeps_them(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_branched(cx).await;
    write(&history.repository, "a.txt", "uncommitted\n");

    scenario.right_click_commit(&history.first).await;
    scenario.choose_starting_with("Checkout Revision").await;

    let title = format!("Could not checkout {}", &history.first[..8]);
    scenario
        .wait_for("the refusal", |scenario| scenario.reported(&title))
        .await;
    assert_eq!(head(&history.repository), history.third);
    assert_eq!(read(&history.repository, "a.txt"), "uncommitted\n");
}

#[gpui::test]
async fn a_new_branch_from_an_older_commit_starts_there_without_an_upstream(
    cx: &mut TestAppContext,
) {
    let (mut scenario, history) = open_branched(cx).await;

    scenario.right_click_commit(&history.first).await;
    scenario.choose("New Branch…").await;
    scenario.wait_for_modal().await;
    scenario.cx.simulate_input("from-first");
    scenario.cx.dispatch_action(menu::Confirm);

    let repository = history.repository.clone();
    scenario
        .wait_for("the new branch", |_| {
            checked_out_branch(&repository) == "from-first"
        })
        .await;
    assert_eq!(head(&repository), history.first);
    assert!(!git_succeeds(
        &repository,
        &["config", "branch.from-first.merge"]
    ));
}

#[gpui::test]
async fn a_new_tag_is_put_on_the_right_clicked_commit(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_branched(cx).await;

    scenario.right_click_commit(&history.second).await;
    scenario.choose("New Tag…").await;
    scenario.wait_for_modal().await;
    scenario.cx.simulate_input("release-1");
    scenario.cx.dispatch_action(menu::Confirm);

    let repository = history.repository.clone();
    scenario
        .wait_for("the tag", |_| {
            git_succeeds(
                &repository,
                &["rev-parse", "--verify", "refs/tags/release-1"],
            )
        })
        .await;
    assert_eq!(
        git(&repository, &["rev-parse", "refs/tags/release-1^{commit}"]),
        history.second
    );
}

#[gpui::test]
async fn cherry_picking_two_selected_commits_applies_the_older_one_first(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_branched(cx).await;

    scenario
        .click_commit(&history.feature_second, Modifiers::none())
        .await;
    scenario
        .click_commit(&history.feature_first, Modifiers::secondary_key())
        .await;
    scenario.right_click_commit(&history.feature_second).await;
    scenario.choose("Cherry-Pick").await;

    let repository = history.repository.clone();
    scenario
        .wait_for("both picks", |_| {
            git(&repository, &["log", "-2", "--format=%s"]) == "extend feature\nstart feature"
        })
        .await;
    assert_eq!(git(&repository, &["rev-parse", "HEAD~2"]), history.third);
    assert_eq!(read(&repository, "f.txt"), "feature two\n");
}

#[gpui::test]
async fn a_conflicting_cherry_pick_stays_in_progress_on_the_chosen_commit(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let history = branched_history(&sandbox);
    let repository = history.repository.clone();
    git(
        &repository,
        &["checkout", "-q", "-b", "clash", &history.first],
    );
    let clashing = commit_file(&repository, "a.txt", "clash\n", "clash on a");
    git(&repository, &["checkout", "-q", "main"]);
    let mut scenario = Scenario::open(cx, sandbox, &[&repository]).await;

    scenario.right_click_commit(&clashing).await;
    scenario.choose("Cherry-Pick").await;

    scenario
        .wait_for("the stopped pick", |_| {
            git_succeeds(&repository, &["rev-parse", "--verify", "CHERRY_PICK_HEAD"])
        })
        .await;
    assert_eq!(
        git(&repository, &["rev-parse", "CHERRY_PICK_HEAD"]),
        clashing
    );
    assert_eq!(head(&repository), history.third);
}

#[gpui::test]
async fn a_cherry_pick_during_an_unfinished_merge_leaves_the_merge_alone(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let history = branched_history(&sandbox);
    let repository = history.repository.clone();
    git(
        &repository,
        &["checkout", "-q", "-b", "clash", &history.first],
    );
    let clashing = commit_file(&repository, "a.txt", "clash\n", "clash on a");
    git(&repository, &["checkout", "-q", "main"]);
    assert!(!git_succeeds(&repository, &["merge", "clash"]));
    let mut scenario = Scenario::open(cx, sandbox, &[&repository]).await;

    scenario.right_click_commit(&history.feature_first).await;
    scenario.choose("Cherry-Pick").await;

    scenario
        .wait_for("the refusal", |scenario| {
            scenario.reported("Cherry-pick failed")
        })
        .await;
    assert_eq!(git(&repository, &["rev-parse", "MERGE_HEAD"]), clashing);
    assert_eq!(head(&repository), history.third);
    assert!(!repository.join("f.txt").exists());
}

#[gpui::test]
async fn reverting_two_selected_commits_restores_the_content_before_both(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_branched(cx).await;

    scenario
        .click_commit(&history.third, Modifiers::none())
        .await;
    scenario
        .click_commit(&history.second, Modifiers::shift())
        .await;
    scenario.right_click_commit(&history.second).await;
    scenario.choose("Revert Commits").await;

    let repository = history.repository.clone();
    scenario
        .wait_for("both reverts", |_| {
            git(&repository, &["log", "-2", "--format=%s"])
                == "Revert \"change a\"\nRevert \"add b\""
        })
        .await;
    assert_eq!(read(&repository, "a.txt"), "one\n");
    assert!(!repository.join("b.txt").exists());
}

#[gpui::test]
async fn a_merge_commit_cannot_be_reverted_or_undone_from_the_menu(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let history = branched_history(&sandbox);
    let repository = history.repository.clone();
    git(&repository, &["merge", "-q", "--no-ff", "feature"]);
    let merge = head(&repository);
    let mut scenario = Scenario::open(cx, sandbox, &[&repository]).await;

    scenario.right_click_commit(&merge).await;
    scenario.choose("Revert Commit").await;
    scenario.choose("Undo Commit…").await;

    assert!(!scenario.modal_is_open());
    assert_eq!(head(&repository), merge);
    assert_eq!(git(&repository, &["status", "--porcelain"]), "");
}

#[gpui::test]
async fn a_soft_reset_moves_only_the_current_branch_and_keeps_changes_staged(
    cx: &mut TestAppContext,
) {
    let (mut scenario, history) = open_branched(cx).await;

    scenario.reset_to(&history.first, "SOFT").await;

    let repository = history.repository.clone();
    scenario
        .wait_for("the reset", |_| head(&repository) == history.first)
        .await;
    assert_eq!(
        git(&repository, &["diff", "--cached", "--name-only"]),
        "a.txt\nb.txt"
    );
    assert_eq!(read(&repository, "a.txt"), "two\n");
    assert_eq!(
        git(&repository, &["rev-parse", "refs/heads/feature"]),
        history.feature_second
    );
}

#[gpui::test]
async fn a_mixed_reset_unstages_but_keeps_the_working_tree(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_branched(cx).await;

    scenario.reset_to(&history.first, "MIXED").await;

    let repository = history.repository.clone();
    scenario
        .wait_for("the reset", |_| head(&repository) == history.first)
        .await;
    assert_eq!(git(&repository, &["diff", "--cached", "--name-only"]), "");
    assert_eq!(read(&repository, "a.txt"), "two\n");
    assert_eq!(read(&repository, "b.txt"), "three\n");
}

#[gpui::test]
async fn a_hard_reset_restores_tracked_files_and_keeps_untracked_ones(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_branched(cx).await;
    write(&history.repository, "notes.txt", "mine\n");

    scenario.reset_to(&history.first, "HARD").await;

    let repository = history.repository.clone();
    scenario
        .wait_for("the reset", |_| head(&repository) == history.first)
        .await;
    assert_eq!(read(&repository, "a.txt"), "one\n");
    assert!(!repository.join("b.txt").exists());
    assert_eq!(read(&repository, "notes.txt"), "mine\n");
}

#[gpui::test]
async fn a_keep_reset_refuses_to_overwrite_a_local_change(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_branched(cx).await;
    write(&history.repository, "a.txt", "uncommitted\n");

    scenario.reset_to(&history.first, "KEEP").await;

    scenario
        .wait_for("the refusal", |scenario| scenario.reported("Reset failed"))
        .await;
    assert_eq!(head(&history.repository), history.third);
    assert_eq!(read(&history.repository, "a.txt"), "uncommitted\n");
}

#[gpui::test]
async fn cancelling_the_reset_dialog_changes_nothing(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_branched(cx).await;
    scenario.remember_reset_mode("HARD").await;

    scenario.right_click_commit(&history.first).await;
    scenario.choose("Reset Current Branch to Here…").await;
    scenario.wait_for_modal().await;
    scenario.cx.dispatch_action(menu::Cancel);
    scenario.cx.run_until_parked();

    assert!(!scenario.modal_is_open());
    assert_eq!(head(&history.repository), history.third);
    assert_eq!(read(&history.repository, "a.txt"), "two\n");
}

#[gpui::test]
async fn undoing_the_last_commit_stages_its_changes_and_restores_its_message(
    cx: &mut TestAppContext,
) {
    let (mut scenario, history) = open_branched(cx).await;
    let panel = scenario
        .workspace
        .update_in(&mut scenario.cx, GitPanel::new_test);
    scenario
        .workspace
        .update_in(&mut scenario.cx, |workspace, window, cx| {
            workspace.add_panel(panel.clone(), window, cx)
        });
    scenario.cx.run_until_parked();

    scenario.right_click_commit(&history.third).await;
    scenario.choose("Undo Commit…").await;

    let repository = history.repository.clone();
    scenario
        .wait_for("the undo", |scenario| {
            head(&repository) == history.second
                && panel.read_with(&scenario.cx, |panel, cx| {
                    panel.commit_message_buffer(cx).read(cx).text().trim() == "add b"
                })
        })
        .await;
    assert_eq!(
        git(&repository, &["diff", "--cached", "--name-only"]),
        "b.txt"
    );
}

#[gpui::test]
async fn undo_commit_refuses_when_head_moved_after_the_menu_opened(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_branched(cx).await;

    scenario.right_click_commit(&history.third).await;
    let newer = commit_file(&history.repository, "c.txt", "four\n", "add c");
    scenario.choose("Undo Commit…").await;

    scenario
        .wait_for("the refusal", |scenario| {
            scenario.reported("Undo commit failed")
        })
        .await;
    assert_eq!(head(&history.repository), newer);
    assert_eq!(
        git(&history.repository, &["diff", "--cached", "--name-only"]),
        ""
    );
}

#[gpui::test]
async fn a_reset_is_refused_when_the_branch_changed_behind_the_dialog(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_branched(cx).await;
    scenario.remember_reset_mode("HARD").await;

    scenario.right_click_commit(&history.first).await;
    scenario.choose("Reset Current Branch to Here…").await;
    scenario.wait_for_modal().await;
    git(&history.repository, &["checkout", "-q", "feature"]);
    scenario.cx.dispatch_action(menu::Confirm);

    scenario
        .wait_for("the refusal", |scenario| scenario.reported("Reset failed"))
        .await;
    assert_eq!(head(&history.repository), history.feature_second);
    assert_eq!(
        git(&history.repository, &["rev-parse", "refs/heads/main"]),
        history.third
    );
}

#[gpui::test]
async fn a_commit_below_head_cannot_be_undone(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_branched(cx).await;

    scenario.right_click_commit(&history.second).await;
    scenario.choose("Undo Commit…").await;

    assert!(!scenario.modal_is_open());
    assert_eq!(head(&history.repository), history.third);
}

#[gpui::test]
async fn compare_with_local_opens_the_diff_against_the_right_clicked_commit(
    cx: &mut TestAppContext,
) {
    let (mut scenario, history) = open_branched(cx).await;

    scenario.right_click_commit(&history.first).await;
    scenario.choose("Compare with Local").await;

    let expected = format!("Changes Between {} and Current Working Tree", history.first);
    scenario
        .wait_for("the comparison", |scenario| {
            scenario.active_item_title().as_deref() == Some(expected.as_str())
        })
        .await;
}

#[gpui::test]
async fn a_selected_commit_stays_selected_when_new_commits_arrive(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_branched(cx).await;
    scenario
        .click_commit(&history.second, Modifiers::none())
        .await;

    let newest = commit_file(&history.repository, "c.txt", "four\n", "add c");
    scenario.center_of(&format!("COMMIT_ROW-{newest}")).await;

    assert_eq!(scenario.selected(), vec![history.second.clone()]);
}

#[gpui::test]
async fn a_menu_opened_before_new_commits_arrive_still_acts_on_its_commit(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_branched(cx).await;
    scenario.right_click_commit(&history.second).await;

    let repository = history.repository.clone();
    commit_file(&repository, "c.txt", "four\n", "add c");
    scenario.cx.run_until_parked();
    scenario.choose_starting_with("Checkout Revision").await;

    scenario
        .wait_for("the checkout", |_| head(&repository) == history.second)
        .await;
}

#[gpui::test]
async fn a_commit_that_leaves_the_history_is_no_longer_selected(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_branched(cx).await;
    scenario
        .click_commit(&history.third, Modifiers::none())
        .await;

    git(
        &history.repository,
        &["reset", "-q", "--hard", &history.second],
    );
    let removed = format!("COMMIT_ROW-{}", history.third);
    scenario
        .wait_for("the commit to disappear", |scenario| {
            scenario.bounds_center(&removed).is_none()
        })
        .await;

    assert_eq!(scenario.selected(), Vec::<String>::new());
}

#[gpui::test]
async fn a_selection_survives_a_filter_that_still_shows_the_commit(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_branched(cx).await;
    scenario
        .click_commit(&history.second, Modifiers::none())
        .await;

    scenario.filter(branches(&["main"])).await;
    let hidden = format!("COMMIT_ROW-{}", history.feature_second);
    scenario
        .wait_for("the filtered log", |scenario| {
            scenario.bounds_center(&hidden).is_none()
        })
        .await;

    assert_eq!(scenario.selected(), vec![history.second.clone()]);
}

#[gpui::test]
async fn a_branch_filter_shows_the_history_of_that_branch_and_clearing_restores_the_log(
    cx: &mut TestAppContext,
) {
    let (mut scenario, history) = open_branched(cx).await;

    scenario.filter(branches(&["feature"])).await;
    scenario
        .expect_log(&[
            &history.feature_second,
            &history.feature_first,
            &history.first,
        ])
        .await;

    scenario.filter(LogFilterState::default()).await;
    scenario
        .expect_log(&[
            &history.third,
            &history.second,
            &history.feature_second,
            &history.feature_first,
            &history.first,
        ])
        .await;
}

#[gpui::test]
async fn a_branch_named_like_a_tag_is_filtered_as_the_branch(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let history = branched_history(&sandbox);
    git(&history.repository, &["tag", "feature", &history.second]);
    let repository = history.repository.clone();
    let mut scenario = Scenario::open(cx, sandbox, &[&repository]).await;

    scenario.filter(branches(&["feature"])).await;

    scenario
        .expect_log(&[
            &history.feature_second,
            &history.feature_first,
            &history.first,
        ])
        .await;
}

#[gpui::test]
async fn an_excluded_branch_hides_the_commits_only_it_contains(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_branched(cx).await;

    scenario.filter(branches(&["-feature"])).await;

    scenario
        .expect_log(&[&history.third, &history.second, &history.first])
        .await;
}

#[gpui::test]
async fn a_range_filter_shows_what_the_second_revision_adds_to_the_first(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_branched(cx).await;

    scenario.filter(branches(&["main..feature"])).await;

    scenario
        .expect_log(&[&history.feature_second, &history.feature_first])
        .await;
}

struct Authored {
    repository: PathBuf,
    by_ann: String,
    by_annabel: String,
    by_punctuated: String,
}

fn authored_history(sandbox: &Sandbox) -> Authored {
    let repository = new_repository(&sandbox.root, "project");
    let commit_as = |name: &str, email: &str, file: &str, message: &str| {
        configure(&repository, name, email);
        commit_file(&repository, file, message, message)
    };
    let by_ann = commit_as("Ann", "ann@example.com", "src/a.rs", "fix(core): a+b");
    let by_annabel = commit_as("Annabel", "annabel@example.com", "docs/b.md", "aab notes");
    let by_punctuated = commit_as(
        "J. (Doe) [x]",
        "doe@example.com",
        "src/with space.rs",
        "Rework Parser",
    );
    Authored {
        repository,
        by_ann,
        by_annabel,
        by_punctuated,
    }
}

async fn open_authored(cx: &mut TestAppContext) -> (Scenario, Authored) {
    let sandbox = Sandbox::new(cx);
    let history = authored_history(&sandbox);
    let repository = history.repository.clone();
    let scenario = Scenario::open(cx, sandbox, &[&repository]).await;
    (scenario, history)
}

#[gpui::test]
async fn a_user_filter_takes_the_whole_name_and_not_longer_ones(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_authored(cx).await;

    scenario.filter(users(&["Ann"])).await;

    scenario.expect_log(&[&history.by_ann]).await;
}

#[gpui::test]
async fn a_user_name_with_pattern_characters_matches_only_that_author(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_authored(cx).await;

    scenario.filter(users(&["J. (Doe) [x]"])).await;

    scenario.expect_log(&[&history.by_punctuated]).await;
}

#[gpui::test]
async fn the_me_user_filter_follows_the_configured_identity(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let history = authored_history(&sandbox);
    configure(&history.repository, "Annabel", "annabel@example.com");
    let repository = history.repository.clone();
    let mut scenario = Scenario::open(cx, sandbox, &[&repository]).await;

    scenario.filter(users(&[USER_FILTER_ME])).await;

    scenario.expect_log(&[&history.by_annabel]).await;
}

#[gpui::test]
async fn an_unknown_user_leaves_the_log_empty(cx: &mut TestAppContext) {
    let (mut scenario, _history) = open_authored(cx).await;

    scenario.filter(users(&["Nobody Here"])).await;

    scenario.expect_log(&[]).await;
}

#[gpui::test]
async fn a_date_period_includes_the_commits_on_both_of_its_ends(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let repository = new_repository(&sandbox.root, "project");
    let commit_on = |file: &str, timestamp: i64| {
        write(&repository, file, "content\n");
        git(&repository, &["add", file]);
        git_at(&repository, &["commit", "-q", "-m", file], timestamp);
        head(&repository)
    };
    commit_on("before", 1_600_000_000);
    let start = commit_on("start", 1_600_000_100);
    let end = commit_on("end", 1_600_000_200);
    commit_on("after", 1_600_000_201);
    let mut scenario = Scenario::open(cx, sandbox, &[&repository]).await;

    scenario
        .filter(LogFilterState {
            date_after: Some(1_600_000_100),
            date_before: Some(1_600_000_200),
            ..LogFilterState::default()
        })
        .await;

    scenario.expect_log(&[&end, &start]).await;
}

#[gpui::test]
async fn a_directory_path_filter_shows_only_commits_under_it(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_authored(cx).await;

    scenario.filter(paths(&["src/"])).await;

    scenario
        .expect_log(&[&history.by_punctuated, &history.by_ann])
        .await;
}

#[gpui::test]
async fn a_path_filter_for_a_file_name_with_a_space_shows_its_commits(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_authored(cx).await;

    scenario.filter(paths(&["src/with space.rs"])).await;

    scenario.expect_log(&[&history.by_punctuated]).await;
}

#[gpui::test]
async fn a_path_filter_for_a_bracketed_file_name_shows_only_that_file(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let repository = new_repository(&sandbox.root, "project");
    let bracketed = commit_file(&repository, "src/[id].rs", "one\n", "bracketed");
    commit_file(&repository, "src/i.rs", "two\n", "neighbour");
    let mut scenario = Scenario::open(cx, sandbox, &[&repository]).await;

    scenario.filter(paths(&["src/[id].rs"])).await;

    scenario.expect_log(&[&bracketed]).await;
}

#[gpui::test]
async fn a_path_outside_the_repository_leaves_the_log_empty(cx: &mut TestAppContext) {
    let (mut scenario, _history) = open_authored(cx).await;

    scenario.filter(paths(&["/elsewhere/file.rs"])).await;

    scenario.expect_log(&[]).await;
}

#[gpui::test]
async fn plain_text_search_takes_pattern_characters_literally(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_authored(cx).await;

    scenario.search_text("a+b").await;

    scenario.expect_log(&[&history.by_ann]).await;
}

#[gpui::test]
async fn the_regex_toggle_makes_the_text_filter_a_pattern(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_authored(cx).await;

    scenario
        .click("git-log-text-filter-regex", Modifiers::none())
        .await;
    scenario.search_text("a+b").await;

    scenario.expect_log(&[&history.by_annabel]).await;
}

#[gpui::test]
async fn the_match_case_toggle_makes_the_text_filter_case_sensitive(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_authored(cx).await;

    scenario.search_text("parser").await;
    scenario.expect_log(&[&history.by_punctuated]).await;
    scenario
        .click("git-log-text-filter-match-case", Modifiers::none())
        .await;

    scenario.expect_log(&[]).await;
}

#[gpui::test]
async fn a_hash_in_the_text_filter_shows_that_commit(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_authored(cx).await;

    scenario.search_text(&history.by_annabel[..10]).await;

    scenario.expect_log(&[&history.by_annabel]).await;
}

#[gpui::test]
async fn combined_filters_show_only_commits_matching_all_of_them(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let history = authored_history(&sandbox);
    let repository = history.repository.clone();
    configure(&repository, "Ann", "ann@example.com");
    commit_file(&repository, "docs/c.md", "fix docs\n", "fix docs");
    git(&repository, &["checkout", "-q", "-b", "side"]);
    commit_file(&repository, "src/d.rs", "fix side\n", "fix side");
    git(&repository, &["checkout", "-q", "main"]);
    let mut scenario = Scenario::open(cx, sandbox, &[&repository]).await;

    scenario
        .filter(LogFilterState {
            branches: vec!["main".to_string()],
            users: vec!["Ann".to_string()],
            paths: vec!["src/".to_string()],
            text: "fix".to_string(),
            ..LogFilterState::default()
        })
        .await;

    scenario.expect_log(&[&history.by_ann]).await;
}

#[gpui::test]
async fn double_clicking_a_branch_shows_that_branch_history(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_branched(cx).await;

    scenario.double_click("BRANCH_ROW-refs/heads/feature").await;

    scenario
        .expect_log(&[
            &history.feature_second,
            &history.feature_first,
            &history.first,
        ])
        .await;
}

#[gpui::test]
async fn checking_out_from_the_branch_menu_switches_to_the_clicked_branch(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_branched(cx).await;

    scenario.right_click("BRANCH_ROW-refs/heads/feature").await;
    scenario.choose("Checkout").await;

    let repository = history.repository.clone();
    scenario
        .wait_for("the checkout", |_| {
            checked_out_branch(&repository) == "feature"
        })
        .await;
}

#[gpui::test]
async fn merging_from_the_branch_menu_merges_the_clicked_branch_into_the_current_one(
    cx: &mut TestAppContext,
) {
    let (mut scenario, history) = open_branched(cx).await;

    scenario.right_click("BRANCH_ROW-refs/heads/feature").await;
    scenario.choose_starting_with("Merge ").await;

    let repository = history.repository.clone();
    scenario
        .wait_for("the merge", |_| {
            git_succeeds(&repository, &["rev-parse", "--verify", "HEAD^2"])
        })
        .await;
    assert_eq!(git(&repository, &["rev-parse", "HEAD^1"]), history.third);
    assert_eq!(
        git(&repository, &["rev-parse", "HEAD^2"]),
        history.feature_second
    );
}

#[gpui::test]
async fn deleting_from_the_branch_menu_removes_only_the_clicked_branch(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let history = branched_history(&sandbox);
    let repository = history.repository.clone();
    git(&repository, &["branch", "merged", &history.first]);
    let mut scenario = Scenario::open(cx, sandbox, &[&repository]).await;

    scenario.right_click("BRANCH_ROW-refs/heads/merged").await;
    scenario.choose("Delete").await;

    scenario
        .wait_for("the deletion", |_| {
            !git_succeeds(&repository, &["rev-parse", "--verify", "refs/heads/merged"])
        })
        .await;
    assert_eq!(
        git(
            &repository,
            &["for-each-ref", "--format=%(refname)", "refs/heads"]
        ),
        "refs/heads/feature\nrefs/heads/main"
    );
}

struct Remote {
    repository: PathBuf,
    publisher: PathBuf,
}

fn repository_with_remote(sandbox: &Sandbox) -> Remote {
    let origin = sandbox.root.join("origin.git");
    git(
        &sandbox.root,
        &["init", "-q", "--bare", "-b", "main", "origin.git"],
    );
    let repository = new_repository(&sandbox.root, "project");
    commit_file(&repository, "a.txt", "one\n", "add a");
    let origin = origin.to_string_lossy().into_owned();
    git(&repository, &["remote", "add", "origin", &origin]);
    git(&repository, &["push", "-q", "-u", "origin", "main"]);
    git(&sandbox.root, &["clone", "-q", &origin, "publisher"]);
    let publisher = sandbox.root.join("publisher");
    configure(&publisher, "Publisher", "publisher@example.com");
    Remote {
        repository,
        publisher,
    }
}

#[gpui::test]
async fn checking_out_a_remote_branch_creates_a_local_branch_tracking_it(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let remote = repository_with_remote(&sandbox);
    git(&remote.publisher, &["checkout", "-q", "-b", "topic"]);
    let published = commit_file(&remote.publisher, "t.txt", "topic\n", "topic work");
    git(&remote.publisher, &["push", "-q", "origin", "topic"]);
    git(&remote.repository, &["fetch", "-q", "origin"]);
    let repository = remote.repository.clone();
    let mut scenario = Scenario::open(cx, sandbox, &[&repository]).await;

    scenario
        .right_click("BRANCH_ROW-refs/remotes/origin/topic")
        .await;
    scenario.choose("Checkout").await;

    scenario
        .wait_for("the tracking branch", |scenario| {
            if scenario.modal_is_open() {
                scenario.cx.dispatch_action(menu::Confirm);
            }
            checked_out_branch(&repository) == "topic"
        })
        .await;
    assert_eq!(head(&repository), published);
    assert_eq!(
        git(
            &repository,
            &["rev-parse", "--abbrev-ref", "topic@{upstream}"]
        ),
        "origin/topic"
    );
}

#[gpui::test]
async fn fetching_from_the_branches_pane_shows_the_new_remote_commits(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let remote = repository_with_remote(&sandbox);
    let repository = remote.repository.clone();
    let local = head(&repository);
    let publisher = remote.publisher.clone();
    let mut scenario = Scenario::open(cx, sandbox, &[&repository]).await;
    scenario.center_of(&format!("COMMIT_ROW-{local}")).await;
    scenario
        .center_of("BRANCH_ROW-refs/remotes/origin/main")
        .await;
    let published = commit_file(&publisher, "p.txt", "published\n", "published work");
    git(&publisher, &["push", "-q", "origin", "main"]);

    scenario.click("ICON-Fetch", Modifiers::none()).await;

    scenario
        .wait_for("the fetch", |_| {
            git(&repository, &["rev-parse", "refs/remotes/origin/main"]) == published
        })
        .await;
    scenario.center_of(&format!("COMMIT_ROW-{published}")).await;
    assert_eq!(head(&repository), local);
    assert_eq!(
        git(&repository, &["rev-parse", "refs/remotes/origin/main"]),
        published
    );
}

#[gpui::test]
async fn a_reset_in_a_two_repository_project_moves_only_the_shown_repository(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let untouched = new_repository(&sandbox.root, "untouched");
    commit_file(&untouched, "u.txt", "one\n", "untouched first");
    let untouched_head = commit_file(&untouched, "u.txt", "two\n", "untouched second");
    let shown = new_repository(&sandbox.root, "shown");
    let shown_first = commit_file(&shown, "s.txt", "one\n", "shown first");
    let shown_head = commit_file(&shown, "s.txt", "two\n", "shown second");
    let mut scenario = Scenario::open(cx, sandbox, &[&untouched, &shown]).await;

    scenario.activate(&shown).await;
    scenario.expect_log(&[&shown_head, &shown_first]).await;
    scenario.click_commit(&shown_first, Modifiers::none()).await;
    scenario.reset_to(&shown_first, "HARD").await;

    scenario
        .wait_for("the reset", |_| head(&shown) == shown_first)
        .await;
    assert_eq!(head(&untouched), untouched_head);
    assert_eq!(read(&untouched, "u.txt"), "two\n");
}

#[gpui::test]
async fn a_reset_in_a_linked_worktree_leaves_the_main_checkout_alone(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let history = branched_history(&sandbox);
    let main_checkout = history.repository.clone();
    let linked = sandbox.root.join("linked");
    let linked_text = linked.to_string_lossy().into_owned();
    git(
        &main_checkout,
        &["worktree", "add", "-q", &linked_text, "feature"],
    );
    let mut scenario = Scenario::open(cx, sandbox, &[&linked]).await;

    scenario.reset_to(&history.feature_first, "HARD").await;

    scenario
        .wait_for("the reset", |_| head(&linked) == history.feature_first)
        .await;
    assert_eq!(checked_out_branch(&linked), "feature");
    assert_eq!(head(&main_checkout), history.third);
    assert_eq!(read(&main_checkout, "a.txt"), "two\n");
}

#[gpui::test]
async fn double_clicking_a_changed_file_shows_what_that_commit_did(cx: &mut TestAppContext) {
    let (mut scenario, history) = open_branched(cx).await;

    scenario
        .click_commit(&history.second, Modifiers::none())
        .await;
    scenario.double_click("CHANGE_ROW-a.txt").await;

    scenario.expect_diff_base("one\n").await;
}

#[gpui::test]
async fn a_diff_under_the_second_merge_parent_compares_with_that_parent(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let history = branched_history(&sandbox);
    let repository = history.repository.clone();
    git(
        &repository,
        &["checkout", "-q", "-b", "clash", &history.first],
    );
    commit_file(&repository, "a.txt", "clash\n", "clash on a");
    git(&repository, &["checkout", "-q", "main"]);
    assert!(!git_succeeds(&repository, &["merge", "clash"]));
    let merge = commit_file(&repository, "a.txt", "resolved\n", "merge clash");
    let mut scenario = Scenario::open(cx, sandbox, &[&repository]).await;

    scenario.click_commit(&merge, Modifiers::none()).await;
    scenario.right_click("CHANGE_ROW-a.txt").await;
    scenario.choose("Show Changes to Parents").await;
    scenario
        .click("CHANGE_ROW-tag:parent1:", Modifiers::none())
        .await;
    scenario.cx.dispatch_action(ShowDiff);

    scenario.expect_diff_base("clash\n").await;
}

#[gpui::test]
async fn a_diff_of_two_selected_commits_starts_before_the_older_one(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let repository = new_repository(&sandbox.root, "project");
    commit_file(&repository, "a.txt", "one\n", "first");
    let second = commit_file(&repository, "a.txt", "two\n", "second");
    let third = commit_file(&repository, "a.txt", "three\n", "third");
    let mut scenario = Scenario::open(cx, sandbox, &[&repository]).await;

    scenario.click_commit(&third, Modifiers::none()).await;
    scenario.click_commit(&second, Modifiers::shift()).await;
    scenario.double_click("CHANGE_ROW-a.txt").await;

    scenario.expect_diff_base("one\n").await;
}

#[gpui::test]
async fn a_file_opened_while_its_commits_load_shows_those_commits(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let repository = new_repository(&sandbox.root, "project");
    write(&repository, "a.txt", "one\n");
    write(&repository, "b.txt", "b one\n");
    git(&repository, &["add", "--", "a.txt", "b.txt"]);
    git(&repository, &["commit", "-q", "-m", "first"]);

    write(&repository, "a.txt", "two\n");
    write(&repository, "b.txt", "b two\n");
    git(&repository, &["add", "--", "a.txt", "b.txt"]);
    git(&repository, &["commit", "-q", "-m", "second"]);
    let second = head(&repository);

    write(&repository, "a.txt", "three\n");
    write(&repository, "c.txt", "c three\n");
    git(&repository, &["add", "--", "a.txt", "c.txt"]);
    git(&repository, &["commit", "-q", "-m", "third"]);
    let third = head(&repository);

    let mut scenario = Scenario::open(cx, sandbox, &[&repository]).await;
    scenario.click_commit(&third, Modifiers::none()).await;
    scenario.click("CHANGE_ROW-a.txt", Modifiers::none()).await;

    // Unlike a simulated click, this leaves no time for git to answer.
    let click_at_once = |scenario: &mut Scenario, button, position, modifiers, click_count| {
        scenario.cx.update(|window, cx| {
            let down = MouseDownEvent {
                position,
                modifiers,
                button,
                click_count,
                first_mouse: false,
            };
            window.dispatch_event(PlatformInput::MouseDown(down), cx);
            let up = MouseUpEvent {
                position,
                modifiers,
                button,
                click_count,
            };
            window.dispatch_event(PlatformInput::MouseUp(up), cx);
        });
    };
    let (left, right) = (MouseButton::Left, MouseButton::Right);
    let none = Modifiers::none();

    let second_row = scenario.center_of(&format!("COMMIT_ROW-{second}")).await;
    let changed_file = scenario.center_of("CHANGE_ROW-a.txt").await;
    click_at_once(&mut scenario, left, second_row, Modifiers::shift(), 1);
    click_at_once(&mut scenario, left, changed_file, none, 1);
    click_at_once(&mut scenario, left, changed_file, none, 2);

    scenario.expect_diff_base("one\n").await;

    scenario.activate_log();
    let second_row = scenario.center_of(&format!("COMMIT_ROW-{second}")).await;
    let changed_file = scenario.center_of("CHANGE_ROW-b.txt").await;
    click_at_once(&mut scenario, left, second_row, none, 1);
    click_at_once(&mut scenario, right, changed_file, none, 1);
    scenario
        .wait_for("the second commit's files", |scenario| {
            scenario.bounds_center("CHANGE_ROW-c.txt").is_none()
        })
        .await;
    scenario.choose("Show Diff").await;
    scenario.expect_diff_base("b one\n").await;
}

#[gpui::test]
async fn history_for_a_revision_stops_at_that_revision(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let repository = new_repository(&sandbox.root, "project");
    let first = commit_file(&repository, "a.txt", "one\n", "first");
    let second = commit_file(&repository, "a.txt", "two\n", "second");
    commit_file(&repository, "a.txt", "three\n", "third");
    let mut scenario = Scenario::open(cx, sandbox, &[&repository]).await;

    scenario.click_commit(&second, Modifiers::none()).await;
    scenario.click("CHANGE_ROW-a.txt", Modifiers::none()).await;
    scenario.cx.dispatch_action(ShowHistory);

    let expected = vec![second, first];
    scenario
        .wait_for("the history", |scenario| {
            scenario.workspace.read_with(&scenario.cx, |workspace, cx| {
                workspace
                    .items_of_type::<GitGraph>(cx)
                    .next()
                    .is_some_and(|graph| {
                        graph
                            .read(cx)
                            .initial_commit_data_for_test()
                            .iter()
                            .map(|commit| commit.sha.to_string())
                            .collect::<Vec<_>>()
                            == expected
                    })
            })
        })
        .await;
}

fn write_bytes(directory: &Path, name: &str, content: &[u8]) {
    let path = directory.join(name);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("the parent directory is created");
    }
    std::fs::write(path, content).expect("the file is written");
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ShownCommitFile {
    path: String,
    counts: (u32, u32),
    hunks: Vec<(u32, u32, u32, u32)>,
}

impl Scenario {
    fn shown_commit_files(&mut self) -> Option<Vec<ShownCommitFile>> {
        self.workspace.read_with(&self.cx, |workspace, cx| {
            let item = workspace.active_item(cx)?;
            item.act_as::<CommitView>(cx)?;
            let editor = item.act_as::<Editor>(cx)?;
            let multibuffer = editor.read(cx).buffer().clone();
            let snapshot = multibuffer.read(cx).snapshot(cx);
            let mut files = Vec::new();
            for (buffer_snapshot, path_key) in snapshot.buffers_with_paths() {
                let buffer_id = buffer_snapshot.remote_id();
                let diff = snapshot.diff_for_buffer_id(buffer_id);
                let counts = diff.map(|diff| diff.changed_row_counts()).unwrap_or((0, 0));
                let hunks = diff
                    .map(|diff| {
                        let base = diff.base_text();
                        diff.hunks(buffer_snapshot)
                            .filter_map(|hunk| {
                                let old_start_point =
                                    base.offset_to_point(hunk.diff_base_byte_range.start);
                                let old_end_point =
                                    base.offset_to_point(hunk.diff_base_byte_range.end);
                                let old_len = old_end_point.row - old_start_point.row
                                    + u32::from(old_end_point.column > 0);
                                let new_len = hunk.range.end.row - hunk.range.start.row
                                    + u32::from(hunk.range.end.column > 0);
                                (old_len > 0 || new_len > 0).then_some((
                                    old_start_point.row,
                                    old_len,
                                    hunk.range.start.row,
                                    new_len,
                                ))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                files.push(ShownCommitFile {
                    path: path_key.path.as_unix_str().to_string(),
                    counts,
                    hunks,
                });
            }
            files.sort_by(|left, right| left.path.cmp(&right.path));
            Some(files)
        })
    }

    async fn open_revision_diff_view(
        &mut self,
        repository: &Path,
        base: &str,
        head: &str,
        path: &str,
    ) -> Vec<ShownCommitFile> {
        let repository = self.repository_at(repository);
        let head = head.parse::<git::Oid>().expect("the head is a valid oid");
        let path = git::repository::repo_path(path);
        self.workspace
            .update_in(&mut self.cx, |workspace, window, cx| {
                CommitView::open_revision_diff(
                    base.to_string(),
                    head,
                    path,
                    repository.downgrade(),
                    workspace.weak_handle(),
                    window,
                    cx,
                );
            });
        let mut files = None;
        self.wait_for("the revision diff", |scenario| {
            files = scenario.shown_commit_files();
            files.as_ref().is_some_and(|files| !files.is_empty())
        })
        .await;
        files.unwrap_or_default()
    }

    async fn open_commit_view(&mut self, repository: &Path, sha: &str) -> Vec<ShownCommitFile> {
        let repository = self.repository_at(repository);
        self.workspace
            .update_in(&mut self.cx, |workspace, window, cx| {
                CommitView::open(
                    sha.to_string(),
                    repository.downgrade(),
                    workspace.weak_handle(),
                    None,
                    None,
                    window,
                    cx,
                );
            });
        let mut files = None;
        self.wait_for("the commit view", |scenario| {
            files = scenario.shown_commit_files();
            files.as_ref().is_some_and(|files| !files.is_empty())
        })
        .await;
        files.unwrap_or_default()
    }
}

fn git_numstat(repository: &Path, revision: &str) -> Vec<(String, (u32, u32))> {
    let output = git(
        repository,
        &["show", "--format=", "--numstat", "--no-renames", revision],
    );
    let mut files = output
        .lines()
        .filter_map(|line| {
            let mut fields = line.splitn(3, '\t');
            let added = fields.next()?;
            let removed = fields.next()?;
            let path = fields.next()?;
            let count = |field: &str| {
                if field == "-" {
                    Some(0)
                } else {
                    field.parse().ok()
                }
            };
            Some((path.to_string(), (count(added)?, count(removed)?)))
        })
        .collect::<Vec<_>>();
    files.sort_by(|left, right| left.0.cmp(&right.0));
    files
}

fn git_hunks(repository: &Path, arguments: &[&str]) -> Vec<(String, Vec<(u32, u32, u32, u32)>)> {
    let output = git(repository, arguments);
    let mut files: Vec<(String, Vec<(u32, u32, u32, u32)>)> = Vec::new();
    let mut path = None;
    for line in output.lines() {
        if let Some(rest) = line.strip_prefix("diff --git a/") {
            if let Some((_, new_path)) = rest.split_once(" b/") {
                path = Some(new_path.to_string());
                files.push((new_path.to_string(), Vec::new()));
            }
        } else if let Some(header) = line.strip_prefix("@@ ") {
            let Some(path) = path.as_ref() else {
                continue;
            };
            let mut parts = header.split(' ');
            let range = |part: &str, sign: char| -> Option<(u32, u32)> {
                let rest = part.strip_prefix(sign)?;
                match rest.split_once(',') {
                    Some((start, len)) => Some((start.parse().ok()?, len.parse().ok()?)),
                    None => Some((rest.parse().ok()?, 1)),
                }
            };
            let Some((old_start, old_len)) = parts.next().and_then(|part| range(part, '-')) else {
                continue;
            };
            let Some((new_start, new_len)) = parts.next().and_then(|part| range(part, '+')) else {
                continue;
            };
            let old_row = if old_len == 0 {
                old_start
            } else {
                old_start - 1
            };
            let new_row = if new_len == 0 {
                new_start
            } else {
                new_start - 1
            };
            if let Some((_, hunks)) = files.iter_mut().find(|(file, _)| file == path) {
                hunks.push((old_row, old_len, new_row, new_len));
            }
        }
    }
    files.sort_by(|left, right| left.0.cmp(&right.0));
    files
}

fn assert_commit_view_matches_git(
    shown: &[ShownCommitFile],
    numstat: &[(String, (u32, u32))],
    hunks: &[(String, Vec<(u32, u32, u32, u32)>)],
) {
    let expected_files = numstat
        .iter()
        .map(|(path, counts)| ShownCommitFile {
            path: path.clone(),
            counts: *counts,
            hunks: hunks
                .iter()
                .find(|(hunk_path, _)| hunk_path == path)
                .map(|(_, hunks)| hunks.clone())
                .unwrap_or_default(),
        })
        .collect::<Vec<_>>();
    assert_eq!(shown, expected_files.as_slice());
}

#[gpui::test]
async fn commit_view_matches_git_for_tricky_changes(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;

    let sandbox = Sandbox::new(cx);
    let repository = new_repository(&sandbox.root, "project");
    write(&repository, "mod.txt", "a\nb\nc\n");
    write(&repository, "added.txt", "added\nline\n");
    write(&repository, "deleted.txt", "gone\nline\n");
    write(&repository, "eol.txt", "x\n");
    write(&repository, "eol_added.txt", "y");
    write(&repository, "crlf.txt", "win\r\nline\r\n");
    write(&repository, "empty_deleted.txt", "");
    write(&repository, "deleted_noeol.txt", "no newline");
    write(&repository, "noeol_mod.txt", "one\ntwo");
    write(&repository, "mode.sh", "#!/bin/sh\n");
    write_bytes(&repository, "binary.bin", b"\x00\x01\x02");
    write(&repository, "unchanged.txt", "same\n");
    git(&repository, &["add", "-A"]);
    git(
        &repository,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            "160000,1111111111111111111111111111111111111111,sub",
        ],
    );
    git(&repository, &["commit", "-q", "-m", "base"]);

    write(&repository, "mod.txt", "a\nB\nc\n");
    write(&repository, "added.txt", "added\nline\ntail\n");
    std::fs::remove_file(repository.join("deleted.txt")).expect("the file is removed");
    write(&repository, "eol.txt", "x");
    write(&repository, "eol_added.txt", "y\n");
    write(&repository, "crlf.txt", "win\r\nLINE\r\n");
    write(&repository, "crlf_added.txt", "one\r\ntwo\r\n");
    std::fs::remove_file(repository.join("empty_deleted.txt")).expect("the file is removed");
    std::fs::remove_file(repository.join("deleted_noeol.txt")).expect("the file is removed");
    write(&repository, "empty_added.txt", "");
    write(&repository, "noeol_added.txt", "no newline");
    write(&repository, "noeol_mod.txt", "one\nTWO");
    write_bytes(&repository, "binary.bin", b"\x00\x01\x03");
    write(&repository, "mode.sh", "#!/bin/sh\n");
    std::fs::set_permissions(
        repository.join("mode.sh"),
        std::fs::Permissions::from_mode(0o755),
    )
    .expect("the mode is set");
    git(&repository, &["add", "-A"]);
    git(
        &repository,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            "160000,2222222222222222222222222222222222222222,sub",
        ],
    );
    git(&repository, &["commit", "-q", "-m", "tricky"]);
    let commit = head(&repository);
    let parent = git(&repository, &["rev-parse", "HEAD^"]);

    let numstat = git_numstat(&repository, &commit);
    let hunks = git_hunks(
        &repository,
        &["diff", "-U0", "--no-renames", &parent, &commit],
    );

    let mut scenario = Scenario::open(cx, sandbox, &[&repository]).await;
    let shown = scenario.open_commit_view(&repository, &commit).await;
    assert_commit_view_matches_git(&shown, &numstat, &hunks);
}

#[gpui::test]
async fn revision_diff_matches_git_for_non_utf8_text(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let repository = new_repository(&sandbox.root, "project");
    write_bytes(&repository, "latin1.txt", b"caf\xe9\nline\n");
    git(&repository, &["add", "-A"]);
    git(&repository, &["commit", "-q", "-m", "base"]);
    write_bytes(&repository, "latin1.txt", b"caf\xe9\nLINE\n");
    git(&repository, &["add", "-A"]);
    git(&repository, &["commit", "-q", "-m", "changed"]);
    let commit = head(&repository);
    let parent = git(&repository, &["rev-parse", "HEAD^"]);

    let numstat = git_numstat(&repository, &commit);
    let hunks = git_hunks(
        &repository,
        &["diff", "-U0", "--no-renames", &parent, &commit],
    );

    let mut scenario = Scenario::open(cx, sandbox, &[&repository]).await;
    let shown = scenario
        .open_revision_diff_view(&repository, &parent, &commit, "latin1.txt")
        .await;
    assert_commit_view_matches_git(&shown, &numstat, &hunks);
}

#[gpui::test]
async fn commit_view_matches_git_for_a_root_commit(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let repository = new_repository(&sandbox.root, "project");
    write(&repository, "a.txt", "one\ntwo\n");
    write(&repository, "b.txt", "no newline");
    write(&repository, "empty.txt", "");
    git(&repository, &["add", "-A"]);
    git(&repository, &["commit", "-q", "-m", "root"]);
    let commit = head(&repository);

    let numstat = git_numstat(&repository, &commit);
    let hunks = git_hunks(
        &repository,
        &["show", "--format=", "-U0", "--no-renames", &commit],
    );

    let mut scenario = Scenario::open(cx, sandbox, &[&repository]).await;
    let shown = scenario.open_commit_view(&repository, &commit).await;
    assert_commit_view_matches_git(&shown, &numstat, &hunks);
}

#[gpui::test]
async fn commit_view_matches_git_for_a_merge_commit(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let repository = new_repository(&sandbox.root, "project");
    write(&repository, "common.txt", "one\n");
    git(&repository, &["add", "-A"]);
    git(&repository, &["commit", "-q", "-m", "root"]);
    git(&repository, &["checkout", "-q", "-b", "side"]);
    write(&repository, "side.txt", "side\n");
    git(&repository, &["add", "-A"]);
    git(&repository, &["commit", "-q", "-m", "side"]);
    git(&repository, &["checkout", "-q", "main"]);
    write(&repository, "main.txt", "main\n");
    git(&repository, &["add", "-A"]);
    git(&repository, &["commit", "-q", "-m", "main"]);
    git(&repository, &["merge", "-q", "--no-edit", "side"]);
    let commit = head(&repository);
    let parent = git(&repository, &["rev-parse", "HEAD^"]);

    let numstat = git_numstat(&repository, &commit);
    let hunks = git_hunks(
        &repository,
        &["diff", "-U0", "--no-renames", &parent, &commit],
    );

    let mut scenario = Scenario::open(cx, sandbox, &[&repository]).await;
    let shown = scenario.open_commit_view(&repository, &commit).await;
    assert_commit_view_matches_git(&shown, &numstat, &hunks);
}

fn long_history(sandbox: &Sandbox, commit_count: usize) -> PathBuf {
    let repository = new_repository(&sandbox.root, "project");
    let mut stream = String::new();
    for index in 1..=commit_count {
        let timestamp = FIRST_COMMIT_TIMESTAMP - (commit_count - index) as i64;
        let message = format!("commit {index}");
        stream.push_str(&format!(
            "commit refs/heads/main\nmark :{index}\n\
             committer Test <test@example.com> {timestamp} +0000\ndata {}\n{message}\n",
            message.len()
        ));
        if index > 1 {
            stream.push_str(&format!("from :{}\n", index - 1));
        }
        let content = index.to_string();
        stream.push_str(&format!(
            "M 100644 inline a.txt\ndata {}\n{content}\n",
            content.len()
        ));
    }
    let history = sandbox.root.join("history");
    std::fs::write(&history, stream).expect("the history is written");
    git(
        &repository,
        &[
            "-c",
            &format!(
                "alias.import-history=!git fast-import --quiet < '{}'",
                history.display()
            ),
            "import-history",
        ],
    );
    git(&repository, &["reset", "-q", "--hard", "main"]);
    repository
}

#[gpui::test]
async fn an_external_commit_leaves_the_scrolled_log_where_it_is(cx: &mut TestAppContext) {
    const COMMIT_COUNT: usize = 2 * git::repository::GRAPH_CHUNK_SIZE + 500;

    let sandbox = Sandbox::new(cx);
    let repository = long_history(&sandbox, COMMIT_COUNT);
    let oldest = git(&repository, &["rev-list", "--max-parents=0", "HEAD"]);
    let mut scenario = Scenario::open(cx, sandbox, &[&repository]).await;
    let displayed = |scenario: &mut Scenario| {
        scenario.tab.read_with(&scenario.cx, |tab, cx| {
            tab.commit_table().read(cx).displayed_commit_count()
        })
    };
    scenario
        .wait_for("the whole history", |scenario| {
            displayed(scenario) == COMMIT_COUNT
        })
        .await;
    scenario.focus_log();
    scenario.cx.dispatch_action(menu::SelectLast);
    let row = format!("COMMIT_ROW-{oldest}");
    scenario.center_of(&row).await;

    let table = scenario
        .tab
        .read_with(&scenario.cx, |tab, _| tab.commit_table().clone());
    let displayed_counts = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = scenario.cx.update({
        let displayed_counts = displayed_counts.clone();
        |_, cx| {
            cx.observe(&table, move |table, cx| {
                displayed_counts
                    .borrow_mut()
                    .push(table.read(cx).displayed_commit_count());
            })
        }
    });

    commit_file(&repository, "b.txt", "agent\n", "commit by an agent");
    scenario
        .wait_for("the new commit", |scenario| {
            displayed(scenario) == COMMIT_COUNT + 1
        })
        .await;

    let mut displayed_counts = displayed_counts.take();
    displayed_counts.dedup();
    assert_eq!(displayed_counts, [COMMIT_COUNT, COMMIT_COUNT + 1]);
    assert!(
        scenario.bounds_center(&row).is_some(),
        "the log scrolled away from the oldest commit"
    );
    assert_eq!(scenario.selected(), [oldest]);
}

#[gpui::test]
async fn a_log_that_is_not_on_screen_reads_new_commits_once_it_is_shown(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let history = branched_history(&sandbox);
    let mut scenario = Scenario::open(cx, sandbox, &[&history.repository]).await;
    scenario
        .expect_log(&[
            &history.third,
            &history.second,
            &history.feature_second,
            &history.feature_first,
            &history.first,
        ])
        .await;
    let repository = scenario.repository_at(&history.repository);
    let history_is_loaded = |scenario: &Scenario| {
        repository.read_with(&scenario.cx, |repository, _| {
            repository
                .get_graph_data(
                    LogSource::Filtered(LogFilter::default()),
                    LogOrder::DateOrder,
                )
                .is_some()
        })
    };
    assert!(history_is_loaded(&scenario));

    let workspace = scenario.workspace.clone();
    workspace.update_in(&mut scenario.cx, |workspace, window, cx| {
        Editor::new_file(workspace, &Default::default(), window, cx)
    });
    scenario.cx.run_until_parked();
    let new_commit = commit_file(
        &history.repository,
        "c.txt",
        "agent\n",
        "commit by an agent",
    );
    scenario
        .wait_for("the new head", |scenario| {
            repository.read_with(&scenario.cx, |repository, _| {
                repository
                    .head_commit
                    .as_ref()
                    .is_some_and(|head| head.sha.as_ref() == new_commit)
            })
        })
        .await;
    assert!(!history_is_loaded(&scenario));

    scenario.activate_log();
    scenario
        .expect_log(&[
            &new_commit,
            &history.third,
            &history.second,
            &history.feature_second,
            &history.feature_first,
            &history.first,
        ])
        .await;
}

#[gpui::test]
async fn the_files_of_a_commit_are_listed_without_reading_their_contents(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let repository = new_repository(&sandbox.root, "project");
    write(&repository, "changed.txt", "one\n");
    write(&repository, "deleted.txt", "deleted\n");
    git(&repository, &["add", "-A"]);
    git(&repository, &["commit", "-q", "-m", "first"]);
    let first = head(&repository);
    write(&repository, "changed.txt", "two\n");
    write(&repository, "added.txt", "added\n");
    std::fs::remove_file(repository.join("deleted.txt")).expect("the file is removed");
    git(&repository, &["add", "-A"]);
    git(&repository, &["commit", "-q", "-m", "second"]);
    let second = head(&repository);
    commit_file(&repository, "changed.txt", "three\n", "third");
    // Like a clone made with `--filter=blob:none` that has no connection.
    for revision in [
        format!("{first}:changed.txt"),
        format!("{first}:deleted.txt"),
        format!("{second}:changed.txt"),
    ] {
        let object = git(&repository, &["rev-parse", &revision]);
        let (folder, name) = object.split_at(2);
        std::fs::remove_file(repository.join(".git/objects").join(folder).join(name))
            .expect("the object is removed");
    }

    let mut scenario = Scenario::open(cx, sandbox, &[&repository]).await;
    scenario.click_commit(&second, Modifiers::none()).await;
    for file in ["added.txt", "changed.txt", "deleted.txt"] {
        scenario.center_of(&format!("CHANGE_ROW-{file}")).await;
    }

    scenario.click_commit(&first, Modifiers::none()).await;
    scenario
        .wait_for("the files of the first commit", |scenario| {
            scenario.bounds_center("CHANGE_ROW-added.txt").is_none()
                && ["changed.txt", "deleted.txt"].iter().all(|file| {
                    scenario
                        .bounds_center(&format!("CHANGE_ROW-{file}"))
                        .is_some()
                })
        })
        .await;
}

#[gpui::test]
async fn the_log_stays_near_the_selected_commit_when_a_rewrite_removes_it(cx: &mut TestAppContext) {
    const COMMIT_COUNT: usize = 2_000;

    let sandbox = Sandbox::new(cx);
    let repository = long_history(&sandbox, COMMIT_COUNT);
    let mut scenario = Scenario::open(cx, sandbox, &[&repository]).await;
    let displayed = |scenario: &mut Scenario| {
        scenario.tab.read_with(&scenario.cx, |tab, cx| {
            tab.commit_table().read(cx).displayed_commit_count()
        })
    };
    scenario
        .wait_for("the whole history", |scenario| {
            displayed(scenario) == COMMIT_COUNT
        })
        .await;
    let selected = git(&repository, &["rev-parse", "HEAD~1500"]);
    let survivor = git(&repository, &["rev-parse", "HEAD~1501"]);
    let table = scenario
        .tab
        .read_with(&scenario.cx, |tab, _| tab.commit_table().clone());
    table.update_in(&mut scenario.cx, |table, window, cx| {
        table.jump_to_revision(selected.clone().into(), window, cx)
    });
    let row = format!("COMMIT_ROW-{survivor}");
    let before = scenario.center_of(&row).await;

    // Like a rebase that rewrote the selected commit and squashed those after it.
    let mut parent = survivor.clone();
    for index in 0..3 {
        parent = git(
            &repository,
            &[
                "commit-tree",
                &format!("{survivor}^{{tree}}"),
                "-p",
                &parent,
                "-m",
                &format!("rewritten {index}"),
            ],
        );
    }
    let kept = git(&repository, &["rev-list", "--count", &parent])
        .parse::<usize>()
        .expect("git counts commits");
    git(&repository, &["reset", "-q", "--hard", &parent]);
    scenario
        .wait_for("the rewritten history", |scenario| {
            displayed(scenario) == kept
        })
        .await;

    assert!(scenario.selected().is_empty());
    let after = scenario.bounds_center(&row);
    assert!(
        after.is_some_and(|after| after.y <= before.y),
        "the commit next to the removed one moved from {before:?} to {after:?}"
    );
}
