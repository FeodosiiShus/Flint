use crate::project_panel_tests::{init_test, select_path};
use crate::*;
use gpui::{TestAppContext, VisualTestContext};
use language::Buffer;
use notifications::status_toast::StatusToast;
use project::Project;
use std::{cell::RefCell, path::Path, process::Command, rc::Rc};
use util::{rel_path::rel_path, test::TempTree};
use workspace::MultiWorkspace;

struct RestoreFixture {
    directory: TempTree,
    buffer: Entity<Buffer>,
    toasts: Rc<RefCell<Vec<String>>>,
    cx: VisualTestContext,
}

impl RestoreFixture {
    /// A real repository that has `committed` in HEAD and `changed` on disk, with the file open
    /// in the editor and selected in the focused project panel.
    async fn open(committed: &[u8], changed: &str, cx: &mut TestAppContext) -> Self {
        cx.executor().allow_parking();
        init_test(cx);
        let toasts = Rc::new(RefCell::new(Vec::new()));
        cx.update(|cx| {
            let toasts = toasts.clone();
            cx.observe_new::<StatusToast>(move |toast, _, _| {
                toasts.borrow_mut().push(toast.text().to_string())
            })
            .detach();
        });

        let directory = TempTree::new(serde_json::json!({ ".git": {} }));
        let root = directory.path();
        std::fs::write(root.join("file.txt"), committed).expect("the file can be written");
        git(root, &["add", "file.txt"]);
        git(root, &["commit", "-m", "initial"]);
        std::fs::write(root.join("file.txt"), changed).expect("the file can be written");

        let fs = fs::RealFs::new(None, cx.executor());
        let project = Project::test(fs, [root], cx).await;
        project
            .update(cx, |project, cx| project.git_scans_complete(cx))
            .await;
        cx.run_until_parked();
        let buffer = project
            .update(cx, |project, cx| {
                project.open_local_buffer(root.join("file.txt"), cx)
            })
            .await
            .expect("the file opens");

        let window =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window
            .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
            .expect("the window is open");
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        let panel = workspace.update_in(&mut cx, ProjectPanel::new);
        workspace.update_in(&mut cx, |workspace, window, cx| {
            workspace.add_panel(panel.clone(), window, cx);
            workspace.focus_panel::<ProjectPanel>(window, cx);
        });
        cx.run_until_parked();
        let root_name = root
            .file_name()
            .and_then(|name| name.to_str())
            .expect("the folder has a name");
        let path = rel_path(root_name).join(rel_path("file.txt"));
        select_path(&panel, path.as_unix_str(), &mut cx);

        Self {
            directory,
            buffer,
            toasts,
            cx,
        }
    }

    fn type_unsaved_text(&mut self) {
        self.buffer.update(&mut self.cx, |buffer, cx| {
            buffer.edit([(0..0, "unsaved ")], None, cx);
        });
    }

    async fn answer_restore_prompt(&mut self, answer: &str) {
        self.cx
            .dispatch_action(git::RestoreFile { skip_prompt: false });
        self.cx.run_until_parked();
        assert!(self.cx.has_pending_prompt(), "restoring asks first");
        self.cx.simulate_prompt_answer(answer);
        for _ in 0..50 {
            self.cx.run_until_parked();
            self.cx
                .background_executor
                .timer(std::time::Duration::from_millis(20))
                .await;
        }
    }

    fn file_text(&self) -> Vec<u8> {
        std::fs::read(self.directory.path().join("file.txt")).expect("the file exists")
    }

    fn buffer_text(&self) -> String {
        self.buffer.read_with(&self.cx, |buffer, _| buffer.text())
    }

    fn toasts(&self) -> Vec<String> {
        self.toasts.borrow().clone()
    }
}

fn git(directory: &Path, arguments: &[&str]) {
    #[expect(clippy::disallowed_methods, reason = "a test runs git before the app")]
    let output = Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args(arguments)
        .current_dir(directory)
        .env("GIT_CONFIG_GLOBAL", "")
        .env("GIT_CONFIG_SYSTEM", "")
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {arguments:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[gpui::test]
async fn restore_returns_the_committed_text(cx: &mut TestAppContext) {
    let mut fixture = RestoreFixture::open(b"committed\n", "changed\n", cx).await;
    fixture.type_unsaved_text();

    fixture.answer_restore_prompt("Restore").await;

    assert_eq!(fixture.file_text(), b"committed\n");
    assert_eq!(fixture.buffer_text(), "committed\n");
    assert_eq!(fixture.toasts(), Vec::<String>::new());
}

#[gpui::test]
async fn cancel_keeps_the_changes(cx: &mut TestAppContext) {
    let mut fixture = RestoreFixture::open(b"committed\n", "changed\n", cx).await;
    fixture.type_unsaved_text();

    fixture.answer_restore_prompt("Cancel").await;

    assert_eq!(fixture.file_text(), b"changed\n");
    assert_eq!(fixture.buffer_text(), "unsaved changed\n");
}

#[gpui::test]
async fn a_failed_restore_keeps_unsaved_text_and_says_why(cx: &mut TestAppContext) {
    let mut fixture = RestoreFixture::open(b"committed\n", "changed\n", cx).await;
    fixture.type_unsaved_text();
    std::fs::write(fixture.directory.path().join(".git/index.lock"), "")
        .expect("the lock can be written");

    fixture.answer_restore_prompt("Restore").await;

    assert_eq!(fixture.file_text(), b"changed\n");
    assert_eq!(fixture.buffer_text(), "unsaved changed\n");
    let toasts = fixture.toasts();
    assert_eq!(toasts.len(), 1, "{toasts:?}");
    assert!(
        toasts[0].starts_with("Failed to restore file.txt") && toasts[0].contains("index.lock"),
        "{toasts:?}"
    );
}

#[gpui::test]
async fn a_restored_file_that_cannot_be_read_is_reported(cx: &mut TestAppContext) {
    let binary = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\0";
    let mut fixture = RestoreFixture::open(binary, "text\n", cx).await;
    fixture.type_unsaved_text();

    fixture.answer_restore_prompt("Restore").await;

    assert_eq!(fixture.file_text(), binary);
    assert_eq!(fixture.buffer_text(), "unsaved text\n");
    assert_eq!(
        fixture.toasts(),
        ["Restored file.txt, but failed to reload it: Binary files are not supported"]
    );
}
