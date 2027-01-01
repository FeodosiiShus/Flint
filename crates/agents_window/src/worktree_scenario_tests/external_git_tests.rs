//! Git changed from outside, as by `git stash` in a terminal, shows in the open session's Changes.

use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AppContext as _, Entity, Modifiers, Role, TestAppContext, VisualContext as _, VisualTestContext,
};
use project::Project;
use project::trusted_worktrees::{DbTrustedPaths, TrustedWorktrees};
use serde_json::json;
use settings::SettingsStore;
use workspace::{MultiWorkspace, Workspace};

use super::{AgentsTest, Fixture, git, rev, text};
use crate::{AppState, ToggleReview};

const CHANGED_FILE: &str = "file-head-file-name";
pub(super) const NO_CHANGES: &str = "inspector-changes-empty";
pub(super) const COMMIT_BUTTON: &str = "inspector-commit-changes";
pub(super) const COMMIT_MODAL_BODY: &str = "commit-modal-body";
pub(super) const COMMIT_MODAL_COMMIT: &str = "commit-modal-commit-button";
pub(super) const COMMIT_MODAL_BRANCH: &str = "commit-modal-branch";
pub(super) const COMMIT_MODAL_ERROR: &str = "commit-modal-error-banner";

pub(super) async fn session_with_changes_shown(
    folder: &Path,
    cx: &mut TestAppContext,
) -> AgentsTest {
    let mut test = AgentsTest::open(folder, cx).await;
    // The side panel is made only with the global state, which the app always has.
    let app_state = test
        .view
        .read_with(&test.cx, |this, _| this.app_state.clone());
    test.cx.update(|_, cx| AppState::set_global(app_state, cx));
    test.write_task("fix the build");
    test.start().await;
    // Not a click: the start page is still leaving over the button.
    test.cx.dispatch_action(ToggleReview);
    test.cx.run_until_parked();
    // Each part comes in on the test clock, once what holds it is on screen.
    let mut frames = 0;
    while test.bounds("inspector-changes-header").is_none() && frames < 20 {
        test.cx.executor().advance_clock(Duration::from_millis(400));
        frames += 1;
    }
    test.expect_bounds("inspector-changes-header");
    test
}

impl AgentsTest {
    /// Reports an edit in `folder`, which moves where the session works when
    /// that folder is in the session repository, and waits until the window
    /// follows and that folder's repository is read.
    pub(super) async fn report_working_in(&mut self, folder: &Path) {
        let folder = folder.to_path_buf();
        let thread = self.view.read_with(&self.cx, |this, _cx| {
            this.active_session()
                .expect("a session is active")
                .thread
                .clone()
        });
        let already = thread.read_with(&self.cx, |thread, _| thread.working_directory() == folder);
        if !already {
            // Report an edit in `folder`, as the agent does, with its own call
            // id each time: a repeated id is one the agent already reported.
            let file = folder.join("packages/web/index.ts");
            if !file.exists() {
                std::fs::write(&file, "export {}\n").expect("the file is written");
            }
            let entries = thread.read_with(&self.cx, |thread, _| thread.shown_entries().len());
            let call = format!("edit-in-{}-{}", text(&folder), entries);
            self.launcher.agent().update(
                "session-1",
                json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": "Edit",
                    "kind": "edit", "status": "pending"}),
            );
            self.cx.run_until_parked();
            self.launcher.agent().update(
                "session-1",
                json!({"sessionUpdate": "tool_call_update", "toolCallId": call,
                    "status": "completed", "content": [{"type": "diff",
                        "path": text(&file), "oldText": "export {}\n",
                        "newText": "export {}\n// edited\n"}]}),
            );
            self.cx.run_until_parked();
            self.cx.executor().advance_clock(Duration::from_secs(4));
            self.cx.run_until_parked();
            self.cx.run_until_parked();
        }
        for _ in 0..200 {
            self.cx.executor().advance_clock(Duration::from_secs(4));
            self.cx.run_until_parked();
            self.cx.run_until_parked();
            let done = self.view.read_with(&self.cx, |this, cx| {
                this.active_session()
                    .is_some_and(|session| session.thread.read(cx).working_directory() == folder)
            });
            if done {
                return;
            }
        }
        let state = self.view.read_with(&self.cx, |this, cx| {
            this.active_session().map(|session| {
                (
                    session.thread.read(cx).working_directory().to_path_buf(),
                    session.thread.read(cx).working_changes(),
                    session.thread.read(cx).work_evidence().cloned(),
                )
            })
        });
        panic!("the working folder never becomes {folder:?}; state: {state:?}");
    }

    /// Real time for the events of the file system to arrive, then test time for the reads
    /// that they ask for.
    #[allow(clippy::disallowed_methods)]
    pub(super) async fn let_time_pass(&mut self) {
        std::thread::sleep(Duration::from_millis(20));
        self.cx.executor().advance_clock(Duration::from_millis(500));
        self.cx.run_until_parked();
    }

    async fn wait_until_painted(&mut self, selector: &str, expectation: &str) {
        for _ in 0..500 {
            if self.bounds(selector).is_some() {
                return;
            }
            self.let_time_pass().await;
        }
        panic!("never shown: {expectation}");
    }

    fn checkout_reads(&mut self) -> usize {
        self.view.read_with(&self.cx, |this, _| {
            this.active_session()
                .expect("a session is active")
                .checkout_reads
        })
    }

    /// Lets the reads that are still due run.
    async fn settle_reads(&mut self) {
        for _ in 0..30 {
            self.let_time_pass().await;
        }
    }
}

async fn stash_and_pop_show_in_changes(folder: &Path, cx: &mut TestAppContext) {
    let file = folder.join("packages/web/index.ts");
    let mut test = session_with_changes_shown(folder, cx).await;
    let new_text = "export {}\nexport const one = 1\n";
    std::fs::write(&file, new_text).expect("the file is written");
    test.launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "edit", "title": "Edit",
            "kind": "edit", "status": "completed", "content": [{"type": "diff",
                "path": text(&file), "oldText": "export {}\n", "newText": new_text}]}),
    );
    test.cx.run_until_parked();
    crate::sidebar::tests::end_turn(&test.launcher.agent());
    test.cx.run_until_parked();
    test.wait_until_painted(CHANGED_FILE, "the agent's change")
        .await;
    test.settle_reads().await;

    git(folder, &["stash", "push", "--", "packages/web/index.ts"]);
    test.wait_until_painted(NO_CHANGES, "no changes after `git stash`")
        .await;

    git(folder, &["stash", "pop"]);
    test.wait_until_painted(CHANGED_FILE, "the change after `git stash pop`")
        .await;

    test.settle_reads().await;
    let reads = test.checkout_reads();
    test.settle_reads().await;
    assert_eq!(
        test.checkout_reads(),
        reads,
        "Git runs while nothing changes"
    );
}

#[gpui::test]
async fn stash_in_a_terminal_updates_changes_of_a_folder(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    stash_and_pop_show_in_changes(&fixture.app, cx).await;
}

#[gpui::test]
async fn stash_in_a_terminal_updates_changes_of_a_linked_worktree(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let worktree = fixture.linked_worktree("linked");
    stash_and_pop_show_in_changes(&worktree, cx).await;
}

/// Checks a branch out in a terminal, first on the start page and then in a running session.
async fn checkouts_show_in_the_window(folder: &Path, cx: &mut TestAppContext) {
    let mut test = AgentsTest::open(folder, cx).await;
    let before = git(folder, &["branch", "--show-current"]);
    assert_eq!(test.start_page_branch(), Some(before));

    git(folder, &["checkout", "-b", "chosen-before"]);
    test.wait_for_branch(
        "the start page",
        "chosen-before",
        AgentsTest::start_page_branch,
    )
    .await;

    test.write_task("fix the build");
    test.start().await;
    test.wait_for_branch("the session", "chosen-before", AgentsTest::session_branch)
        .await;
    git(folder, &["checkout", "-b", "test/agents-local"]);
    test.wait_for_branch(
        "the session",
        "test/agents-local",
        AgentsTest::session_branch,
    )
    .await;
}

impl AgentsTest {
    fn start_page_branch(&mut self) -> Option<String> {
        self.view.read_with(&self.cx, |this, _| {
            this.checkouts
                .current_branch()
                .map(|branch| branch.to_string())
        })
    }

    fn session_branch(&mut self) -> Option<String> {
        self.session().branch
    }

    async fn wait_for_branch(
        &mut self,
        place: &str,
        expected: &str,
        shown: fn(&mut Self) -> Option<String>,
    ) {
        for _ in 0..500 {
            if shown(self).as_deref() == Some(expected) {
                return;
            }
            self.let_time_pass().await;
        }
        panic!("git is on {expected}, but {place} shows {:?}", shown(self));
    }
}

#[gpui::test]
async fn checkout_in_a_terminal_shows_for_a_folder(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    checkouts_show_in_the_window(&fixture.app, cx).await;
}

#[gpui::test]
async fn checkout_in_a_terminal_shows_for_a_subfolder(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    checkouts_show_in_the_window(&fixture.app.join("packages/web"), cx).await;
}

#[gpui::test]
async fn checkout_in_a_terminal_shows_for_a_linked_worktree(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let worktree = fixture.linked_worktree("linked");
    checkouts_show_in_the_window(&worktree, cx).await;
}

#[gpui::test]
async fn checkout_in_a_terminal_shows_for_a_folder_behind_a_symlink(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let link = fixture.root.join("link");
    std::os::unix::fs::symlink(&fixture.app, &link).expect("the link is made");
    checkouts_show_in_the_window(&link, cx).await;
}

#[gpui::test]
async fn checkout_in_a_terminal_shows_for_a_subfolder_behind_a_symlink(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let link = fixture.root.join("web");
    std::os::unix::fs::symlink(fixture.app.join("packages/web"), &link).expect("the link is made");
    checkouts_show_in_the_window(&link, cx).await;
}

#[gpui::test]
async fn checkout_in_a_terminal_shows_for_a_submodule(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (_, submodule) = fixture.submodule();
    git(&submodule, &["checkout", "-B", "main"]);
    checkouts_show_in_the_window(&submodule, cx).await;
}

#[gpui::test]
async fn checkout_in_a_terminal_shows_for_a_folder_whose_git_directory_is_a_symlink(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let store = fixture.root.join("store");
    std::fs::rename(fixture.app.join(".git"), &store).expect("the Git directory moves");
    std::os::unix::fs::symlink(&store, fixture.app.join(".git")).expect("the link is made");
    checkouts_show_in_the_window(&fixture.app, cx).await;
}

/// A commit taken back by moving the branch only, which writes neither `HEAD` nor the index.
async fn a_commit_taken_back_shows_in_changes(
    folder: &Path,
    take_back: &[&str],
    cx: &mut TestAppContext,
) {
    let file = folder.join("packages/web/index.ts");
    let mut test = session_with_changes_shown(folder, cx).await;
    let new_text = "export {}\nexport const one = 1\n";
    std::fs::write(&file, new_text).expect("the file is written");
    test.launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "edit", "title": "Edit",
            "kind": "edit", "status": "completed", "content": [{"type": "diff",
                "path": text(&file), "oldText": "export {}\n", "newText": new_text}]}),
    );
    test.cx.run_until_parked();
    crate::sidebar::tests::end_turn(&test.launcher.agent());
    test.cx.run_until_parked();
    test.wait_until_painted(CHANGED_FILE, "the agent's change")
        .await;
    test.settle_reads().await;
    git(
        folder,
        &["commit", "-q", "-m", "one", "--", "packages/web/index.ts"],
    );
    test.wait_until_painted(NO_CHANGES, "no changes after `git commit`")
        .await;
    test.settle_reads().await;

    git(folder, take_back);

    test.wait_until_painted(CHANGED_FILE, "the change that is uncommitted again")
        .await;
}

#[gpui::test]
async fn a_soft_reset_in_a_terminal_updates_changes_of_a_folder(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    a_commit_taken_back_shows_in_changes(&fixture.app, &["reset", "-q", "--soft", "HEAD~1"], cx)
        .await;
}

#[gpui::test]
async fn a_soft_reset_in_a_terminal_updates_changes_of_a_linked_worktree(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let worktree = fixture.linked_worktree("linked");
    a_commit_taken_back_shows_in_changes(&worktree, &["reset", "-q", "--soft", "HEAD~1"], cx).await;
}

#[gpui::test]
async fn a_ref_update_in_a_terminal_updates_changes_of_a_folder(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    a_commit_taken_back_shows_in_changes(&fixture.app, &["update-ref", "HEAD", "HEAD~1"], cx).await;
}

#[gpui::test]
async fn a_ref_update_in_a_terminal_updates_changes_of_a_linked_worktree(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let worktree = fixture.linked_worktree("linked");
    a_commit_taken_back_shows_in_changes(&worktree, &["update-ref", "HEAD", "HEAD~1"], cx).await;
}

/// The branches of the New Worktree form, as its list shows them.
fn listed_branches(test: &mut AgentsTest) -> Vec<String> {
    let list = test
        .form()
        .read_with(&test.cx, |form, _| form.branch_list().clone());
    list.read_with(&test.cx, |picker, _| {
        picker
            .delegate
            .visible_entries()
            .iter()
            .map(|entry| entry.name.to_string())
            .collect()
    })
}

#[gpui::test]
async fn branches_made_in_a_terminal_show_in_the_new_worktree_form(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    git(&fixture.app, &["branch", "chosen"]);
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    let form = test.show_form().await;
    test.name_branch("agent").await;
    test.choose_branch(&form, "chosen");

    git(&fixture.app, &["branch", "topic/one"]);
    test.wait_until_listed("topic/one", true).await;
    git(&fixture.app, &["branch", "-D", "topic/one"]);
    test.wait_until_listed("topic/one", false).await;
    fixture.publish("published");
    git(&fixture.app, &["fetch", "origin"]);
    test.wait_until_listed("origin/published", true).await;

    let request = form
        .read_with(&test.cx, |form, cx| form.request(cx))
        .expect("the form is complete");
    assert_eq!(request.branch_name(), "agent");
    let list = form.read_with(&test.cx, |form, _| form.branch_list().clone());
    let chosen = list.read_with(&test.cx, |picker, _| {
        picker.delegate.chosen().map(|entry| entry.name.to_string())
    });
    assert_eq!(chosen.as_deref(), Some("chosen"));
}

impl AgentsTest {
    async fn wait_until_listed(&mut self, branch: &str, is_listed: bool) {
        for _ in 0..500 {
            if listed_branches(self).iter().any(|name| name == branch) == is_listed {
                return;
            }
            self.let_time_pass().await;
        }
        panic!(
            "{branch} is listed should be {is_listed}, but the form lists {:?}",
            listed_branches(self)
        );
    }

    /// The worktrees of the start page with their branches, except the folder's own.
    async fn wait_for_other_worktrees(&mut self, expected: &[(&Path, Option<&str>)]) {
        let mut shown = Vec::new();
        for _ in 0..500 {
            shown = self.view.read_with(&self.cx, |this, _| {
                this.checkouts
                    .worktrees
                    .iter()
                    .filter(|worktree| !this.checkouts.is_current(worktree))
                    .map(|worktree| (worktree.path.clone(), worktree.branch.clone()))
                    .collect::<Vec<_>>()
            });
            let is_reached = shown
                .iter()
                .map(|(path, branch)| (path.as_path(), branch.as_deref()))
                .eq(expected.iter().copied());
            if is_reached {
                return;
            }
            self.let_time_pass().await;
        }
        panic!("the start page should offer {expected:?}, but it offers {shown:?}");
    }
}

/// Adds, moves and removes a worktree while the start page shows `folder`. `others` are the
/// worktrees that it offers all the time.
async fn worktrees_show_on_the_start_page(
    folder: &Path,
    added: &Path,
    others: &[(&Path, Option<&str>)],
    cx: &mut TestAppContext,
) {
    let mut test = AgentsTest::open(folder, cx).await;
    let with_added = |branch| [others, &[(added, branch)]].concat();
    // Without a branch nothing in `refs` changes.
    git(folder, &["worktree", "add", "--detach", text(added)]);
    test.wait_for_other_worktrees(&with_added(None)).await;
    git(added, &["checkout", "-b", "in-added"]);
    test.wait_for_other_worktrees(&with_added(Some("in-added")))
        .await;
    git(folder, &["worktree", "remove", text(added)]);
    test.wait_for_other_worktrees(others).await;
}

#[gpui::test]
async fn worktrees_made_in_a_terminal_show_on_the_start_page(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let added = fixture.root.join("zz-added");
    worktrees_show_on_the_start_page(&fixture.app, &added, &[], cx).await;
}

#[gpui::test]
async fn worktrees_made_in_a_terminal_show_on_the_start_page_of_a_linked_worktree(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let linked = fixture.linked_worktree("linked");
    let added = fixture.root.join("zz-added");
    let main = (fixture.app.as_path(), Some("main"));
    worktrees_show_on_the_start_page(&linked, &added, &[main], cx).await;
}

pub(super) fn write_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("the parent directory is created");
    }
    std::fs::write(path, content).expect("the file is written");
}

fn status_lines(root: &Path) -> Vec<String> {
    let mut lines = git(root, &["status", "--porcelain=v1", "-z"])
        .split('\0')
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect::<Vec<_>>();
    lines.sort();
    lines
}

fn install_failing_hook(root: &Path) {
    // The fixture points core.hooksPath at the main clone's hooks folder, which
    // a linked worktree shares; the hook belongs there.
    let hooks = git(root, &["config", "--get", "core.hooksPath"]);
    let hooks = if Path::new(&hooks).is_absolute() {
        Path::new(&hooks).to_path_buf()
    } else {
        root.join(&hooks)
    };
    std::fs::create_dir_all(&hooks).expect("the hooks directory is created");
    let hook = hooks.join("pre-commit");
    std::fs::write(&hook, "#!/bin/sh\necho hook refused >&2\nexit 1\n")
        .expect("the hook is written");
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755))
        .expect("the hook is executable");
}

pub(super) fn window_texts(test: &mut AgentsTest) -> Vec<String> {
    test.draw();
    test.cx
        .update(|window, cx| window.read_accessibility_tree(cx))
        .into_iter()
        .filter_map(|node| node.value().or(node.label()).map(|text| text.to_string()))
        .collect()
}

pub(super) async fn wait_for_tooltip_text(test: &mut AgentsTest) -> Vec<String> {
    for _ in 0..500 {
        test.draw();
        if test.cx.debug_bounds("SURFACE-Tooltip").is_some() {
            return window_texts(test);
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    panic!("no tooltip is shown for the disabled commit button");
}

pub(super) fn dialog_texts(test: &mut AgentsTest) -> Vec<String> {
    test.draw();
    let dialog = test
        .cx
        .debug_bounds(COMMIT_MODAL_BODY)
        .expect("the commit dialog is painted");
    let scale = f64::from(test.cx.update(|window, _| window.scale_factor()));
    let left = f64::from(dialog.left().as_f32()) * scale;
    let right = f64::from(dialog.right().as_f32()) * scale;
    let top = f64::from(dialog.top().as_f32()) * scale;
    let bottom = f64::from(dialog.bottom().as_f32()) * scale;
    test.cx.update(|window, cx| {
        window
            .read_accessibility_tree(cx)
            .into_iter()
            .filter_map(|node| {
                let bounds = node.bounds()?;
                let center_x = (bounds.x0 + bounds.x1) / 2.;
                let center_y = (bounds.y0 + bounds.y1) / 2.;
                if center_x < left || center_x > right || center_y < top || center_y > bottom {
                    return None;
                }
                node.value().or(node.label()).map(|text| text.to_string())
            })
            .collect()
    })
}

pub(super) async fn wait_for_painted(
    test: &mut AgentsTest,
    selector: &'static str,
    expectation: &str,
) {
    for _ in 0..500 {
        test.draw();
        if test.cx.debug_bounds(selector).is_some() {
            return;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    panic!("never shown: {expectation}");
}

pub(super) fn agents_window_is_active(test: &mut AgentsTest) -> bool {
    let handle = test.cx.window_handle();
    test.cx.update(|_, cx| {
        let active = cx.active_window().expect("a window is active");
        handle == active
    })
}

fn trust_all_worktrees(project: &Entity<Project>, cx: &mut TestAppContext) {
    let worktree_store = project.read_with(cx, |project, _| project.worktree_store());
    let worktrees = worktree_store.read_with(cx, |store, cx| {
        use project::trusted_worktrees::PathTrust;
        store
            .worktrees()
            .map(|worktree| PathTrust::Worktree(worktree.read(cx).id()))
            .collect()
    });
    cx.update(|cx| {
        TrustedWorktrees::try_get_global(cx)
            .expect("worktree trust is initialized")
            .update(cx, |trusted_worktrees, cx| {
                trusted_worktrees.trust(&worktree_store, worktrees, cx)
            })
    });
}

fn register_commit_languages(project: &Entity<Project>, cx: &mut TestAppContext) {
    project.read_with(cx, |project, _| {
        for name in ["Git Commit", "Git Commit Message"] {
            let config = language::LanguageConfig {
                name: name.into(),
                ..Default::default()
            };
            project
                .languages()
                .add(Arc::new(language::Language::new(config, None)));
        }
    });
}

type GitPanelEntity = Entity<git_ui::git_panel::GitPanel>;

pub(super) fn open_editor_window(
    cx: &mut TestAppContext,
    folder: &Path,
) -> (
    Entity<Project>,
    VisualTestContext,
    Entity<Workspace>,
    GitPanelEntity,
) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        cx.set_global(db::AppDatabase::test_new());
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        editor::init(cx);
        git_ui::init(cx);
        project::trusted_worktrees::init(DbTrustedPaths::default(), cx);
    });
    let fs_handle: Arc<dyn fs::Fs> = fs::RealFs::new(None, cx.executor());
    // The app's own state is the global one, as in the app.
    cx.update(|cx| {
        let state = AppState::test(cx);
        let state = Arc::new(AppState {
            fs: fs_handle.clone(),
            languages: state.languages.clone(),
            client: state.client.clone(),
            user_store: state.user_store.clone(),
            workspace_store: state.workspace_store.clone(),
            build_window_options: state.build_window_options,
            node_runtime: state.node_runtime.clone(),
            session: state.session.clone(),
        });
        AppState::set_global(state, cx);
    });
    let project = cx.foreground_executor().clone().block_test(async {
        let project = Project::test_with_worktree_trust(fs_handle.clone(), [folder], cx).await;
        project
            .update(cx, |project, cx| project.git_scans_complete(cx))
            .await;
        project
    });
    trust_all_worktrees(&project, cx);
    register_commit_languages(&project, cx);
    cx.run_until_parked();
    let repository = project.read_with(cx, |project, cx| {
        project
            .repositories(cx)
            .values()
            .find(|repository| repository.read(cx).work_directory_abs_path.as_ref() == folder)
            .cloned()
    });
    if let Some(repository) = repository {
        repository.update(cx, |repository, cx| repository.set_as_active_repository(cx));
    }
    let window = cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let mut editor_cx = VisualTestContext::from_window(window.into(), cx);
    let workspace = window
        .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
        .expect("the window is open");
    let panel = workspace.update_in(&mut editor_cx, |workspace, window, cx| {
        let panel = git_ui::git_panel::GitPanel::new_test(workspace, window, cx);
        workspace.add_panel(panel.clone(), window, cx);
        panel
    });
    cx.foreground_executor()
        .clone()
        .block_test(wait_for_commit_buffer(cx, &panel));
    (project, editor_cx, workspace, panel)
}

async fn wait_for_commit_buffer(cx: &mut TestAppContext, panel: &GitPanelEntity) {
    for _ in 0..500 {
        cx.run_until_parked();
        let loaded = panel.read_with(cx, |panel, cx| {
            panel
                .active_repository()
                .and_then(|repository| repository.read(cx).commit_message_buffer().cloned())
                .is_some_and(|buffer| buffer == panel.commit_message_buffer(cx))
        });
        if loaded {
            return;
        }
        cx.executor().timer(Duration::from_millis(10)).await;
    }
    panic!("the commit message buffer never loads");
}

pub(super) async fn open_commit_dialog_from_changes(test: &mut AgentsTest) {
    test.click(COMMIT_BUTTON);
    wait_for_painted(test, COMMIT_MODAL_BODY, "the commit dialog").await;
    wait_for_dialog_commit_buffer(test).await;
}

/// Waits until the dialog's Commit button is enabled, as a user sees it turn
/// on once the panel has loaded the buffer and read the changes. The clock
/// advances let the panel's debounced work land. Enabled is the painted
/// button's own computed state: the node at its bounds carries no disabled
/// flag. Absence of a tooltip proves nothing, so it is not waited on.
pub(super) async fn wait_for_dialog_commit_buffer(test: &mut AgentsTest) {
    for _ in 0..500 {
        test.cx.executor().advance_clock(Duration::from_millis(100));
        test.cx.run_until_parked();
        test.draw();
        let Some(bounds) = test.cx.debug_bounds(COMMIT_MODAL_COMMIT) else {
            test.cx.executor().timer(Duration::from_millis(10)).await;
            continue;
        };
        let enabled = commit_button_enabled_at(test, bounds);
        if enabled {
            return;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    panic!("the commit button never becomes enabled");
}

fn commit_button_enabled_at(test: &mut AgentsTest, bounds: gpui::Bounds<gpui::Pixels>) -> bool {
    let center = bounds.center();
    let scale = test.cx.update(|window, _cx| window.scale_factor());
    let center = gpui::point(center.x * scale, center.y * scale);
    test.cx
        .update(|window, cx| window.read_accessibility_tree(cx))
        .into_iter()
        .any(|node| {
            node.role() == Role::Button
                && !node.is_disabled()
                && node.bounds().is_some_and(|rect| {
                    rect.x0 <= f64::from(center.x)
                        && f64::from(center.x) <= rect.x1
                        && rect.y0 <= f64::from(center.y)
                        && f64::from(center.y) <= rect.y1
                })
        })
}

pub(super) fn type_commit_message(test: &mut AgentsTest, message: &str) {
    test.cx.simulate_input(message);
    test.cx.run_until_parked();
    // The message field takes focus in a deferred call; typing costs a frame
    // occasionally, so repeat until the text is in the field.
    for _ in 0..100 {
        if window_texts(test).iter().any(|text| text.contains(message)) {
            return;
        }
        test.cx.simulate_input(message);
        test.cx.run_until_parked();
    }
    panic!("the commit message {message:?} never reaches the field");
}

pub(super) async fn wait_until_head_moves(test: &mut AgentsTest, root: &Path, head_before: &str) {
    for _ in 0..500 {
        if rev(root, "HEAD") != head_before {
            return;
        }
        test.cx.run_until_parked();
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    panic!("HEAD of {root:?} never moves");
}

async fn wait_until_error_shown(test: &mut AgentsTest) {
    for _ in 0..500 {
        test.draw();
        if test.cx.debug_bounds(COMMIT_MODAL_ERROR).is_some() {
            return;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    panic!("the hook failure is never shown");
}

#[gpui::test]
async fn committing_from_changes_in_a_linked_worktree_commits_there(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let fixture = Fixture::new();
    let worktree = fixture.root.join("wt-commit");
    git(
        &fixture.app,
        &["worktree", "add", "-b", "topic-branch", text(&worktree)],
    );
    let main_head = rev(&fixture.app, "HEAD");
    let chosen = worktree.join("packages/web/index.ts");
    let untracked = worktree.join("scratch.txt");
    write_file(&chosen, "export {}\nexport const one = 1\n");
    write_file(&worktree.join("packages/web/other.txt"), "other\n");
    git(&worktree, &["add", "packages/web/other.txt"]);
    git(&worktree, &["commit", "-q", "-m", "add other"]);
    let worktree_head = rev(&worktree, "HEAD");
    let unchosen = worktree.join("packages/web/other.txt");
    write_file(&unchosen, "other changed\n");
    write_file(&untracked, "untracked\n");
    git(&worktree, &["add", "packages/web/index.ts"]);

    let (_project, _editor_cx, _workspace, panel) = open_editor_window(cx, &fixture.app);
    let editor_repository = panel
        .read_with(cx, |panel, cx| {
            panel
                .active_repository()
                .map(|repository| repository.read(cx).work_directory_abs_path.clone())
        })
        .expect("the editor panel has its repository");

    let mut test = session_with_changes_shown(&worktree, cx).await;
    test.expect_changes(&[chosen.as_path(), unchosen.as_path(), untracked.as_path()])
        .await;
    test.cx.deactivate_window();
    test.cx.update(|window, _| window.activate_window());
    assert!(agents_window_is_active(&mut test));

    open_commit_dialog_from_changes(&mut test).await;
    assert_eq!(
        panel.read_with(cx, |panel, cx| panel
            .active_repository()
            .map(|repository| repository.read(cx).work_directory_abs_path.clone())),
        Some(editor_repository.clone()),
        "the editor's Git panel still has its own repository while the dialog is open"
    );
    assert!(
        agents_window_is_active(&mut test),
        "no editor window comes to the front"
    );
    test.draw();
    assert!(
        test.cx.debug_bounds(COMMIT_MODAL_BRANCH).is_some(),
        "the dialog names the branch"
    );
    let texts = dialog_texts(&mut test);
    let joined = texts.join(" ");
    assert!(
        joined.contains("wt-commit"),
        "the dialog names the worktree folder: {texts:?}"
    );
    // The count lands with the panel's status entries, a frame after the dialog.
    let mut joined = joined;
    for _ in 0..500 {
        test.draw();
        joined = dialog_texts(&mut test).join(" ");
        if joined.contains("1 untracked file not included") {
            break;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    assert!(
        joined.contains("1 untracked file not included"),
        "untracked files are counted: {joined}"
    );

    type_commit_message(&mut test, "Commit the chosen file");
    wait_for_dialog_commit_buffer(&mut test).await;
    let commit_bounds = test
        .cx
        .debug_bounds(COMMIT_MODAL_COMMIT)
        .expect("the commit button is painted");
    test.cx
        .simulate_click(commit_bounds.center(), Modifiers::none());
    wait_until_head_moves(&mut test, &worktree, &worktree_head).await;

    assert!(
        agents_window_is_active(&mut test),
        "the agents window stays in front after committing"
    );
    assert_ne!(rev(&worktree, "HEAD"), worktree_head);
    assert_eq!(
        git(&worktree, &["log", "-1", "--format=%s"]),
        "Commit the chosen file"
    );
    assert_eq!(
        rev(&fixture.app, "HEAD"),
        main_head,
        "the main folder is unchanged"
    );
    assert_eq!(
        status_lines(&worktree),
        ["?? scratch.txt", "M packages/web/other.txt"],
        "the unchosen and untracked files stay uncommitted"
    );
    assert_eq!(
        git(&worktree, &["show", "HEAD:packages/web/index.ts"]),
        "export {}\nexport const one = 1"
    );
    test.draw();
    test.cx.run_until_parked();
    assert_eq!(
        panel.read_with(cx, |panel, cx| panel
            .active_repository()
            .map(|repository| repository.read(cx).work_directory_abs_path.clone())),
        Some(editor_repository),
        "the editor's Git panel still has its own repository after the dialog"
    );
}

#[gpui::test]
async fn commit_button_is_disabled_without_changes(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let fixture = Fixture::new();
    let mut test = session_with_changes_shown(&fixture.app, cx).await;
    test.expect_changes(&[]).await;

    let bounds = test.expect_bounds(COMMIT_BUTTON);
    let center = bounds.center();
    test.cx.simulate_mouse_move(center, None, Modifiers::none());
    test.cx.executor().advance_clock(Duration::from_secs(2));
    let texts = wait_for_tooltip_text(&mut test).await;
    assert!(
        texts
            .iter()
            .any(|text| text.contains("No changes to commit")),
        "the disabled button says why it is disabled: {texts:?}"
    );

    let head_before = rev(&fixture.app, "HEAD");
    test.cx.simulate_click(center, Modifiers::none());
    test.cx.run_until_parked();
    assert!(
        test.cx.debug_bounds(COMMIT_MODAL_BODY).is_none(),
        "clicking the disabled button opens no dialog"
    );
    assert_eq!(rev(&fixture.app, "HEAD"), head_before);
}

#[gpui::test]
async fn a_failing_hook_shows_its_output_over_the_agents_window(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let fixture = Fixture::new();
    let worktree = fixture.linked_worktree("linked");
    let file = worktree.join("packages/web/index.ts");
    write_file(&file, "export {}\nexport const one = 1\n");
    git(&worktree, &["add", "packages/web/index.ts"]);
    install_failing_hook(&worktree);

    let (_project, _editor_cx, _workspace, _panel) = open_editor_window(cx, &fixture.app);

    let mut test = session_with_changes_shown(&worktree, cx).await;
    test.expect_changes(&[file.as_path()]).await;

    open_commit_dialog_from_changes(&mut test).await;
    type_commit_message(&mut test, "Refused by the hook");
    wait_for_dialog_commit_buffer(&mut test).await;
    let head_before = rev(&worktree, "HEAD");
    let commit_bounds = test
        .cx
        .debug_bounds(COMMIT_MODAL_COMMIT)
        .expect("the commit button is painted");
    test.cx
        .simulate_click(commit_bounds.center(), Modifiers::none());
    wait_until_error_shown(&mut test).await;

    assert_eq!(
        rev(&worktree, "HEAD"),
        head_before,
        "a failing hook blocks the commit"
    );
    test.draw();
    assert!(
        test.cx.debug_bounds(COMMIT_MODAL_ERROR).is_some(),
        "the hook output is shown over the agents window"
    );
    let texts = dialog_texts(&mut test);
    assert!(
        texts.iter().any(|text| text.contains("hook refused")),
        "the hook output is visible: {texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|text| text.contains("Refused by the hook")),
        "the message is kept: {texts:?}"
    );
    test.cx.update(|window, _| window.activate_window());
    test.cx.run_until_parked();
    assert!(agents_window_is_active(&mut test));
}

fn show_note(
    workspace: &Entity<Workspace>,
    cx: &mut TestAppContext,
    message: &str,
) -> workspace::notifications::NotificationId {
    let id = workspace::notifications::NotificationId::named(message.into());
    workspace.update(cx, |workspace, cx| {
        workspace.show_notification(id.clone(), cx, |cx| {
            cx.new(|cx| {
                workspace::notifications::simple_message_notification::MessageNotification::new(
                    message, cx,
                )
            })
        });
    });
    id
}

#[gpui::test]
async fn a_note_that_was_already_there_is_not_shown_over_the_agents_window(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let fixture = Fixture::new();
    let worktree = fixture.linked_worktree("linked");
    let file = worktree.join("packages/web/index.ts");
    write_file(&file, "export {}\nexport const one = 1\n");
    git(&worktree, &["add", "packages/web/index.ts"]);

    let (_project, _editor_cx, workspace, _panel) = open_editor_window(cx, &fixture.app);
    show_note(&workspace, cx, "already standing note");

    let mut test = session_with_changes_shown(&worktree, cx).await;
    test.expect_changes(&[file.as_path()]).await;

    open_commit_dialog_from_changes(&mut test).await;
    test.draw();
    let texts = window_texts(&mut test);
    assert!(
        !texts.iter().any(|t| t.contains("already standing note")),
        "a note from before the dialog is not shown over the Agents window: {texts:?}"
    );
    assert!(test.cx.debug_bounds(COMMIT_MODAL_BODY).is_some());
}

#[gpui::test]
async fn notes_that_were_already_there_are_never_shown_over_the_agents_window(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let fixture = Fixture::new();
    let worktree = fixture.linked_worktree("linked");
    let file = worktree.join("packages/web/index.ts");
    write_file(&file, "export {}\nexport const one = 1\n");
    git(&worktree, &["add", "packages/web/index.ts"]);

    let (_project, _editor_cx, workspace, _panel) = open_editor_window(cx, &fixture.app);
    show_note(&workspace, cx, "old note one");
    show_note(&workspace, cx, "old note two");

    let mut test = session_with_changes_shown(&worktree, cx).await;
    test.expect_changes(&[file.as_path()]).await;

    open_commit_dialog_from_changes(&mut test).await;
    show_note(&workspace, cx, "new note");
    for _ in 0..500 {
        test.draw();
        if window_texts(&mut test)
            .iter()
            .any(|t| t.contains("new note"))
        {
            break;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    assert!(
        window_texts(&mut test)
            .iter()
            .any(|t| t.contains("new note")),
        "a new note is mirrored"
    );

    let close = test
        .cx
        .debug_bounds("CLOSE_BUTTON-balloon-close")
        .expect("the mirrored note's close button is painted");
    test.cx.simulate_click(close.center(), Modifiers::none());
    test.cx.run_until_parked();
    for _ in 0..200 {
        test.draw();
        let texts = window_texts(&mut test);
        if !texts.iter().any(|t| t.contains("old note")) {
            break;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    let texts = window_texts(&mut test);
    assert!(
        !texts.iter().any(|t| t.contains("old note one")),
        "the first old note never appears: {texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t.contains("old note two")),
        "the second old note never appears: {texts:?}"
    );
}

#[gpui::test]
async fn closing_a_mirrored_note_in_the_agents_window_closes_it_in_the_editor(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let fixture = Fixture::new();
    let worktree = fixture.linked_worktree("linked");
    let file = worktree.join("packages/web/index.ts");
    write_file(&file, "export {}\nexport const one = 1\n");
    git(&worktree, &["add", "packages/web/index.ts"]);

    let (_project, mut editor_cx, workspace, _panel) = open_editor_window(cx, &fixture.app);

    let mut test = session_with_changes_shown(&worktree, cx).await;
    test.expect_changes(&[file.as_path()]).await;

    open_commit_dialog_from_changes(&mut test).await;

    let id = show_note(&workspace, cx, "mirrored note text");
    // The note arrives over the Agents window while the dialog is open.
    for _ in 0..500 {
        test.draw();
        if window_texts(&mut test)
            .iter()
            .any(|t| t.contains("mirrored note text"))
        {
            break;
        }
        test.cx.executor().timer(Duration::from_millis(10)).await;
    }
    assert!(
        window_texts(&mut test)
            .iter()
            .any(|t| t.contains("mirrored note text")),
        "the new note is mirrored over the Agents window"
    );

    // Close it where the user sees it: the Agents window. The same entity
    // stands in the editor, so its dismiss closes it there too.
    let close = test
        .cx
        .debug_bounds("CLOSE_BUTTON-balloon-close")
        .expect("the mirrored note's close button is painted");
    test.cx.simulate_click(close.center(), Modifiers::none());
    test.cx.run_until_parked();
    editor_cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    editor_cx.run_until_parked();
    test.draw();
    assert!(
        !workspace.read_with(cx, |workspace, _| workspace.has_notification(&id)),
        "closing it in the Agents window closes it in the editor"
    );
    assert!(
        !window_texts(&mut test)
            .iter()
            .any(|t| t.contains("mirrored note text")),
        "and it is gone over the Agents window"
    );
}

impl AgentsTest {
    pub(crate) async fn edit(&mut self, path: &Path, old_text: &str, new_text: &str) {
        std::fs::write(path, new_text).expect("the file is written");
        self.launcher.agent().update(
            "session-1",
            json!({"sessionUpdate": "tool_call", "toolCallId": path, "title": "Edit",
                "kind": "edit", "status": "completed", "content": [{"type": "diff",
                    "path": path, "oldText": old_text, "newText": new_text}]}),
        );
        self.cx.run_until_parked();
    }

    pub(super) fn report_command(&mut self, call: &str) {
        let agent = self.launcher.agent();
        agent.update(
            "session-1",
            json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": "git",
                "kind": "execute", "status": "in_progress"}),
        );
        agent.update(
            "session-1",
            json!({"sessionUpdate": "tool_call_update", "toolCallId": call,
                "status": "completed"}),
        );
    }

    /// Waits until both the list above the message field and the Changes tab have these files.
    pub(crate) async fn expect_changes(&mut self, expected: &[&Path]) {
        let mut expected = expected
            .iter()
            .map(|path| path.to_path_buf())
            .collect::<Vec<_>>();
        expected.sort();
        let mut shown = Vec::new();
        let mut rows = 0;
        for _ in 0..1000 {
            self.cx.run_until_parked();
            shown = self.view.read_with(&self.cx, |this, cx| {
                let session = this.active_session().expect("a session is active");
                let files = session.thread.read(cx).changed_diffs();
                files
                    .iter()
                    .map(|file| file.path().to_path_buf())
                    .collect::<Vec<_>>()
            });
            shown.sort();
            rows = self
                .cx
                .debug_bounds_with_prefix("file-head-file-name")
                .into_iter()
                .filter(|(name, _)| name.as_str() == "file-head-file-name")
                .count();
            if shown == expected && rows == expected.len() {
                return;
            }
            self.cx.executor().timer(Duration::from_millis(10)).await;
        }
        assert_eq!(shown, expected);
        assert_eq!(rows, expected.len(), "the files in the Changes tab");
    }
}
