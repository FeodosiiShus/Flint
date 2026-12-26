use super::*;
use crate::acp::tests::{FakeAgentHandle, FakeLauncher, method};
use git_ui_core::worktree_dialog::{BranchMode, WorktreeBranch};
use git_ui_core::worktree_service::RemoteBranchName;
use gpui::{TestAppContext, VisualTestContext};
use serde_json::{Value, json};

struct Fixture {
    _directory: tempfile::TempDir,
    root: PathBuf,
    seed: PathBuf,
    app: PathBuf,
    default_branch: &'static str,
    first: String,
}

#[allow(clippy::disallowed_methods)]
fn git(directory: &Path, arguments: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .args(arguments)
        .current_dir(directory)
        .env("GIT_CONFIG_GLOBAL", "")
        .env("GIT_CONFIG_SYSTEM", "")
        .env("GIT_AUTHOR_NAME", "test")
        .env("GIT_AUTHOR_EMAIL", "test@zed.dev")
        .env("GIT_AUTHOR_DATE", "2024-01-01T00:00:00Z")
        .env("GIT_COMMITTER_NAME", "test")
        .env("GIT_COMMITTER_EMAIL", "test@zed.dev")
        .env("GIT_COMMITTER_DATE", "2024-01-01T00:00:00Z")
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {arguments:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn text(path: &Path) -> &str {
    path.to_str().expect("temporary paths are unicode")
}

fn configure(repository: &Path, default_branch: &str, hooks: &Path) {
    git(
        repository,
        &["config", "init.defaultBranch", default_branch],
    );
    git(repository, &["config", "core.hooksPath", text(hooks)]);
    git(repository, &["config", "fetch.prune", "false"]);
}

fn rev(repository: &Path, revision: &str) -> String {
    git(repository, &["rev-parse", revision])
}

fn commit(repository: &Path, message: &str) -> String {
    git(repository, &["commit", "--allow-empty", "-m", message]);
    rev(repository, "HEAD")
}

fn upstream_of(repository: &Path, branch: &str) -> String {
    git(
        repository,
        &[
            "for-each-ref",
            "--format=%(upstream)",
            &format!("refs/heads/{branch}"),
        ],
    )
}

fn local_branch_exists(repository: &Path, branch: &str) -> bool {
    !git(repository, &["branch", "--list", branch]).is_empty()
}

fn write_executable(path: &Path, script: &str) {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::create_dir_all(path.parent().expect("the script has a folder"))
        .expect("the folder is made");
    std::fs::write(path, script).expect("the script is written");
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
        .expect("the script is executable");
}

impl Fixture {
    fn new() -> Self {
        Self::with_default_branch("main")
    }

    fn with_default_branch(default_branch: &'static str) -> Self {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let root = directory
            .path()
            .canonicalize()
            .expect("the directory exists");
        let seed = root.join("seed");
        let app = root.join("app");
        git(
            &root,
            &["init", "--bare", "-b", default_branch, "origin.git"],
        );
        git(&root, &["init", "-b", default_branch, "seed"]);
        git(&seed, &["remote", "add", "origin", "../origin.git"]);
        std::fs::create_dir_all(seed.join("packages/web")).expect("the package folder is made");
        std::fs::write(seed.join("packages/web/index.ts"), "export {}\n")
            .expect("the file is written");
        git(&seed, &["add", "."]);
        git(&seed, &["commit", "-m", "first"]);
        git(&seed, &["push", "origin", default_branch]);
        git(&root, &["clone", "origin.git", "app"]);
        configure(&app, default_branch, &app.join(".git/hooks"));
        let first = rev(&app, "HEAD");
        Self {
            _directory: directory,
            root,
            seed,
            app,
            default_branch,
            first,
        }
    }

    fn publish(&self, branch: &str) -> String {
        if local_branch_exists(&self.seed, branch) {
            git(&self.seed, &["checkout", branch]);
        } else {
            git(&self.seed, &["checkout", "-b", branch]);
        }
        let published = commit(&self.seed, &format!("published on {branch}"));
        git(&self.seed, &["push", "origin", branch]);
        git(&self.seed, &["checkout", self.default_branch]);
        published
    }

    fn advance(&self) -> String {
        self.publish(self.default_branch)
    }

    fn fetch(&self) {
        git(&self.app, &["fetch", "origin"]);
    }

    fn local_commit_on(&self, branch: &str) -> String {
        git(&self.app, &["checkout", branch]);
        let committed = commit(&self.app, &format!("unpushed on {branch}"));
        git(&self.app, &["checkout", self.default_branch]);
        committed
    }

    fn break_remote(&self) {
        git(
            &self.app,
            &["remote", "set-url", "origin", "../missing.git"],
        );
    }

    fn remote_through_script(&self, script: &str) {
        let helper = self.root.join("remote-helper.sh");
        write_executable(&helper, script);
        git(&self.app, &["config", "protocol.ext.allow", "always"]);
        git(
            &self.app,
            &[
                "remote",
                "set-url",
                "origin",
                &format!("ext::sh {}", helper.display()),
            ],
        );
    }

    fn remote_behind_a_gate(&self, then: &str) {
        let root = self.root.display();
        self.remote_through_script(&format!(
            "attempt=0\nwhile [ ! -e '{root}/gate' ] && [ $attempt -lt 200 ]; do\n  sleep 0.05\n  attempt=$((attempt+1))\ndone\necho run >> '{root}/attempts'\n{then}\n"
        ));
    }

    fn open_gate(&self) {
        std::fs::write(self.root.join("gate"), "").expect("the gate is opened");
    }

    fn post_checkout_hook(&self, script: &str) {
        write_executable(&self.app.join(".git/hooks/post-checkout"), script);
    }

    fn linked_worktree(&self, name: &str) -> PathBuf {
        let path = self.root.join(name);
        git(&self.app, &["worktree", "add", "-b", name, text(&path)]);
        path
    }

    fn submodule(&self) -> (PathBuf, PathBuf) {
        let superproject = self.root.join("super");
        git(&self.root, &["init", "-b", "main", "super"]);
        commit(&superproject, "superproject");
        git(
            &superproject,
            &[
                "-c",
                "protocol.file.allow=always",
                "submodule",
                "add",
                "../origin.git",
                "sub",
            ],
        );
        let submodule = superproject.join("sub");
        configure(&submodule, "main", &self.root.join("no-hooks"));
        (superproject, submodule)
    }

    fn bare_repository(&self) -> PathBuf {
        git(&self.root, &["clone", "--bare", "origin.git", "bare.git"]);
        let bare = self.root.join("bare.git");
        configure(&bare, "main", &bare.join("hooks"));
        bare
    }

    fn agent_path(&self) -> PathBuf {
        self.root.join("trees/agent")
    }
}

fn based_on(base_ref: &str, base_remote: Option<&str>) -> WorktreeBranch {
    WorktreeBranch::New {
        name: "agent".to_string(),
        base_ref: base_ref.to_string(),
        base_remote: base_remote.and_then(RemoteBranchName::parse),
    }
}

fn existing_branch(name: &str) -> WorktreeBranch {
    WorktreeBranch::Existing {
        name: name.to_string(),
    }
}

fn new_worktree(repository: &Path, path: PathBuf, branch: WorktreeBranch) -> CheckoutChoice {
    CheckoutChoice::NewWorktree(NewWorktreeRequest {
        repository: repository.to_path_buf(),
        path,
        branch,
    })
}

async fn resolve(
    folder: &Path,
    checkout: CheckoutChoice,
    cx: &mut TestAppContext,
) -> anyhow::Result<ResolvedCheckout> {
    cx.executor().allow_parking();
    let fs = fs::RealFs::new(None, cx.executor());
    let fs_handle: Arc<dyn fs::Fs> = fs;
    let git_binary = which::which("git").expect("git is installed");
    resolve_checkout(
        &fs_handle,
        folder,
        checkout,
        Some(&git_binary),
        BaseFetch::FromRemote,
        &mut cx.to_async(),
    )
    .await
}

fn kiro_command() -> AgentCommand {
    AgentCommand {
        program: PathBuf::from("/bin/kiro-cli"),
        arguments: vec!["acp".to_string()],
        environment: Vec::new(),
    }
}

fn agent_that_accepts_sessions() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(
        |message: &Value, agent: &FakeAgentHandle| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
                _ => {}
            }
        },
    ))
}

#[derive(Debug)]
struct SessionSummary {
    branch: Option<String>,
    directory: PathBuf,
    is_linked_worktree: bool,
    subtitle: String,
}

struct AgentsTest {
    view: Entity<AgentsWindow>,
    cx: VisualTestContext,
    launcher: Arc<FakeLauncher>,
}

impl AgentsTest {
    async fn open(folder: &Path, cx: &mut TestAppContext) -> Self {
        cx.executor().allow_parking();
        let app_state = cx.update(|cx| {
            let app_state = AppState::test(cx);
            cx.set_global(db::AppDatabase::test_new());
            editor::init(cx);
            app_state
        });
        let app_state = Arc::new(AppState {
            fs: fs::RealFs::new(None, cx.executor()),
            languages: app_state.languages.clone(),
            client: app_state.client.clone(),
            user_store: app_state.user_store.clone(),
            workspace_store: app_state.workspace_store.clone(),
            build_window_options: app_state.build_window_options,
            node_runtime: app_state.node_runtime.clone(),
            session: app_state.session.clone(),
        });
        let launcher = agent_that_accepts_sessions();
        let services = AgentsServices {
            commands: crate::usage::tests::FakeCommands::new([]),
            launcher: launcher.clone(),
            usage_environment: crate::usage::UsageEnvironment {
                home: PathBuf::from("/home/nobody"),
                claude_config_dir: None,
                codex_home: None,
                data_home: None,
                use_keychain: false,
            },
            search_path: Some(std::ffi::OsString::new()),
            git_binary: Some(which::which("git").expect("git is installed")),
        };
        let folders = vec![folder.to_path_buf()];
        let handle =
            cx.add_window(|window, cx| AgentsWindow::new(app_state, services, folders, window, cx));
        let view = handle
            .update(cx, |_, _, cx| cx.entity())
            .expect("the window is open");
        let cx = VisualTestContext::from_window(handle.into(), cx);
        let mut test = Self { view, cx, launcher };
        test.cx.run_until_parked();
        test.view.update_in(&mut test.cx, |this, _, _| {
            this.installed = vec![(Harness::KiroCli, Some(kiro_command()))];
            this.selected_harness = Harness::KiroCli;
        });
        test.wait("the folder is read", |this, _| {
            this.checkouts_folder.is_some()
        })
        .await;
        test
    }

    async fn wait(&mut self, expectation: &str, done: impl Fn(&AgentsWindow, &App) -> bool) {
        for _ in 0..1000 {
            self.cx.run_until_parked();
            if self.view.read_with(&self.cx, |this, cx| done(this, cx)) {
                return;
            }
            self.cx.executor().timer(Duration::from_millis(10)).await;
        }
        let error = self.view.read_with(&self.cx, |this, _| this.error.clone());
        panic!("timed out waiting until {expectation}; the composer shows {error:?}");
    }

    async fn show_form(&mut self) -> Entity<NewWorktreeForm> {
        self.view.update_in(&mut self.cx, |this, window, cx| {
            this.set_checkout_mode(CheckoutMode::NewWorktree, None, window, cx)
        });
        self.wait("the branches are loaded", |this, cx| {
            this.worktree_form
                .as_ref()
                .is_some_and(|form| form.read(cx).loaded_refs().is_some())
        })
        .await;
        self.form()
    }

    fn form(&mut self) -> Entity<NewWorktreeForm> {
        self.view.read_with(&self.cx, |this, _| {
            this.worktree_form.clone().expect("the form is shown")
        })
    }

    fn rename_folder(&mut self, name: &str) {
        self.form().update_in(&mut self.cx, |form, window, cx| {
            form.folder_name_editor()
                .clone()
                .update(cx, |editor, cx| editor.set_text(name, window, cx))
        });
    }

    async fn wait_until_ready(&mut self) {
        self.wait("the form is complete", |this, cx| {
            this.worktree_form
                .as_ref()
                .is_some_and(|form| form.read(cx).request(cx).is_ok())
        })
        .await;
    }

    async fn name_branch(&mut self, name: &str) {
        self.cx.simulate_input(name);
        self.wait_until_ready().await;
    }

    fn choose_branch(&mut self, form: &Entity<NewWorktreeForm>, name: &str) {
        let list = form.read_with(&self.cx, |form, _| form.branch_list().clone());
        list.update_in(&mut self.cx, |picker, window, cx| {
            let index = picker
                .delegate
                .visible_entries()
                .iter()
                .position(|entry| entry.name.as_ref() == name)
                .expect("the branch is listed");
            picker.set_selected_index(index, None, true, window, cx);
        });
        self.cx.run_until_parked();
    }

    async fn check_out(&mut self, form: &Entity<NewWorktreeForm>, name: &str) {
        form.update_in(&mut self.cx, |form, window, cx| {
            form.set_mode(BranchMode::Existing, window, cx)
        });
        self.cx.run_until_parked();
        self.choose_branch(form, name);
        self.wait_until_ready().await;
    }

    async fn start(&mut self) {
        self.cx.dispatch_action(StartSession);
        self.wait_until_started_or_refused().await;
    }

    async fn wait_until_started_or_refused(&mut self) {
        self.wait("the start finishes", |this, _| {
            !this.starting && (this.error.is_some() || this.active_session.is_some())
        })
        .await;
    }

    async fn use_local_base(&mut self) {
        let button = self
            .cx
            .debug_bounds("use-local-base")
            .expect("the local branch is offered");
        self.cx
            .simulate_click(button.center(), gpui::Modifiers::default());
        self.wait_until_started_or_refused().await;
    }

    fn offers_local_base(&mut self) -> bool {
        self.cx.debug_bounds("use-local-base").is_some()
    }

    fn error(&mut self) -> Option<String> {
        self.view.read_with(&self.cx, |this, _| {
            this.error.as_ref().map(ToString::to_string)
        })
    }

    fn session(&mut self) -> SessionSummary {
        self.view.read_with(&self.cx, |this, cx| {
            assert_eq!(this.error, None);
            let session = this.active_session().expect("a session is active");
            SessionSummary {
                branch: session.branch.as_ref().map(ToString::to_string),
                directory: session.directory.clone(),
                is_linked_worktree: session.view.read(cx).is_linked_worktree(),
                subtitle: session_subtitle(session),
            }
        })
    }

    fn listed_worktrees(&mut self) -> Vec<(PathBuf, Option<String>, bool)> {
        let mut worktrees = self.view.read_with(&self.cx, |this, _| {
            this.checkouts
                .worktrees
                .iter()
                .map(|worktree| {
                    (
                        worktree.path.clone(),
                        worktree.branch.clone(),
                        worktree.is_main,
                    )
                })
                .collect::<Vec<_>>()
        });
        worktrees.sort();
        worktrees
    }

    fn draw(&mut self) {
        for _ in 0..2 {
            self.cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            });
            self.cx.run_until_parked();
        }
    }

    fn bounds(&mut self, selector: &str) -> Option<gpui::Bounds<gpui::Pixels>> {
        self.draw();
        self.cx
            .debug_bounds_with_prefix(selector)
            .into_iter()
            .find(|(painted, _)| painted == selector)
            .map(|(_, bounds)| bounds)
    }

    fn expect_bounds(&mut self, selector: &str) -> gpui::Bounds<gpui::Pixels> {
        self.bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is painted"))
    }

    fn hover(&mut self, selector: &str) {
        let position = self.expect_bounds(selector).center();
        self.cx
            .simulate_mouse_move(position, None, gpui::Modifiers::none());
        self.draw();
    }

    fn click(&mut self, selector: &str) {
        self.hover(selector);
        let position = self.expect_bounds(selector).center();
        self.cx.simulate_click(position, gpui::Modifiers::none());
        self.draw();
    }

    fn write_task(&mut self, task: &str) {
        self.view.update_in(&mut self.cx, |this, window, cx| {
            this.prompt_editor
                .update(cx, |editor, cx| editor.set_text(task, window, cx));
        });
    }

    fn active_id(&mut self) -> ThreadId {
        self.view
            .read_with(&self.cx, |this, _| this.active_session)
            .expect("a session is active")
    }

    fn stored(&mut self, id: ThreadId) -> Option<ThreadMetadata> {
        self.view
            .read_with(&self.cx, |this, cx| this.store.read(cx).entry(id).cloned())
    }

    async fn wait_for_prompt(&mut self) -> (String, String) {
        for _ in 0..200 {
            self.cx.run_until_parked();
            if let Some((message, detail)) = self.cx.pending_prompt() {
                return (message, detail);
            }
            self.cx.executor().timer(Duration::from_millis(10)).await;
        }
        panic!("timed out waiting for a prompt");
    }

    async fn expect_no_prompt(&mut self) {
        self.cx.executor().timer(Duration::from_secs(1)).await;
        self.cx.run_until_parked();
        assert!(
            !self.cx.has_pending_prompt(),
            "unexpected prompt: {:?}",
            self.cx.pending_prompt()
        );
    }

    async fn wait_until(&mut self, expectation: &str, done: impl Fn(&Self) -> bool) {
        for _ in 0..200 {
            self.cx.run_until_parked();
            if done(self) {
                return;
            }
            self.cx.executor().timer(Duration::from_millis(10)).await;
        }
        panic!("timed out waiting until {expectation}");
    }

    async fn wait_for_history_problem(&mut self) -> SharedString {
        for _ in 0..200 {
            self.cx.run_until_parked();
            if let Some(problem) = self.view.read_with(&self.cx, |this, cx| {
                this.sidebar.read(cx).reported_problem(cx)
            }) {
                return problem;
            }
            self.cx.executor().timer(Duration::from_millis(10)).await;
        }
        panic!("timed out waiting for the problem");
    }

    async fn confirm_delete_in_history(&mut self, id: ThreadId) {
        self.click("toggle-agents-history");
        self.hover(&format!("agents-history-row-{id}"));
        self.click(&format!("agents-history-delete-{id}"));
        let (message, detail) = self.wait_for_prompt().await;
        assert_eq!(message, "Delete this session?");
        assert!(detail.contains("deleted from the agent"), "{detail}");
        self.cx.simulate_prompt_answer("Delete");
        self.cx.run_until_parked();
    }
}

impl AgentsTest {
    async fn edit(&mut self, path: &Path, old_text: &str, new_text: &str) {
        std::fs::write(path, new_text).expect("the file is written");
        self.launcher.agent().update(
            "session-1",
            json!({"sessionUpdate": "tool_call", "toolCallId": path, "title": "Edit",
                "kind": "edit", "status": "completed", "content": [{"type": "diff",
                    "path": path, "oldText": old_text, "newText": new_text}]}),
        );
        self.cx.run_until_parked();
    }

    fn report_command(&mut self, call: &str) {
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
    async fn expect_changes(&mut self, expected: &[&Path]) {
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
                let files = session.thread.read(cx).changed_files();
                files.into_iter().map(|file| file.path).collect::<Vec<_>>()
            });
            shown.sort();
            rows = 0;
            while self
                .bounds(&format!("inspector-change-name-{rows}"))
                .is_some()
            {
                rows += 1;
            }
            if shown == expected && rows == expected.len() {
                return;
            }
            self.cx.executor().timer(Duration::from_millis(10)).await;
        }
        assert_eq!(shown, expected);
        let painted = self.cx.debug_bounds_with_prefix("inspector");
        assert_eq!(
            rows,
            expected.len(),
            "the files in the Changes tab, which paints {painted:#?}"
        );
    }
}

async fn session_with_changes_shown(folder: &Path, cx: &mut TestAppContext) -> AgentsTest {
    let mut test = AgentsTest::open(folder, cx).await;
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
    let is_open = test.view.read_with(&test.cx, |this, cx| {
        this.active_session()
            .is_some_and(|session| session.view.read(cx).review_open)
    });
    let painted = test
        .cx
        .debug_bounds_with_prefix("")
        .into_iter()
        .map(|(selector, _)| selector)
        .collect::<Vec<_>>();
    assert!(
        test.bounds("inspector-changes-header").is_some(),
        "the changes are shown; open: {is_open}, painted: {painted:?}"
    );
    test
}

#[gpui::test]
async fn files_of_another_worktree_leave_the_changes_once_committed_or_restored(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    std::fs::write(fixture.app.join("restored.ts"), "old\n").expect("the file is written");
    git(&fixture.app, &["add", "restored.ts"]);
    commit(&fixture.app, "second");
    let other = fixture.linked_worktree("app-other");
    let committed = other.join("packages/web/index.ts");
    let restored = other.join("restored.ts");
    let created = other.join("created.ts");
    let unversioned = fixture.root.join("notes.txt");
    let mut test = session_with_changes_shown(&fixture.app, cx).await;
    test.edit(&committed, "export {}\n", "export const a = 1\n")
        .await;
    test.edit(&restored, "old\n", "new\n").await;
    test.edit(&created, "", "created\n").await;
    test.edit(&unversioned, "", "notes\n").await;
    test.expect_changes(&[&committed, &restored, &created, &unversioned])
        .await;

    git(&other, &["add", "packages/web/index.ts"]);
    git(&other, &["commit", "-m", "third"]);
    test.report_command("commit");
    test.expect_changes(&[&restored, &created, &unversioned])
        .await;

    git(&other, &["checkout", "--", "restored.ts"]);
    std::fs::remove_file(&created).expect("the file is removed");
    test.report_command("restore");
    test.expect_changes(&[&unversioned]).await;
}

#[gpui::test]
async fn files_of_removed_worktrees_leave_the_changes(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    std::fs::write(fixture.app.join(".git/info/exclude"), ".worktrees/\n")
        .expect("the file is written");
    let beside = fixture.linked_worktree("app-other");
    let inside = fixture.app.join(".worktrees/inner");
    git(
        &fixture.app,
        &["worktree", "add", "-b", "inner", text(&inside)],
    );
    let unversioned = fixture.root.join("notes.txt");
    let edited = [&beside, &inside].map(|worktree| worktree.join("packages/web/index.ts"));
    let created = [&beside, &inside].map(|worktree| worktree.join("created.ts"));
    let mut test = session_with_changes_shown(&fixture.app, cx).await;
    for path in &edited {
        test.edit(path, "export {}\n", "export const a = 1\n").await;
    }
    for path in &created {
        test.edit(path, "", "created\n").await;
    }
    test.edit(&unversioned, "", "notes\n").await;
    test.expect_changes(&[
        &edited[0],
        &edited[1],
        &created[0],
        &created[1],
        &unversioned,
    ])
    .await;

    for worktree in [&beside, &inside] {
        git(
            &fixture.app,
            &["worktree", "remove", "--force", text(worktree)],
        );
    }
    test.report_command("remove");
    test.expect_changes(&[&unversioned]).await;
}

async fn started_on_default_base(folder: &Path, cx: &mut TestAppContext) -> SessionSummary {
    let mut test = AgentsTest::open(folder, cx).await;
    test.show_form().await;
    test.name_branch("agent").await;
    test.start().await;
    test.session()
}

async fn started_on_base(folder: &Path, base: &str, cx: &mut TestAppContext) -> SessionSummary {
    let mut test = AgentsTest::open(folder, cx).await;
    let form = test.show_form().await;
    test.name_branch("agent").await;
    test.choose_branch(&form, base);
    test.wait_until_ready().await;
    test.start().await;
    test.session()
}

async fn failed_default_fetch(fixture: &Fixture, cx: &mut TestAppContext) -> AgentsTest {
    fixture.break_remote();
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    test.show_form().await;
    test.name_branch("agent").await;
    test.start().await;
    assert!(test.offers_local_base());
    test
}

async fn assert_failure_forgotten(test: &mut AgentsTest) {
    test.wait("the failure is forgotten", |this, _| {
        this.failed_fetch.is_none() && this.error.is_none()
    })
    .await;
    assert!(!test.offers_local_base());
}

#[gpui::test]
async fn the_default_choice_branches_from_the_fetched_remote_tip_without_tracking(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let tip = fixture.advance();

    let session = started_on_default_base(&fixture.app, cx).await;

    assert_eq!(rev(&session.directory, "HEAD"), tip);
    assert_eq!(upstream_of(&fixture.app, "agent"), "");
    assert_eq!(rev(&fixture.app, "main"), fixture.first);
    assert_eq!(session.branch.as_deref(), Some("agent"));
    assert_eq!(session.subtitle, "app · agent");
    assert!(session.is_linked_worktree);
}

#[gpui::test]
async fn the_default_choice_follows_a_master_remote(cx: &mut TestAppContext) {
    let fixture = Fixture::with_default_branch("master");
    let tip = fixture.advance();

    let session = started_on_default_base(&fixture.app, cx).await;

    assert_eq!(rev(&session.directory, "HEAD"), tip);
}

#[gpui::test]
async fn a_clone_without_origin_head_still_defaults_to_the_remote_master(cx: &mut TestAppContext) {
    let fixture = Fixture::with_default_branch("master");
    git(&fixture.app, &["remote", "set-head", "origin", "-d"]);
    git(&fixture.app, &["checkout", "-b", "feature"]);
    commit(&fixture.app, "the folder is on another branch");
    let tip = fixture.advance();

    let session = started_on_default_base(&fixture.app, cx).await;

    assert_eq!(rev(&session.directory, "HEAD"), tip);
}

#[gpui::test]
async fn a_fork_defaults_to_the_upstream_remote_rather_than_origin(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    git(
        &fixture.root,
        &["clone", "--bare", "origin.git", "upstream.git"],
    );
    git(
        &fixture.app,
        &["remote", "add", "upstream", "../upstream.git"],
    );
    git(&fixture.app, &["fetch", "upstream"]);
    let tip = commit(&fixture.seed, "only upstream has this");
    git(&fixture.seed, &["push", "../upstream.git", "main"]);

    let session = started_on_default_base(&fixture.app, cx).await;

    assert_eq!(rev(&session.directory, "HEAD"), tip);
}

#[gpui::test]
async fn a_chosen_local_main_that_is_behind_starts_at_the_tip_and_stays_put(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let tip = fixture.advance();

    let session = started_on_base(&fixture.app, "main", cx).await;

    assert_eq!(rev(&session.directory, "HEAD"), tip);
    assert_eq!(rev(&fixture.app, "main"), fixture.first);
}

#[gpui::test]
async fn a_local_base_equal_to_its_upstream_starts_at_that_commit(cx: &mut TestAppContext) {
    let fixture = Fixture::new();

    let session = started_on_base(&fixture.app, "main", cx).await;

    assert_eq!(rev(&session.directory, "HEAD"), fixture.first);
}

#[gpui::test]
async fn a_local_base_with_unpushed_commits_keeps_them(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    git(&fixture.app, &["config", "branch.autoSetupMerge", "always"]);
    let unpushed = commit(&fixture.app, "unpushed");

    let session = started_on_base(&fixture.app, "main", cx).await;

    assert_eq!(rev(&session.directory, "HEAD"), unpushed);
    assert_eq!(upstream_of(&fixture.app, "agent"), "");
}

#[gpui::test]
async fn a_local_base_without_an_upstream_needs_no_remote(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    git(&fixture.app, &["branch", "topic"]);
    let topic = fixture.local_commit_on("topic");
    fixture.break_remote();

    let session = started_on_base(&fixture.app, "topic", cx).await;

    assert_eq!(rev(&session.directory, "HEAD"), topic);
}

#[gpui::test]
async fn a_local_base_whose_upstream_was_deleted_starts_at_its_own_commit(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    fixture.publish("feature");
    fixture.fetch();
    git(
        &fixture.app,
        &["branch", "--track", "orphaned", "origin/feature"],
    );
    let local = fixture.local_commit_on("orphaned");
    git(&fixture.seed, &["push", "origin", "--delete", "feature"]);
    git(&fixture.app, &["fetch", "--prune", "origin"]);
    fixture.break_remote();

    let session = started_on_base(&fixture.app, "orphaned", cx).await;

    assert_eq!(rev(&session.directory, "HEAD"), local);
}

#[gpui::test]
async fn a_local_base_is_refreshed_from_the_differently_named_branch_it_tracks(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let old = fixture.publish("release");
    fixture.fetch();
    git(
        &fixture.app,
        &["branch", "--track", "work", "origin/release"],
    );
    let tip = fixture.publish("release");

    let session = started_on_base(&fixture.app, "work", cx).await;

    assert_eq!(rev(&session.directory, "HEAD"), tip);
    assert_eq!(rev(&fixture.app, "work"), old);
}

#[gpui::test]
async fn a_chosen_remote_branch_is_fetched_first_and_not_tracked(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    fixture.publish("feature");
    fixture.fetch();
    let tip = fixture.publish("feature");

    let session = started_on_base(&fixture.app, "origin/feature", cx).await;

    assert_eq!(rev(&session.directory, "HEAD"), tip);
    assert_eq!(upstream_of(&fixture.app, "agent"), "");
}

#[gpui::test]
async fn a_worktree_based_on_an_annotated_tag_starts_at_the_tagged_commit(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    git(&fixture.app, &["tag", "-a", "v1", "-m", "v1"]);
    commit(&fixture.app, "after the tag");
    fixture.break_remote();

    let checkout = resolve(
        &fixture.app,
        new_worktree(
            &fixture.app,
            fixture.agent_path(),
            based_on("refs/tags/v1", None),
        ),
        cx,
    )
    .await
    .expect("the worktree is made");

    assert_eq!(rev(&checkout.directory, "HEAD"), fixture.first);
}

#[gpui::test]
async fn an_existing_branch_is_checked_out_at_its_commit_without_a_fetch(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    git(&fixture.app, &["branch", "review"]);
    let reviewed = fixture.local_commit_on("review");
    fixture.break_remote();
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    let form = test.show_form().await;
    test.check_out(&form, "review").await;

    test.start().await;

    let session = test.session();
    assert_eq!(rev(&session.directory, "HEAD"), reviewed);
    assert_eq!(
        git(&session.directory, &["symbolic-ref", "HEAD"]),
        "refs/heads/review"
    );
    assert_eq!(session.branch.as_deref(), Some("review"));
}

#[gpui::test]
async fn a_remote_branch_without_a_local_one_is_tracked_from_its_fetched_tip(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    fixture.publish("feature");
    fixture.fetch();
    let tip = fixture.publish("feature");
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    let form = test.show_form().await;
    test.check_out(&form, "origin/feature").await;

    test.start().await;

    let session = test.session();
    assert_eq!(rev(&session.directory, "HEAD"), tip);
    assert_eq!(
        upstream_of(&fixture.app, "feature"),
        "refs/remotes/origin/feature"
    );
    assert_eq!(session.branch.as_deref(), Some("feature"));
}

#[gpui::test]
async fn use_local_checks_out_a_remote_branch_as_last_fetched_and_tracks_it(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let fetched = fixture.publish("feature");
    fixture.fetch();
    fixture.break_remote();
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    let form = test.show_form().await;
    test.check_out(&form, "origin/feature").await;
    test.start().await;
    assert!(!local_branch_exists(&fixture.app, "feature"));

    test.use_local_base().await;

    let session = test.session();
    assert_eq!(rev(&session.directory, "HEAD"), fetched);
    assert_eq!(
        upstream_of(&fixture.app, "feature"),
        "refs/remotes/origin/feature"
    );
}

#[gpui::test]
async fn use_local_for_a_stale_local_main_starts_from_what_was_already_fetched(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let fetched = fixture.advance();
    fixture.fetch();
    fixture.break_remote();
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    let form = test.show_form().await;
    test.name_branch("agent").await;
    test.choose_branch(&form, "main");
    test.wait_until_ready().await;
    test.start().await;
    assert!(!local_branch_exists(&fixture.app, "agent"));

    test.use_local_base().await;

    let session = test.session();
    assert_eq!(rev(&session.directory, "HEAD"), fetched);
}

#[gpui::test]
async fn a_remote_that_asks_for_a_password_is_declined_without_hanging(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    fixture.remote_through_script(
        r#"socket=$(sed -n 's/.*--askpass=\([^ ]*\).*/\1/p' "$GIT_ASKPASS")
eval "socket=$socket"
perl -MIO::Socket::UNIX -e 'my $peer = IO::Socket::UNIX->new(Peer => $ARGV[0]) or exit 1; syswrite($peer, "Password for origin: \0"); sysread($peer, my $reply, 1)' "$socket"
exit 1
"#,
    );
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    test.show_form().await;
    test.name_branch("agent").await;

    test.start().await;

    let error = test.error().expect("the start is refused");
    assert!(
        error.contains("git fetch failed for origin/main"),
        "{error}"
    );
    assert!(
        error.contains("cannot ask for: Password for origin"),
        "{error}"
    );
    assert!(!local_branch_exists(&fixture.app, "agent"));
    assert!(test.offers_local_base());
}

#[gpui::test]
async fn a_default_branch_renamed_on_the_remote_is_refused_and_the_reopened_form_uses_the_new_one(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::with_default_branch("master");
    git(&fixture.app, &["config", "init.defaultBranch", "main"]);
    git(
        &fixture.root.join("origin.git"),
        &["branch", "-m", "master", "main"],
    );
    git(&fixture.seed, &["branch", "-m", "master", "main"]);
    let newest = commit(&fixture.seed, "published on main");
    git(&fixture.seed, &["push", "origin", "main"]);
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    test.show_form().await;
    test.name_branch("agent").await;

    test.start().await;

    let error = test.error().expect("the start is refused");
    assert!(
        error.contains("origin no longer has a branch named master"),
        "{error}"
    );
    assert!(!local_branch_exists(&fixture.app, "agent"));
    assert!(test.offers_local_base());

    test.view.update_in(&mut test.cx, |this, window, cx| {
        this.set_checkout_mode(CheckoutMode::Local, None, window, cx)
    });
    test.show_form().await;
    test.name_branch("agent").await;
    test.start().await;

    assert_eq!(rev(&test.session().directory, "HEAD"), newest);
}

#[gpui::test]
async fn switching_the_harness_forgets_a_failed_fetch(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let mut test = failed_default_fetch(&fixture, cx).await;

    test.view.update(&mut test.cx, |this, cx| {
        this.select_harness(Harness::Omp, cx)
    });

    assert_failure_forgotten(&mut test).await;
}

#[gpui::test]
async fn choosing_a_model_forgets_a_failed_fetch(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let mut test = failed_default_fetch(&fixture, cx).await;

    test.view.update(&mut test.cx, |this, cx| {
        this.choose_start_model(Harness::KiroCli, "opus".into(), cx)
    });

    assert_failure_forgotten(&mut test).await;
}

#[gpui::test]
async fn choosing_another_folder_forgets_a_failed_fetch(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let mut test = failed_default_fetch(&fixture, cx).await;

    test.view.update(&mut test.cx, |this, cx| {
        this.select_folder(fixture.seed.clone(), cx)
    });

    assert_failure_forgotten(&mut test).await;
}

#[gpui::test]
async fn leaving_new_worktree_forgets_a_failed_fetch(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let mut test = failed_default_fetch(&fixture, cx).await;

    test.view.update_in(&mut test.cx, |this, window, cx| {
        this.set_checkout_mode(CheckoutMode::Local, None, window, cx)
    });

    assert_failure_forgotten(&mut test).await;
}

#[gpui::test]
async fn renaming_the_worktree_folder_forgets_a_failed_fetch(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let mut test = failed_default_fetch(&fixture, cx).await;

    test.rename_folder("elsewhere");

    assert_failure_forgotten(&mut test).await;
}

#[gpui::test]
async fn changing_the_location_forgets_a_failed_fetch(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let mut test = failed_default_fetch(&fixture, cx).await;
    let form = test.form();
    let location = fixture.root.join("elsewhere");

    form.update_in(&mut test.cx, |form, window, cx| {
        form.set_location(&location, window, cx)
    });

    assert_failure_forgotten(&mut test).await;
}

#[gpui::test]
async fn choosing_another_base_forgets_a_failed_fetch(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let mut test = failed_default_fetch(&fixture, cx).await;
    let form = test.form();

    test.choose_branch(&form, "main");

    assert_failure_forgotten(&mut test).await;
}

#[gpui::test]
async fn a_worktree_form_problem_is_shown_once_and_clears_when_edited(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    let form = test.show_form().await;
    form.update_in(&mut test.cx, |form, window, cx| {
        form.branch_name_editor()
            .update(cx, |editor, cx| editor.set_text("main", window, cx));
    });
    test.cx.run_until_parked();
    form.read_with(&test.cx, |form, cx| {
        assert!(
            form.shown_branch_problem(cx)
                .as_deref()
                .is_some_and(|problem| problem.contains("already exists"))
        );
    });
    test.view.update_in(&mut test.cx, |this, window, cx| {
        this.start_session(&StartSession, window, cx);
    });
    test.cx.run_until_parked();
    assert!(
        test.error()
            .as_deref()
            .is_some_and(|error| error.contains("already exists")),
        "the form keeps the problem until the field changes"
    );
    form.update_in(&mut test.cx, |form, window, cx| {
        form.branch_name_editor()
            .update(cx, |editor, cx| editor.set_text("agent", window, cx));
    });
    test.wait("the error clears", |this, _| this.error.is_none())
        .await;
    form.read_with(&test.cx, |form, cx| {
        assert_eq!(form.shown_branch_problem(cx), None);
    });
}

#[gpui::test]
async fn starting_a_worktree_without_a_name_says_why(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    let form = test.show_form().await;

    test.view.update_in(&mut test.cx, |this, window, cx| {
        this.start_session(&StartSession, window, cx);
    });
    test.cx.run_until_parked();

    let problem = form.read_with(&test.cx, |form, cx| form.request(cx).err());
    assert!(problem.is_some());
    assert_eq!(test.error(), problem);
    assert!(test.cx.debug_bounds("start-session-error").is_some());
}

#[gpui::test]
async fn switching_to_an_existing_branch_forgets_a_failed_fetch(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let mut test = failed_default_fetch(&fixture, cx).await;
    let form = test.form();

    form.update_in(&mut test.cx, |form, window, cx| {
        form.set_mode(BranchMode::Existing, window, cx)
    });

    assert_failure_forgotten(&mut test).await;
}

#[gpui::test]
async fn a_choice_changed_while_fetching_is_not_offered_the_local_branch(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    fixture.remote_behind_a_gate("exit 1");
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    test.show_form().await;
    test.name_branch("agent").await;
    test.cx.dispatch_action(StartSession);

    test.rename_folder("elsewhere");
    fixture.open_gate();
    test.wait_until_started_or_refused().await;

    let error = test.error().expect("the start is refused");
    assert!(
        error.contains("git fetch failed for origin/main"),
        "{error}"
    );
    assert!(!test.offers_local_base());
}

#[gpui::test]
async fn starting_again_while_the_fetch_runs_creates_one_session(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let origin = fixture.root.join("origin.git");
    fixture.remote_behind_a_gate(&format!("exec git upload-pack '{}'", origin.display()));
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    let form = test.show_form().await;
    test.name_branch("agent").await;
    test.cx.dispatch_action(StartSession);
    assert!(test.view.read_with(&test.cx, |this, _| this.starting));

    test.cx.dispatch_action(StartSession);
    form.update(&mut test.cx, |form, cx| form.submit(false, cx));
    fixture.open_gate();
    test.wait_until_started_or_refused().await;

    assert_eq!(test.session().branch.as_deref(), Some("agent"));
    assert_eq!(test.launcher.launched.lock().len(), 1);
    let attempts =
        std::fs::read_to_string(fixture.root.join("attempts")).expect("the remote was asked");
    assert_eq!(attempts.lines().count(), 1);
}

#[gpui::test]
async fn a_task_typed_while_the_session_starts_is_not_erased(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let origin = fixture.root.join("origin.git");
    fixture.remote_behind_a_gate(&format!("exec git upload-pack '{}'", origin.display()));
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    test.show_form().await;
    test.name_branch("agent").await;
    test.view.update_in(&mut test.cx, |this, window, cx| {
        this.prompt_editor
            .update(cx, |editor, cx| editor.set_text("first task", window, cx));
    });
    test.cx.dispatch_action(StartSession);

    test.view.update_in(&mut test.cx, |this, window, cx| {
        this.prompt_editor.update(cx, |editor, cx| {
            editor.set_text("first task and the next one", window, cx)
        });
    });
    fixture.open_gate();
    test.wait_until_started_or_refused().await;

    test.session();
    let prompt = test
        .view
        .read_with(&test.cx, |this, cx| this.prompt_editor.read(cx).text(cx));
    assert_eq!(prompt, "first task and the next one");
}

#[gpui::test]
async fn a_hook_failure_is_explained_and_the_same_form_retries(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    fixture.post_checkout_hook("#!/bin/sh\nexit 1\n");
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    test.show_form().await;
    test.name_branch("agent").await;

    test.start().await;

    let error = test.error().expect("the start is refused");
    assert!(
        error.contains("creating the worktree of branch agent"),
        "{error}"
    );
    assert!(!test.offers_local_base());
    assert!(!local_branch_exists(&fixture.app, "agent"));

    fixture.post_checkout_hook("#!/bin/sh\nexit 0\n");
    test.wait_until_ready().await;
    test.start().await;
    assert_eq!(test.session().branch.as_deref(), Some("agent"));
}

#[gpui::test]
async fn a_hook_failure_keeps_the_existing_branch_it_was_checking_out(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    git(&fixture.app, &["branch", "review"]);
    let reviewed = fixture.local_commit_on("review");
    fixture.post_checkout_hook("#!/bin/sh\nexit 1\n");

    let result = resolve(
        &fixture.app,
        new_worktree(
            &fixture.app,
            fixture.agent_path(),
            existing_branch("review"),
        ),
        cx,
    )
    .await;

    assert!(result.is_err());
    assert!(!fixture.agent_path().exists());
    assert_eq!(rev(&fixture.app, "review"), reviewed);
}

#[gpui::test]
async fn a_hook_failure_removes_the_new_tracking_branch_but_not_the_remote_one(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let published = fixture.publish("feature");
    fixture.fetch();
    fixture.post_checkout_hook("#!/bin/sh\nexit 1\n");
    let remote = RemoteBranchName::parse("origin/feature").expect("a remote branch name");

    let result = resolve(
        &fixture.app,
        new_worktree(
            &fixture.app,
            fixture.agent_path(),
            WorktreeBranch::Tracking { remote },
        ),
        cx,
    )
    .await;

    assert!(result.is_err());
    assert!(!local_branch_exists(&fixture.app, "feature"));
    assert_eq!(rev(&fixture.app, "origin/feature"), published);
}

#[gpui::test]
async fn a_branch_that_appeared_meanwhile_keeps_its_commits(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    git(&fixture.app, &["branch", "agent"]);
    let theirs = fixture.local_commit_on("agent");

    let result = resolve(
        &fixture.app,
        new_worktree(
            &fixture.app,
            fixture.agent_path(),
            based_on("refs/heads/main", None),
        ),
        cx,
    )
    .await;

    assert!(result.is_err());
    assert!(!fixture.agent_path().exists());
    assert_eq!(rev(&fixture.app, "agent"), theirs);
}

#[gpui::test]
async fn a_folder_that_already_has_files_is_left_untouched(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let kept = fixture.agent_path().join("notes.txt");
    std::fs::create_dir_all(fixture.agent_path()).expect("the folder is made");
    std::fs::write(&kept, "mine").expect("the file is written");

    let result = resolve(
        &fixture.app,
        new_worktree(
            &fixture.app,
            fixture.agent_path(),
            based_on("refs/heads/main", None),
        ),
        cx,
    )
    .await;

    assert!(result.is_err());
    assert_eq!(
        std::fs::read_to_string(&kept).expect("the file is still there"),
        "mine"
    );
    assert!(!local_branch_exists(&fixture.app, "agent"));
}

#[gpui::test]
async fn a_subproject_session_starts_in_the_same_subfolder_of_the_new_worktree(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();

    let checkout = resolve(
        &fixture.app.join("packages/web"),
        new_worktree(
            &fixture.app,
            fixture.agent_path(),
            based_on("refs/heads/main", None),
        ),
        cx,
    )
    .await
    .expect("the worktree is made");

    assert_eq!(
        checkout.directory,
        fixture.agent_path().join("packages/web")
    );
    assert!(checkout.directory.join("index.ts").is_file());
}

#[gpui::test]
async fn a_subproject_session_in_an_existing_worktree_uses_its_subfolder(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let other = fixture.linked_worktree("other");

    let checkout = resolve(
        &fixture.app.join("packages/web"),
        CheckoutChoice::ExistingWorktree {
            path: other.clone(),
        },
        cx,
    )
    .await
    .expect("the worktree is used");

    assert_eq!(checkout.directory, other.join("packages/web"));
    assert_eq!(checkout.branch.as_deref(), Some("other"));
    assert!(checkout.is_linked_worktree);
}

#[gpui::test]
async fn an_existing_worktree_without_the_subfolder_starts_at_its_root(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let other = fixture.linked_worktree("other");
    git(&other, &["rm", "-r", "-q", "packages"]);
    git(&other, &["commit", "-m", "no packages"]);

    let checkout = resolve(
        &fixture.app.join("packages/web"),
        CheckoutChoice::ExistingWorktree {
            path: other.clone(),
        },
        cx,
    )
    .await
    .expect("the worktree is used");

    assert_eq!(checkout.directory, other);
}

#[gpui::test]
async fn a_session_in_a_linked_worktree_folder_shows_that_worktrees_branch(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let linked = fixture.linked_worktree("linked");

    let checkout = resolve(&linked, CheckoutChoice::Local, cx)
        .await
        .expect("the folder is used as it is");

    assert_eq!(checkout.directory, linked);
    assert_eq!(checkout.branch.as_deref(), Some("linked"));
}

#[gpui::test]
async fn a_worktree_started_from_a_linked_worktree_goes_beside_the_main_checkout(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let linked = fixture.linked_worktree("linked");
    let tip = fixture.advance();

    let session = started_on_default_base(&linked, cx).await;

    assert_eq!(session.directory, fixture.root.join("worktrees/app/agent"));
    assert_eq!(rev(&session.directory, "HEAD"), tip);
    assert_eq!(rev(&linked, "HEAD"), fixture.first);
}

#[gpui::test]
async fn the_main_checkout_chosen_from_a_linked_worktree_is_not_marked_linked(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let linked = fixture.linked_worktree("linked");

    let checkout = resolve(
        &linked,
        CheckoutChoice::ExistingWorktree {
            path: fixture.app.clone(),
        },
        cx,
    )
    .await
    .expect("the main checkout is used");

    assert_eq!(checkout.directory, fixture.app);
    assert_eq!(checkout.branch.as_deref(), Some("main"));
    assert!(!checkout.is_linked_worktree);
}

#[gpui::test]
async fn a_submodule_session_shows_the_submodules_branch(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (_, submodule) = fixture.submodule();
    git(&submodule, &["checkout", "-b", "inside"]);

    let checkout = resolve(&submodule, CheckoutChoice::Local, cx)
        .await
        .expect("the folder is used as it is");

    assert_eq!(checkout.branch.as_deref(), Some("inside"));
}

#[gpui::test]
async fn a_worktree_from_a_submodule_belongs_to_the_submodule(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (superproject, submodule) = fixture.submodule();
    let tip = fixture.advance();

    let checkout = resolve(
        &submodule,
        new_worktree(
            &submodule,
            fixture.agent_path(),
            based_on("refs/remotes/origin/main", Some("origin/main")),
        ),
        cx,
    )
    .await
    .expect("the worktree is made");

    assert_eq!(rev(&checkout.directory, "HEAD"), tip);
    assert!(local_branch_exists(&submodule, "agent"));
    assert!(!local_branch_exists(&superproject, "agent"));
}

#[gpui::test]
async fn a_submodule_offers_its_checkout_rather_than_its_git_directory(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (_, submodule) = fixture.submodule();

    let mut test = AgentsTest::open(&submodule, cx).await;

    assert_eq!(
        test.listed_worktrees(),
        [(submodule.clone(), Some("main".to_string()), true)]
    );
}

#[gpui::test]
async fn a_worktree_from_a_symlinked_folder_starts_at_the_fetched_tip(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let link = fixture.root.join("link");
    std::os::unix::fs::symlink(&fixture.app, &link).expect("the link is made");
    let tip = fixture.advance();

    let session = started_on_default_base(&link, cx).await;

    assert_eq!(rev(&session.directory, "HEAD"), tip);
    assert_eq!(session.branch.as_deref(), Some("agent"));
}

#[gpui::test]
async fn a_symlink_into_a_subproject_offers_worktrees_and_keeps_the_subfolder(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let link = fixture.root.join("web");
    std::os::unix::fs::symlink(fixture.app.join("packages/web"), &link).expect("the link is made");

    let session = started_on_default_base(&link, cx).await;

    assert_eq!(
        session.directory,
        fixture.root.join("worktrees/app/agent/packages/web")
    );
    assert_eq!(session.branch.as_deref(), Some("agent"));
}

#[gpui::test]
async fn the_main_checkout_chosen_from_a_symlinked_folder_is_not_marked_linked(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let link = fixture.root.join("link");
    std::os::unix::fs::symlink(&fixture.app, &link).expect("the link is made");

    let checkout = resolve(
        &link,
        CheckoutChoice::ExistingWorktree {
            path: fixture.app.clone(),
        },
        cx,
    )
    .await
    .expect("the main checkout is used");

    assert_eq!(checkout.branch.as_deref(), Some("main"));
    assert!(!checkout.is_linked_worktree);
}

#[gpui::test]
async fn a_detached_folder_session_shows_no_branch(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    git(&fixture.app, &["checkout", "--detach"]);

    let checkout = resolve(&fixture.app, CheckoutChoice::Local, cx)
        .await
        .expect("the folder is used as it is");

    assert_eq!(checkout.branch, None);
}

#[gpui::test]
async fn a_detached_worktree_is_used_without_a_branch(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let detached = fixture.root.join("detached");
    git(
        &fixture.app,
        &["worktree", "add", "--detach", text(&detached)],
    );

    let checkout = resolve(
        &fixture.app,
        CheckoutChoice::ExistingWorktree {
            path: detached.clone(),
        },
        cx,
    )
    .await
    .expect("the worktree is used");

    assert_eq!(checkout.directory, detached);
    assert_eq!(checkout.branch, None);
    assert!(checkout.is_linked_worktree);
}

#[gpui::test]
async fn a_worktree_deleted_after_it_was_chosen_is_unselected_on_refresh(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let gone = fixture.linked_worktree("gone");
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    test.view.update_in(&mut test.cx, |this, window, cx| {
        this.set_checkout_mode(
            CheckoutMode::ExistingWorktree,
            Some(gone.clone()),
            window,
            cx,
        )
    });
    std::fs::remove_dir_all(&gone).expect("the worktree folder is deleted");

    test.view.update(&mut test.cx, |this, cx| {
        this.select_folder(fixture.app.clone(), cx)
    });
    test.wait("the deleted worktree is unselected", |this, _| {
        this.selected_worktree.is_none()
    })
    .await;
    test.start().await;

    assert_eq!(
        test.error().as_deref(),
        Some("Choose one of the folder's worktrees.")
    );
    assert!(test.launcher.launched.lock().is_empty());
}

#[gpui::test]
async fn a_locked_worktree_is_offered_and_usable(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let locked = fixture.linked_worktree("locked");
    git(&fixture.app, &["worktree", "lock", text(&locked)]);
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    test.view.update_in(&mut test.cx, |this, window, cx| {
        this.set_checkout_mode(
            CheckoutMode::ExistingWorktree,
            Some(locked.clone()),
            window,
            cx,
        )
    });

    test.start().await;

    let session = test.session();
    assert_eq!(session.directory, locked);
    assert_eq!(session.branch.as_deref(), Some("locked"));
    assert_eq!(session.subtitle, "app · locked");
    assert!(session.is_linked_worktree);
}

#[gpui::test]
async fn a_bare_repository_offers_its_worktrees_but_not_itself(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let bare = fixture.bare_repository();
    let one = fixture.root.join("one");
    let two = fixture.root.join("two");
    git(&bare, &["worktree", "add", text(&one), "main"]);
    git(&bare, &["worktree", "add", "-b", "two", text(&two), "main"]);

    let mut test = AgentsTest::open(&one, cx).await;

    assert_eq!(
        test.listed_worktrees(),
        [
            (one.clone(), Some("main".to_string()), false),
            (two.clone(), Some("two".to_string()), false),
        ]
    );
}

#[gpui::test]
async fn a_new_worktree_of_a_bare_repository_starts_at_its_default_branch(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let bare = fixture.bare_repository();
    let one = fixture.root.join("one");
    git(
        &bare,
        &["worktree", "add", "-b", "side", text(&one), "main"],
    );
    commit(&one, "only on the side branch");

    let session = started_on_default_base(&one, cx).await;

    assert_eq!(rev(&session.directory, "HEAD"), fixture.first);
    assert_eq!(session.branch.as_deref(), Some("agent"));
}

#[gpui::test]
async fn after_a_creation_the_form_and_menu_show_the_new_worktree_and_fetched_branches(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    fixture.publish("colleague");
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    let form = test.show_form().await;
    test.name_branch("agent").await;

    test.start().await;

    let directory = test.session().directory;
    test.wait("the form and menu are refreshed", |this, cx| {
        let listed = this
            .checkouts
            .worktrees
            .iter()
            .any(|worktree| worktree.branch.as_deref() == Some("agent"));
        let refs_are_fresh = this.worktree_form.as_ref().is_some_and(|form| {
            form.read(cx).loaded_refs().is_some_and(|refs| {
                let checkouts = refs.entries(BranchMode::Existing);
                checkouts
                    .iter()
                    .any(|entry| entry.name.as_ref() == "origin/colleague")
                    && checkouts.iter().any(|entry| {
                        entry.name.as_ref() == "agent"
                            && entry.checked_out_at.as_ref() == Some(&directory)
                    })
            })
        });
        listed && refs_are_fresh
    })
    .await;
    let typed = form.read_with(&test.cx, |form, cx| {
        form.branch_name_editor().read(cx).text(cx)
    });
    assert_eq!(typed, "");
}

#[gpui::test]
async fn a_typed_location_and_folder_name_decide_where_the_worktree_goes(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let tip = fixture.advance();
    let location = fixture.root.join("elsewhere");
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    let form = test.show_form().await;
    test.name_branch("agent").await;
    form.update_in(&mut test.cx, |form, window, cx| {
        form.set_location(&location, window, cx);
        form.folder_name_editor()
            .clone()
            .update(cx, |editor, cx| editor.set_text("here", window, cx));
    });
    test.wait_until_ready().await;

    test.start().await;

    let session = test.session();
    assert_eq!(session.directory, location.join("here"));
    assert_eq!(rev(&session.directory, "HEAD"), tip);
}

#[gpui::test]
async fn a_spawned_session_stays_in_the_same_worktree_and_branch(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    test.show_form().await;
    test.name_branch("agent").await;
    test.start().await;
    let original = test.session();

    test.view.update_in(&mut test.cx, |this, window, cx| {
        let source = this.active_session.expect("a session is active");
        this.spawn_session(source, "more work".to_string(), None, window, cx);
    });
    test.cx.run_until_parked();

    let spawned = test.session();
    assert_eq!(spawned.directory, original.directory);
    assert_eq!(spawned.branch.as_deref(), Some("agent"));
    assert!(spawned.is_linked_worktree);
}

async fn start_in_new_worktree(
    folder: &Path,
    task: &str,
    cx: &mut TestAppContext,
) -> (AgentsTest, ThreadId, PathBuf) {
    let mut test = AgentsTest::open(folder, cx).await;
    test.show_form().await;
    test.name_branch("agent").await;
    test.write_task(task);
    test.start().await;
    let directory = test.session().directory;
    let id = test.active_id();
    test.wait("the session is stored", |this, cx| {
        this.store.read(cx).entry(id).is_some()
    })
    .await;
    (test, id, directory)
}

async fn spawn_second_session(test: &mut AgentsTest, source: ThreadId) {
    test.view.update_in(&mut test.cx, |this, window, cx| {
        this.spawn_session(source, "more work".to_string(), None, window, cx);
    });
    test.cx.run_until_parked();
    test.wait("both sessions are stored", |this, cx| {
        this.store.read(cx).entries().count() == 2
    })
    .await;
}

#[gpui::test]
async fn deleting_the_last_session_of_a_worktree_offers_to_delete_the_worktree(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let (mut test, id, worktree) = start_in_new_worktree(&fixture.app, "fix the build", cx).await;

    test.confirm_delete_in_history(id).await;

    let (message, detail) = test.wait_for_prompt().await;
    assert_eq!(message, "This session is the only one in this worktree");
    assert!(
        detail.contains(worktree.to_str().expect("the path is unicode")),
        "{detail}"
    );
    assert!(detail.contains("branch stays"), "{detail}");
    test.cx.simulate_prompt_answer("Delete Worktree");
    test.cx.run_until_parked();

    test.wait_until("the worktree is deleted", |_| !worktree.exists())
        .await;
    assert_eq!(test.stored(id), None);
    assert!(!worktree.exists(), "the worktree folder is gone");
    assert!(
        local_branch_exists(&fixture.app, "agent"),
        "the branch stays"
    );
    assert!(
        !git(&fixture.app, &["worktree", "list"]).contains(text(&worktree)),
        "the worktree is no longer listed"
    );
}

#[gpui::test]
async fn keeping_the_worktree_after_deleting_its_last_session_leaves_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (mut test, id, worktree) = start_in_new_worktree(&fixture.app, "fix the build", cx).await;

    test.confirm_delete_in_history(id).await;

    let (message, _) = test.wait_for_prompt().await;
    assert_eq!(message, "This session is the only one in this worktree");
    test.cx.simulate_prompt_answer("Keep");
    test.cx.run_until_parked();
    test.expect_no_prompt().await;

    assert_eq!(test.stored(id), None, "the session is deleted");
    assert!(worktree.exists(), "the worktree stays");
    assert!(
        local_branch_exists(&fixture.app, "agent"),
        "the branch stays"
    );
}

#[gpui::test]
async fn a_worktree_with_changes_stays_when_deleting_it_and_says_why(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (mut test, id, worktree) = start_in_new_worktree(&fixture.app, "fix the build", cx).await;
    let unfinished = worktree.join("unfinished.txt");
    std::fs::write(&unfinished, "not committed yet\n").expect("the file is written");

    test.confirm_delete_in_history(id).await;

    let (message, _) = test.wait_for_prompt().await;
    assert_eq!(message, "This session is the only one in this worktree");
    test.cx.simulate_prompt_answer("Delete Worktree");
    test.cx.run_until_parked();

    let problem = test.wait_for_history_problem().await;
    assert!(
        problem.contains(worktree.to_str().expect("the path is unicode")),
        "{problem}"
    );
    assert!(
        problem.contains("modified") || problem.contains("untracked") || problem.contains("force"),
        "{problem}"
    );
    assert!(
        test.bounds("agents-history-problem").is_some(),
        "the reason is shown in the history"
    );
    assert_eq!(test.stored(id), None, "the session is deleted anyway");
    assert!(worktree.exists(), "the worktree stays");
    assert_eq!(
        std::fs::read_to_string(&unfinished).expect("the file is still there"),
        "not committed yet\n"
    );
    assert!(
        local_branch_exists(&fixture.app, "agent"),
        "the branch stays"
    );
}

#[gpui::test]
async fn a_worktree_without_a_branch_is_not_offered_for_deletion(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (mut test, id, worktree) = start_in_new_worktree(&fixture.app, "fix the build", cx).await;
    git(&worktree, &["checkout", "--detach"]);

    test.confirm_delete_in_history(id).await;
    test.expect_no_prompt().await;

    assert_eq!(test.stored(id), None);
    assert!(worktree.exists(), "the commits made there are kept");
}

#[gpui::test]
async fn another_session_in_the_same_worktree_keeps_it_on_delete(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (mut test, id, worktree) = start_in_new_worktree(&fixture.app, "fix the build", cx).await;
    spawn_second_session(&mut test, id).await;

    test.confirm_delete_in_history(id).await;
    test.expect_no_prompt().await;

    assert_eq!(test.stored(id), None);
    assert!(
        worktree.exists(),
        "the worktree stays for the other session"
    );
    assert!(
        local_branch_exists(&fixture.app, "agent"),
        "the branch stays"
    );
    assert_eq!(
        test.view
            .read_with(&test.cx, |this, cx| this.store.read(cx).entries().count()),
        1
    );
}

#[gpui::test]
async fn another_session_in_a_folder_inside_the_worktree_keeps_it_on_delete(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let web = fixture.app.join("packages/web");
    let (mut test, id, directory) = start_in_new_worktree(&web, "fix the build", cx).await;
    let worktree = fixture.root.join("worktrees/app/agent");
    assert_eq!(directory, worktree.join("packages/web"));
    spawn_second_session(&mut test, id).await;

    test.confirm_delete_in_history(id).await;
    test.expect_no_prompt().await;

    assert_eq!(test.stored(id), None);
    assert!(
        worktree.exists(),
        "the worktree stays for the other session"
    );
    assert!(
        local_branch_exists(&fixture.app, "agent"),
        "the branch stays"
    );
}

#[gpui::test]
async fn deleting_a_session_in_the_main_folder_does_not_offer_a_worktree(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    test.write_task("fix the build");
    test.start().await;
    let id = test.active_id();
    test.wait("the session is stored", |this, cx| {
        this.store.read(cx).entry(id).is_some()
    })
    .await;

    test.confirm_delete_in_history(id).await;
    test.expect_no_prompt().await;

    assert_eq!(test.stored(id), None);
    assert!(fixture.app.exists(), "the main folder stays");
    assert!(local_branch_exists(&fixture.app, "main"));
}

#[gpui::test]
async fn deleting_a_session_outside_git_does_not_offer_a_worktree(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let notes = fixture.root.join("notes");
    std::fs::create_dir_all(&notes).expect("the folder is made");
    let mut test = AgentsTest::open(&notes, cx).await;
    test.write_task("write notes");
    test.start().await;
    let id = test.active_id();
    test.wait("the session is stored", |this, cx| {
        this.store.read(cx).entry(id).is_some()
    })
    .await;

    test.confirm_delete_in_history(id).await;
    test.expect_no_prompt().await;

    assert_eq!(test.stored(id), None);
    assert!(notes.exists(), "the folder stays");
}

impl Fixture {
    /// Gives the repository a submodule `sub` that ignores `*.local`.
    fn add_submodule(&self) {
        let library = self.root.join("library");
        git(&self.root, &["init", "-b", "main", "library"]);
        std::fs::write(library.join(".gitignore"), "*.local\n").expect("the file is written");
        git(&library, &["add", "."]);
        git(&library, &["commit", "-m", "library"]);
        git(&self.root, &["clone", "--bare", "library", "library.git"]);
        git(
            &self.seed,
            &[
                "-c",
                "protocol.file.allow=always",
                "submodule",
                "add",
                text(&self.root.join("library.git")),
                "sub",
            ],
        );
        git(&self.seed, &["commit", "-m", "submodule"]);
        git(&self.seed, &["push", "origin", self.default_branch]);
        git(&self.app, &["pull", "origin", self.default_branch]);
    }
}

fn init_submodules(worktree: &Path) {
    git(
        worktree,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "update",
            "--init",
            "--recursive",
        ],
    );
}

fn worktree_with_submodule(fixture: &Fixture) -> PathBuf {
    fixture.add_submodule();
    let worktree = fixture.linked_worktree("agent");
    init_submodules(&worktree);
    worktree
}

async fn delete_worktree(worktree: &Path, cx: &mut TestAppContext) -> anyhow::Result<()> {
    cx.executor().allow_parking();
    let fs = fs::RealFs::new(None, cx.executor());
    let git_binary = which::which("git").expect("git is installed");
    worktree::remove_worktree(fs.as_ref(), worktree, Some(&git_binary)).await
}

async fn assert_worktree_stays(worktree: &Path, reason: &str, cx: &mut TestAppContext) {
    let error = delete_worktree(worktree, cx)
        .await
        .expect_err("the worktree holds work");
    assert!(format!("{error:#}").contains(reason), "{error:#}");
    assert!(worktree.join("README.md").exists() || worktree.join("packages").exists());
}

#[gpui::test]
async fn a_clean_worktree_with_a_submodule_is_deleted(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    fixture.add_submodule();
    let (mut test, id, worktree) = start_in_new_worktree(&fixture.app, "fix the build", cx).await;
    init_submodules(&worktree);

    test.confirm_delete_in_history(id).await;
    test.wait_for_prompt().await;
    test.cx.simulate_prompt_answer("Delete Worktree");
    test.cx.run_until_parked();

    test.wait_until("the worktree is deleted", |_| !worktree.exists())
        .await;
    assert!(local_branch_exists(&fixture.app, "agent"));
}

#[gpui::test]
async fn a_file_that_was_not_committed_in_a_submodule_keeps_the_worktree(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let worktree = worktree_with_submodule(&fixture);
    let unfinished = worktree.join("sub/unfinished.txt");
    std::fs::write(&unfinished, "mine").expect("the file is written");

    assert_worktree_stays(&worktree, "submodule sub", cx).await;
    assert!(unfinished.exists());
}

#[gpui::test]
async fn an_ignored_file_in_a_submodule_keeps_the_worktree(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let worktree = worktree_with_submodule(&fixture);
    let secrets = worktree.join("sub/secrets.local");
    std::fs::write(&secrets, "mine").expect("the file is written");

    assert_worktree_stays(&worktree, "submodule sub", cx).await;
    assert!(secrets.exists());
}

#[gpui::test]
async fn a_commit_that_no_remote_has_in_a_submodule_keeps_the_worktree(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let worktree = worktree_with_submodule(&fixture);
    let submodule = worktree.join("sub");
    let recorded = rev(&submodule, "HEAD");
    commit(&submodule, "unpushed");
    // Only the reflog keeps the commit now, and the superproject is clean.
    git(&submodule, &["checkout", &recorded]);

    assert_worktree_stays(&worktree, "no remote", cx).await;
}

#[gpui::test]
async fn a_deinitialized_submodule_with_unpushed_commits_keeps_the_worktree(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let worktree = worktree_with_submodule(&fixture);
    let submodule = worktree.join("sub");
    let recorded = rev(&submodule, "HEAD");
    git(&submodule, &["checkout", "-b", "topic"]);
    commit(&submodule, "unpushed");
    git(&submodule, &["checkout", &recorded]);
    git(&worktree, &["submodule", "deinit", "--force", "sub"]);

    assert_worktree_stays(&worktree, "no remote", cx).await;
}

#[gpui::test]
async fn the_branch_of_a_worktree_deleted_outside_flint_can_be_checked_out_again(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let gone = fixture.linked_worktree("agent");
    std::fs::remove_dir_all(&gone).expect("the worktree is removed");
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    let form = test.show_form().await;

    test.check_out(&form, "agent").await;
    test.start().await;

    let session = test.session();
    assert_eq!(session.branch.as_deref(), Some("agent"));
    assert!(session.directory.is_dir());
}

#[gpui::test]
async fn the_folder_of_a_worktree_deleted_outside_flint_can_be_used_again(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let gone = fixture.agent_path();
    git(
        &fixture.app,
        &["worktree", "add", "-b", "earlier", text(&gone)],
    );
    std::fs::remove_dir_all(&gone).expect("the worktree is removed");

    let checkout = resolve(
        &fixture.app,
        new_worktree(
            &fixture.app,
            gone.clone(),
            based_on("refs/heads/main", None),
        ),
        cx,
    )
    .await
    .expect("the folder is free");

    assert_eq!(checkout.directory, gone);
    assert!(local_branch_exists(&fixture.app, "earlier"));
}

#[gpui::test]
async fn the_start_page_forgets_a_worktree_once_it_is_deleted(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (mut test, id, worktree) = start_in_new_worktree(&fixture.app, "fix the build", cx).await;
    test.wait("the new worktree is listed", |this, _| {
        this.checkouts.worktrees.len() == 2
    })
    .await;

    test.confirm_delete_in_history(id).await;
    test.wait_for_prompt().await;
    test.cx.simulate_prompt_answer("Delete Worktree");
    test.cx.run_until_parked();
    test.wait_until("the worktree is deleted", |_| !worktree.exists())
        .await;

    test.wait("the deleted worktree is not offered", |this, _| {
        this.checkouts.worktrees.len() == 1
    })
    .await;
}

#[gpui::test]
async fn deleting_a_worktree_names_the_ignored_files_it_takes_along(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    std::fs::write(fixture.app.join(".git/info/exclude"), ".env\n").expect("the file is written");
    let (mut test, id, worktree) = start_in_new_worktree(&fixture.app, "fix the build", cx).await;
    std::fs::write(worktree.join(".env"), "mine").expect("the file is written");

    test.confirm_delete_in_history(id).await;

    let (_, detail) = test.wait_for_prompt().await;
    assert!(detail.contains("ignored by git"), "{detail}");
    assert!(detail.contains("\n.env"), "{detail}");
    test.cx.simulate_prompt_answer("Keep");
    test.cx.run_until_parked();
    assert!(worktree.join(".env").exists());
}

#[gpui::test]
async fn a_worktree_on_a_drive_that_is_not_connected_keeps_its_registration(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let drive = fixture.root.join("drive");
    let away = fixture.root.join("away");
    let worktree = drive.join("agent");
    git(
        &fixture.app,
        &["worktree", "add", "-b", "agent", text(&worktree)],
    );
    std::fs::write(worktree.join("staged.txt"), "mine").expect("the file is written");
    git(&worktree, &["add", "staged.txt"]);
    std::fs::rename(&drive, &away).expect("the drive is disconnected");

    let error = resolve(
        &fixture.app,
        new_worktree(&fixture.app, fixture.agent_path(), existing_branch("agent")),
        cx,
    )
    .await
    .err()
    .expect("the branch is still taken");

    assert!(
        format!("{error:#}").contains("git worktree prune"),
        "{error:#}"
    );
    std::fs::rename(&away, &drive).expect("the drive is connected");
    assert_eq!(git(&worktree, &["status", "--porcelain"]), "A  staged.txt");
}
