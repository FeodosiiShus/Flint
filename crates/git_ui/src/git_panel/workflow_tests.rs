#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 2188 lines")
)]
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use editor::SelectionEffects;
use fs::RealFs;
use git::status::StageStatus;
use gpui::{Modifiers, TestAppContext, VisualTestContext};
use language::Point;
use picker::PickerDelegate as _;
use project::trusted_worktrees::DbTrustedPaths;
use serde_json::json;
use settings::SettingsStore;
use util::test::TempTree;
use workspace::MultiWorkspace;

use super::*;
use crate::branch_operations::branch_notification::BranchNotification;
use crate::branch_operations::operation_tests::trust_all_worktrees;
use crate::commit_view::{ApplyCurrentStash, CommitView, DropCurrentStash};
use crate::project_diff::DeployBranchDiff;
use crate::stash_picker::{DropStashItem, ShowStashItem, StashList};

const TICK: Duration = Duration::from_millis(20);
const TIMEOUT: Duration = Duration::from_secs(60);
const FIXED_DATE: &str = "2026-01-02T03:04:05+0000";
const COMMIT_BUTTON: &str = "commit-modal-commit-button";
const COMMIT_AND_PUSH_BUTTON: &str = "commit-modal-commit-and-push-button";

#[allow(clippy::disallowed_methods)]
fn git_output(directory: &Path, arguments: &[&str]) -> std::process::Output {
    util::command::new_std_command("git")
        .args(arguments)
        .current_dir(directory)
        .env("GIT_CONFIG_GLOBAL", "")
        .env("GIT_CONFIG_SYSTEM", "")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_AUTHOR_DATE", FIXED_DATE)
        .env("GIT_COMMITTER_DATE", FIXED_DATE)
        .output()
        .expect("git runs")
}

#[track_caller]
fn git(directory: &Path, arguments: &[&str]) -> String {
    let output = git_output(directory, arguments);
    assert!(
        output.status.success(),
        "git {arguments:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout)
        .trim_end()
        .to_string()
}

fn status(root: &Path) -> Vec<String> {
    let mut lines = git(root, &["status", "--porcelain", "--untracked-files=all"])
        .lines()
        .map(str::to_string)
        .collect::<Vec<_>>();
    lines.sort();
    lines
}

fn head(root: &Path) -> String {
    git(root, &["rev-parse", "HEAD"])
}

fn resolve(root: &Path, revision: &str) -> String {
    git(root, &["rev-parse", revision])
}

fn parent_count(root: &Path) -> usize {
    git(root, &["rev-list", "--parents", "-n1", "HEAD"])
        .split_whitespace()
        .count()
        - 1
}

fn stashes(root: &Path) -> Vec<String> {
    git(root, &["stash", "list", "--format=%gs"])
        .lines()
        .map(str::to_string)
        .collect()
}

fn write(root: &Path, name: &str, content: &str) {
    let path = root.join(name);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("the parent directory is created");
    }
    std::fs::write(path, content).expect("the file is written");
}

fn read(root: &Path, name: &str) -> String {
    std::fs::read_to_string(root.join(name)).expect("the file is readable")
}

fn remove(root: &Path, name: &str) {
    std::fs::remove_file(root.join(name)).expect("the file is removed");
}

fn commit_all(root: &Path, message: &str) {
    git(root, &["add", "--all"]);
    git(root, &["commit", "-q", "-m", message]);
}

fn commit_file(root: &Path, name: &str, content: &str, message: &str) {
    write(root, name, content);
    commit_all(root, message);
}

fn configure(root: &Path) {
    let hooks = root.join(".git/hooks");
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.com"),
        ("commit.gpgsign", "false"),
        ("tag.gpgsign", "false"),
        ("pull.rebase", "false"),
        ("core.autocrlf", "false"),
        ("branch.autoSetupMerge", "true"),
        (
            "core.hooksPath",
            hooks.to_str().expect("the hooks path is valid"),
        ),
    ] {
        git(root, &["config", key, value]);
    }
}

fn initialize(root: &Path) {
    std::fs::create_dir_all(root).expect("the directory is created");
    git(root, &["init", "-q", "-b", "main"]);
    configure(root);
}

fn new_repository(cx: &mut TestAppContext) -> (TempTree, PathBuf) {
    cx.executor().allow_parking();
    let directory = TempTree::new(json!({}));
    let root = directory.path().join("project");
    initialize(&root);
    (directory, root)
}

fn publish(root: &Path) -> PathBuf {
    let base = root.parent().expect("the repository has a parent");
    let remote = base.join("remote.git");
    git(base, &["init", "-q", "--bare", "-b", "main", "remote.git"]);
    git(
        root,
        &[
            "remote",
            "add",
            "origin",
            remote.to_str().expect("the path is valid"),
        ],
    );
    git(root, &["push", "-q", "-u", "origin", "main"]);
    remote
}

fn commit_in_other_clone(remote: &Path, branch: &str, name: &str, content: &str) -> String {
    let base = remote.parent().expect("the remote has a parent");
    let other = base.join("other");
    if !other.exists() {
        git(base, &["clone", "-q", "remote.git", "other"]);
        configure(&other);
    }
    git(&other, &["fetch", "-q", "origin"]);
    git(
        &other,
        &["checkout", "-q", "-B", branch, &format!("origin/{branch}")],
    );
    commit_file(&other, name, content, content);
    git(&other, &["push", "-q", "origin", branch]);
    head(&other)
}

fn install_hook(root: &Path, name: &str, body: &str) {
    use std::os::unix::fs::PermissionsExt as _;
    let path = root.join(".git/hooks").join(name);
    write(
        root,
        &format!(".git/hooks/{name}"),
        &format!("#!/bin/sh\n{body}\n"),
    );
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
        .expect("the hook is executable");
}

fn start_conflicted_merge(root: &Path) {
    commit_file(root, "file.txt", "base\n", "base");
    git(root, &["switch", "-q", "-c", "side"]);
    commit_file(root, "file.txt", "theirs\n", "theirs");
    git(root, &["switch", "-q", "main"]);
    commit_file(root, "file.txt", "ours\n", "ours");
    assert!(
        !git_output(root, &["merge", "side"]).status.success(),
        "the merge conflicts"
    );
}

struct Harness {
    directory: TempTree,
    project: Entity<Project>,
    workspace: Entity<Workspace>,
    panel: Entity<GitPanel>,
    cx: VisualTestContext,
}

impl Harness {
    async fn open(cx: &mut TestAppContext, directory: TempTree) -> Self {
        Self::open_roots(cx, directory, &["project"]).await
    }

    async fn open_roots(cx: &mut TestAppContext, directory: TempTree, roots: &[&str]) -> Self {
        let mut harness = Self::start(cx, directory, roots, |_, _, _| {}).await;
        harness.wait_for_commit_buffer().await;
        harness
    }

    /// Opens the commit dialog in the same turn that creates the panel, as a user who presses
    /// the shortcut right after opening a project does.
    async fn open_with_commit_modal_at_startup(
        cx: &mut TestAppContext,
        directory: TempTree,
    ) -> Self {
        Self::start(cx, directory, &["project"], |workspace, window, cx| {
            let focus_handle = workspace.focus_handle(cx);
            window.focus(&focus_handle, cx);
            window.dispatch_action(Box::new(git::Commit), cx);
        })
        .await
    }

    async fn start(
        cx: &mut TestAppContext,
        directory: TempTree,
        roots: &[&str],
        after_panel: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>),
    ) -> Self {
        cx.update(|cx| {
            let settings_store = SettingsStore::test(cx);
            cx.set_global(settings_store);
            cx.set_global(db::AppDatabase::test_new());
            theme_settings::init(theme::LoadThemes::JustBase, cx);
            editor::init(cx);
            crate::init(cx);
            project::trusted_worktrees::init(DbTrustedPaths::default(), cx);
        });
        let paths = roots
            .iter()
            .map(|root| directory.path().join(root))
            .collect::<Vec<_>>();
        let project = Project::test_with_worktree_trust(
            RealFs::new(None, cx.executor()),
            paths.iter().map(PathBuf::as_path),
            cx,
        )
        .await;
        project
            .update(cx, |project, cx| project.git_scans_complete(cx))
            .await;
        trust_all_worktrees(&project, cx);
        cx.run_until_parked();
        project.read_with(cx, |project, _| {
            project.languages().add(Arc::new(language::Language::new(
                language::LanguageConfig {
                    name: "Git Commit".into(),
                    ..Default::default()
                },
                None,
            )));
        });
        cx.run_until_parked();
        let first_root = paths.first().expect("there is a root").clone();
        let repository = project.read_with(cx, |project, cx| {
            project
                .repositories(cx)
                .values()
                .find(|repository| {
                    repository.read(cx).work_directory_abs_path.as_ref() == first_root
                })
                .cloned()
                .expect("the first root has a repository")
        });
        repository.update(cx, |repository, cx| repository.set_as_active_repository(cx));
        let window =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window
            .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
            .expect("the window is open");
        let mut visual_cx = VisualTestContext::from_window(window.into(), cx);
        let panel = workspace.update_in(&mut visual_cx, |workspace, window, cx| {
            let panel = GitPanel::new_test(workspace, window, cx);
            workspace.add_panel(panel.clone(), window, cx);
            after_panel(workspace, window, cx);
            panel
        });
        Self {
            directory,
            project,
            workspace,
            panel,
            cx: visual_cx,
        }
    }

    async fn wait_for_commit_buffer(&mut self) {
        self.wait_for("the commit message buffer", |harness| {
            harness.commit_buffer_is_loaded()
        })
        .await;
    }

    fn repository_at(&mut self, name: &str) -> Entity<Repository> {
        let root = self.path(name);
        self.project.read_with(&self.cx, |project, cx| {
            project
                .repositories(cx)
                .values()
                .find(|repository| repository.read(cx).work_directory_abs_path.as_ref() == root)
                .cloned()
                .expect("the repository is open")
        })
    }

    fn activate_repository(&mut self, name: &str) {
        let repository = self.repository_at(name);
        repository.update(&mut self.cx, |repository, cx| {
            repository.set_as_active_repository(cx)
        });
        self.cx.run_until_parked();
    }

    fn path(&self, name: &str) -> PathBuf {
        self.directory.path().join(name)
    }

    fn commit_buffer_is_loaded(&mut self) -> bool {
        self.panel.read_with(&self.cx, |panel, cx| {
            panel
                .active_repository
                .as_ref()
                .and_then(|repository| repository.read(cx).commit_message_buffer().cloned())
                .is_some_and(|buffer| buffer == panel.commit_message_buffer(cx))
        })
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

    async fn wait_for_changes(&mut self, count: usize) {
        self.wait_for("the changed files", |harness| {
            harness
                .panel
                .read_with(&harness.cx, |panel, _| panel.status_entries.len() == count)
        })
        .await;
    }

    async fn wait_for_status(&mut self, root: &Path, expected: &[&str]) {
        self.wait_for(&format!("status {expected:?}"), |_| {
            status(root) == expected
        })
        .await;
    }

    async fn wait_for_idle(&mut self) {
        self.wait_for("the running git operation", |harness| {
            harness.panel.read_with(&harness.cx, |panel, _| {
                panel.pending_commit.is_none() && panel.pending_remote_operation.is_none()
            })
        })
        .await;
    }

    async fn wait_for_button(&mut self, selector: &'static str) {
        self.wait_for(selector, |harness| {
            harness.cx.update(|window, _| window.refresh());
            harness.cx.run_until_parked();
            harness.cx.debug_bounds(selector).is_some()
        })
        .await;
    }

    fn click(&mut self, selector: &'static str) {
        let bounds = self
            .cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is not rendered"));
        self.cx.simulate_click(bounds.center(), Modifiers::none());
        self.cx.run_until_parked();
    }

    fn run(&mut self, action: impl Action) {
        self.workspace
            .update_in(&mut self.cx, |workspace, window, cx| {
                let focus_handle = workspace.focus_handle(cx);
                window.focus(&focus_handle, cx);
            });
        self.cx.run_until_parked();
        self.cx.dispatch_action(action);
        self.cx.run_until_parked();
    }

    fn set_message(&mut self, message: &str) {
        self.panel.update(&mut self.cx, |panel, cx| {
            panel
                .commit_message_buffer(cx)
                .update(cx, |buffer, cx| buffer.set_text(message, cx));
        });
        self.cx.run_until_parked();
    }

    fn message(&mut self) -> String {
        self.panel.read_with(&self.cx, |panel, cx| {
            panel.commit_message_buffer(cx).read(cx).text()
        })
    }

    async fn open_commit_modal(&mut self) {
        self.run(git::Commit);
        self.wait_for_button(COMMIT_BUTTON).await;
    }

    async fn commit(&mut self) {
        self.open_commit_modal().await;
        self.click(COMMIT_BUTTON);
        self.wait_for_idle().await;
    }

    fn active_editor(&mut self) -> Option<Entity<Editor>> {
        self.workspace.read_with(&self.cx, |workspace, cx| {
            workspace.active_item(cx)?.act_as::<Editor>(cx)
        })
    }

    fn shown_files(&mut self) -> Vec<String> {
        let Some(editor) = self.active_editor() else {
            return Vec::new();
        };
        editor.read_with(&self.cx, |editor, cx| {
            let multibuffer = editor.buffer().read(cx);
            let mut files = multibuffer
                .snapshot(cx)
                .excerpts()
                .filter_map(|excerpt| {
                    let buffer = multibuffer.buffer(excerpt.context.start.buffer_id)?;
                    let path = buffer.read(cx).file()?.path().as_unix_str().to_string();
                    Some(path)
                })
                .collect::<Vec<_>>();
            files.sort();
            files.dedup();
            files
        })
    }

    async fn wait_for_files(&mut self, files: &[&str]) {
        self.wait_for(&format!("the files {files:?}"), |harness| {
            harness.shown_files() == files
        })
        .await;
    }

    async fn show(&mut self, action: impl Action, files: &[&str]) {
        self.run(action);
        self.wait_for_files(files).await;
    }

    async fn show_uncommitted_changes(&mut self, files: &[&str]) {
        self.show(zed_actions::git::ViewUncommittedChanges, files)
            .await;
    }

    fn place_cursor_on_first_row(&mut self) {
        let editor = self.active_editor().expect("a diff is open");
        editor.update_in(&mut self.cx, |editor, window, cx| {
            editor.focus_handle(cx).focus(window, cx);
            editor.change_selections(SelectionEffects::no_scroll(), window, cx, |selections| {
                selections.select_ranges([Point::zero()..Point::zero()])
            });
        });
        self.cx.run_until_parked();
    }

    fn notice_titles(&mut self) -> Vec<String> {
        self.workspace.read_with(&self.cx, |workspace, cx| {
            workspace
                .notification_views()
                .into_iter()
                .filter_map(|view| view.downcast::<BranchNotification>().ok())
                .filter_map(|notification| {
                    notification
                        .read(cx)
                        .notice()
                        .title
                        .as_ref()
                        .map(|title| title.to_string())
                })
                .collect()
        })
    }

    fn repository(&mut self) -> Entity<Repository> {
        self.panel.read_with(&self.cx, |panel, _| {
            panel
                .active_repository
                .clone()
                .expect("there is an active repository")
        })
    }

    async fn answer_prompt(&mut self, answer: &str) {
        self.wait_for("a prompt", |harness| harness.cx.has_pending_prompt())
            .await;
        self.cx.simulate_prompt_answer(answer);
        self.cx.run_until_parked();
    }
}

#[gpui::test]
async fn stage_all_stages_modified_deleted_renamed_and_untracked_files(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    write(&root, "a.txt", "a\n");
    write(&root, "gone.txt", "gone\n");
    write(&root, "old.txt", "a file that is renamed\nwith two lines\n");
    commit_all(&root, "base");
    write(&root, "a.txt", "changed\n");
    remove(&root, "gone.txt");
    std::fs::rename(root.join("old.txt"), root.join("new.txt")).expect("the file is renamed");
    write(&root, "untracked.txt", "new\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(5).await;

    harness.run(git::StageAll);

    harness
        .wait_for_status(
            &root,
            &[
                "A  untracked.txt",
                "D  gone.txt",
                "M  a.txt",
                "R  old.txt -> new.txt",
            ],
        )
        .await;
}

#[gpui::test]
async fn unstage_all_empties_the_index_and_keeps_the_working_tree(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "a\n", "base");
    write(&root, "a.txt", "changed\n");
    write(&root, "new.txt", "new\n");
    git(&root, &["add", "--all"]);
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(2).await;

    harness.run(git::UnstageAll);

    harness
        .wait_for_status(&root, &[" M a.txt", "?? new.txt"])
        .await;
    assert_eq!(read(&root, "a.txt"), "changed\n");
    assert_eq!(read(&root, "new.txt"), "new\n");
}

#[gpui::test]
async fn the_file_checkbox_stages_the_rest_of_a_partially_staged_file_then_unstages_it(
    cx: &mut TestAppContext,
) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "file.txt", "one\n", "base");
    write(&root, "file.txt", "one\ntwo\n");
    git(&root, &["add", "file.txt"]);
    write(&root, "file.txt", "one\ntwo\nthree\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.show_uncommitted_changes(&["file.txt"]).await;
    harness.wait_for_button("stage-file").await;

    harness.click("stage-file");
    harness.wait_for_status(&root, &["M  file.txt"]).await;
    assert_eq!(git(&root, &["show", ":file.txt"]), "one\ntwo\nthree");

    harness
        .wait_for("the panel to see the file staged", |harness| {
            harness.panel.read_with(&harness.cx, |panel, _| {
                panel
                    .status_entries
                    .first()
                    .is_some_and(|entry| entry.staging == StageStatus::Staged)
            })
        })
        .await;
    harness.click("stage-file");
    harness.wait_for_status(&root, &[" M file.txt"]).await;
    assert_eq!(read(&root, "file.txt"), "one\ntwo\nthree\n");
}

#[gpui::test]
async fn the_file_checkbox_of_a_deleted_file_stages_the_deletion(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "file.txt", "content\n", "base");
    remove(&root, "file.txt");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.show_uncommitted_changes(&["file.txt"]).await;
    harness.wait_for_button("stage-file").await;

    harness.click("stage-file");

    harness.wait_for_status(&root, &["D  file.txt"]).await;
}

#[gpui::test]
async fn stage_all_leaves_the_other_repository_of_the_project_alone(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    let second = directory.path().join("second");
    initialize(&second);
    for repository in [&root, &second] {
        commit_file(repository, "file.txt", "base\n", "base");
        write(repository, "file.txt", "changed\n");
    }
    let mut harness = Harness::open_roots(cx, directory, &["project", "second"]).await;
    harness.wait_for_changes(1).await;

    harness.run(git::StageAll);

    harness.wait_for_status(&root, &["M  file.txt"]).await;
    assert_eq!(status(&second), [" M file.txt"]);
}

async fn open_diff_of_inactive_repository(
    cx: &mut TestAppContext,
) -> (Harness, Entity<Repository>) {
    let (directory, root) = new_repository(cx);
    let second = directory.path().join("second");
    initialize(&second);
    commit_file(&root, "file.txt", "base\n", "base");
    commit_file(&second, "other.txt", "base\n", "base");
    write(&root, "file.txt", "changed\n");
    write(&second, "other.txt", "changed\n");
    let mut harness = Harness::open_roots(cx, directory, &["project", "second"]).await;
    harness.wait_for_changes(1).await;
    harness.show_uncommitted_changes(&["file.txt"]).await;
    let second_path = harness.path("second");
    let second_repository = harness.project.read_with(&harness.cx, |project, cx| {
        project
            .repositories(cx)
            .values()
            .find(|repository| repository.read(cx).work_directory_abs_path.as_ref() == second_path)
            .cloned()
            .expect("the second root has a repository")
    });
    second_repository.update(&mut harness.cx, |repository, cx| {
        repository.set_as_active_repository(cx)
    });
    harness
        .panel
        .update_in(&mut harness.cx, |panel, window, cx| {
            panel.schedule_update(window, cx)
        });
    harness
        .wait_for("the second repository to be shown", |harness| {
            harness.panel.read_with(&harness.cx, |panel, _| {
                panel
                    .status_entries
                    .iter()
                    .any(|entry| entry.repo_path.as_unix_str() == "other.txt")
            })
        })
        .await;
    (harness, second_repository)
}

#[gpui::test]
async fn committing_from_the_branches_popup_ignores_the_repository_of_the_focused_diff(
    cx: &mut TestAppContext,
) {
    let (mut harness, second_repository) = open_diff_of_inactive_repository(cx).await;
    let context = BranchContext::new(harness.workspace.downgrade(), second_repository.clone());

    harness
        .cx
        .update(|window, cx| context.commit_changes(window, cx));
    harness.wait_for_button(COMMIT_BUTTON).await;

    assert_eq!(harness.repository(), second_repository);
    assert!(harness.commit_buffer_is_loaded());
}

#[gpui::test]
async fn committing_from_a_diff_of_a_removed_repository_opens_no_dialog(cx: &mut TestAppContext) {
    let (mut harness, second_repository) = open_diff_of_inactive_repository(cx).await;
    let root = harness.path("project");
    harness.project.update(&mut harness.cx, |project, cx| {
        let worktree = project
            .worktrees(cx)
            .find(|worktree| worktree.read(cx).abs_path().as_ref() == root)
            .expect("the first root is open");
        let worktree_id = worktree.read(cx).id();
        project.remove_worktree(worktree_id, cx);
    });
    harness.cx.run_until_parked();
    harness
        .workspace
        .update_in(&mut harness.cx, |workspace, window, cx| {
            let item = workspace.active_item(cx).expect("the diff is open");
            item.item_focus_handle(cx).focus(window, cx);
        });
    harness.cx.run_until_parked();
    let toast_count = std::rc::Rc::new(std::cell::Cell::new(0));
    let _toast_subscription = harness.cx.update(|_, cx| {
        let toast_count = toast_count.clone();
        cx.observe_new::<StatusToast>(move |_, _, _| toast_count.set(toast_count.get() + 1))
    });

    harness.cx.dispatch_action(git::Commit);
    harness.cx.run_until_parked();

    assert_eq!(toast_count.get(), 1, "the user is told why nothing opened");
    assert_eq!(harness.repository(), second_repository);
    harness.workspace.read_with(&harness.cx, |workspace, cx| {
        assert!(workspace.active_modal::<CommitModal>(cx).is_none());
    });
}

#[gpui::test]
async fn the_commit_dialog_opens_while_another_git_job_is_running(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "file.txt", "base\n", "base");
    let mut harness = Harness::open(cx, directory).await;
    let repository = harness.repository();
    let (finish_job, job_finished) = futures::channel::oneshot::channel::<()>();
    let running_job = repository.update(&mut harness.cx, |repository, _| {
        repository.send_job("blocked", None, move |_, _| job_finished)
    });
    let context = BranchContext::new(harness.workspace.downgrade(), repository);

    harness
        .cx
        .update(|window, cx| context.commit_changes(window, cx));
    harness.cx.run_until_parked();

    harness.workspace.read_with(&harness.cx, |workspace, cx| {
        assert!(workspace.active_modal::<CommitModal>(cx).is_some());
    });
    finish_job.send(()).expect("the job is still running");
    running_job
        .await
        .expect("the job completes")
        .expect("the job is not cancelled");
}

#[gpui::test]
async fn committing_from_a_diff_commits_the_repository_the_diff_shows(cx: &mut TestAppContext) {
    let (mut harness, _) = open_diff_of_inactive_repository(cx).await;
    let root = harness.path("project");
    let second = harness.path("second");
    let second_head = head(&second);

    harness.cx.dispatch_action(git::Commit);
    harness.wait_for_button(COMMIT_BUTTON).await;
    harness
        .wait_for("the shown repository to be active", |harness| {
            harness.commit_buffer_is_loaded()
                && harness.panel.read_with(&harness.cx, |panel, _| {
                    panel
                        .status_entries
                        .iter()
                        .any(|entry| entry.repo_path.as_unix_str() == "file.txt")
                })
        })
        .await;
    harness.set_message("From the diff");
    harness.click(COMMIT_BUTTON);
    harness.wait_for_idle().await;

    assert_eq!(git(&root, &["log", "-1", "--format=%s"]), "From the diff");
    assert_eq!(head(&second), second_head);
    assert_eq!(status(&second), [" M other.txt"]);
}

#[gpui::test]
async fn staging_one_hunk_and_committing_leaves_the_other_hunk_uncommitted(
    cx: &mut TestAppContext,
) {
    let (directory, root) = new_repository(cx);
    let lines = (1..=30)
        .map(|line| format!("line {line}\n"))
        .collect::<String>();
    commit_file(&root, "file.txt", &lines, "base");
    let changed = lines
        .replace("line 1\n", "first change\n")
        .replace("line 30\n", "last change\n");
    write(&root, "file.txt", &changed);
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.show_uncommitted_changes(&["file.txt"]).await;
    harness.place_cursor_on_first_row();

    harness.cx.dispatch_action(git::ToggleStaged);
    harness.wait_for_status(&root, &["MM file.txt"]).await;
    harness
        .wait_for("the panel to see the staged hunk", |harness| {
            harness
                .panel
                .read_with(&harness.cx, |panel, _| panel.has_staged_changes())
        })
        .await;
    harness.set_message("First hunk");
    harness.commit().await;

    let committed = git(&root, &["show", "HEAD:file.txt"]);
    assert!(committed.starts_with("first change\n"), "{committed}");
    assert!(committed.ends_with("line 30"), "{committed}");
    assert_eq!(read(&root, "file.txt"), changed);
    assert_eq!(status(&root), [" M file.txt"]);
}

#[gpui::test]
async fn a_commit_is_refused_while_a_conflict_is_unresolved(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    start_conflicted_merge(&root);
    let before = head(&root);
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.set_message("Too early");
    harness.open_commit_modal().await;

    harness.cx.dispatch_action(git::Commit);
    harness.cx.run_until_parked();

    let (prompt, _) = harness.cx.pending_prompt().expect("the commit is refused");
    assert_eq!(
        prompt,
        "There are still conflicts. You must stage these before committing"
    );
    assert_eq!(head(&root), before);
    assert_eq!(status(&root), ["UU file.txt"]);
}

#[gpui::test]
async fn staging_a_resolved_conflict_and_committing_creates_a_merge_commit(
    cx: &mut TestAppContext,
) {
    let (directory, root) = new_repository(cx);
    start_conflicted_merge(&root);
    let side = resolve(&root, "side");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    write(&root, "file.txt", "merged\n");

    harness.run(git::StageAll);
    harness.wait_for_status(&root, &["M  file.txt"]).await;
    harness
        .wait_for("the conflict to be resolved", |harness| {
            harness.panel.read_with(&harness.cx, |panel, _| {
                !panel.has_unstaged_conflicts() && panel.has_staged_changes()
            })
        })
        .await;
    harness.commit().await;

    assert_eq!(parent_count(&root), 2);
    assert_eq!(resolve(&root, "HEAD^2"), side);
    assert_eq!(git(&root, &["show", "HEAD:file.txt"]), "merged");
    assert!(git(&root, &["log", "-1", "--format=%s"]).starts_with("Merge branch 'side'"));
    assert!(!git(&root, &["log", "-1", "--format=%B"]).contains('#'));
}

#[gpui::test]
async fn a_merge_resolved_to_our_side_can_still_be_committed(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    start_conflicted_merge(&root);
    let side = resolve(&root, "side");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    write(&root, "file.txt", "ours\n");

    harness.run(git::StageAll);
    harness.wait_for_status(&root, &[]).await;
    harness.wait_for_changes(0).await;
    harness.commit().await;

    assert_eq!(parent_count(&root), 2);
    assert_eq!(resolve(&root, "HEAD^2"), side);
    assert!(!root.join(".git/MERGE_HEAD").exists());
}

#[gpui::test]
async fn committing_with_nothing_staged_takes_tracked_changes_and_leaves_untracked_files(
    cx: &mut TestAppContext,
) {
    let (directory, root) = new_repository(cx);
    write(&root, "a.txt", "a\n");
    write(&root, "gone.txt", "gone\n");
    commit_all(&root, "base");
    write(&root, "a.txt", "changed\n");
    remove(&root, "gone.txt");
    write(&root, "untracked.txt", "new\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(3).await;
    harness.set_message("Tracked");

    harness.commit().await;

    assert_eq!(
        git(&root, &["show", "--name-status", "--format=", "HEAD"]),
        "M\ta.txt\nD\tgone.txt"
    );
    assert_eq!(status(&root), ["?? untracked.txt"]);
}

#[gpui::test]
async fn committing_with_a_staged_file_leaves_the_unstaged_one_alone(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    write(&root, "a.txt", "a\n");
    write(&root, "b.txt", "b\n");
    commit_all(&root, "base");
    write(&root, "a.txt", "changed\n");
    write(&root, "b.txt", "changed\n");
    git(&root, &["add", "a.txt"]);
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(2).await;
    harness.set_message("Only a");

    harness.commit().await;

    assert_eq!(
        git(&root, &["show", "--name-status", "--format=", "HEAD"]),
        "M\ta.txt"
    );
    assert_eq!(status(&root), [" M b.txt"]);
}

#[gpui::test]
async fn a_multi_line_message_is_committed_with_its_line_breaks(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "a\n", "base");
    write(&root, "a.txt", "changed\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    let message = "Subject line\n\nBody first line\nBody second line";
    harness.set_message(message);

    harness.commit().await;

    assert_eq!(git(&root, &["log", "-1", "--format=%B"]), message);
}

#[gpui::test]
async fn message_lines_starting_with_a_hash_are_committed(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    git(&root, &["config", "commit.cleanup", "default"]);
    commit_file(&root, "a.txt", "a\n", "base");
    write(&root, "a.txt", "changed\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    let message = "#42 Fix login\n\n# Steps\ndone";
    harness.set_message(message);

    harness.commit().await;

    assert_eq!(git(&root, &["log", "-1", "--format=%B"]), message);
}

#[gpui::test]
async fn comment_lines_of_the_commit_template_are_not_committed(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "a\n", "base");
    let template = "\n# Explain why.\n# Keep it short.\n";
    write(&root, ".git/commit-template", template);
    git(
        &root,
        &["config", "commit.template", ".git/commit-template"],
    );
    write(&root, "a.txt", "changed\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness
        .wait_for("the commit template", |harness| {
            harness.message() == template
        })
        .await;
    harness.set_message(&format!("Fix login{template}"));

    harness.commit().await;

    assert_eq!(git(&root, &["log", "-1", "--format=%B"]), "Fix login");
}

#[gpui::test]
async fn a_whitespace_only_message_commits_nothing(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "a\n", "base");
    write(&root, "a.txt", "changed\n");
    let before = head(&root);
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.set_message("  \n\n  ");

    harness.commit().await;

    assert_eq!(head(&root), before);
    assert_eq!(status(&root), [" M a.txt"]);
}

#[gpui::test]
async fn sign_off_adds_the_trailer_to_the_commit(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "a\n", "base");
    write(&root, "a.txt", "changed\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.set_message("Signed");
    harness
        .panel
        .update_in(&mut harness.cx, |panel, window, cx| {
            panel.toggle_signoff_enabled(&Signoff, window, cx)
        });

    harness.commit().await;

    assert_eq!(
        git(&root, &["log", "-1", "--format=%B"]),
        "Signed\n\nSigned-off-by: Test <test@example.com>"
    );
}

#[gpui::test]
async fn a_failing_pre_commit_hook_keeps_the_message_and_the_head(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "a\n", "base");
    install_hook(&root, "pre-commit", "echo refused >&2\nexit 1");
    write(&root, "a.txt", "changed\n");
    let before = head(&root);
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.set_message("Refused by the hook");

    harness.commit().await;

    assert_eq!(head(&root), before);
    assert_eq!(harness.message(), "Refused by the hook");
    assert_eq!(harness.notice_titles(), ["Commit failed with error"]);
    assert_eq!(read(&root, "a.txt"), "changed\n");
}

#[gpui::test]
async fn a_commit_retried_after_a_failing_hook_contains_the_fixed_file(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "a\n", "base");
    install_hook(
        &root,
        "pre-commit",
        "! git grep --cached -q broken -- a.txt",
    );
    write(&root, "a.txt", "broken\n");
    let before = head(&root);
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.set_message("Retried");

    harness.commit().await;

    assert_eq!(head(&root), before);
    assert_eq!(status(&root), [" M a.txt"]);

    write(&root, "a.txt", "fixed\n");
    harness.commit().await;

    assert_eq!(git(&root, &["show", "HEAD:a.txt"]), "fixed");
    assert_eq!(status(&root), Vec::<String>::new());
}

#[gpui::test]
async fn files_changed_by_a_pre_commit_hook_are_part_of_the_commit(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "a\n", "base");
    install_hook(
        &root,
        "pre-commit",
        "echo generated > generated.txt\ngit add generated.txt",
    );
    write(&root, "a.txt", "changed\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.set_message("With a generated file");

    harness.commit().await;

    assert_eq!(git(&root, &["show", "HEAD:generated.txt"]), "generated");
    assert_eq!(status(&root), Vec::<String>::new());
}

#[gpui::test]
async fn skipping_hooks_commits_past_a_failing_hook(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "a\n", "base");
    install_hook(&root, "pre-commit", "exit 1");
    write(&root, "a.txt", "changed\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.set_message("Without hooks");
    harness.open_commit_modal().await;

    harness.cx.dispatch_action(SkipHooks);
    harness.cx.run_until_parked();
    harness.click(COMMIT_BUTTON);
    harness.wait_for_idle().await;

    assert_eq!(git(&root, &["log", "-1", "--format=%s"]), "Without hooks");
}

#[gpui::test]
async fn amending_replaces_the_last_commit_and_includes_the_new_change(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    commit_file(&root, "a.txt", "two\n", "two");
    let first = resolve(&root, "HEAD^");
    write(&root, "a.txt", "three\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;

    harness.run(git::Amend);
    harness.wait_for_button(COMMIT_BUTTON).await;
    harness
        .wait_for("the last message", |harness| {
            harness.message().trim() == "two"
        })
        .await;
    harness.set_message("two amended");
    harness.click(COMMIT_BUTTON);
    harness.wait_for_idle().await;

    assert_eq!(resolve(&root, "HEAD^"), first);
    assert_eq!(git(&root, &["log", "-1", "--format=%s"]), "two amended");
    assert_eq!(git(&root, &["show", "HEAD:a.txt"]), "three");
}

#[gpui::test]
async fn amending_a_clean_tree_rewrites_only_the_message(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    commit_file(&root, "a.txt", "two\n", "two");
    let first = resolve(&root, "HEAD^");
    let tree = resolve(&root, "HEAD^{tree}");
    let mut harness = Harness::open(cx, directory).await;

    harness.run(git::Amend);
    harness.wait_for_button(COMMIT_BUTTON).await;
    harness
        .wait_for("the last message", |harness| {
            harness.message().trim() == "two"
        })
        .await;
    harness.set_message("renamed");
    harness.click(COMMIT_BUTTON);
    harness.wait_for_idle().await;

    assert_eq!(resolve(&root, "HEAD^"), first);
    assert_eq!(resolve(&root, "HEAD^{tree}"), tree);
    assert_eq!(git(&root, &["log", "-1", "--format=%s"]), "renamed");
}

#[gpui::test]
async fn uncommit_keeps_the_changes_staged_and_restores_the_message(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    let first = head(&root);
    commit_file(&root, "a.txt", "two\n", "two");
    let mut harness = Harness::open(cx, directory).await;

    harness.run(git::Uncommit);
    harness.wait_for_idle().await;

    assert_eq!(head(&root), first);
    assert_eq!(status(&root), ["M  a.txt"]);
    assert_eq!(harness.message().trim(), "two");
}

#[gpui::test]
async fn uncommitting_during_an_amend_keeps_the_uncommitted_message(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    let first = head(&root);
    commit_file(&root, "a.txt", "two\n", "two");
    let mut harness = Harness::open(cx, directory).await;
    harness.set_message("draft");
    harness.run(git::Amend);
    harness
        .wait_for("the last message", |harness| {
            harness.message().trim() == "two"
        })
        .await;

    harness.run(git::Uncommit);
    harness.wait_for_idle().await;
    harness
        .wait_for("amend mode to end", |harness| {
            !harness
                .panel
                .read_with(&harness.cx, |panel, _| panel.amend_pending())
        })
        .await;

    assert_eq!(head(&root), first);
    assert_eq!(harness.message().trim(), "two");
}

#[gpui::test]
async fn cancelling_the_uncommit_of_a_pushed_commit_keeps_it(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    commit_file(&root, "a.txt", "two\n", "two");
    publish(&root);
    let pushed = head(&root);
    let mut harness = Harness::open(cx, directory).await;

    harness.run(git::Uncommit);
    harness
        .wait_for("the warning", |harness| harness.cx.has_pending_prompt())
        .await;
    let (_, detail) = harness.cx.pending_prompt().expect("the warning is shown");
    assert_eq!(detail, "This commit was already pushed to origin/main.");
    harness.cx.simulate_prompt_answer("Cancel");
    harness.wait_for_idle().await;

    assert_eq!(head(&root), pushed);
    assert_eq!(status(&root), Vec::<String>::new());
}

#[gpui::test]
async fn uncommitting_the_only_commit_leaves_it_in_place(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    let only = head(&root);
    let mut harness = Harness::open(cx, directory).await;

    harness.run(git::Uncommit);
    harness.wait_for_idle().await;

    assert_eq!(head(&root), only);
    assert_eq!(status(&root), Vec::<String>::new());
}

#[gpui::test]
async fn a_draft_message_survives_a_branch_switch(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    let mut harness = Harness::open(cx, directory).await;
    harness.set_message("Unfinished thought");

    git(&root, &["switch", "-q", "-c", "other"]);
    harness
        .wait_for("the new branch", |harness| {
            let repository = harness.repository();
            repository.read_with(&harness.cx, |repository, _| {
                repository
                    .branch
                    .as_ref()
                    .is_some_and(|branch| branch.name() == "other")
            })
        })
        .await;

    assert!(harness.commit_buffer_is_loaded());
    assert_eq!(harness.message(), "Unfinished thought");
}

#[gpui::test]
async fn committing_on_a_detached_head_moves_no_branch(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    let main = head(&root);
    git(&root, &["switch", "-q", "--detach"]);
    write(&root, "a.txt", "two\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.set_message("Detached work");

    harness.commit().await;

    assert_eq!(resolve(&root, "HEAD^"), main);
    assert_eq!(resolve(&root, "refs/heads/main"), main);
}

#[gpui::test]
async fn commit_and_push_publishes_the_first_commit_of_an_unborn_repository(
    cx: &mut TestAppContext,
) {
    let (directory, root) = new_repository(cx);
    let remote = directory.path().join("remote.git");
    git(
        directory.path(),
        &["init", "-q", "--bare", "-b", "main", "remote.git"],
    );
    git(
        &root,
        &[
            "remote",
            "add",
            "origin",
            remote.to_str().expect("the path is valid"),
        ],
    );
    write(&root, "a.txt", "one\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.run(git::StageAll);
    harness
        .wait_for("the staged file", |harness| {
            harness
                .panel
                .read_with(&harness.cx, |panel, _| panel.has_staged_changes())
        })
        .await;
    harness.set_message("First commit");
    harness.open_commit_modal().await;

    harness.click(COMMIT_AND_PUSH_BUTTON);
    harness
        .wait_for("the remote branch", |_| {
            git_output(&remote, &["rev-parse", "--verify", "-q", "main"])
                .status
                .success()
        })
        .await;
    harness.wait_for_idle().await;

    assert_eq!(resolve(&remote, "main"), head(&root));
    assert_eq!(
        git(&root, &["rev-parse", "--abbrev-ref", "main@{upstream}"]),
        "origin/main"
    );
}

#[gpui::test]
async fn commit_and_push_updates_the_tracked_remote_branch(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    let remote = publish(&root);
    let published = head(&root);
    write(&root, "a.txt", "two\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.set_message("Second");
    harness.open_commit_modal().await;

    harness.click(COMMIT_AND_PUSH_BUTTON);
    harness
        .wait_for("the pushed commit", |_| {
            resolve(&remote, "main") != published
        })
        .await;
    harness.wait_for_idle().await;

    assert_eq!(resolve(&remote, "main"), head(&root));
}

#[gpui::test]
async fn stash_all_with_a_message_takes_everything_and_pop_brings_it_back(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    write(&root, "a.txt", "changed\n");
    write(&root, "untracked.txt", "new\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(2).await;

    harness.run(git::StashAll);
    harness
        .wait_for("the stash dialog", |harness| {
            harness.workspace.read_with(&harness.cx, |workspace, cx| {
                workspace.active_modal::<StashMessageModal>(cx).is_some()
            })
        })
        .await;
    harness.cx.simulate_input("work in progress");
    harness.cx.dispatch_action(menu::Confirm);
    harness.wait_for_status(&root, &[]).await;
    assert_eq!(stashes(&root), ["On main: work in progress"]);

    harness.run(StashPop);
    harness
        .wait_for_status(&root, &[" M a.txt", "?? untracked.txt"])
        .await;
    assert_eq!(read(&root, "a.txt"), "changed\n");
    // Pop restores the files before it drops the entry.
    harness
        .wait_for("the popped stash to be dropped", |_| {
            let entry = git_output(&root, &["rev-parse", "--verify", "--quiet", "refs/stash"]);
            entry.status.code() == Some(1)
        })
        .await;
    assert_eq!(stashes(&root), Vec::<String>::new());
}

#[gpui::test]
async fn stash_tracked_leaves_untracked_files_in_place(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    write(&root, "a.txt", "changed\n");
    write(&root, "untracked.txt", "new\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(2).await;

    harness.run(StashTracked);
    harness
        .wait_for("the stash dialog", |harness| {
            harness.workspace.read_with(&harness.cx, |workspace, cx| {
                workspace.active_modal::<StashMessageModal>(cx).is_some()
            })
        })
        .await;
    harness.cx.dispatch_action(menu::Confirm);

    harness.wait_for_status(&root, &["?? untracked.txt"]).await;
    assert_eq!(read(&root, "a.txt"), "one\n");
    assert_eq!(stashes(&root).len(), 1);
}

#[gpui::test]
async fn stash_staged_takes_only_the_index(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    write(&root, "a.txt", "a\n");
    write(&root, "b.txt", "b\n");
    commit_all(&root, "base");
    write(&root, "a.txt", "staged\n");
    git(&root, &["add", "a.txt"]);
    write(&root, "b.txt", "unstaged\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(2).await;

    harness.run(StashStaged);
    harness
        .wait_for("the stash dialog", |harness| {
            harness.workspace.read_with(&harness.cx, |workspace, cx| {
                workspace.active_modal::<StashMessageModal>(cx).is_some()
            })
        })
        .await;
    harness.cx.dispatch_action(menu::Confirm);

    harness.wait_for_status(&root, &[" M b.txt"]).await;
    assert_eq!(read(&root, "b.txt"), "unstaged\n");
    assert_eq!(
        git(&root, &["stash", "show", "--name-only", "stash@{0}"]),
        "a.txt"
    );
}

#[gpui::test]
async fn stash_apply_restores_the_change_and_keeps_the_entry(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    write(&root, "a.txt", "stashed\n");
    git(&root, &["stash", "push", "-q", "-m", "kept"]);
    let mut harness = Harness::open(cx, directory).await;

    harness.run(StashApply);

    harness.wait_for_status(&root, &[" M a.txt"]).await;
    assert_eq!(read(&root, "a.txt"), "stashed\n");
    assert_eq!(stashes(&root), ["On main: kept"]);
}

#[gpui::test]
async fn a_pop_that_would_overwrite_local_work_keeps_both(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    write(&root, "a.txt", "stashed\n");
    git(&root, &["stash", "push", "-q", "-m", "kept"]);
    write(&root, "a.txt", "local\n");
    let mut harness = Harness::open(cx, directory).await;

    harness.run(StashPop);
    harness
        .wait_for("the failure", |harness| {
            harness.notice_titles() == ["Unstash failed"]
        })
        .await;

    assert_eq!(read(&root, "a.txt"), "local\n");
    assert_eq!(stashes(&root), ["On main: kept"]);
}

#[gpui::test]
async fn a_pop_that_cannot_restore_an_untracked_file_reports_it_and_keeps_the_stash(
    cx: &mut TestAppContext,
) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    write(&root, "a.txt", "stashed\n");
    write(&root, "new.txt", "stashed\n");
    git(
        &root,
        &["stash", "push", "-q", "--include-untracked", "-m", "kept"],
    );
    write(&root, "new.txt", "local\n");
    let mut harness = Harness::open(cx, directory).await;

    harness.run(StashPop);
    harness
        .wait_for("the failure", |harness| {
            harness.notice_titles() == ["Unstash failed"]
        })
        .await;

    assert_eq!(read(&root, "new.txt"), "local\n");
    assert_eq!(stashes(&root), ["On main: kept"]);
}

fn two_stashes(root: &Path) {
    write(root, "a.txt", "a\n");
    write(root, "b.txt", "b\n");
    commit_all(root, "base");
    write(root, "a.txt", "older\n");
    git(root, &["stash", "push", "-q", "-m", "older"]);
    write(root, "b.txt", "newer\n");
    git(root, &["stash", "push", "-q", "-m", "newer"]);
}

async fn open_stash_picker(harness: &mut Harness, count: usize) -> Entity<StashList> {
    harness.run(zed_actions::git::ViewStash);
    harness
        .wait_for("the stash picker", |harness| {
            harness.workspace.read_with(&harness.cx, |workspace, cx| {
                workspace.active_modal::<StashList>(cx).is_some_and(|list| {
                    list.read(cx).picker.read(cx).delegate.match_count() == count
                })
            })
        })
        .await;
    harness
        .workspace
        .read_with(&harness.cx, |workspace, cx| {
            workspace.active_modal::<StashList>(cx)
        })
        .expect("the stash picker is open")
}

fn select_stash(harness: &mut Harness, list: &Entity<StashList>, index: usize) {
    list.update_in(&mut harness.cx, |list, window, cx| {
        list.picker.update(cx, |picker, cx| {
            picker.set_selected_index(index, None, false, window, cx)
        })
    });
    harness.cx.run_until_parked();
}

#[gpui::test]
async fn popping_an_older_stash_from_the_picker_leaves_the_newer_one(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    two_stashes(&root);
    let mut harness = Harness::open(cx, directory).await;
    let list = open_stash_picker(&mut harness, 2).await;
    select_stash(&mut harness, &list, 1);

    harness.cx.dispatch_action(menu::SecondaryConfirm);
    harness.wait_for_status(&root, &[" M a.txt"]).await;

    assert_eq!(read(&root, "a.txt"), "older\n");
    assert_eq!(read(&root, "b.txt"), "b\n");
    assert_eq!(stashes(&root), ["On main: newer"]);
}

#[gpui::test]
async fn dropping_a_stash_from_the_picker_removes_exactly_that_one(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    two_stashes(&root);
    let mut harness = Harness::open(cx, directory).await;
    let list = open_stash_picker(&mut harness, 2).await;
    select_stash(&mut harness, &list, 1);

    harness.cx.dispatch_action(DropStashItem);
    harness.answer_prompt("Yes").await;
    harness
        .wait_for("the dropped stash", |_| stashes(&root).len() == 1)
        .await;

    assert_eq!(stashes(&root), ["On main: newer"]);
    assert_eq!(status(&root), Vec::<String>::new());
}

async fn view_newest_stash(harness: &mut Harness) {
    let list = open_stash_picker(harness, 1).await;
    select_stash(harness, &list, 0);
    harness.cx.dispatch_action(ShowStashItem);
    harness
        .wait_for("the stash view", |harness| {
            harness.workspace.read_with(&harness.cx, |workspace, cx| {
                workspace.active_item_as::<CommitView>(cx).is_some()
            })
        })
        .await;
}

#[gpui::test]
async fn applying_from_the_stash_view_keeps_the_entry(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    write(&root, "a.txt", "stashed\n");
    git(&root, &["stash", "push", "-q", "-m", "viewed"]);
    let mut harness = Harness::open(cx, directory).await;
    view_newest_stash(&mut harness).await;

    harness.cx.dispatch_action(ApplyCurrentStash);
    harness.answer_prompt("Apply").await;
    harness.wait_for_status(&root, &[" M a.txt"]).await;

    assert_eq!(read(&root, "a.txt"), "stashed\n");
    assert_eq!(stashes(&root), ["On main: viewed"]);
}

#[gpui::test]
async fn dropping_from_the_stash_view_removes_the_entry_without_applying_it(
    cx: &mut TestAppContext,
) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    write(&root, "a.txt", "stashed\n");
    git(&root, &["stash", "push", "-q", "-m", "viewed"]);
    let mut harness = Harness::open(cx, directory).await;
    view_newest_stash(&mut harness).await;

    harness.cx.dispatch_action(DropCurrentStash);
    harness.answer_prompt("Drop").await;
    harness
        .wait_for("the dropped stash", |_| stashes(&root).is_empty())
        .await;

    assert_eq!(read(&root, "a.txt"), "one\n");
}

async fn show_empty_diff_with_button(harness: &mut Harness, selector: &'static str) {
    harness.run(zed_actions::git::ViewUncommittedChanges);
    harness.wait_for_button(selector).await;
}

#[gpui::test]
async fn publish_creates_the_remote_branch_and_tracks_it(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    let remote = publish(&root);
    git(&root, &["switch", "-q", "-c", "feature"]);
    commit_file(&root, "b.txt", "feature\n", "feature");
    let mut harness = Harness::open(cx, directory).await;
    show_empty_diff_with_button(&mut harness, "remote-button-Publish").await;

    harness.click("remote-button-Publish");
    harness
        .wait_for("the published branch", |_| {
            git_output(&remote, &["rev-parse", "--verify", "-q", "feature"])
                .status
                .success()
        })
        .await;
    harness.wait_for_idle().await;

    assert_eq!(resolve(&remote, "feature"), head(&root));
    assert_eq!(
        git(&root, &["rev-parse", "--abbrev-ref", "feature@{upstream}"]),
        "origin/feature"
    );
}

#[gpui::test]
async fn an_ahead_branch_offers_push_and_pushes(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    let remote = publish(&root);
    commit_file(&root, "a.txt", "two\n", "two");
    let mut harness = Harness::open(cx, directory).await;
    show_empty_diff_with_button(&mut harness, "remote-button-Push").await;

    harness.click("remote-button-Push");
    harness
        .wait_for("the pushed commit", |_| {
            resolve(&remote, "main") == head(&root)
        })
        .await;
}

#[gpui::test]
async fn a_behind_branch_offers_pull_and_fast_forwards(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    let remote = publish(&root);
    let advanced = commit_in_other_clone(&remote, "main", "remote.txt", "remote");
    git(&root, &["fetch", "-q", "origin"]);
    let mut harness = Harness::open(cx, directory).await;
    show_empty_diff_with_button(&mut harness, "remote-button-Pull").await;

    harness.click("remote-button-Pull");
    harness
        .wait_for("the pulled commit", |_| head(&root) == advanced)
        .await;
}

#[gpui::test]
async fn a_diverged_branch_offers_pull_and_merges_both_sides(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    let remote = publish(&root);
    let advanced = commit_in_other_clone(&remote, "main", "remote.txt", "remote");
    commit_file(&root, "local.txt", "local\n", "local");
    let local = head(&root);
    git(&root, &["fetch", "-q", "origin"]);
    let mut harness = Harness::open(cx, directory).await;
    show_empty_diff_with_button(&mut harness, "remote-button-Pull").await;

    harness.click("remote-button-Pull");
    harness
        .wait_for("the merge", |_| head(&root) != local)
        .await;
    harness.wait_for_idle().await;

    assert_eq!(resolve(&root, "HEAD^1"), local);
    assert_eq!(resolve(&root, "HEAD^2"), advanced);
}

#[gpui::test]
async fn an_up_to_date_branch_offers_fetch_which_leaves_head_alone(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    let remote = publish(&root);
    let before = head(&root);
    let mut harness = Harness::open(cx, directory).await;
    show_empty_diff_with_button(&mut harness, "remote-button-Fetch").await;
    let advanced = commit_in_other_clone(&remote, "main", "remote.txt", "remote");

    harness.click("remote-button-Fetch");
    harness
        .wait_for("the fetched commit", |_| {
            resolve(&root, "origin/main") == advanced
        })
        .await;

    assert_eq!(head(&root), before);
}

#[gpui::test]
async fn a_deleted_upstream_offers_republish_which_recreates_it(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    let remote = publish(&root);
    git(&root, &["switch", "-q", "-c", "feature"]);
    commit_file(&root, "b.txt", "feature\n", "feature");
    git(&root, &["push", "-q", "-u", "origin", "feature"]);
    git(&remote, &["branch", "-q", "-D", "feature"]);
    git(&root, &["fetch", "-q", "--prune", "origin"]);
    let mut harness = Harness::open(cx, directory).await;
    show_empty_diff_with_button(&mut harness, "remote-button-Republish").await;

    harness.click("remote-button-Republish");
    harness
        .wait_for("the recreated branch", |_| {
            git_output(&remote, &["rev-parse", "--verify", "-q", "feature"])
                .status
                .success()
        })
        .await;

    assert_eq!(resolve(&remote, "feature"), head(&root));
}

#[gpui::test]
async fn push_from_a_branch_tracking_main_does_not_push_to_main(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    let remote = publish(&root);
    let published = head(&root);
    git(
        &root,
        &["switch", "-q", "-c", "feature", "--track", "origin/main"],
    );
    commit_file(&root, "b.txt", "feature\n", "feature");
    let mut harness = Harness::open(cx, directory).await;

    harness.run(git::Push);
    harness
        .wait_for("the feature branch on the remote", |_| {
            git_output(&remote, &["rev-parse", "--verify", "-q", "feature"])
                .status
                .success()
        })
        .await;
    harness.wait_for_idle().await;

    assert_eq!(resolve(&remote, "feature"), head(&root));
    assert_eq!(resolve(&remote, "main"), published);
}

#[gpui::test]
async fn push_goes_to_a_differently_named_tracked_branch(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    let remote = publish(&root);
    git(&root, &["push", "-q", "origin", "main:release"]);
    git(
        &root,
        &["switch", "-q", "-c", "hotfix", "--track", "origin/release"],
    );
    commit_file(&root, "b.txt", "fix\n", "fix");
    let mut harness = Harness::open(cx, directory).await;

    harness.run(git::Push);
    harness
        .wait_for("the pushed fix", |_| {
            resolve(&remote, "release") == head(&root)
        })
        .await;
    harness.wait_for_idle().await;

    assert!(
        !git_output(&remote, &["rev-parse", "--verify", "-q", "hotfix"])
            .status
            .success()
    );
}

#[gpui::test]
async fn pull_merges_the_differently_named_tracked_branch(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    let remote = publish(&root);
    git(&root, &["push", "-q", "origin", "main:release"]);
    git(
        &root,
        &["switch", "-q", "-c", "hotfix", "--track", "origin/release"],
    );
    let advanced = commit_in_other_clone(&remote, "release", "release.txt", "release");
    let mut harness = Harness::open(cx, directory).await;

    harness.run(git::Pull);
    harness
        .wait_for("the release commit", |_| head(&root) == advanced)
        .await;

    assert_eq!(git(&root, &["branch", "--show-current"]), "hotfix");
}

#[gpui::test]
async fn pull_without_an_upstream_takes_the_same_named_remote_branch(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    let remote = publish(&root);
    git(&root, &["branch", "-q", "--unset-upstream"]);
    let advanced = commit_in_other_clone(&remote, "main", "remote.txt", "remote");
    let mut harness = Harness::open(cx, directory).await;

    harness.run(git::Pull);
    harness
        .wait_for("the remote commit", |_| head(&root) == advanced)
        .await;
}

#[gpui::test]
async fn pull_rebase_replays_the_local_commit_on_the_remote_tip(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    let remote = publish(&root);
    let advanced = commit_in_other_clone(&remote, "main", "remote.txt", "remote");
    commit_file(&root, "local.txt", "local\n", "local work");
    let local = head(&root);
    let mut harness = Harness::open(cx, directory).await;

    harness.run(git::PullRebase);
    harness
        .wait_for("the rebase", |_| {
            head(&root) != local && !root.join(".git/rebase-merge").exists()
        })
        .await;
    harness.wait_for_idle().await;

    assert_eq!(resolve(&root, "HEAD^"), advanced);
    assert_eq!(parent_count(&root), 1);
    assert_eq!(git(&root, &["log", "-1", "--format=%s"]), "local work");
}

#[gpui::test]
async fn fetch_updates_every_remote(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    let remote = publish(&root);
    let base = directory.path().to_path_buf();
    git(&base, &["clone", "-q", "--bare", "remote.git", "fork.git"]);
    let fork = base.join("fork.git");
    git(
        &root,
        &[
            "remote",
            "add",
            "fork",
            fork.to_str().expect("the path is valid"),
        ],
    );
    let advanced = commit_in_other_clone(&remote, "main", "remote.txt", "remote");
    let mut harness = Harness::open(cx, directory).await;

    harness.run(git::Fetch);
    harness
        .wait_for("both remotes", |_| {
            resolve(&root, "origin/main") == advanced
                && git_output(&root, &["rev-parse", "--verify", "-q", "fork/main"])
                    .status
                    .success()
        })
        .await;
}

#[gpui::test]
async fn fetch_from_updates_only_the_chosen_remote(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    let remote = publish(&root);
    let base = directory.path().to_path_buf();
    git(&base, &["clone", "-q", "--bare", "remote.git", "fork.git"]);
    let fork = base.join("fork.git");
    git(
        &root,
        &[
            "remote",
            "add",
            "fork",
            fork.to_str().expect("the path is valid"),
        ],
    );
    let before = resolve(&root, "origin/main");
    commit_in_other_clone(&remote, "main", "remote.txt", "remote");
    let mut harness = Harness::open(cx, directory).await;

    harness.run(git::FetchFrom);
    harness
        .wait_for("the remote picker", |harness| {
            harness.workspace.read_with(&harness.cx, |workspace, cx| {
                workspace
                    .active_modal::<crate::picker_prompt::PickerPrompt>(cx)
                    .is_some()
            })
        })
        .await;
    harness.cx.simulate_input("fork");
    harness.cx.run_until_parked();
    harness.cx.dispatch_action(menu::Confirm);
    harness
        .wait_for("the fork", |_| {
            git_output(&root, &["rev-parse", "--verify", "-q", "fork/main"])
                .status
                .success()
        })
        .await;
    harness.wait_for_idle().await;

    assert_eq!(resolve(&root, "origin/main"), before);
}

#[gpui::test]
async fn uncommitted_changes_list_staged_unstaged_untracked_and_nested_files(
    cx: &mut TestAppContext,
) {
    let (directory, root) = new_repository(cx);
    write(&root, "staged.txt", "a\n");
    write(&root, "sub/nested.txt", "b\n");
    write(&root, "untouched.txt", "c\n");
    commit_all(&root, "base");
    write(&root, "staged.txt", "changed\n");
    git(&root, &["add", "staged.txt"]);
    write(&root, "sub/nested.txt", "changed\n");
    write(&root, "untracked.txt", "new\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(3).await;

    harness
        .show_uncommitted_changes(&["staged.txt", "sub/nested.txt", "untracked.txt"])
        .await;
}

#[gpui::test]
async fn staged_and_unstaged_diffs_split_the_changes(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    write(&root, "staged.txt", "a\n");
    write(&root, "unstaged.txt", "b\n");
    commit_all(&root, "base");
    write(&root, "staged.txt", "changed\n");
    git(&root, &["add", "staged.txt"]);
    write(&root, "unstaged.txt", "changed\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(2).await;

    harness
        .show(zed_actions::git::ViewStagedChanges, &["staged.txt"])
        .await;
    harness
        .show(zed_actions::git::ViewUnstagedChanges, &["unstaged.txt"])
        .await;
}

#[gpui::test]
async fn an_open_diff_empties_after_its_changes_are_committed(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    write(&root, "a.txt", "two\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.show_uncommitted_changes(&["a.txt"]).await;
    harness.set_message("Two");

    harness.commit().await;

    harness.wait_for_files(&[]).await;
}

#[gpui::test]
async fn the_branch_diff_compares_with_the_remote_default_branch_at_the_fork_point(
    cx: &mut TestAppContext,
) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "base.txt", "base\n", "base");
    let remote = publish(&root);
    git(&root, &["remote", "set-head", "origin", "main"]);
    git(&root, &["switch", "-q", "-c", "feature"]);
    commit_file(&root, "feature.txt", "feature\n", "feature");
    commit_in_other_clone(&remote, "main", "main-only.txt", "main only");
    git(&root, &["fetch", "-q", "origin"]);
    write(&root, "base.txt", "edited\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;

    harness
        .show(DeployBranchDiff, &["base.txt", "feature.txt"])
        .await;
}

#[gpui::test]
async fn the_branch_diff_follows_a_checkout_when_there_is_only_a_local_main(
    cx: &mut TestAppContext,
) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "base.txt", "base\n", "base");
    git(&root, &["switch", "-q", "-c", "feature"]);
    commit_file(&root, "feature.txt", "feature\n", "feature");
    git(&root, &["switch", "-q", "main"]);
    write(&root, "base.txt", "edited\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.show(DeployBranchDiff, &["base.txt"]).await;

    git(&root, &["switch", "-q", "feature"]);

    harness.wait_for_files(&["base.txt", "feature.txt"]).await;
}

async fn restore_first_hunk(harness: &mut Harness, expected: &str) -> Entity<Buffer> {
    let path = harness.path("project/file.txt");
    let buffer = harness
        .project
        .update(&mut harness.cx, |project, cx| {
            project.open_local_buffer(path, cx)
        })
        .await
        .expect("the file opens");
    harness.place_cursor_on_first_row();
    harness.cx.dispatch_action(git::Restore);
    harness
        .wait_for("the restored text", |harness| {
            buffer.read_with(&harness.cx, |buffer, _| buffer.text() == expected)
        })
        .await;
    buffer
}

#[gpui::test]
async fn restoring_a_hunk_in_the_unstaged_diff_keeps_what_is_staged(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "file.txt", "committed\n", "base");
    write(&root, "file.txt", "staged\n");
    git(&root, &["add", "file.txt"]);
    write(&root, "file.txt", "unstaged\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness
        .show(zed_actions::git::ViewUnstagedChanges, &["file.txt"])
        .await;

    let buffer = restore_first_hunk(&mut harness, "staged\n").await;
    let saved = harness.project.update(&mut harness.cx, |project, cx| {
        project.save_buffer(buffer, cx)
    });
    saved.await.expect("the file is saved");

    assert_eq!(read(&root, "file.txt"), "staged\n");
    assert_eq!(status(&root), ["M  file.txt"]);
}

#[gpui::test]
async fn restoring_a_hunk_in_the_uncommitted_diff_leaves_the_other_hunk(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    let lines = (1..=30)
        .map(|line| format!("line {line}\n"))
        .collect::<String>();
    commit_file(&root, "file.txt", &lines, "base");
    let changed = lines
        .replace("line 1\n", "first change\n")
        .replace("line 30\n", "last change\n");
    write(&root, "file.txt", &changed);
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.show_uncommitted_changes(&["file.txt"]).await;
    let expected = lines.replace("line 30\n", "last change\n");

    let buffer = restore_first_hunk(&mut harness, &expected).await;
    let saved = harness.project.update(&mut harness.cx, |project, cx| {
        project.save_buffer(buffer, cx)
    });
    saved.await.expect("the file is saved");

    assert_eq!(read(&root, "file.txt"), expected);
}

async fn view_commit(harness: &mut Harness, sha: String, files: &[&str]) {
    let repository = harness.repository();
    harness
        .workspace
        .update_in(&mut harness.cx, |workspace, window, cx| {
            CommitView::open(
                sha,
                repository.downgrade(),
                workspace.weak_handle(),
                None,
                None,
                window,
                cx,
            );
        });
    harness.wait_for_files(files).await;
}

#[gpui::test]
async fn the_commit_view_of_a_rename_shows_both_names(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "old.txt", "a file that is renamed\n", "base");
    git(&root, &["mv", "old.txt", "new.txt"]);
    commit_all(&root, "rename");
    let sha = head(&root);
    let mut harness = Harness::open(cx, directory).await;

    view_commit(&mut harness, sha, &["new.txt", "old.txt"]).await;
}

#[gpui::test]
async fn the_commit_view_of_a_merge_shows_what_the_merge_brought_in(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "base.txt", "base\n", "base");
    git(&root, &["switch", "-q", "-c", "side"]);
    commit_file(&root, "side.txt", "side\n", "side");
    git(&root, &["switch", "-q", "main"]);
    commit_file(&root, "main.txt", "main\n", "main");
    git(
        &root,
        &["merge", "-q", "--no-ff", "-m", "merge side", "side"],
    );
    let sha = head(&root);
    let mut harness = Harness::open(cx, directory).await;

    view_commit(&mut harness, sha, &["side.txt"]).await;
}

#[gpui::test]
async fn the_commit_view_of_the_first_commit_lists_its_files(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    write(&root, "a.txt", "a\n");
    write(&root, "dir/b.txt", "b\n");
    commit_all(&root, "first");
    let sha = head(&root);
    let mut harness = Harness::open(cx, directory).await;

    view_commit(&mut harness, sha, &["a.txt", "dir/b.txt"]).await;
}

#[gpui::test]
async fn cloning_a_url_with_a_trailing_slash_opens_the_cloned_folder(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    let remote = publish(&root);
    let destination = directory.path().join("destination");
    std::fs::create_dir_all(&destination).expect("the destination is created");
    let url = format!("{}/", remote.to_str().expect("the path is valid"));
    let mut harness = Harness::open(cx, directory).await;

    harness.run(git::Clone);
    harness.cx.simulate_input(&url);
    harness.cx.dispatch_action(menu::Confirm);
    harness.cx.run_until_parked();
    let chosen = destination.clone();
    harness
        .cx
        .simulate_path_prompt_response(move |_| Some(vec![chosen]));
    harness.answer_prompt("Add repo to project").await;

    let cloned = destination.join("remote");
    harness
        .wait_for("the cloned worktree", |harness| {
            harness.project.read_with(&harness.cx, |project, cx| {
                project
                    .visible_worktrees(cx)
                    .any(|worktree| worktree.read(cx).abs_path().as_ref() == cloned)
            })
        })
        .await;
    assert_eq!(read(&cloned, "a.txt"), "one\n");
}

#[gpui::test]
async fn a_message_typed_into_a_commit_dialog_opened_at_startup_is_committed(
    cx: &mut TestAppContext,
) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "file.txt", "one\n", "first");
    write(&root, "file.txt", "two\n");
    let mut harness = Harness::open_with_commit_modal_at_startup(cx, directory).await;
    harness.wait_for_commit_buffer().await;
    harness.wait_for_changes(1).await;
    harness.wait_for_button(COMMIT_BUTTON).await;

    harness.cx.simulate_input("Show a week");
    harness.cx.dispatch_action(git::Commit);
    harness.wait_for_idle().await;

    assert_eq!(git(&root, &["log", "-1", "--format=%s"]), "Show a week");
    assert_eq!(harness.message(), "");
}

#[gpui::test]
async fn text_typed_before_the_commit_buffer_loads_is_kept(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "file.txt", "one\n", "first");
    write(&root, "file.txt", "two\n");
    let mut harness = Harness::open_with_commit_modal_at_startup(cx, directory).await;
    assert!(!harness.commit_buffer_is_loaded());

    harness.cx.simulate_input("Show a");
    harness.wait_for_commit_buffer().await;
    harness.wait_for_changes(1).await;
    harness.wait_for_button(COMMIT_BUTTON).await;
    assert_eq!(harness.message(), "Show a");
    harness.cx.simulate_input(" week");
    harness.click(COMMIT_BUTTON);
    harness.wait_for_idle().await;

    assert_eq!(git(&root, &["log", "-1", "--format=%s"]), "Show a week");
    assert_eq!(harness.message(), "");
}

#[gpui::test]
async fn the_commit_dialog_follows_a_repository_switch(cx: &mut TestAppContext) {
    let (directory, first) = new_repository(cx);
    let second = directory.path().join("second");
    initialize(&second);
    for root in [&first, &second] {
        commit_file(root, "file.txt", "one\n", "first");
        write(root, "file.txt", "two\n");
    }
    let first_head = head(&first);
    let mut harness = Harness::open_roots(cx, directory, &["project", "second"]).await;
    harness.wait_for_changes(1).await;
    harness.open_commit_modal().await;
    harness.cx.simulate_input("For the first");

    harness.activate_repository("second");
    harness.wait_for_commit_buffer().await;
    harness.wait_for_changes(1).await;
    harness.wait_for_button(COMMIT_BUTTON).await;
    harness.cx.simulate_input("For the second");
    harness.click(COMMIT_BUTTON);
    harness.wait_for_idle().await;

    assert_eq!(
        git(&second, &["log", "-1", "--format=%s"]),
        "For the second"
    );
    assert_eq!(head(&first), first_head);
    harness.activate_repository("project");
    harness.wait_for_commit_buffer().await;
    assert_eq!(harness.message(), "For the first");
}

/// Two repositories with a changed file each, the second with a message left in it, and the
/// commit dialog open on the first.
async fn open_two_repositories_with_a_draft_in_the_second(
    cx: &mut TestAppContext,
) -> (Harness, PathBuf) {
    let (directory, first) = new_repository(cx);
    let second = directory.path().join("second");
    initialize(&second);
    for root in [&first, &second] {
        commit_file(root, "file.txt", "one\n", "first");
        write(root, "file.txt", "two\n");
    }
    let mut harness = Harness::open_roots(cx, directory, &["project", "second"]).await;
    harness.activate_repository("second");
    harness.wait_for_commit_buffer().await;
    harness.set_message("Draft of the second");
    harness.activate_repository("project");
    harness.wait_for_commit_buffer().await;
    harness.wait_for_changes(1).await;
    harness.open_commit_modal().await;
    (harness, second)
}

/// Switches the active repository and runs `after_the_switch` once the panel and the dialog
/// have followed, before the repository's commit buffer can load.
fn switch_repository_without_loading(
    harness: &mut Harness,
    name: &str,
    after_the_switch: impl FnOnce(&mut Window, &mut App) + 'static,
) {
    let repository = harness.repository_at(name);
    harness.cx.update(|window, cx| {
        repository.update(cx, |repository, cx| repository.set_as_active_repository(cx));
        // The panel hears of the switch two effects later, and the dialog one after that.
        window.defer(cx, |window, cx| {
            window.defer(cx, |window, cx| window.defer(cx, after_the_switch));
        });
    });
}

#[gpui::test]
async fn nothing_is_committed_while_a_switched_repository_loads(cx: &mut TestAppContext) {
    let (mut harness, second) = open_two_repositories_with_a_draft_in_the_second(cx).await;
    harness.cx.simulate_input("For the first");
    let second_head = head(&second);

    switch_repository_without_loading(&mut harness, "second", |window, cx| {
        window.dispatch_action(Box::new(git::Commit), cx);
    });
    harness.cx.run_until_parked();
    harness.wait_for_commit_buffer().await;
    harness.wait_for_idle().await;

    assert_eq!(head(&second), second_head);
    harness.wait_for_button(COMMIT_BUTTON).await;
    assert_eq!(harness.message(), "Draft of the second");
    harness.activate_repository("project");
    harness.wait_for_commit_buffer().await;
    assert_eq!(harness.message(), "For the first");
}

#[gpui::test]
async fn text_typed_for_a_loading_repository_stays_with_it(cx: &mut TestAppContext) {
    let (mut harness, _) = open_two_repositories_with_a_draft_in_the_second(cx).await;
    harness.cx.simulate_input("For the first");
    let first = harness.repository_at("project");
    let panel = harness.panel.clone();

    switch_repository_without_loading(&mut harness, "second", move |_, cx| {
        panel.update(cx, |panel, cx| {
            panel
                .commit_message_buffer(cx)
                .update(cx, |buffer, cx| buffer.set_text("For the second", cx));
        });
        first.update(cx, |repository, cx| repository.set_as_active_repository(cx));
    });
    harness.cx.run_until_parked();
    harness.wait_for_commit_buffer().await;
    assert_eq!(harness.message(), "For the first");

    harness.activate_repository("second");
    harness.wait_for_commit_buffer().await;
    assert_eq!(harness.message(), "For the second\n\nDraft of the second");
}

#[gpui::test]
async fn a_draft_contained_in_the_typed_text_is_kept(cx: &mut TestAppContext) {
    let (mut harness, _) = open_two_repositories_with_a_draft_in_the_second(cx).await;
    harness.activate_repository("second");
    harness.wait_for_commit_buffer().await;
    harness.set_message("a");
    harness.activate_repository("project");
    harness.wait_for_commit_buffer().await;

    switch_repository_without_loading(&mut harness, "second", |_, _| {});
    harness.cx.simulate_input("add");
    harness.wait_for_commit_buffer().await;

    assert_eq!(harness.message(), "add\n\na");
}

#[gpui::test]
async fn saving_drafts_while_a_repository_loads_keeps_its_draft(cx: &mut TestAppContext) {
    let (mut harness, second) = open_two_repositories_with_a_draft_in_the_second(cx).await;
    let panel = harness.panel.clone();
    let saved = Rc::new(RefCell::new(None));

    switch_repository_without_loading(&mut harness, "second", {
        let saved = saved.clone();
        move |_, cx| {
            *saved.borrow_mut() = Some(panel.read(cx).serialized_commit_messages(cx));
        }
    });
    harness.cx.run_until_parked();

    let saved = saved.borrow_mut().take().expect("the drafts were saved");
    let draft = saved
        .get(second.to_string_lossy().as_ref())
        .and_then(|draft| draft.message.as_deref());
    assert_eq!(draft, Some("Draft of the second"));
}
