//! Checkout and new-branch entries of the branches popup, driven the way a user drives them:
//! the popup opens over a real repository, a row is searched for, its menu opens with the
//! keyboard, and the entry is clicked with the mouse. Each test then checks the real repository
//! and what the user sees afterwards.
//!
//! The underlying git operations are covered by `branch_operations/scenario_tests.rs`; these
//! tests prove the popup wiring reaches them with the right ref, and that the popup dismisses,
//! notices, and reopens in the new state.

use std::path::{Path, PathBuf};

use gpui::{AppContext as _, Entity, Focusable as _, Modifiers, TestAppContext};
use picker::Picker;
use serde_json::json;

use crate::branch_operations::branch_notification::BranchNotification;
use crate::branch_operations::operation_tests::{
    GitFixture, commit_file, configure_identity, git, initialize_repository, read_file,
    real_git_directory,
};
use crate::branch_operations::smart_operation::SmartOperationDialog;
use crate::branches_popup::delegate::BranchesDelegate;
use crate::branches_popup::rows::{PopupRow, summarize};
use crate::branches_popup::{BranchesPopup, BranchesPopupStyle};

const BASE: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\n";
const FIRST_LINE_CHANGED: &str = "ONE\ntwo\nthree\nfour\nfive\nsix\nseven\n";
const LAST_LINE_CHANGED: &str = "one\ntwo\nthree\nfour\nfive\nsix\nSEVEN\n";
const BOTH_ENDS_CHANGED: &str = "ONE\ntwo\nthree\nfour\nfive\nsix\nSEVEN\n";

fn notices_on_screen(fixture: &mut GitFixture) -> Vec<(Option<String>, String)> {
    fixture.workspace.read_with(&fixture.cx, |workspace, cx| {
        workspace
            .notification_views()
            .into_iter()
            .filter_map(|view| view.downcast::<BranchNotification>().ok())
            .map(|notification| {
                let notice = notification.read(cx).notice();
                (
                    notice.title.as_ref().map(|title| title.to_string()),
                    notice.message.to_string(),
                )
            })
            .collect()
    })
}

pub(super) struct PopupFixture {
    pub(super) fixture: GitFixture,
    pub(super) popup: Entity<BranchesPopup>,
}

impl PopupFixture {
    pub(super) fn picker(&self) -> Entity<Picker<BranchesDelegate>> {
        self.popup
            .read_with(&self.fixture.cx, |popup, _| popup.picker.clone())
    }

    pub(super) fn rows(&self) -> Vec<String> {
        let picker = self.picker();
        picker.read_with(&self.fixture.cx, |picker, _| {
            summarize(picker.delegate.rows())
        })
    }

    pub(super) fn selected(&self) -> Option<String> {
        let picker = self.picker();
        picker.read_with(&self.fixture.cx, |picker, _| {
            picker
                .delegate
                .selected_row()
                .and_then(|row| summarize(std::slice::from_ref(row)).into_iter().next())
        })
    }

    pub(super) async fn wait_for_ref_row(&mut self, name: &str) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        loop {
            self.fixture.cx.run_until_parked();
            if self.ref_is_current(name)
                || self
                    .rows()
                    .iter()
                    .any(|row| row.ends_with(&format!("ref:{name}")))
            {
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for ref row {name:?}; rows: {:?}",
                self.rows()
            );
            self.fixture
                .cx
                .executor()
                .timer(std::time::Duration::from_millis(5))
                .await;
        }
    }

    pub(super) async fn wait_for_input_error(&mut self) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        loop {
            self.draw();
            self.fixture.cx.run_until_parked();
            self.draw();
            if self.fixture.cx.debug_bounds("INPUT_FIELD_ERROR").is_some() {
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for the dialog error; found: {:?}",
                self.fixture.cx.debug_bounds_with_prefix("INPUT_FIELD")
            );
            self.fixture
                .cx
                .executor()
                .timer(std::time::Duration::from_millis(5))
                .await;
        }
    }

    pub(super) async fn wait_for_arrow(
        &mut self,
        selector: &'static str,
    ) -> gpui::Bounds<gpui::Pixels> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        loop {
            self.fixture
                .cx
                .update(|window, cx| window.simulate_next_frame(cx));
            self.draw();
            if let Some(bounds) = self.fixture.cx.debug_bounds(selector) {
                return bounds;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "{selector} is rendered; found {:?}",
                self.fixture
                    .cx
                    .debug_bounds_with_prefix("branches-popup-ref-arrow-")
            );
            self.fixture
                .cx
                .executor()
                .timer(std::time::Duration::from_millis(5))
                .await;
        }
    }

    pub(super) fn index_of(&self, line: &str) -> usize {
        self.rows()
            .iter()
            .position(|row| row == line)
            .unwrap_or_else(|| panic!("row {line:?} not found in {:?}", self.rows()))
    }

    pub(super) fn ref_is_current(&self, name: &str) -> bool {
        let picker = self.picker();
        picker.read_with(&self.fixture.cx, |picker, _| {
            picker.delegate.rows().iter().any(|row| {
                matches!(row, PopupRow::Ref(entry) if &*entry.row.target.name == name && entry.row.is_current)
            })
        })
    }

    pub(super) fn set_query(&mut self, query: &str) {
        let picker = self.picker();
        picker.update_in(&mut self.fixture.cx, |picker, window, cx| {
            picker.set_query(query, window, cx);
        });
        self.fixture.cx.run_until_parked();
    }

    /// The search matches run off the foreground scheduler; wait (on a real timer)
    /// until the rows the query selects are there, like a user sees them appear.
    pub(super) async fn wait_for_query_rows(&mut self, query: &str) {
        self.fixture
            .wait_for("the popup rows for the query", |fixture| {
                fixture.cx.run_until_parked();
                true
            })
            .await;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        loop {
            self.fixture.cx.run_until_parked();
            self.draw();
            self.fixture.cx.run_until_parked();
            if self
                .rows()
                .iter()
                .any(|row| row.contains("ref:") || row.starts_with("action:"))
            {
                return;
            }
            if std::time::Instant::now() >= deadline {
                let picker = self.picker();
                let (popup_query, remote_branches) =
                    picker.read_with(&self.fixture.cx, |picker, _| {
                        (
                            picker.delegate.query.clone(),
                            picker
                                .delegate
                                .data
                                .remote
                                .iter()
                                .map(|branch| branch.name().to_string())
                                .collect::<Vec<_>>(),
                        )
                    });
                panic!(
                    "timed out waiting for rows for {query:?}; rows: {:?}, popup query: {:?}, remote branches: {:?}",
                    self.rows(),
                    popup_query,
                    remote_branches
                );
            }
            self.fixture
                .cx
                .executor()
                .timer(std::time::Duration::from_millis(5))
                .await;
        }
    }

    pub(super) fn reopen(&mut self) {
        let repository = self.fixture.context.repository.clone();
        let workspace = self.fixture.workspace.clone();
        self.popup = self.fixture.cx.update(|window, cx| {
            cx.new(|cx| {
                BranchesPopup::new(
                    workspace.downgrade(),
                    Some(repository),
                    BranchesPopupStyle::Modal,
                    window,
                    cx,
                )
            })
        });
        self.fixture.cx.run_until_parked();
    }

    /** Reloads the repository snapshot after branches were created by hand, then reopens. */
    pub(super) async fn reload(&mut self) {
        self.fixture
            .context
            .repository
            .update(&mut self.fixture.cx, |repository, _| repository.barrier())
            .await
            .expect("the repository is open");
        self.fixture.cx.run_until_parked();
        self.reopen();
    }

    pub(super) fn draw(&mut self) {
        self.fixture.cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }

    /// Opens the popup in the modal layer, searches, and clicks the arrow of the
    /// row the search selects, as a mouse user would.
    pub(super) async fn open_menu_for_query(&mut self, query: &str) {
        self.open_in_modal_layer();
        // A repository with remotes loads their names in the background; the ref
        // menu plan is built at arrow render time, so wait for that load when the
        // popup has a Remote section.
        if self
            .rows()
            .iter()
            .any(|row| row.starts_with("section:Remote"))
        {
            self.wait_for_remote_names().await;
        }
        self.set_query(query);
        self.wait_for_query_rows(query).await;
        let row = self
            .selected()
            .unwrap_or_else(|| panic!("search {query:?} selects a row; rows: {:?}", self.rows()));
        let index = self.index_of(&row);
        let picker = self.picker();
        picker.update_in(&mut self.fixture.cx, |picker, window, cx| {
            picker.set_selected_index(index, None, true, window, cx);
        });
        self.fixture.cx.run_until_parked();
        for _ in 0..2 {
            self.fixture
                .cx
                .update(|window, cx| window.simulate_next_frame(cx));
            self.draw();
        }
        self.draw();
        let selector: &'static str =
            Box::leak(format!("branches-popup-ref-arrow-{index}").into_boxed_str());
        let arrow = self.wait_for_arrow(selector).await;
        let _ = self.fixture.cx.debug_bounds(selector).unwrap_or_else(|| {
            panic!(
                "{selector} is rendered; found {:?}",
                self.fixture
                    .cx
                    .debug_bounds_with_prefix("branches-popup-ref-arrow-")
            )
        });
        self.fixture
            .cx
            .simulate_click(arrow.center(), Modifiers::none());
        self.fixture.cx.run_until_parked();
        self.draw();
        for _ in 0..2 {
            self.fixture
                .cx
                .update(|window, cx| window.simulate_next_frame(cx));
            self.draw();
        }
        self.fixture.cx.run_until_parked();
        assert!(
            !self
                .fixture
                .cx
                .debug_bounds_with_prefix("MENU_ITEM-")
                .is_empty(),
            "the ref menu is open; selected: {:?}, rows: {:?}",
            self.selected(),
            self.rows()
        );
    }

    pub(super) fn open_in_modal_layer(&mut self) {
        let repository = self.fixture.context.repository.clone();
        self.fixture
            .workspace
            .update_in(&mut self.fixture.cx, |workspace, window, cx| {
                let workspace_handle = workspace.weak_handle();
                let repository = repository.clone();
                workspace.toggle_modal(window, cx, move |window, cx| {
                    BranchesPopup::new(
                        workspace_handle,
                        Some(repository),
                        BranchesPopupStyle::Modal,
                        window,
                        cx,
                    )
                });
            });
        self.fixture.cx.run_until_parked();
        self.popup = self
            .fixture
            .workspace
            .read_with(&self.fixture.cx, |workspace, cx| {
                workspace.active_modal::<BranchesPopup>(cx)
            })
            .expect("the modal layer shows the popup");
        self.fixture.cx.run_until_parked();
    }

    /// Opens a row's menu by expanding its section with the keyboard, then clicking
    /// the row's arrow, as a user who browses instead of searching would.
    pub(super) async fn open_menu_for_row(&mut self, section: &str, row: &str) {
        self.open_in_modal_layer();
        self.wait_for_row(section).await;
        self.select_row(section);
        self.popup
            .update_in(&mut self.fixture.cx, |popup, window, cx| {
                popup.focus_handle(cx).focus(window, cx);
            });
        self.popup
            .update_in(&mut self.fixture.cx, |popup, window, cx| {
                popup.select_child(&menu::SelectChild, window, cx);
            });
        self.fixture.cx.run_until_parked();
        self.select_row(row);
        self.click_row_arrow(self.index_of(row));
    }

    pub(super) async fn wait_for_row(&mut self, line: &str) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        loop {
            self.fixture.cx.run_until_parked();
            if self.rows().iter().any(|row| row == line) {
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for row {line:?}; rows: {:?}",
                self.rows()
            );
            self.fixture
                .cx
                .executor()
                .timer(std::time::Duration::from_millis(5))
                .await;
        }
    }

    pub(super) fn select_row(&mut self, line: &str) {
        let index = self.index_of(line);
        let picker = self.picker();
        picker.update_in(&mut self.fixture.cx, |picker, window, cx| {
            picker.set_selected_index(index, None, true, window, cx);
        });
        self.fixture.cx.run_until_parked();
    }

    pub(super) fn click_row_arrow(&mut self, index: usize) {
        let selector: &'static str =
            Box::leak(format!("branches-popup-ref-arrow-{index}").into_boxed_str());
        self.fixture.cx.update(|window, _| window.refresh());
        self.fixture.cx.run_until_parked();
        let arrow = self.fixture.cx.debug_bounds(selector).unwrap_or_else(|| {
            panic!(
                "{selector} is rendered; found {:?}",
                self.fixture
                    .cx
                    .debug_bounds_with_prefix("branches-popup-ref-arrow-")
            )
        });
        self.fixture
            .cx
            .simulate_click(arrow.center(), Modifiers::none());
        self.fixture.cx.run_until_parked();
        self.draw();
        for _ in 0..2 {
            self.fixture
                .cx
                .update(|window, cx| window.simulate_next_frame(cx));
            self.draw();
        }
        self.fixture.cx.run_until_parked();
        assert!(
            !self
                .fixture
                .cx
                .debug_bounds_with_prefix("MENU_ITEM-")
                .is_empty(),
            "the ref menu is open; rows: {:?}",
            self.rows()
        );
    }

    /// Presses Enter in the popup, as a user confirming the selected row would:
    /// it routes through the picker's `menu::Confirm` action, not the delegate directly.
    pub(super) fn press_enter(&mut self) {
        self.popup
            .update_in(&mut self.fixture.cx, |popup, window, cx| {
                popup.focus_handle(cx).focus(window, cx);
            });
        self.fixture.cx.run_until_parked();
        self.fixture.cx.dispatch_action(menu::Confirm);
        self.fixture.cx.run_until_parked();
    }

    pub(super) fn click_menu_item(&mut self, label: &str) {
        let selector: &'static str = Box::leak(format!("MENU_ITEM-{label}").into_boxed_str());
        let item = self.fixture.cx.debug_bounds(&selector).unwrap_or_else(|| {
            panic!(
                "{selector} is rendered; found {:?}",
                self.fixture.cx.debug_bounds_with_prefix("MENU_ITEM-")
            )
        });
        self.fixture
            .cx
            .simulate_click(item.center(), Modifiers::none());
        self.fixture.cx.run_until_parked();
    }

    /// Clicks a menu item with the given label, redrawing a bounded number of
    /// frames first, so a menu built while the popup was still loading can settle.
    pub(super) fn click_menu_item_settled(&mut self, label: &str) {
        for _ in 0..20 {
            self.fixture
                .cx
                .update(|window, cx| window.simulate_next_frame(cx));
            self.draw();
            self.fixture.cx.run_until_parked();
            let selector: &'static str = Box::leak(format!("MENU_ITEM-{label}").into_boxed_str());
            if let Some(item) = self.fixture.cx.debug_bounds(selector) {
                self.fixture
                    .cx
                    .simulate_click(item.center(), Modifiers::none());
                self.fixture.cx.run_until_parked();
                return;
            }
        }
        let selector: &'static str = Box::leak(format!("MENU_ITEM-{label}").into_boxed_str());
        self.click_menu_item_for_settled(selector);
    }

    pub(super) fn click_menu_item_for_settled(&mut self, selector: &'static str) {
        let item = self.fixture.cx.debug_bounds(&selector).unwrap_or_else(|| {
            panic!(
                "{selector} is rendered; found {:?}",
                self.fixture.cx.debug_bounds_with_prefix("MENU_ITEM-")
            )
        });
        self.fixture
            .cx
            .simulate_click(item.center(), Modifiers::none());
        self.fixture.cx.run_until_parked();
    }

    /// Waits until the popup's background load has delivered the remote names,
    /// which the ref menu needs to build entries such as Checkout and Update.
    pub(super) async fn wait_for_remote_names(&mut self) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        loop {
            self.fixture.cx.run_until_parked();
            self.draw();
            self.fixture.cx.run_until_parked();
            let has_origin = self.picker().read_with(&self.fixture.cx, |picker, _| {
                picker
                    .delegate
                    .data
                    .remote_names
                    .iter()
                    .any(|name| &**name == "origin")
            });
            if has_origin {
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for remote names; rows: {:?}",
                self.rows()
            );
            self.fixture
                .cx
                .executor()
                .timer(std::time::Duration::from_millis(5))
                .await;
        }
    }

    /// Waits until the repository snapshot carries the named branch, which the
    /// filesystem watcher delivers after a hand-made branch or fetch.
    pub(super) async fn wait_for_snapshot_branch(&mut self, name: &str) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        loop {
            self.fixture.cx.run_until_parked();
            self.draw();
            self.fixture.cx.run_until_parked();
            let has_branch =
                self.fixture
                    .context
                    .repository
                    .read_with(&self.fixture.cx, |repository, _| {
                        repository
                            .branch_list
                            .iter()
                            .any(|branch| branch.name() == name)
                    });
            if has_branch {
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for snapshot branch {name:?}"
            );
            self.fixture
                .cx
                .executor()
                .timer(std::time::Duration::from_millis(5))
                .await;
        }
    }

    pub(super) async fn wait_for_notice(&mut self, text: &str) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        loop {
            self.fixture.cx.run_until_parked();
            if self.fixture.reported(text) {
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for the notice {text:?}; notices on screen: {:?}",
                notices_on_screen(&mut self.fixture)
            );
            self.fixture
                .cx
                .executor()
                .timer(std::time::Duration::from_millis(20))
                .await;
        }
    }

    pub(super) async fn wait_for_smart_dialog(&mut self) -> Entity<SmartOperationDialog> {
        let mut found = None;
        self.fixture
            .wait_for("the smart checkout dialog", |fixture| {
                found = fixture.workspace.read_with(&fixture.cx, |workspace, cx| {
                    workspace.active_modal::<SmartOperationDialog>(cx)
                });
                found.is_some()
            })
            .await;
        found.expect("the dialog is open")
    }

    pub(super) fn has_smart_dialog(&self) -> bool {
        self.fixture
            .workspace
            .read_with(&self.fixture.cx, |workspace, cx| {
                workspace.active_modal::<SmartOperationDialog>(cx).is_some()
            })
    }

    /// Clicks a rendered button of the smart-operation dialog by its debug selector.
    pub(super) fn click_smart_button(&mut self, selector: &'static str) {
        for _ in 0..20 {
            self.fixture
                .cx
                .update(|window, cx| window.simulate_next_frame(cx));
            self.draw();
            self.fixture.cx.run_until_parked();
            if let Some(bounds) = self.fixture.cx.debug_bounds(selector) {
                self.fixture
                    .cx
                    .simulate_click(bounds.center(), Modifiers::none());
                self.fixture.cx.run_until_parked();
                return;
            }
        }
        panic!(
            "{selector} is rendered; found {:?}",
            self.fixture.cx.debug_bounds_with_prefix("smart-operation-")
        );
    }

    pub(super) fn confirm_dialog(&mut self) {
        self.fixture.cx.dispatch_action(menu::Confirm);
        self.fixture.cx.run_until_parked();
    }

    pub(super) fn assert_popup_closed(&self) {
        let closed = self
            .fixture
            .workspace
            .read_with(&self.fixture.cx, |workspace, cx| {
                workspace.active_modal::<BranchesPopup>(cx).is_none()
            });
        assert!(closed, "the branches popup is closed");
    }
}

pub(super) async fn popup_with_base(cx: &mut TestAppContext) -> (PopupFixture, PathBuf) {
    let directory = real_git_directory(cx, json!({}));
    let root = directory
        .path()
        .canonicalize()
        .expect("the directory exists")
        .join("project");
    initialize_repository(&root).await;
    std::fs::write(root.join("file.txt"), BASE).expect("base file");
    git(&root, &["add", "file.txt"]).await;
    git(&root, &["commit", "-q", "-m", "base"]).await;

    let mut fixture = GitFixture::open(cx, directory).await;
    let repository = fixture.context.repository.clone();
    fixture.cx.run_until_parked();
    let popup = fixture.cx.update(|window, c| {
        c.new(|c| {
            BranchesPopup::new(
                fixture.workspace.downgrade(),
                Some(repository),
                BranchesPopupStyle::Modal,
                window,
                c,
            )
        })
    });
    fixture.cx.run_until_parked();
    (PopupFixture { fixture, popup }, root)
}

pub(super) struct RemotePopup {
    pub(super) other: PathBuf,
}

pub(super) async fn popup_with_remote(
    cx: &mut TestAppContext,
) -> (PopupFixture, PathBuf, RemotePopup) {
    let directory = real_git_directory(cx, json!({}));
    let base = directory
        .path()
        .canonicalize()
        .expect("the directory exists");
    let other = base.join("other");
    let root = base.join("project");
    initialize_repository(&other).await;
    std::fs::write(other.join("file.txt"), BASE).expect("base file");
    git(&other, &["add", "file.txt"]).await;
    git(&other, &["commit", "-q", "-m", "base"]).await;
    git(&base, &["init", "-q", "--bare", "-b", "main", "origin.git"]).await;
    git(&other, &["remote", "add", "origin", "../origin.git"]).await;
    git(&other, &["push", "-q", "-u", "origin", "main"]).await;
    git(&base, &["clone", "-q", "origin.git", "project"]).await;
    configure_identity(&root).await;

    let mut fixture = GitFixture::open(cx, directory).await;
    let repository = fixture.context.repository.clone();
    fixture.cx.run_until_parked();
    let popup = fixture.cx.update(|window, c| {
        c.new(|c| {
            BranchesPopup::new(
                fixture.workspace.downgrade(),
                Some(repository),
                BranchesPopupStyle::Modal,
                window,
                c,
            )
        })
    });
    fixture.cx.run_until_parked();
    (PopupFixture { fixture, popup }, root, RemotePopup { other })
}

pub(super) async fn publish_branch(remote: &RemotePopup, branch: &str, file: &str) {
    git(&remote.other, &["switch", "-q", "-c", branch]).await;
    commit_file(&remote.other, file, file).await;
    git(&remote.other, &["push", "-q", "-u", "origin", branch]).await;
    git(&remote.other, &["switch", "-q", "main"]).await;
}

pub(super) async fn upstream_of(directory: &Path, branch: &str) -> String {
    let reference = format!("refs/heads/{branch}");
    git(
        directory,
        &["for-each-ref", "--format=%(upstream)", &reference],
    )
    .await
}

pub(super) async fn tip(directory: &Path, revision: &str) -> String {
    git(directory, &["rev-parse", revision]).await
}

pub(super) async fn current_branch(directory: &Path) -> String {
    git(directory, &["rev-parse", "--abbrev-ref", "HEAD"]).await
}

pub(super) async fn stashes(directory: &Path) -> String {
    git(directory, &["stash", "list"]).await
}

#[gpui::test]
async fn checkout_of_a_local_branch_from_the_popup_switches_head_and_records_the_previous_branch(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&root, "topic.txt", "topic").await;
    git(&root, &["switch", "-q", "main"]).await;
    fixture.reload().await;

    fixture.open_menu_for_query("topic").await;
    fixture.click_menu_item("Checkout");
    fixture.wait_for_notice("Checked out topic").await;
    fixture.assert_popup_closed();

    assert_eq!(current_branch(&root).await, "topic");
    assert!(root.join("topic.txt").exists());

    fixture.reopen();
    fixture.wait_for_ref_row("topic").await;
    assert_eq!(
        fixture.selected().as_deref(),
        Some("  ref:main"),
        "the branch that was left is preselected; rows: {:?}",
        fixture.rows()
    );
    assert!(fixture.ref_is_current("topic"));
    assert!(!fixture.ref_is_current("main"));
}

#[gpui::test]
async fn checkout_of_a_tag_from_the_popup_detaches_head_at_the_tagged_commit(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["tag", "-a", "v1", "-m", "release"]).await;
    let tagged = tip(&root, "HEAD").await;
    commit_file(&root, "later.txt", "later").await;
    fixture.reload().await;

    fixture
        .open_menu_for_row("section:Tags:closed", "  ref:v1")
        .await;
    fixture.click_menu_item("Checkout");
    fixture.wait_for_notice("Checked out refs/tags/v1").await;
    fixture.assert_popup_closed();

    assert_eq!(current_branch(&root).await, "HEAD");
    assert_eq!(tip(&root, "HEAD").await, tagged);
    assert!(!root.join("later.txt").exists());
}

#[gpui::test]
async fn checkout_tag_or_revision_with_a_short_hash_from_the_popup_detaches_head(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = popup_with_base(cx).await;
    let first = tip(&root, "HEAD").await;
    commit_file(&root, "later.txt", "later").await;
    fixture.reload().await;

    fixture.open_in_modal_layer();
    fixture.set_query("Checkout Tag or Revision");
    fixture
        .wait_for_query_rows("Checkout Tag or Revision")
        .await;
    fixture.press_enter();
    let short = &first[..8];
    fixture.fixture.cx.simulate_input(short);
    fixture.confirm_dialog();
    fixture
        .wait_for_notice(&format!("Checked out {short}"))
        .await;
    fixture.assert_popup_closed();

    assert_eq!(current_branch(&root).await, "HEAD");
    assert_eq!(tip(&root, "HEAD").await, first);
}

#[gpui::test]
async fn checkout_tag_or_revision_with_a_tag_name_from_the_popup_detaches_head(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["tag", "v9"]).await;
    let tagged = tip(&root, "HEAD").await;
    commit_file(&root, "later.txt", "later").await;
    fixture.reload().await;

    fixture.open_in_modal_layer();
    fixture.set_query("Checkout Tag or Revision");
    fixture
        .wait_for_query_rows("Checkout Tag or Revision")
        .await;
    fixture.press_enter();
    fixture.fixture.cx.simulate_input("v9");
    fixture.confirm_dialog();
    fixture.wait_for_notice("Checked out v9").await;
    fixture.assert_popup_closed();

    assert_eq!(current_branch(&root).await, "HEAD");
    assert_eq!(tip(&root, "HEAD").await, tagged);
    assert!(!root.join("later.txt").exists());
}

#[gpui::test]
async fn checkout_tag_or_revision_with_an_unknown_name_from_the_popup_keeps_head_and_shows_the_error(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = popup_with_base(cx).await;
    let head = tip(&root, "HEAD").await;

    fixture.open_in_modal_layer();
    fixture.set_query("Checkout Tag or Revision");
    fixture
        .wait_for_query_rows("Checkout Tag or Revision")
        .await;
    fixture.press_enter();
    fixture.fixture.cx.simulate_input("nothing-here");
    fixture.confirm_dialog();
    fixture
        .wait_for_notice("Could not checkout nothing-here")
        .await;
    fixture.assert_popup_closed();

    assert_eq!(current_branch(&root).await, "main");
    assert_eq!(tip(&root, "HEAD").await, head);
}

pub(super) async fn colliding_setup(cx: &mut TestAppContext) -> (PopupFixture, PathBuf) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    std::fs::write(root.join("file.txt"), FIRST_LINE_CHANGED).expect("topic file");
    git(&root, &["add", "file.txt"]).await;
    git(&root, &["commit", "-q", "-m", "topic edit"]).await;
    git(&root, &["switch", "-q", "main"]).await;
    std::fs::write(root.join("file.txt"), LAST_LINE_CHANGED).expect("local file");
    fixture.reload().await;
    (fixture, root)
}

#[gpui::test]
async fn a_colliding_checkout_from_the_popup_carries_the_change_when_answered_with_stash(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = colliding_setup(cx).await;

    fixture.open_menu_for_query("topic").await;
    fixture.click_menu_item("Checkout");
    fixture.wait_for_smart_dialog().await;
    fixture.click_smart_button("smart-operation-smart");
    fixture.wait_for_notice("Checked out topic").await;
    fixture.assert_popup_closed();

    assert_eq!(current_branch(&root).await, "topic");
    assert_eq!(read_file(root.join("file.txt")), BOTH_ENDS_CHANGED);
    assert_eq!(stashes(&root).await, "");
}

#[gpui::test]
async fn force_checkout_from_the_popup_discards_the_colliding_change(cx: &mut TestAppContext) {
    let (mut fixture, root) = colliding_setup(cx).await;

    fixture.open_menu_for_query("topic").await;
    fixture.click_menu_item("Checkout");
    fixture.wait_for_smart_dialog().await;
    fixture.click_smart_button("smart-operation-force");
    fixture.wait_for_notice("Checked out topic").await;
    fixture.assert_popup_closed();

    assert_eq!(current_branch(&root).await, "topic");
    assert_eq!(read_file(root.join("file.txt")), FIRST_LINE_CHANGED);
    assert_eq!(stashes(&root).await, "");
}

#[gpui::test]
async fn declining_a_colliding_checkout_from_the_popup_leaves_branch_and_change_alone(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = colliding_setup(cx).await;

    fixture.open_menu_for_query("topic").await;
    fixture.click_menu_item("Checkout");
    fixture.wait_for_smart_dialog().await;
    fixture.click_smart_button("smart-operation-decline");
    fixture.fixture.cx.run_until_parked();
    fixture.fixture.cx.run_until_parked();

    assert_eq!(current_branch(&root).await, "main");
    assert_eq!(read_file(root.join("file.txt")), LAST_LINE_CHANGED);
    assert_eq!(stashes(&root).await, "");
    assert!(!fixture.has_smart_dialog());
    fixture.assert_popup_closed();
}

#[gpui::test]
async fn new_branch_from_the_current_branch_in_the_popup_starts_at_head_with_the_change(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = popup_with_base(cx).await;
    let head = tip(&root, "HEAD").await;
    std::fs::write(root.join("file.txt"), LAST_LINE_CHANGED).expect("local file");
    fixture.reload().await;

    fixture.open_in_modal_layer();
    fixture.set_query("New Branch");
    fixture.wait_for_query_rows("New Branch").await;
    fixture.press_enter();
    fixture.fixture.cx.simulate_input("feature");
    fixture.confirm_dialog();
    fixture
        .wait_for_notice("Checked out new branch feature from HEAD")
        .await;
    fixture.assert_popup_closed();

    assert_eq!(current_branch(&root).await, "feature");
    assert_eq!(tip(&root, "HEAD").await, head);
    assert_eq!(read_file(root.join("file.txt")), LAST_LINE_CHANGED);

    fixture.reopen();
    fixture.wait_for_ref_row("feature").await;
    assert!(
        fixture.ref_is_current("feature"),
        "rows: {:?}",
        fixture.rows()
    );
}

#[gpui::test]
async fn new_branch_from_a_chosen_branch_in_the_popup_starts_at_that_branch(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["switch", "-q", "-c", "topic2"]).await;
    commit_file(&root, "topic2.txt", "topic2").await;
    git(&root, &["switch", "-q", "main"]).await;
    let topic_tip = tip(&root, "topic2").await;
    fixture.reload().await;

    fixture.open_menu_for_query("topic2").await;
    fixture.click_menu_item("New Branch from 'topic2'…");
    fixture.fixture.cx.simulate_input("copy");
    let checkout = fixture
        .fixture
        .cx
        .debug_bounds("NEW_BRANCH_CHECKOUT")
        .expect("the checkout option is rendered");
    fixture
        .fixture
        .cx
        .simulate_click(checkout.center(), Modifiers::none());
    fixture.fixture.cx.run_until_parked();
    fixture.confirm_dialog();
    fixture.wait_for_notice("Branch copy was created").await;
    fixture.assert_popup_closed();

    assert_eq!(current_branch(&root).await, "main");
    assert_eq!(tip(&root, "copy").await, topic_tip);
}

#[gpui::test]
async fn a_taken_new_branch_name_in_the_popup_shows_the_error_and_creates_nothing(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["switch", "-q", "-c", "taken"]).await;
    commit_file(&root, "taken.txt", "taken").await;
    git(&root, &["switch", "-q", "main"]).await;
    let taken_tip = tip(&root, "taken").await;
    fixture.reload().await;

    fixture.open_in_modal_layer();
    fixture.set_query("New Branch");
    fixture.wait_for_query_rows("New Branch").await;
    fixture.press_enter();
    fixture.fixture.cx.simulate_input("taken");
    fixture.confirm_dialog();
    fixture.wait_for_input_error().await;

    assert!(
        fixture
            .fixture
            .cx
            .debug_bounds("INPUT_FIELD_ERROR")
            .is_some(),
        "the taken name shows its error in the dialog"
    );
    assert_eq!(tip(&root, "taken").await, taken_tip);
    assert_eq!(current_branch(&root).await, "main");
}

#[gpui::test]
async fn a_new_branch_name_colliding_with_a_branch_folder_in_the_popup_shows_the_error(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["branch", "-q", "feature/a"]).await;
    fixture.reload().await;

    fixture.open_in_modal_layer();
    fixture.set_query("New Branch");
    fixture.wait_for_query_rows("New Branch").await;
    fixture.press_enter();
    fixture.fixture.cx.simulate_input("feature");
    fixture.confirm_dialog();

    assert_eq!(
        git(
            &root,
            &["for-each-ref", "--format=%(refname)", "refs/heads/feature"]
        )
        .await,
        "refs/heads/feature/a",
        "no branch named feature was created beside feature/a"
    );

    assert_eq!(current_branch(&root).await, "main");
    fixture.wait_for_input_error().await;
    assert!(
        fixture
            .fixture
            .cx
            .debug_bounds("INPUT_FIELD_ERROR")
            .is_some(),
        "the folder collision shows its error in the dialog"
    );
}

#[gpui::test]
async fn checkout_and_rebase_from_the_popup_rebases_the_branch_onto_current(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&root, "topic.txt", "topic").await;
    git(&root, &["switch", "-q", "main"]).await;
    commit_file(&root, "main.txt", "main").await;
    let main_tip = tip(&root, "main").await;
    fixture.reload().await;

    fixture.open_menu_for_query("topic").await;
    fixture.click_menu_item("Checkout and Rebase onto 'main'");
    fixture
        .wait_for_notice("Checked out topic and rebased it on main")
        .await;
    fixture.assert_popup_closed();

    assert_eq!(current_branch(&root).await, "topic");
    assert_eq!(tip(&root, "HEAD~1").await, main_tip);
    assert_eq!(tip(&root, "main").await, main_tip);
    assert!(root.join("topic.txt").exists());
}

#[gpui::test]
async fn checkout_of_a_remote_branch_from_the_popup_creates_a_local_branch_tracking_it(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root, remote) = popup_with_remote(cx).await;
    publish_branch(&remote, "topic", "topic.txt").await;
    git(&root, &["fetch", "-q", "origin"]).await;
    fixture.wait_for_snapshot_branch("origin/topic").await;
    fixture.reload().await;
    fixture.open_menu_for_query("topic").await;
    fixture.click_menu_item_settled("Checkout");
    fixture
        .wait_for_notice("Checked out new branch topic from origin/topic")
        .await;
    fixture.assert_popup_closed();

    assert_eq!(current_branch(&root).await, "topic");
    assert_eq!(
        upstream_of(&root, "topic").await,
        "refs/remotes/origin/topic"
    );
    assert_eq!(tip(&root, "HEAD").await, tip(&root, "origin/topic").await);
    assert!(root.join("topic.txt").exists());
}

#[gpui::test]
async fn checkout_and_update_from_the_popup_switches_and_takes_the_incoming_commits(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root, remote) = popup_with_remote(cx).await;
    publish_branch(&remote, "topic", "topic.txt").await;
    git(&root, &["fetch", "-q", "origin"]).await;
    git(&root, &["branch", "-q", "--track", "topic", "origin/topic"]).await;
    git(&remote.other, &["switch", "-q", "topic"]).await;
    commit_file(&remote.other, "newer.txt", "newer").await;
    git(&remote.other, &["push", "-q", "origin", "topic"]).await;
    git(&remote.other, &["switch", "-q", "main"]).await;
    git(&root, &["fetch", "-q", "origin"]).await;
    let remote_tip = tip(&remote.other, "topic").await;
    fixture.reload().await;

    fixture.open_menu_for_query("topic").await;
    fixture.click_menu_item_settled("Checkout and Update");
    fixture
        .wait_for_notice("Updated topic from origin/topic")
        .await;
    fixture.assert_popup_closed();

    assert_eq!(current_branch(&root).await, "topic");
    assert_eq!(tip(&root, "HEAD").await, remote_tip);
    assert!(root.join("newer.txt").exists());
}
