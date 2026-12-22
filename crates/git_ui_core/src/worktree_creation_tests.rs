use std::time::{Duration, Instant};

use fs::RealFs;
use gpui::{TestAppContext, VisualTestContext};
use language::language_settings::AllLanguageSettings;
use project::WorktreeSettings;
use project::git_store::Repository;
use project::project_settings::ProjectSettings;
use project::trusted_worktrees::{PathTrust, TrustedWorktrees};
use settings::{Settings as _, SettingsStore};
use util::test::TempTree;
use workspace::WorkspaceSettings;

use super::*;
use crate::worktree_dialog::{NewWorktreeForm, NewWorktreeModal, open_new_worktree_dialog};
use crate::worktree_service::handle_create_worktree_in_repository;

const WAIT_TIMEOUT: Duration = Duration::from_secs(60);
const WAIT_TICK: Duration = Duration::from_millis(20);

#[allow(clippy::disallowed_methods)]
fn git(directory: &Path, arguments: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .args(arguments)
        .current_dir(directory)
        .env("GIT_CONFIG_GLOBAL", "")
        .env("GIT_CONFIG_SYSTEM", "")
        .env("GIT_AUTHOR_NAME", "test")
        .env("GIT_AUTHOR_EMAIL", "test@zed.dev")
        .env("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z")
        .env("GIT_COMMITTER_NAME", "test")
        .env("GIT_COMMITTER_EMAIL", "test@zed.dev")
        .env("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z")
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {arguments:?} in {} failed: {}",
        directory.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn configure_repository(directory: &Path) {
    let hooks = directory.join(".git/hooks");
    for (key, value) in [
        ("user.name", "test"),
        ("user.email", "test@zed.dev"),
        ("commit.gpgsign", "false"),
        ("tag.gpgsign", "false"),
        ("core.autocrlf", "false"),
        ("branch.autoSetupMerge", "true"),
        (
            "core.hooksPath",
            hooks.to_str().expect("the hooks path is valid"),
        ),
    ] {
        git(directory, &["config", key, value]);
    }
}

fn commit(directory: &Path, message: &str) -> String {
    git(directory, &["commit", "-q", "--allow-empty", "-m", message]);
    git(directory, &["rev-parse", "HEAD"])
}

fn tip(directory: &Path, reference: &str) -> String {
    git(directory, &["rev-parse", reference])
}

#[derive(Debug, PartialEq)]
struct Checkout {
    head: String,
    branch: String,
    upstream: Option<String>,
}

fn checkout(worktree: &Path) -> Checkout {
    let head = git(worktree, &["rev-parse", "HEAD"]);
    let branch = git(worktree, &["rev-parse", "--abbrev-ref", "HEAD"]);
    let upstream = git(
        worktree,
        &[
            "for-each-ref",
            "--format=%(upstream)",
            &format!("refs/heads/{branch}"),
        ],
    );
    Checkout {
        head,
        branch,
        upstream: (!upstream.is_empty()).then_some(upstream),
    }
}

fn on_branch(head: &str, branch: &str, upstream: Option<&str>) -> Checkout {
    Checkout {
        head: head.to_string(),
        branch: branch.to_string(),
        upstream: upstream.map(str::to_string),
    }
}

fn detached(head: &str) -> Checkout {
    on_branch(head, "HEAD", None)
}

fn linked_worktrees(repository: &Path) -> Vec<PathBuf> {
    git(repository, &["worktree", "list", "--porcelain"])
        .lines()
        .filter_map(|line| line.strip_prefix("worktree "))
        .skip(1)
        .map(PathBuf::from)
        .collect()
}

fn has_branch(repository: &Path, branch: &str) -> bool {
    !git(
        repository,
        &["for-each-ref", &format!("refs/heads/{branch}")],
    )
    .is_empty()
}

struct Clones {
    _directory: TempTree,
    root: PathBuf,
    app: PathBuf,
    seed: PathBuf,
    default_branch: String,
}

impl Clones {
    fn new() -> Self {
        Self::with_default_branch("main")
    }

    fn with_default_branch(default_branch: &str) -> Self {
        let directory = TempTree::new(serde_json::json!({}));
        let root = directory.path().to_path_buf();
        git(
            &root,
            &["init", "-q", "--bare", "-b", default_branch, "origin.git"],
        );
        git(&root, &["init", "-q", "-b", default_branch, "seed"]);
        let seed = root.join("seed");
        configure_repository(&seed);
        git(&seed, &["remote", "add", "origin", "../origin.git"]);
        commit(&seed, "first");
        git(&seed, &["push", "-q", "origin", default_branch]);
        git(&root, &["clone", "-q", "origin.git", "app"]);
        let app = root.join("app");
        configure_repository(&app);
        Self {
            _directory: directory,
            root,
            app,
            seed,
            default_branch: default_branch.to_string(),
        }
    }

    fn push(&self, branch: &str) -> String {
        git(&self.seed, &["switch", "-q", branch]);
        let commit = commit(&self.seed, &format!("advance {branch}"));
        git(&self.seed, &["push", "-q", "origin", branch]);
        commit
    }

    fn advance(&self) -> String {
        self.push(&self.default_branch)
    }

    fn publish_branch(&self, branch: &str) -> String {
        git(&self.seed, &["switch", "-q", "-c", branch]);
        let commit = self.push(branch);
        git(&self.app, &["fetch", "-q", "origin"]);
        commit
    }

    fn worktree_path(&self, name: &str) -> PathBuf {
        self.root.join("worktrees").join("app").join(name)
    }
}

struct Harness {
    multi_workspace: Entity<MultiWorkspace>,
    workspace: Entity<Workspace>,
    project: Entity<Project>,
    cx: VisualTestContext,
}

impl Harness {
    async fn open(roots: &[&Path], cx: &mut TestAppContext) -> Self {
        Self::open_with_trust(roots, false, cx).await
    }

    async fn open_with_trust(roots: &[&Path], trusted: bool, cx: &mut TestAppContext) -> Self {
        cx.executor().allow_parking();
        cx.update(|cx| {
            let settings_store = SettingsStore::test(cx);
            cx.set_global(settings_store);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
            editor::init(cx);
            AllLanguageSettings::register(cx);
            ProjectSettings::register(cx);
            WorktreeSettings::register(cx);
            WorkspaceSettings::register(cx);
            cx.set_global(db::AppDatabase::test_new());
            if trusted {
                project::trusted_worktrees::init(Default::default(), cx);
            }
        });
        let fs = RealFs::new(None, cx.executor());
        cx.update(|cx| <dyn Fs>::set_global(fs.clone(), cx));
        let project = if trusted {
            Project::test_with_worktree_trust(fs, roots.iter().copied(), cx).await
        } else {
            Project::test(fs, roots.iter().copied(), cx).await
        };
        project
            .update(cx, |project, cx| project.git_scans_complete(cx))
            .await;
        if trusted {
            let worktree_store = project.read_with(cx, |project, _| project.worktree_store());
            let trusted_paths = worktree_store.read_with(cx, |store, cx| {
                store
                    .worktrees()
                    .map(|worktree| PathTrust::Worktree(worktree.read(cx).id()))
                    .collect::<HashSet<_>>()
            });
            cx.update(|cx| {
                if let Some(trusted_worktrees) = TrustedWorktrees::try_get_global(cx) {
                    trusted_worktrees.update(cx, |trusted_worktrees, cx| {
                        trusted_worktrees.trust(&worktree_store, trusted_paths, cx)
                    });
                }
            });
        }
        let window =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let multi_workspace = window.root(cx).expect("the window is open");
        let workspace =
            multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
        let cx = VisualTestContext::from_window(window.into(), cx);
        let harness = Self {
            multi_workspace,
            workspace,
            project,
            cx,
        };
        harness.cx.run_until_parked();
        harness
    }

    async fn wait_for(&mut self, description: &str, mut reached: impl FnMut(&mut Self) -> bool) {
        let deadline = Instant::now() + WAIT_TIMEOUT;
        loop {
            self.cx.run_until_parked();
            if reached(self) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {description}"
            );
            self.cx.executor().timer(WAIT_TICK).await;
        }
    }

    fn find_repository(&mut self, work_directory: &Path) -> Option<Entity<Repository>> {
        self.project.read_with(&self.cx, |project, cx| {
            project
                .repositories(cx)
                .values()
                .find(|repository| {
                    repository.read(cx).work_directory_abs_path.as_ref() == work_directory
                })
                .cloned()
        })
    }

    async fn repository(&mut self, work_directory: &Path) -> Entity<Repository> {
        self.wait_for("the repository", |harness| {
            harness.find_repository(work_directory).is_some()
        })
        .await;
        self.find_repository(work_directory)
            .expect("the repository is open")
    }

    fn dialog_form(&mut self) -> Option<Entity<NewWorktreeForm>> {
        self.workspace.read_with(&self.cx, |workspace, cx| {
            workspace
                .active_modal::<NewWorktreeModal>(cx)
                .map(|modal| modal.read(cx).form().clone())
        })
    }

    async fn loaded_dialog(&mut self) -> Entity<NewWorktreeForm> {
        self.wait_for("the dialog's branches", |harness| {
            harness.dialog_form().is_some_and(|form| {
                form.read_with(&harness.cx, |form, _| form.loaded_refs().is_some())
            })
        })
        .await;
        self.dialog_form().expect("the dialog is open")
    }

    async fn dialog(&mut self, prefill: NewWorktreePrefill) -> Entity<NewWorktreeForm> {
        self.workspace
            .update_in(&mut self.cx, |workspace, window, cx| {
                open_new_worktree_dialog(workspace, prefill, window, cx)
            });
        self.loaded_dialog().await
    }

    fn name(&mut self, form: &Entity<NewWorktreeForm>, name: &str) {
        let editor = form.read_with(&self.cx, |form, _| form.branch_name_editor().clone());
        editor.update_in(&mut self.cx, |editor, window, cx| {
            editor.set_text(name, window, cx)
        });
        self.cx.run_until_parked();
    }

    fn choose(&mut self, form: &Entity<NewWorktreeForm>, name: &str) {
        let list = form.read_with(&self.cx, |form, _| form.branch_list().clone());
        list.update_in(&mut self.cx, |picker, window, cx| {
            let index = picker
                .delegate
                .visible_entries()
                .iter()
                .position(|entry| entry.name.as_ref() == name)
                .unwrap_or_else(|| panic!("{name} is listed"));
            picker.set_selected_index(index, None, true, window, cx);
        });
        self.cx.run_until_parked();
    }

    async fn valid_path(&mut self, form: &Entity<NewWorktreeForm>) -> PathBuf {
        self.wait_for("a valid form", |harness| {
            form.read_with(&harness.cx, |form, cx| form.request(cx).is_ok())
        })
        .await;
        form.read_with(&self.cx, |form, cx| form.request(cx))
            .expect("the form is valid")
            .path
    }

    async fn creation_finished(&mut self) {
        self.wait_for("the worktree operation", |harness| {
            harness.workspace.read_with(&harness.cx, |workspace, _| {
                workspace.active_worktree_creation().label.is_none()
            })
        })
        .await;
    }

    async fn submit(&mut self, form: &Entity<NewWorktreeForm>, in_new_window: bool) {
        form.update(&mut self.cx, |form, cx| form.submit(in_new_window, cx));
        self.creation_finished().await;
    }

    async fn create(&mut self, form: &Entity<NewWorktreeForm>, name: &str) -> PathBuf {
        self.name(form, name);
        let path = self.valid_path(form).await;
        self.submit(form, false).await;
        path
    }

    async fn picker(&mut self) -> Entity<WorktreePicker> {
        let project = self.project.clone();
        self.workspace
            .update_in(&mut self.cx, |workspace, window, cx| {
                let handle = workspace.weak_handle();
                workspace.toggle_modal(window, cx, |window, cx| {
                    WorktreePicker::new_modal(project, handle, None, window, cx)
                });
            });
        let picker = self
            .workspace
            .read_with(&self.cx, |workspace, cx| {
                workspace.active_modal::<WorktreePicker>(cx)
            })
            .expect("the picker is open");
        self.wait_for("the picker's worktrees", |harness| {
            picker.read_with(&harness.cx, |picker, cx| {
                !picker.picker.read(cx).delegate.all_worktrees.is_empty()
            })
        })
        .await;
        picker
    }

    fn select(
        &mut self,
        picker: &Entity<WorktreePicker>,
        matches: impl Fn(&WorktreeEntry) -> bool,
    ) {
        picker.update_in(&mut self.cx, |picker, window, cx| {
            picker.picker.update(cx, |picker, cx| {
                let index = picker
                    .delegate
                    .matches
                    .iter()
                    .position(|entry| matches(entry))
                    .expect("the entry is listed");
                picker.set_selected_index(index, None, false, window, cx);
            })
        });
        self.cx.run_until_parked();
    }

    fn select_worktree(&mut self, picker: &Entity<WorktreePicker>, path: &Path) {
        self.select(picker, |entry| {
            matches!(entry, WorktreeEntry::Worktree { worktree, .. } if worktree.path == path)
        });
    }

    async fn type_name(&mut self, picker: &Entity<WorktreePicker>, name: &str) {
        picker.update_in(&mut self.cx, |picker, window, cx| {
            picker
                .picker
                .update(cx, |picker, cx| picker.set_query(name, window, cx))
        });
        self.wait_for("the create entry", |harness| {
            picker.read_with(&harness.cx, |picker, cx| {
                picker
                    .picker
                    .read(cx)
                    .delegate
                    .matches
                    .iter()
                    .any(|entry| matches!(entry, WorktreeEntry::CreateNamed { .. }))
            })
        })
        .await;
        self.select(picker, |entry| {
            matches!(entry, WorktreeEntry::CreateNamed { .. })
        });
    }

    async fn create_now(&mut self) {
        self.cx.dispatch_action(menu::SecondaryConfirm);
        self.creation_finished().await;
    }

    async fn deletion_finished(&mut self, picker: &Entity<WorktreePicker>) {
        self.wait_for("the deletion", |harness| {
            picker.read_with(&harness.cx, |picker, cx| {
                picker
                    .picker
                    .read(cx)
                    .delegate
                    .deleting_worktree_paths
                    .is_empty()
            })
        })
        .await;
    }

    fn roots(&mut self) -> Vec<PathBuf> {
        self.multi_workspace
            .read_with(&self.cx, |multi_workspace, cx| {
                multi_workspace
                    .workspace()
                    .read(cx)
                    .root_paths(cx)
                    .into_iter()
                    .map(|path| path.to_path_buf())
                    .collect()
            })
    }
}

fn prefill_ref(git_ref: &str) -> NewWorktreePrefill {
    NewWorktreePrefill {
        git_ref: Some(git_ref.to_string()),
        ..NewWorktreePrefill::default()
    }
}

fn prefill_repository(repository: &Path) -> NewWorktreePrefill {
    NewWorktreePrefill {
        repository: Some(repository.to_path_buf()),
        ..NewWorktreePrefill::default()
    }
}

fn existing_branch_mode() -> NewWorktreePrefill {
    NewWorktreePrefill {
        mode: Some(BranchMode::Existing),
        ..NewWorktreePrefill::default()
    }
}

async fn create_from_default(clones: &Clones, cx: &mut TestAppContext) -> PathBuf {
    let mut harness = Harness::open(&[&clones.app], cx).await;
    let form = harness.dialog(NewWorktreePrefill::default()).await;
    harness.create(&form, "task").await
}

async fn create_from_local_main(clones: &Clones, cx: &mut TestAppContext) -> PathBuf {
    let mut harness = Harness::open(&[&clones.app], cx).await;
    let form = harness.dialog(NewWorktreePrefill::default()).await;
    harness.choose(&form, "main");
    harness.create(&form, "task").await
}

#[gpui::test]
async fn a_worktree_from_a_clone_behind_its_remote_starts_at_the_remote_tip(
    cx: &mut TestAppContext,
) {
    let clones = Clones::new();
    let first = tip(&clones.app, "HEAD");
    let remote_tip = clones.advance();
    git(&clones.app, &["config", "branch.autoSetupMerge", "always"]);

    let path = create_from_default(&clones, cx).await;

    assert_eq!(path, clones.worktree_path("task"));
    assert_eq!(checkout(&path), on_branch(&remote_tip, "task", None));
    assert_eq!(tip(&clones.app, "refs/heads/main"), first);
}

#[gpui::test]
async fn a_local_main_behind_its_upstream_starts_at_the_remote_tip_without_moving(
    cx: &mut TestAppContext,
) {
    let clones = Clones::new();
    let first = tip(&clones.app, "HEAD");
    let remote_tip = clones.advance();

    let path = create_from_local_main(&clones, cx).await;

    assert_eq!(checkout(&path), on_branch(&remote_tip, "task", None));
    assert_eq!(tip(&clones.app, "refs/heads/main"), first);
}

#[gpui::test]
async fn a_local_main_equal_to_its_upstream_is_the_start(cx: &mut TestAppContext) {
    let clones = Clones::new();
    let remote_tip = clones.advance();
    git(&clones.app, &["pull", "-q"]);

    let path = create_from_local_main(&clones, cx).await;

    assert_eq!(checkout(&path), on_branch(&remote_tip, "task", None));
}

#[gpui::test]
async fn a_local_main_ahead_of_its_upstream_keeps_its_own_commits(cx: &mut TestAppContext) {
    let clones = Clones::new();
    let local = commit(&clones.app, "local work");

    let path = create_from_local_main(&clones, cx).await;

    assert_eq!(checkout(&path), on_branch(&local, "task", None));
}

#[gpui::test]
async fn a_local_main_diverged_from_its_upstream_is_used_as_it_is(cx: &mut TestAppContext) {
    let clones = Clones::new();
    let local = commit(&clones.app, "local work");
    clones.advance();

    let path = create_from_local_main(&clones, cx).await;

    assert_eq!(checkout(&path), on_branch(&local, "task", None));
}

#[gpui::test]
async fn a_local_main_without_an_upstream_is_used_as_it_is(cx: &mut TestAppContext) {
    let clones = Clones::new();
    let first = tip(&clones.app, "HEAD");
    clones.advance();
    git(&clones.app, &["branch", "-q", "--unset-upstream", "main"]);

    let path = create_from_local_main(&clones, cx).await;

    assert_eq!(checkout(&path), on_branch(&first, "task", None));
}

#[gpui::test]
async fn a_master_repository_starts_at_the_remote_master(cx: &mut TestAppContext) {
    let clones = Clones::with_default_branch("master");
    let remote_tip = clones.advance();

    let path = create_from_default(&clones, cx).await;

    assert_eq!(checkout(&path), on_branch(&remote_tip, "task", None));
}

#[gpui::test]
async fn a_clone_without_origin_head_still_starts_at_the_remote_main(cx: &mut TestAppContext) {
    let clones = Clones::new();
    git(&clones.app, &["remote", "set-head", "origin", "--delete"]);
    let remote_tip = clones.advance();

    let path = create_from_default(&clones, cx).await;

    assert_eq!(checkout(&path), on_branch(&remote_tip, "task", None));
}

#[gpui::test]
async fn a_dangling_origin_head_falls_back_to_the_remote_main(cx: &mut TestAppContext) {
    let clones = Clones::new();
    git(
        &clones.app,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/gone",
        ],
    );
    let remote_tip = clones.advance();

    let path = create_from_default(&clones, cx).await;

    assert_eq!(checkout(&path), on_branch(&remote_tip, "task", None));
}

#[gpui::test]
async fn an_upstream_remote_wins_over_origin(cx: &mut TestAppContext) {
    let clones = Clones::new();
    git(
        &clones.root,
        &["clone", "-q", "--bare", "origin.git", "upstream.git"],
    );
    git(
        &clones.app,
        &["remote", "add", "upstream", "../upstream.git"],
    );
    git(&clones.app, &["fetch", "-q", "upstream"]);
    git(&clones.app, &["remote", "set-head", "upstream", "main"]);
    let upstream_tip = commit(&clones.seed, "only upstream");
    git(&clones.seed, &["push", "-q", "../upstream.git", "main"]);

    let path = create_from_default(&clones, cx).await;

    assert_eq!(checkout(&path), on_branch(&upstream_tip, "task", None));
}

#[gpui::test]
async fn a_remote_feature_branch_as_base_is_fetched_first(cx: &mut TestAppContext) {
    let clones = Clones::new();
    clones.publish_branch("feature");
    let feature_tip = clones.push("feature");
    let mut harness = Harness::open(&[&clones.app], cx).await;

    let form = harness.dialog(prefill_ref("origin/feature")).await;
    let path = harness.create(&form, "task").await;

    assert_eq!(checkout(&path), on_branch(&feature_tip, "task", None));
}

#[gpui::test]
async fn a_tag_as_base_starts_at_the_tagged_commit(cx: &mut TestAppContext) {
    let clones = Clones::new();
    let first = tip(&clones.app, "HEAD");
    git(&clones.app, &["tag", "v1"]);
    clones.advance();
    git(&clones.app, &["pull", "-q"]);
    let mut harness = Harness::open(&[&clones.app], cx).await;

    let form = harness.dialog(prefill_ref("refs/tags/v1")).await;
    let path = harness.create(&form, "task").await;

    assert_eq!(checkout(&path), on_branch(&first, "task", None));
}

#[gpui::test]
async fn a_project_on_a_feature_branch_still_starts_at_the_remote_default(cx: &mut TestAppContext) {
    let clones = Clones::new();
    git(&clones.app, &["switch", "-q", "-c", "feature"]);
    commit(&clones.app, "feature work");
    let remote_tip = clones.advance();

    let path = create_from_default(&clones, cx).await;

    assert_eq!(checkout(&path), on_branch(&remote_tip, "task", None));
}

#[gpui::test]
async fn a_project_on_a_detached_head_still_starts_at_the_remote_default(cx: &mut TestAppContext) {
    let clones = Clones::new();
    git(&clones.app, &["switch", "-q", "--detach"]);
    commit(&clones.app, "detached work");
    let remote_tip = clones.advance();

    let path = create_from_default(&clones, cx).await;

    assert_eq!(checkout(&path), on_branch(&remote_tip, "task", None));
}

#[gpui::test]
async fn the_picker_current_entry_on_a_detached_head_starts_at_that_commit(
    cx: &mut TestAppContext,
) {
    let clones = Clones::new();
    git(&clones.app, &["switch", "-q", "--detach"]);
    let detached_commit = commit(&clones.app, "detached work");
    clones.advance();
    let mut harness = Harness::open(&[&clones.app], cx).await;
    let picker = harness.picker().await;

    harness.select(&picker, |entry| {
        matches!(entry, WorktreeEntry::CreateFromCurrentBranch)
    });
    harness.cx.dispatch_action(menu::Confirm);
    let form = harness.loaded_dialog().await;
    let path = harness.create(&form, "task").await;

    assert_eq!(checkout(&path), on_branch(&detached_commit, "task", None));
}

#[gpui::test]
async fn the_picker_default_entry_fills_in_the_dialog_that_starts_at_the_remote_tip(
    cx: &mut TestAppContext,
) {
    let clones = Clones::new();
    let remote_tip = clones.advance();
    let mut harness = Harness::open(&[&clones.app], cx).await;
    let picker = harness.picker().await;

    harness.select(&picker, |entry| {
        matches!(entry, WorktreeEntry::CreateFromDefaultBranch { .. })
    });
    harness.cx.dispatch_action(menu::Confirm);
    let form = harness.loaded_dialog().await;
    let path = harness.create(&form, "task").await;

    assert_eq!(checkout(&path), on_branch(&remote_tip, "task", None));
}

#[gpui::test]
async fn a_project_opened_on_a_linked_worktree_creates_beside_the_main_one(
    cx: &mut TestAppContext,
) {
    let clones = Clones::new();
    git(
        &clones.app,
        &["worktree", "add", "-q", "../linked", "-b", "linked"],
    );
    let remote_tip = clones.advance();
    let mut harness = Harness::open(&[&clones.root.join("linked")], cx).await;

    let form = harness.dialog(NewWorktreePrefill::default()).await;
    let path = harness.create(&form, "task").await;

    assert_eq!(path, clones.worktree_path("task"));
    assert_eq!(checkout(&path), on_branch(&remote_tip, "task", None));
}

#[gpui::test]
async fn an_earlier_creation_from_a_feature_branch_does_not_change_the_default(
    cx: &mut TestAppContext,
) {
    let clones = Clones::new();
    let feature_tip = clones.publish_branch("feature");
    let remote_tip = clones.advance();
    let mut harness = Harness::open(&[&clones.app], cx).await;

    let form = harness.dialog(prefill_ref("origin/feature")).await;
    harness.name(&form, "from-feature");
    let first_path = harness.valid_path(&form).await;
    harness.submit(&form, true).await;
    harness
        .wait_for("the first dialog to close", |harness| {
            harness.dialog_form().is_none()
        })
        .await;
    let form = harness.dialog(NewWorktreePrefill::default()).await;
    let second_path = harness.create(&form, "task").await;

    assert_eq!(
        checkout(&first_path),
        on_branch(&feature_tip, "from-feature", None)
    );
    assert_eq!(checkout(&second_path), on_branch(&remote_tip, "task", None));
}

#[gpui::test]
async fn the_chosen_repository_of_two_gets_the_worktree(cx: &mut TestAppContext) {
    let clones = Clones::new();
    git(&clones.root, &["clone", "-q", "origin.git", "lib"]);
    let lib = clones.root.join("lib");
    configure_repository(&lib);
    let remote_tip = clones.advance();
    let mut harness = Harness::open(&[&clones.app, &lib], cx).await;
    harness.repository(&lib).await;

    let form = harness.dialog(prefill_repository(&lib)).await;
    let path = harness.create(&form, "task").await;

    assert_eq!(linked_worktrees(&lib), std::slice::from_ref(&path));
    assert_eq!(linked_worktrees(&clones.app), Vec::<PathBuf>::new());
    assert_eq!(checkout(&path), on_branch(&remote_tip, "task", None));
}

#[gpui::test]
async fn a_nested_repository_gets_the_worktree_from_its_own_remote(cx: &mut TestAppContext) {
    let clones = Clones::new();
    git(&clones.app, &["clone", "-q", "../origin.git", "vendor/lib"]);
    let nested = clones.app.join("vendor/lib");
    configure_repository(&nested);
    let remote_tip = clones.advance();
    let mut harness = Harness::open(&[&clones.app], cx).await;
    harness.repository(&nested).await;

    let form = harness.dialog(prefill_repository(&nested)).await;
    let path = harness.create(&form, "task").await;

    assert_eq!(linked_worktrees(&nested), std::slice::from_ref(&path));
    assert_eq!(linked_worktrees(&clones.app), Vec::<PathBuf>::new());
    assert_eq!(checkout(&path), on_branch(&remote_tip, "task", None));
}

#[gpui::test]
async fn an_existing_local_branch_is_checked_out_where_it_is(cx: &mut TestAppContext) {
    let clones = Clones::new();
    let published = clones.publish_branch("feature");
    git(
        &clones.app,
        &["branch", "-q", "--track", "feature", "origin/feature"],
    );
    clones.push("feature");
    let mut harness = Harness::open(&[&clones.app], cx).await;

    let form = harness.dialog(existing_branch_mode()).await;
    harness.choose(&form, "feature");
    let path = harness.valid_path(&form).await;
    harness.submit(&form, false).await;

    assert_eq!(
        checkout(&path),
        on_branch(&published, "feature", Some("refs/remotes/origin/feature"))
    );
    assert_eq!(tip(&clones.app, "refs/heads/feature"), published);
}

#[gpui::test]
async fn a_remote_branch_is_checked_out_as_a_tracking_branch_at_its_new_tip(
    cx: &mut TestAppContext,
) {
    let clones = Clones::new();
    clones.publish_branch("feature");
    let feature_tip = clones.push("feature");
    git(&clones.app, &["config", "branch.autoSetupMerge", "false"]);
    let mut harness = Harness::open(&[&clones.app], cx).await;

    let form = harness.dialog(existing_branch_mode()).await;
    harness.choose(&form, "origin/feature");
    let path = harness.valid_path(&form).await;
    harness.submit(&form, false).await;

    assert_eq!(
        checkout(&path),
        on_branch(&feature_tip, "feature", Some("refs/remotes/origin/feature"))
    );
}

#[gpui::test]
async fn new_worktree_from_a_remote_ref_in_one_repository_tracks_it(cx: &mut TestAppContext) {
    let clones = Clones::new();
    clones.publish_branch("feature");
    let feature_tip = clones.push("feature");
    git(&clones.app, &["config", "branch.autoSetupMerge", "false"]);
    let mut harness = Harness::open(&[&clones.app], cx).await;
    let repository = harness.repository(&clones.app).await;

    harness
        .workspace
        .update_in(&mut harness.cx, |workspace, window, cx| {
            handle_create_worktree_in_repository(
                workspace,
                repository,
                &CreateWorktree {
                    worktree_name: Some("review".to_string()),
                    branch_target: NewWorktreeBranchTarget::RemoteBranch {
                        remote_name: "origin".to_string(),
                        branch_name: "feature".to_string(),
                    },
                },
                window,
                None,
                cx,
            )
        });
    harness.creation_finished().await;

    let worktrees = linked_worktrees(&clones.app);
    assert_eq!(worktrees.len(), 1);
    assert_eq!(
        checkout(&worktrees[0]),
        on_branch(&feature_tip, "feature", Some("refs/remotes/origin/feature"))
    );
}

#[gpui::test]
async fn create_now_on_the_default_entry_detaches_at_the_remote_tip(cx: &mut TestAppContext) {
    let clones = Clones::new();
    let remote_tip = clones.advance();
    let mut harness = Harness::open(&[&clones.app], cx).await;
    let picker = harness.picker().await;

    harness.select(&picker, |entry| {
        matches!(entry, WorktreeEntry::CreateFromDefaultBranch { .. })
    });
    harness.create_now().await;

    let worktrees = linked_worktrees(&clones.app);
    assert_eq!(worktrees.len(), 1);
    assert_eq!(checkout(&worktrees[0]), detached(&remote_tip));
}

#[gpui::test]
async fn create_now_on_a_typed_name_detaches_at_the_remote_tip_under_that_name(
    cx: &mut TestAppContext,
) {
    let clones = Clones::new();
    let remote_tip = clones.advance();
    let mut harness = Harness::open(&[&clones.app], cx).await;
    let picker = harness.picker().await;

    harness.type_name(&picker, "my task").await;
    harness.create_now().await;

    let path = clones.worktree_path("my-task").join("app");
    assert_eq!(linked_worktrees(&clones.app), std::slice::from_ref(&path));
    assert_eq!(checkout(&path), detached(&remote_tip));
}

#[gpui::test]
async fn create_now_on_the_current_entry_detaches_at_the_current_commit(cx: &mut TestAppContext) {
    let clones = Clones::new();
    git(&clones.app, &["switch", "-q", "-c", "feature"]);
    let feature_commit = commit(&clones.app, "feature work");
    clones.advance();
    let mut harness = Harness::open(&[&clones.app], cx).await;
    let picker = harness.picker().await;

    harness.select(&picker, |entry| {
        matches!(entry, WorktreeEntry::CreateFromCurrentBranch)
    });
    harness.create_now().await;

    let worktrees = linked_worktrees(&clones.app);
    assert_eq!(worktrees.len(), 1);
    assert_eq!(checkout(&worktrees[0]), detached(&feature_commit));
}

#[gpui::test]
async fn create_now_from_a_local_default_behind_its_upstream_detaches_at_the_remote_tip(
    cx: &mut TestAppContext,
) {
    let clones = Clones::new();
    git(&clones.app, &["remote", "rename", "origin", "fork"]);
    let remote_tip = clones.advance();
    let mut harness = Harness::open(&[&clones.app], cx).await;
    let picker = harness.picker().await;

    harness.select(&picker, |entry| {
        matches!(entry, WorktreeEntry::CreateFromDefaultBranch { .. })
    });
    harness.create_now().await;

    let worktrees = linked_worktrees(&clones.app);
    assert_eq!(worktrees.len(), 1);
    assert_eq!(checkout(&worktrees[0]), detached(&remote_tip));
}

#[gpui::test]
async fn create_now_from_a_local_default_ignores_a_tag_of_the_same_name(cx: &mut TestAppContext) {
    let clones = Clones::new();
    git(&clones.app, &["tag", "main"]);
    let branch_tip = commit(&clones.app, "after the tag");
    git(&clones.app, &["remote", "remove", "origin"]);
    let mut harness = Harness::open(&[&clones.app], cx).await;
    let picker = harness.picker().await;

    harness.select(&picker, |entry| {
        matches!(entry, WorktreeEntry::CreateFromDefaultBranch { .. })
    });
    harness.create_now().await;

    let worktrees = linked_worktrees(&clones.app);
    assert_eq!(worktrees.len(), 1);
    assert_eq!(checkout(&worktrees[0]), detached(&branch_tip));
}

#[gpui::test]
async fn a_local_main_tracking_a_remote_with_a_slash_in_its_name_starts_at_the_remote_tip(
    cx: &mut TestAppContext,
) {
    let clones = Clones::new();
    git(&clones.app, &["remote", "rename", "origin", "team/fork"]);
    let remote_tip = clones.advance();
    let mut harness = Harness::open(&[&clones.app], cx).await;
    let form = harness.dialog(NewWorktreePrefill::default()).await;
    harness.choose(&form, "main");

    let path = harness.create(&form, "task").await;

    assert_eq!(checkout(&path), on_branch(&remote_tip, "task", None));
}

#[gpui::test]
async fn an_unreachable_remote_creates_nothing_until_use_local_takes_the_fetched_tip(
    cx: &mut TestAppContext,
) {
    let clones = Clones::new();
    let fetched_tip = clones.advance();
    git(&clones.app, &["fetch", "-q", "origin"]);
    clones.advance();
    let gone = clones.root.join("gone.git");
    git(
        &clones.app,
        &["remote", "set-url", "origin", &gone.to_string_lossy()],
    );
    let mut harness = Harness::open(&[&clones.app], cx).await;
    let form = harness.dialog(NewWorktreePrefill::default()).await;
    harness.choose(&form, "main");
    harness.name(&form, "task");
    let path = harness.valid_path(&form).await;

    harness.submit(&form, false).await;

    assert_eq!(linked_worktrees(&clones.app), Vec::<PathBuf>::new());
    assert!(!has_branch(&clones.app, "task"));

    harness
        .workspace
        .update_in(&mut harness.cx, |workspace, window, cx| {
            workspace.hide_modal(window, cx);
        });
    harness.cx.run_until_parked();
    harness.cx.update(|window, _| window.refresh());
    harness.cx.run_until_parked();
    let use_local = harness
        .cx
        .debug_bounds("BALLOON_ACTION_0")
        .expect("the toast offers the local ref");
    harness
        .cx
        .simulate_click(use_local.center(), Modifiers::none());
    harness.creation_finished().await;

    assert_eq!(checkout(&path), on_branch(&fetched_tip, "task", None));
}

fn chosen_base_ref(harness: &Harness, form: &Entity<NewWorktreeForm>) -> String {
    match form
        .read_with(&harness.cx, |form, cx| form.request(cx))
        .expect("the form is valid")
        .branch
    {
        crate::worktree_dialog::WorktreeBranch::New { base_ref, .. } => base_ref,
        branch => panic!("expected a new branch, got {branch:?}"),
    }
}

#[gpui::test]
async fn a_default_branch_renamed_on_the_remote_creates_nothing_and_the_next_dialog_uses_the_new_one(
    cx: &mut TestAppContext,
) {
    let clones = Clones::with_default_branch("master");
    git(
        &clones.root.join("origin.git"),
        &["branch", "-m", "master", "main"],
    );
    git(&clones.seed, &["branch", "-m", "master", "main"]);
    let newest = clones.push("main");
    let mut harness = Harness::open(&[&clones.app], cx).await;
    let form = harness.dialog(NewWorktreePrefill::default()).await;
    harness.name(&form, "task");
    harness.valid_path(&form).await;
    assert_eq!(
        chosen_base_ref(&harness, &form),
        "refs/remotes/origin/master"
    );

    harness.submit(&form, false).await;

    assert_eq!(linked_worktrees(&clones.app), Vec::<PathBuf>::new());
    assert!(!has_branch(&clones.app, "task"));
    harness
        .workspace
        .update_in(&mut harness.cx, |workspace, window, cx| {
            workspace.hide_modal(window, cx);
        });
    harness.cx.run_until_parked();
    harness.cx.update(|window, _| window.refresh());
    harness.cx.run_until_parked();
    let show_logs = harness
        .cx
        .debug_bounds("BALLOON_ACTION_1")
        .expect("the toast offers the error log");
    harness
        .cx
        .simulate_click(show_logs.center(), Modifiers::none());
    harness.cx.run_until_parked();
    let log = harness.workspace.read_with(&harness.cx, |workspace, cx| {
        workspace
            .active_item_as::<editor::Editor>(cx)
            .map(|editor| editor.read(cx).text(cx))
    });
    let log = log.expect("the error log is open");
    assert!(
        log.contains("origin no longer has a branch named master"),
        "{log}"
    );

    let form = harness.dialog(NewWorktreePrefill::default()).await;
    harness.name(&form, "task");
    let path = harness.valid_path(&form).await;
    assert_eq!(chosen_base_ref(&harness, &form), "refs/remotes/origin/main");
    harness.submit(&form, false).await;

    assert_eq!(checkout(&path), on_branch(&newest, "task", None));
}

fn install_failing_hook(repository: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt as _;

    let hook = repository.join(".git/hooks/post-checkout");
    std::fs::write(&hook, "#!/bin/sh\nexit 1\n").expect("the hook is written");
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755))
        .expect("the hook is executable");
    hook
}

#[gpui::test]
async fn a_failing_hook_leaves_nothing_behind_and_the_same_name_works_after_it(
    cx: &mut TestAppContext,
) {
    let clones = Clones::new();
    let remote_tip = clones.advance();
    let hook = install_failing_hook(&clones.app);
    let mut harness = Harness::open_with_trust(&[&clones.app], true, cx).await;
    let repository = harness.repository(&clones.app).await;
    harness
        .wait_for("the trust", |harness| {
            repository.read_with(&harness.cx, |repository, _| repository.is_trusted())
        })
        .await;
    let form = harness.dialog(NewWorktreePrefill::default()).await;

    let path = harness.create(&form, "task").await;

    assert_eq!(linked_worktrees(&clones.app), Vec::<PathBuf>::new());
    assert!(!has_branch(&clones.app, "task"));
    assert!(!path.exists());

    std::fs::remove_file(hook).expect("the hook is removed");
    let form = harness.loaded_dialog().await;
    harness.valid_path(&form).await;
    harness.submit(&form, false).await;

    assert_eq!(checkout(&path), on_branch(&remote_tip, "task", None));
}

#[gpui::test]
async fn a_failing_hook_under_a_symlinked_location_is_rolled_back(cx: &mut TestAppContext) {
    let clones = Clones::new();
    std::fs::create_dir(clones.root.join("real")).expect("the folder is made");
    std::os::unix::fs::symlink(clones.root.join("real"), clones.root.join("link"))
        .expect("the symlink is made");
    install_failing_hook(&clones.app);
    let mut harness = Harness::open_with_trust(&[&clones.app], true, cx).await;
    let repository = harness.repository(&clones.app).await;
    harness
        .wait_for("the trust", |harness| {
            repository.read_with(&harness.cx, |repository, _| repository.is_trusted())
        })
        .await;
    let form = harness.dialog(NewWorktreePrefill::default()).await;
    let location = clones.root.join("link");
    form.update_in(&mut harness.cx, |form, window, cx| {
        form.set_location(&location, window, cx)
    });

    harness.create(&form, "task").await;

    assert_eq!(linked_worktrees(&clones.app), Vec::<PathBuf>::new());
    assert!(!has_branch(&clones.app, "task"));
    assert!(!clones.root.join("real/task").exists());
}

#[gpui::test]
async fn a_branch_created_meanwhile_is_neither_reused_nor_deleted(cx: &mut TestAppContext) {
    let clones = Clones::new();
    let first = tip(&clones.app, "HEAD");
    clones.advance();
    let mut harness = Harness::open(&[&clones.app], cx).await;
    let form = harness.dialog(NewWorktreePrefill::default()).await;
    harness.name(&form, "task");
    harness.valid_path(&form).await;
    git(&clones.app, &["branch", "-q", "task", &first]);

    harness.submit(&form, false).await;

    assert_eq!(linked_worktrees(&clones.app), Vec::<PathBuf>::new());
    assert_eq!(tip(&clones.app, "refs/heads/task"), first);
}

#[gpui::test]
async fn a_folder_filled_meanwhile_keeps_its_files(cx: &mut TestAppContext) {
    let clones = Clones::new();
    let mut harness = Harness::open(&[&clones.app], cx).await;
    let form = harness.dialog(NewWorktreePrefill::default()).await;
    harness.name(&form, "task");
    let path = harness.valid_path(&form).await;
    std::fs::create_dir_all(&path).expect("the folder is made");
    std::fs::write(path.join("notes.txt"), "mine").expect("the file is written");

    harness.submit(&form, false).await;

    assert_eq!(linked_worktrees(&clones.app), Vec::<PathBuf>::new());
    assert!(!has_branch(&clones.app, "task"));
    assert_eq!(
        std::fs::read_to_string(path.join("notes.txt")).expect("the file is still there"),
        "mine"
    );
}

#[gpui::test]
async fn creating_opens_the_worktree_in_this_window(cx: &mut TestAppContext) {
    let clones = Clones::new();
    let mut harness = Harness::open(&[&clones.app], cx).await;
    let form = harness.dialog(NewWorktreePrefill::default()).await;

    let path = harness.create(&form, "task").await;

    assert_eq!(harness.roots(), [path]);
    assert_eq!(harness.cx.update(|_, cx| cx.windows().len()), 1);
}

#[gpui::test]
async fn creating_in_a_new_window_leaves_this_window_alone(cx: &mut TestAppContext) {
    let clones = Clones::new();
    let remote_tip = clones.advance();
    let mut harness = Harness::open(&[&clones.app], cx).await;
    let form = harness.dialog(NewWorktreePrefill::default()).await;
    harness.name(&form, "task");
    let path = harness.valid_path(&form).await;

    harness.submit(&form, true).await;
    harness
        .wait_for("the new window", |harness| {
            harness.cx.update(|_, cx| cx.windows().len()) == 2
        })
        .await;

    assert_eq!(harness.roots(), std::slice::from_ref(&clones.app));
    assert_eq!(checkout(&path), on_branch(&remote_tip, "task", None));
}

fn add_worktree(clones: &Clones) -> PathBuf {
    git(
        &clones.app,
        &["worktree", "add", "-q", "../other", "-b", "other"],
    );
    clones.root.join("other")
}

#[gpui::test]
async fn switching_opens_the_chosen_worktree_and_leaves_its_checkout(cx: &mut TestAppContext) {
    let clones = Clones::new();
    let other = add_worktree(&clones);
    let before = checkout(&other);
    let mut harness = Harness::open(&[&clones.app], cx).await;
    let picker = harness.picker().await;

    harness.select_worktree(&picker, &other);
    harness.cx.dispatch_action(menu::Confirm);
    harness.creation_finished().await;

    assert_eq!(harness.roots(), std::slice::from_ref(&other));
    assert_eq!(checkout(&other), before);
}

#[gpui::test]
async fn deleting_a_clean_worktree_keeps_its_branch(cx: &mut TestAppContext) {
    let clones = Clones::new();
    let other = add_worktree(&clones);
    let mut harness = Harness::open(&[&clones.app], cx).await;
    let picker = harness.picker().await;

    harness.select_worktree(&picker, &other);
    harness.cx.dispatch_action(DeleteWorktree);
    harness.deletion_finished(&picker).await;

    assert!(!other.exists());
    assert_eq!(linked_worktrees(&clones.app), Vec::<PathBuf>::new());
    assert!(has_branch(&clones.app, "other"));
}

#[gpui::test]
async fn deleting_a_dirty_worktree_keeps_it_when_the_force_prompt_is_cancelled(
    cx: &mut TestAppContext,
) {
    let clones = Clones::new();
    let other = add_worktree(&clones);
    std::fs::write(other.join("notes.txt"), "unsaved").expect("the file is written");
    let mut harness = Harness::open(&[&clones.app], cx).await;
    let picker = harness.picker().await;

    harness.select_worktree(&picker, &other);
    harness.cx.dispatch_action(DeleteWorktree);
    harness
        .wait_for("the force delete question", |harness| {
            harness.cx.has_pending_prompt()
        })
        .await;
    harness.cx.simulate_prompt_answer("Cancel");
    harness.cx.run_until_parked();

    assert_eq!(linked_worktrees(&clones.app), std::slice::from_ref(&other));
    assert_eq!(
        std::fs::read_to_string(other.join("notes.txt")).expect("the file is still there"),
        "unsaved"
    );
}

#[gpui::test]
async fn confirming_the_force_prompt_removes_a_dirty_worktree(cx: &mut TestAppContext) {
    let clones = Clones::new();
    let other = add_worktree(&clones);
    std::fs::write(other.join("notes.txt"), "unsaved").expect("the file is written");
    let mut harness = Harness::open(&[&clones.app], cx).await;
    let picker = harness.picker().await;

    harness.select_worktree(&picker, &other);
    harness.cx.dispatch_action(DeleteWorktree);
    harness
        .wait_for("the force delete question", |harness| {
            harness.cx.has_pending_prompt()
        })
        .await;
    harness.cx.simulate_prompt_answer("Force Delete");
    let app = clones.app.clone();
    harness
        .wait_for("the removal", |_| linked_worktrees(&app).is_empty())
        .await;

    assert!(!other.exists());
}

#[gpui::test]
async fn force_delete_removes_a_dirty_worktree_without_asking(cx: &mut TestAppContext) {
    let clones = Clones::new();
    let other = add_worktree(&clones);
    std::fs::write(other.join("notes.txt"), "unsaved").expect("the file is written");
    let mut harness = Harness::open(&[&clones.app], cx).await;
    let picker = harness.picker().await;

    harness.select_worktree(&picker, &other);
    harness.cx.dispatch_action(ForceDeleteWorktree);
    harness.deletion_finished(&picker).await;

    assert!(!harness.cx.has_pending_prompt());
    assert!(!other.exists());
    assert_eq!(linked_worktrees(&clones.app), Vec::<PathBuf>::new());
}

#[gpui::test]
async fn force_delete_does_not_destroy_a_locked_worktree(cx: &mut TestAppContext) {
    let clones = Clones::new();
    let other = add_worktree(&clones);
    std::fs::write(other.join("notes.txt"), "unsaved").expect("the file is written");
    git(&clones.app, &["worktree", "lock", "../other"]);
    let mut harness = Harness::open(&[&clones.app], cx).await;
    let picker = harness.picker().await;

    harness.select_worktree(&picker, &other);
    harness.cx.dispatch_action(ForceDeleteWorktree);
    harness.deletion_finished(&picker).await;

    assert_eq!(linked_worktrees(&clones.app), std::slice::from_ref(&other));
    assert_eq!(
        std::fs::read_to_string(other.join("notes.txt")).expect("the file is still there"),
        "unsaved"
    );
}
