//! Compare, working-tree diff, commit, worktree and disabled entries of the branches popup,
//! driven the way a user drives them over a real repository: open the popup, search for a row,
//! open its menu, click the entry, then check the tab or dialog the user sees and the real
//! repository afterwards.
//!
//! The underlying git operations are covered by `branch_operations/scenario_tests.rs` and the
//! compare view by `operation_tests.rs`; these tests prove the popup wiring reaches them with
//! the right ref, and that disabled entries refuse both the mouse and Enter without closing
//! the popup.

use gpui::{AppContext as _, Entity, Focusable as _, Modifiers, TestAppContext};
use project::git_store::diff_buffer_list::DiffBase;
use workspace::Item as _;

use super::checkout_outcomes::{PopupFixture, popup_with_base, popup_with_remote, tip};
use crate::branch_diff::BranchDiff;
use crate::branch_operations::compare_view::{CompareSide, CompareView};
use crate::branch_operations::operation_tests::{
    GitFixture, commit_file, git, initialize_repository, real_git_directory, trust_all_worktrees,
};
use crate::branch_refs::RefTarget;
use crate::branches_popup::ref_menu::{
    DETACHED_HEAD_REBASE_TOOLTIP, EMPTY_REPOSITORY_TOOLTIP, FETCH_IN_PROGRESS_TOOLTIP,
    MenuItemPlan, PROTECTED_BRANCH_DELETE_TOOLTIP,
};
use crate::commit_modal::CommitModal;
use crate::git_panel::GitPanel;
use fs::RealFs;
use serde_json::json;

const COMMIT_BUTTON: &str = "commit-modal-commit-button";

fn repo_refs(fixture: &PopupFixture, target: &RefTarget) -> Vec<(String, bool, Option<String>)> {
    fixture
        .picker()
        .read_with(&fixture.fixture.cx, |picker, cx| {
            picker
                .delegate
                .menu_plan_for(target, cx)
                .into_iter()
                .filter_map(|planned| match planned {
                    MenuItemPlan::Item(item) => Some((item.label, item.enabled, item.tooltip)),
                    MenuItemPlan::Submenu { .. } | MenuItemPlan::Separator => None,
                })
                .collect()
        })
}

fn item_for<'a>(
    plan: &'a [(String, bool, Option<String>)],
    label: &str,
) -> &'a (String, bool, Option<String>) {
    plan.iter()
        .find(|(entry, _, _)| entry == label)
        .unwrap_or_else(|| panic!("{label:?} is offered; plan: {plan:?}"))
}

fn menu_is_open(fixture: &PopupFixture) -> bool {
    fixture
        .picker()
        .read_with(&fixture.fixture.cx, |picker, cx| {
            picker.delegate.has_another_open_menu_for_tests(cx)
        })
}

fn popup_is_modal_open(fixture: &PopupFixture) -> bool {
    fixture
        .fixture
        .workspace
        .read_with(&fixture.fixture.cx, |workspace, cx| {
            workspace
                .active_modal::<crate::branches_popup::BranchesPopup>(cx)
                .is_some()
        })
}

fn deployed_menu(fixture: &PopupFixture) -> Entity<ui::ContextMenu> {
    let picker = fixture.picker();
    picker.read_with(&fixture.fixture.cx, |picker, _| {
        picker
            .delegate
            .rows()
            .iter()
            .find_map(|row| match row {
                crate::branches_popup::rows::PopupRow::Ref(entry) => {
                    entry.menu_handle.deployed_menu()
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("a ref menu is deployed"))
    })
}

/// Focuses the deployed ref menu, selects the entry with this label, and sends
/// a real Enter keystroke to it. Keyboard navigation in the menu only ever
/// lands on enabled entries, so the selection is placed the way a stray Enter
/// after a rebuild would find it: on the disabled entry itself.
fn press_enter_on_entry(fixture: &mut PopupFixture, label: &str) {
    fixture.fixture.cx.update(|_, cx| {
        cx.bind_keys([gpui::KeyBinding::new("enter", menu::Confirm, None)]);
    });
    let menu = deployed_menu(fixture);
    menu.update_in(&mut fixture.fixture.cx, |menu, window, cx| {
        ui::select_item_matching(menu, label, cx);
        let handle = menu.focus_handle(cx);
        window.focus(&handle, cx);
    });
    fixture.fixture.cx.run_until_parked();
    let selected = menu.read_with(&fixture.fixture.cx, |menu, _| menu.selected_index());
    assert!(
        selected.is_some(),
        "the disabled entry {label:?} is selected before Enter"
    );
    fixture.fixture.cx.simulate_keystrokes("enter");
    fixture.fixture.cx.run_until_parked();
}

fn branch_diff_files_from(
    _workspace: &Entity<workspace::Workspace>,
    cx: &gpui::TestAppContext,
    diff: &Entity<BranchDiff>,
) -> Vec<String> {
    let _ = _workspace;
    diff.read_with(cx, |diff, cx| {
        let editor = diff.editor(cx).read(cx).rhs_editor().clone();
        let snapshot = editor.read(cx).buffer().read(cx).snapshot(cx);
        let mut files: Vec<String> = snapshot
            .buffers_with_paths()
            .map(|(_, path_key)| path_key.path.as_unix_str().to_string())
            .collect();
        files.sort();
        files.dedup();
        files
    })
}

async fn add_git_panel(fixture: &mut PopupFixture) {
    fixture
        .fixture
        .workspace
        .update_in(&mut fixture.fixture.cx, |workspace, window, cx| {
            let panel = GitPanel::new_test(workspace, window, cx);
            workspace.add_panel(panel, window, cx);
        });
    fixture
        .fixture
        .cx
        .executor()
        .advance_clock(std::time::Duration::from_millis(200));
    fixture.fixture.cx.run_until_parked();
}

fn set_real_fs(fixture: &mut PopupFixture) {
    let executor = fixture.fixture.cx.executor();
    fixture.fixture.cx.update(|_, cx| {
        <dyn fs::Fs>::set_global(RealFs::new(None, executor), cx);
    });
}

fn panel_of(fixture: &PopupFixture) -> Entity<GitPanel> {
    fixture
        .fixture
        .workspace
        .read_with(&fixture.fixture.cx, |workspace, cx| {
            workspace.panel::<GitPanel>(cx)
        })
        .expect("the Git panel is open")
}

async fn wait_for_commit_modal(fixture: &mut PopupFixture) -> Entity<CommitModal> {
    let mut found = None;
    fixture
        .fixture
        .wait_for("the commit dialog", |f| {
            f.cx.update(|window, _| window.refresh());
            found = f.workspace.read_with(&f.cx, |workspace, cx| {
                workspace.active_modal::<CommitModal>(cx)
            });
            found.is_some() && f.cx.debug_bounds(COMMIT_BUTTON).is_some()
        })
        .await;
    found.expect("the commit dialog is open")
}

async fn type_commit_message(fixture: &mut PopupFixture, message: &str) {
    let panel = panel_of(fixture);
    fixture
        .fixture
        .wait_for("the commit buffer", |f| {
            panel.read_with(&f.cx, |panel, cx| {
                panel
                    .active_repository
                    .as_ref()
                    .and_then(|repository| repository.read(cx).commit_message_buffer().cloned())
                    .is_some_and(|buffer| buffer == panel.commit_message.buffer().clone())
            })
        })
        .await;
    fixture.fixture.cx.run_until_parked();
    panel.update(&mut fixture.fixture.cx, |panel, cx| {
        panel
            .commit_message
            .buffer()
            .clone()
            .update(cx, |buffer, cx| buffer.set_text(message, cx));
    });
    fixture.fixture.cx.run_until_parked();
}

async fn click_commit_button(fixture: &mut PopupFixture) {
    fixture
        .fixture
        .wait_for("the commit button", |f| {
            f.cx.update(|window, _| window.refresh());
            f.cx.debug_bounds(COMMIT_BUTTON).is_some()
        })
        .await;
    let bounds = fixture
        .fixture
        .cx
        .debug_bounds(COMMIT_BUTTON)
        .expect("the commit button is rendered");
    fixture
        .fixture
        .cx
        .simulate_click(bounds.center(), Modifiers::none());
    fixture.fixture.cx.run_until_parked();
}

async fn wait_for_panel_idle(fixture: &mut PopupFixture) {
    fixture
        .fixture
        .wait_for("the commit to finish", |f| {
            f.workspace.read_with(&f.cx, |workspace, cx| {
                workspace.active_modal::<CommitModal>(cx).is_none()
            })
        })
        .await;
}

// ---- Compare with 'x' -----------------------------------------------------------

#[gpui::test]
async fn compare_with_current_from_the_popup_opens_a_tab_with_each_sides_commits(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&root, "topic.txt", "topic").await;
    git(&root, &["switch", "-q", "main"]).await;
    commit_file(&root, "main.txt", "main").await;
    let topic_tip = tip(&root, "topic").await;
    let main_tip = tip(&root, "main").await;
    fixture.reload().await;

    fixture.open_menu_for_query("topic").await;
    fixture.click_menu_item("Compare with 'main'");
    fixture.assert_popup_closed();

    let mut view_found = None;
    fixture
        .fixture
        .wait_for("the compare tab", |f| {
            view_found = f.workspace.read_with(&f.cx, |workspace, cx| {
                workspace.items_of_type::<CompareView>(cx).next()
            });
            view_found.is_some()
        })
        .await;
    let view = view_found.expect("the compare tab is open");
    view.read_with(&fixture.fixture.cx, |view, _| {
        assert_eq!(view.refs().selected_label.as_ref(), "topic");
        assert_eq!(view.refs().selected_revision, "refs/heads/topic");
        assert_eq!(view.refs().current_label.as_ref(), "main");
        assert_eq!(view.refs().current_revision, "refs/heads/main");
        assert_eq!(view.refs().tab_title().as_ref(), "Compare topic and main");
    });

    fixture
        .fixture
        .wait_for("both commit lists to load", |f| {
            let picked = view.update(&mut f.cx, |view, cx| {
                view.select_commit(CompareSide::SelectedOnly, 0, cx);
                view.select_commit(CompareSide::CurrentOnly, 0, cx);
                view.selected_commit(CompareSide::SelectedOnly)
                    .zip(view.selected_commit(CompareSide::CurrentOnly))
            });
            picked.is_some()
        })
        .await;

    let (selected, current) = view.read_with(&fixture.fixture.cx, |view, _cx| {
        (
            view.selected_commit(CompareSide::SelectedOnly)
                .map(|oid| oid.to_string()),
            view.selected_commit(CompareSide::CurrentOnly)
                .map(|oid| oid.to_string()),
        )
    });
    assert_eq!(selected.as_deref(), Some(topic_tip.as_str()));
    assert_eq!(current.as_deref(), Some(main_tip.as_str()));
    let selected_changes: Vec<String> = view.read_with(&fixture.fixture.cx, |view, cx| {
        view.changes_browser(CompareSide::SelectedOnly)
            .read(cx)
            .commits()
            .iter()
            .map(|oid| oid.to_string())
            .collect()
    });
    assert_eq!(selected_changes, vec![topic_tip]);
    assert_eq!(tip(&root, "HEAD").await, main_tip, "HEAD did not move");
}

// ---- Show Diff with Working Tree ------------------------------------------------

#[gpui::test]
async fn show_diff_with_working_tree_from_the_popup_opens_the_working_tree_diff(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&root, "topic.txt", "topic").await;
    git(&root, &["switch", "-q", "main"]).await;
    std::fs::write(root.join("local.txt"), "local").expect("local file");
    fixture.reload().await;

    fixture.open_menu_for_query("topic").await;
    fixture.click_menu_item("Show Diff with Working Tree");
    fixture.assert_popup_closed();

    let mut found = None;
    fixture
        .fixture
        .wait_for("the working tree diff tab", |f| {
            found = f.workspace.read_with(&f.cx, |workspace, cx| {
                workspace.items_of_type::<BranchDiff>(cx).next()
            });
            found.is_some()
        })
        .await;
    let diff = found.expect("the working tree diff tab is open");
    {
        let files_are_there = |f: &mut crate::branch_operations::operation_tests::GitFixture| {
            f.cx.run_until_parked();
            !branch_diff_files_from(&f.workspace, &f.cx, &diff).is_empty()
        };
        fixture
            .fixture
            .wait_for("the working tree files", files_are_there)
            .await;
    }
    diff.read_with(&fixture.fixture.cx, |diff, cx| {
        match diff.diff_base(cx) {
            DiffBase::WorkingTree { base_ref } => {
                assert_eq!(base_ref.as_ref(), "refs/heads/topic");
            }
            other => panic!("the diff is based on the working tree, got {other:?}"),
        }
        assert_eq!(
            diff.tab_content_text(0, cx).as_ref(),
            "Changes Between topic and Current Working Tree"
        );
    });
    let files = branch_diff_files_from(&fixture.fixture.workspace, &fixture.fixture.cx, &diff);
    assert!(
        files.iter().any(|file| file.ends_with("topic.txt")),
        "the topic-only file is in the diff: {files:?}"
    );
    assert!(
        files.iter().any(|file| file.ends_with("local.txt")),
        "the uncommitted file is in the diff: {files:?}"
    );
    assert_eq!(tip(&root, "HEAD").await, tip(&root, "main").await);
}

// ---- Commit… --------------------------------------------------------------------

/// Two repositories in one project, `other` active: a popup opened for the
/// first must commit there, not in the active one.
async fn popup_with_base_and_other_active(
    cx: &mut TestAppContext,
) -> (PopupFixture, std::path::PathBuf, std::path::PathBuf) {
    let directory = real_git_directory(cx, json!({}));
    let base = directory
        .path()
        .canonicalize()
        .expect("the directory exists");
    let root = base.join("project");
    let other_root = base.join("other");
    initialize_repository(&root).await;
    std::fs::write(root.join("file.txt"), "base\n").expect("base file");
    git(&root, &["add", "file.txt"]).await;
    git(&root, &["commit", "-q", "-m", "base"]).await;
    initialize_repository(&other_root).await;
    std::fs::write(other_root.join("file.txt"), "other\n").expect("other file");
    git(&other_root, &["add", "file.txt"]).await;
    git(&other_root, &["commit", "-q", "-m", "base"]).await;

    let mut fixture = GitFixture::open(cx, directory).await;
    let project = fixture
        .workspace
        .read_with(&fixture.cx, |workspace, _| workspace.project().clone());
    project
        .update(&mut fixture.cx, |project, cx| {
            project.find_or_create_worktree(&other_root, true, cx)
        })
        .await
        .expect("the second worktree is added");
    trust_all_worktrees(&project, &mut fixture.cx);
    fixture.cx.run_until_parked();
    fixture
        .wait_for("the second repository to load", |f| {
            f.workspace.read_with(&f.cx, |workspace, cx| {
                workspace
                    .project()
                    .read(cx)
                    .repositories(cx)
                    .values()
                    .any(|repository| {
                        repository.read(cx).work_directory_abs_path.as_ref() == other_root
                    })
            })
        })
        .await;
    let other = project
        .read_with(&fixture.cx, |project, cx| {
            project
                .repositories(cx)
                .values()
                .find(|repository| {
                    repository.read(cx).work_directory_abs_path.as_ref() == other_root
                })
                .cloned()
        })
        .expect("the second repository is loaded");
    other.update(&mut fixture.cx, |repository, cx| {
        repository.set_as_active_repository(cx)
    });
    fixture.cx.run_until_parked();
    let active = project
        .read_with(&fixture.cx, |project, cx| project.active_repository(cx))
        .expect("a repository is active");
    assert_eq!(active.entity_id(), other.entity_id());

    let repository = fixture.context.repository.clone();
    let popup = fixture.cx.update(|window, c| {
        c.new(|c| {
            crate::branches_popup::BranchesPopup::new(
                fixture.workspace.downgrade(),
                Some(repository),
                crate::branches_popup::BranchesPopupStyle::Modal,
                window,
                c,
            )
        })
    });
    fixture.cx.run_until_parked();
    (PopupFixture { fixture, popup }, root, other_root)
}

#[gpui::test]
async fn commit_from_the_popup_opens_the_commit_dialog_and_commits(cx: &mut TestAppContext) {
    let (mut fixture, root, other_root) = popup_with_base_and_other_active(cx).await;
    let other_head_before = tip(&other_root, "HEAD").await;
    std::fs::write(root.join("file.txt"), "changed by popup test\n").expect("change file");
    std::fs::write(
        other_root.join("file.txt"),
        "changed in the other repository\n",
    )
    .expect("change the other file");
    fixture.reload().await;
    set_real_fs(&mut fixture);
    assert_ne!(
        fixture
            .fixture
            .workspace
            .read_with(&fixture.fixture.cx, |workspace, cx| {
                workspace
                    .project()
                    .read(cx)
                    .active_repository(cx)
                    .map(|repository| repository.entity_id())
            }),
        Some(fixture.fixture.context.repository.entity_id()),
        "the active repository is the other one, not the popup's"
    );
    {
        let project = fixture
            .fixture
            .workspace
            .read_with(&fixture.fixture.cx, |workspace, _| {
                workspace.project().clone()
            });
        project.read_with(&fixture.fixture.cx, |project, _| {
            for name in ["Git Commit", "Git Commit Message"] {
                let config = language::LanguageConfig {
                    name: name.into(),
                    ..Default::default()
                };
                project
                    .languages()
                    .add(std::sync::Arc::new(language::Language::new(config, None)));
            }
        });
    }
    fixture.fixture.cx.run_until_parked();
    add_git_panel(&mut fixture).await;
    fixture.fixture.cx.run_until_parked();
    {
        let panel = panel_of(&fixture);
        fixture
            .fixture
            .wait_for("the changed files", |f| {
                panel.read_with(&f.cx, |panel, _| panel.changes.entries().len() == 1)
            })
            .await;
    }
    fixture.open_in_modal_layer();
    fixture.set_query("Commit");
    fixture.wait_for_query_rows("Commit").await;
    let row = fixture
        .selected()
        .unwrap_or_else(|| panic!("search selects Commit…; rows: {:?}", fixture.rows()));
    assert!(row.contains("Commit"), "rows: {:?}", fixture.rows());
    fixture.select_row(&row);
    fixture.press_enter();
    fixture.assert_popup_closed();
    let _modal = wait_for_commit_modal(&mut fixture).await;
    type_commit_message(&mut fixture, "From the branches popup").await;
    click_commit_button(&mut fixture).await;
    wait_for_panel_idle(&mut fixture).await;

    assert_eq!(
        tip(&other_root, "HEAD").await,
        other_head_before,
        "the commit did not land in the active repository"
    );
    assert_eq!(
        git(&root, &["log", "-1", "--format=%s"]).await,
        "From the branches popup"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("file.txt"))
            .expect("the file is readable")
            .trim(),
        "changed by popup test"
    );
    let dialog_open = fixture
        .fixture
        .workspace
        .read_with(&fixture.fixture.cx, |workspace, cx| {
            workspace.active_modal::<CommitModal>(cx).is_some()
        });
    assert!(!dialog_open, "a successful commit closes the dialog");
}

// ---- Open Worktree --------------------------------------------------------------

#[gpui::test]
async fn open_worktree_from_the_popup_switches_the_project_to_the_linked_worktree(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&root, "topic.txt", "topic").await;
    git(&root, &["switch", "-q", "main"]).await;
    let linked = root
        .parent()
        .expect("the linked worktree lives beside the project")
        .join("linked");
    git(
        &root,
        &[
            "worktree",
            "add",
            "-q",
            linked.to_str().expect("the path is text"),
            "topic",
        ],
    )
    .await;
    fixture.reload().await;

    set_real_fs(&mut fixture);
    fixture.open_menu_for_query("topic").await;
    let windows_before = fixture.fixture.cx.update(|_, cx| cx.windows().len());
    fixture.click_menu_item("Open Worktree…");
    fixture.assert_popup_closed();
    fixture
        .fixture
        .wait_for("the project to switch to the linked worktree", |f| {
            let handles = f.cx.update(|_, cx| cx.windows());
            handles.iter().any(|handle| {
                handle
                    .downcast::<workspace::MultiWorkspace>()
                    .map(|window| {
                        window
                            .read_with(&f.cx, |multi, cx| {
                                multi.workspaces().any(|workspace| {
                                    workspace
                                        .read(cx)
                                        .root_paths(cx)
                                        .iter()
                                        .any(|path| path.as_ref() == linked.as_path())
                                })
                            })
                            .expect("the MultiWorkspace window is still open")
                    })
                    .unwrap_or(false)
            })
        })
        .await;

    assert_eq!(
        fixture.fixture.cx.update(|_, cx| cx.windows().len()),
        windows_before,
        "Open Worktree… never opens a window"
    );
    assert_eq!(
        git(&linked, &["rev-parse", "--abbrev-ref", "HEAD"]).await,
        "topic"
    );
    assert!(linked.join("topic.txt").exists());
    assert_eq!(
        git(&root, &["rev-parse", "--abbrev-ref", "HEAD"]).await,
        "main"
    );
}

// ---- New Worktree from 'x'… : a path that exists already ------------------------

#[gpui::test]
async fn new_worktree_from_a_branch_to_an_existing_folder_shows_the_error_and_creates_nothing(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&root, "topic.txt", "topic").await;
    git(&root, &["switch", "-q", "main"]).await;
    let head_before = tip(&root, "HEAD").await;
    fixture.reload().await;

    fixture.open_menu_for_query("topic").await;
    fixture.click_menu_item("New Worktree from 'topic'…");
    fixture.assert_popup_closed();

    let mut form = None;
    fixture
        .fixture
        .wait_for("the new worktree dialog", |f| {
            form = f.workspace.read_with(&f.cx, |workspace, cx| {
                workspace
                    .active_modal::<git_ui_core::worktree_dialog::NewWorktreeModal>(cx)
                    .map(|modal| modal.read(cx).form().clone())
            });
            form.is_some()
        })
        .await;
    let form = form.expect("the New Worktree dialog is open");

    fixture
        .fixture
        .wait_for("the dialog to propose the folder", |f| {
            form.read_with(&f.cx, |form, cx| {
                form.folder_name(cx) == "topic" && form.worktree_path(cx).is_some()
            })
        })
        .await;
    let (requested_path, folder) = form.read_with(&fixture.fixture.cx, |form, cx| {
        (form.worktree_path(cx), form.folder_name(cx))
    });
    let requested = requested_path.expect("the dialog proposes a folder");
    assert_eq!(folder, "topic");
    std::fs::create_dir_all(&requested).expect("the folder is created by hand");
    std::fs::write(requested.join("keep.txt"), "keep").expect("a file is put in the folder");

    // Re-enter the folder name so the form re-checks the now-existing path.
    {
        let editor = form.read_with(&fixture.fixture.cx, |form, _| {
            form.folder_name_editor().clone()
        });
        fixture.fixture.cx.update(|window, cx| {
            editor.update(cx, |editor, cx| {
                editor.set_text("topic", window, cx);
            });
        });
        fixture.fixture.cx.run_until_parked();
    }
    fixture
        .fixture
        .wait_for("the existing folder to be reported", |f| {
            form.read_with(&f.cx, |form, cx| {
                form.shown_location_problem(cx)
                    .is_some_and(|problem| problem.contains("already exists"))
            })
        })
        .await;

    let (shown, request_error) = form.read_with(&fixture.fixture.cx, |form, cx| {
        (form.shown_location_problem(cx), form.request(cx).err())
    });
    let expected = format!("{} already exists and is not empty", requested.display());
    assert_eq!(shown.as_deref(), Some(expected.as_str()));
    assert_eq!(request_error.as_deref(), Some(expected.as_str()));

    let dialog_open = fixture
        .fixture
        .workspace
        .read_with(&fixture.fixture.cx, |workspace, cx| {
            workspace
                .active_modal::<git_ui_core::worktree_dialog::NewWorktreeModal>(cx)
                .is_some()
        });
    assert!(dialog_open, "the dialog stays open on the error");
    assert_eq!(tip(&root, "HEAD").await, head_before);
    assert_eq!(
        git(&root, &["worktree", "list", "--porcelain"])
            .await
            .matches("worktree ")
            .count(),
        1,
        "no second worktree was created"
    );
    assert!(
        requested.join("keep.txt").exists(),
        "the existing folder is untouched"
    );
}

// ---- Disabled entries -----------------------------------------------------------

#[gpui::test]
async fn detached_head_disables_rebase_and_click_and_enter_change_nothing(cx: &mut TestAppContext) {
    let (mut fixture, root, _remote) = popup_with_remote(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&root, "topic.txt", "topic").await;
    git(&root, &["switch", "-q", "--detach", "HEAD"]).await;
    fixture.reload().await;
    let head_before = tip(&root, "HEAD").await;

    fixture.wait_for_remote_names().await;
    {
        let picker = fixture.picker();
        fixture
            .fixture
            .wait_for("the detached HEAD in the popup data", |f| {
                picker.read_with(&f.cx, |picker, _| {
                    picker.delegate.data.current_branch.is_none()
                })
            })
            .await;
    }
    let target = RefTarget::local("topic");
    let plan = repo_refs(&fixture, &target);
    let short = head_before[..8].to_string();
    let rebase_label = format!("Rebase '{short}' onto 'topic'");
    let rebase = item_for(&plan, &rebase_label);
    assert!(!rebase.1, "Rebase is disabled in a detached HEAD: {plan:?}");
    assert_eq!(rebase.2.as_deref(), Some(DETACHED_HEAD_REBASE_TOOLTIP));
    assert!(
        item_for(&plan, &format!("Merge 'topic' into '{short}'")).1,
        "Merge into a detached HEAD stays enabled: {plan:?}"
    );

    fixture.open_menu_for_query("topic").await;
    fixture.click_menu_item(&rebase_label);
    fixture.fixture.cx.run_until_parked();
    assert!(
        menu_is_open(&fixture),
        "clicking a disabled entry keeps the menu open"
    );
    assert!(popup_is_modal_open(&fixture), "the popup stays open");
    assert_eq!(tip(&root, "HEAD").await, head_before);
    assert_eq!(
        git(&root, &["rev-parse", "--abbrev-ref", "HEAD"]).await,
        "HEAD"
    );

    press_enter_on_entry(&mut fixture, &rebase_label);
    assert!(
        menu_is_open(&fixture),
        "Enter on a disabled entry keeps the menu open"
    );
    assert!(popup_is_modal_open(&fixture), "the popup stays open");
    assert_eq!(tip(&root, "HEAD").await, head_before);
}

#[gpui::test]
async fn protected_remote_branch_delete_is_disabled_and_click_and_enter_do_nothing(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root, _remote) = popup_with_remote(cx).await;
    fixture.reload().await;
    let head_before = tip(&root, "HEAD").await;
    let remote_before = git(&root, &["rev-parse", "refs/remotes/origin/main"]).await;

    let target = RefTarget::remote("origin/main");
    let plan = repo_refs(&fixture, &target);
    let delete = item_for(&plan, "Delete");
    assert!(
        !delete.1,
        "Delete is disabled for a protected branch: {plan:?}"
    );
    assert_eq!(delete.2.as_deref(), Some(PROTECTED_BRANCH_DELETE_TOOLTIP));

    fixture.open_menu_for_query("origin/main").await;
    fixture.click_menu_item_settled("Delete");
    fixture.fixture.cx.run_until_parked();
    assert!(
        menu_is_open(&fixture),
        "the menu stays open after clicking disabled Delete"
    );
    assert!(popup_is_modal_open(&fixture));
    assert_eq!(
        git(&root, &["rev-parse", "refs/remotes/origin/main"]).await,
        remote_before
    );

    press_enter_on_entry(&mut fixture, "Delete");
    assert!(
        menu_is_open(&fixture),
        "Enter on disabled Delete keeps the menu open"
    );
    assert!(popup_is_modal_open(&fixture));
    assert_eq!(
        git(&root, &["rev-parse", "refs/remotes/origin/main"]).await,
        remote_before
    );
    assert_eq!(tip(&root, "HEAD").await, head_before);
}

#[gpui::test]
async fn a_branch_in_another_worktree_hides_checkout_and_rebase_and_offers_open_worktree(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&root, "topic.txt", "topic").await;
    git(&root, &["switch", "-q", "main"]).await;
    let linked = root
        .parent()
        .expect("the linked worktree lives beside the project")
        .join("linked");
    git(
        &root,
        &[
            "worktree",
            "add",
            "-q",
            linked.to_str().expect("the path is text"),
            "topic",
        ],
    )
    .await;
    fixture.reload().await;
    fixture
        .fixture
        .wait_for("the linked worktree in the snapshot", |f| {
            f.context.repository.read_with(&f.cx, |repository, _| {
                repository
                    .snapshot()
                    .linked_worktrees
                    .iter()
                    .any(|worktree| worktree.path == linked)
            })
        })
        .await;
    fixture.reload().await;

    let target = RefTarget::local("topic");
    let plan = repo_refs(&fixture, &target);
    let labels: Vec<&str> = plan.iter().map(|(label, _, _)| label.as_str()).collect();
    assert!(
        labels.contains(&"Open Worktree…"),
        "Open Worktree… is offered: {labels:?}"
    );
    assert!(
        !labels
            .iter()
            .any(|label| label.starts_with("Checkout and Rebase")),
        "Checkout and Rebase is hidden while the branch is in another worktree: {labels:?}"
    );
    assert!(
        item_for(&plan, "Checkout").1,
        "plain Checkout stays enabled: {plan:?}"
    );
    assert_eq!(tip(&root, "HEAD").await, tip(&root, "main").await);
    let head_before = tip(&root, "HEAD").await;
    let topic_before = tip(&root, "topic").await;

    fixture.open_menu_for_query("topic").await;
    fixture.draw();
    let rendered: Vec<String> = fixture
        .fixture
        .cx
        .debug_bounds_with_prefix("MENU_ITEM-")
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert!(
        rendered
            .iter()
            .any(|name| name == "MENU_ITEM-Open Worktree…"),
        "Open Worktree… is rendered: {rendered:?}"
    );
    assert!(
        !rendered
            .iter()
            .any(|name| name.starts_with("MENU_ITEM-Checkout and Rebase")),
        "Checkout and Rebase is not rendered: {rendered:?}"
    );
    fixture.click_menu_item("Checkout");
    fixture
        .fixture
        .wait_for("the worktree conflict prompt", |f| {
            f.cx.has_pending_prompt()
        })
        .await;
    let (title, message) = fixture
        .fixture
        .cx
        .pending_prompt()
        .expect("the worktree conflict prompt is pending");
    assert_eq!(title, "Worktree Conflict");
    assert!(
        message.contains("already checked out in a worktree"),
        "the prompt names the other worktree: {message:?}"
    );
    assert_eq!(
        tip(&root, "HEAD").await,
        head_before,
        "HEAD did not move while prompting"
    );
    assert_eq!(
        tip(&linked, "HEAD").await,
        topic_before,
        "the linked worktree did not move"
    );
    fixture.fixture.cx.simulate_prompt_answer("Cancel");
    fixture.fixture.cx.run_until_parked();
    assert!(
        !fixture.fixture.cx.has_pending_prompt(),
        "cancelling closes the worktree conflict prompt"
    );
    assert_eq!(
        tip(&root, "HEAD").await,
        head_before,
        "HEAD did not move after Cancel"
    );
    assert_eq!(
        tip(&linked, "HEAD").await,
        topic_before,
        "the linked worktree did not move after Cancel"
    );
    fixture.assert_popup_closed();
}

#[gpui::test]
async fn without_a_remote_update_entries_are_hidden(cx: &mut TestAppContext) {
    let (mut fixture, root) = popup_with_base(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&root, "topic.txt", "topic").await;
    git(&root, &["switch", "-q", "main"]).await;
    fixture.reload().await;
    let head_before = tip(&root, "HEAD").await;

    let target = RefTarget::local("topic");
    let plan = repo_refs(&fixture, &target);
    let labels: Vec<&str> = plan.iter().map(|(label, _, _)| label.as_str()).collect();
    assert!(
        !labels.contains(&"Update"),
        "no remote, no Update: {labels:?}"
    );
    assert!(
        !labels.contains(&"Checkout and Update"),
        "no remote, no Checkout and Update: {labels:?}"
    );
    assert!(item_for(&plan, "Push…").1, "Push… stays offered: {plan:?}");

    fixture.open_menu_for_query("topic").await;
    assert!(
        fixture
            .fixture
            .cx
            .debug_bounds("MENU_ITEM-Update")
            .is_none(),
        "Update is not rendered without a remote; found {:?}",
        fixture.fixture.cx.debug_bounds_with_prefix("MENU_ITEM-")
    );
    assert_eq!(tip(&root, "HEAD").await, head_before);
}

#[gpui::test]
async fn untracked_branch_with_a_remote_disables_update_with_the_tracking_reason(
    cx: &mut TestAppContext,
) {
    let (mut fixture, root, _remote) = popup_with_remote(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&root, "topic.txt", "topic").await;
    git(&root, &["switch", "-q", "main"]).await;
    fixture.reload().await;
    fixture.wait_for_remote_names().await;

    let target = RefTarget::local("topic");
    let plan = repo_refs(&fixture, &target);
    for label in ["Update", "Checkout and Update"] {
        let entry = item_for(&plan, label);
        assert!(!entry.1, "{label} is disabled without tracking: {plan:?}");
        assert_eq!(
            entry.2.as_deref(),
            Some("Tracked branch is not configured for 'topic'"),
            "{label} carries the reason"
        );
    }
    assert!(item_for(&plan, "Checkout").1);
    assert!(item_for(&plan, "Push…").1);

    fixture.open_menu_for_query("topic").await;
    fixture.click_menu_item_settled("Update");
    fixture.fixture.cx.run_until_parked();
    assert!(
        menu_is_open(&fixture),
        "clicking disabled Update keeps the menu open"
    );
    assert!(popup_is_modal_open(&fixture));

    press_enter_on_entry(&mut fixture, "Update");
    assert!(
        menu_is_open(&fixture),
        "Enter on disabled Update keeps the menu open"
    );
    assert!(popup_is_modal_open(&fixture));
    assert_eq!(
        git(&root, &["rev-parse", "--abbrev-ref", "HEAD"]).await,
        "main"
    );
}

#[gpui::test]
async fn a_running_fetch_disables_update_but_not_checkout_and_update(cx: &mut TestAppContext) {
    let (mut fixture, root, _remote) = popup_with_remote(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&root, "topic.txt", "topic").await;
    git(&root, &["push", "-q", "-u", "origin", "topic"]).await;
    git(&root, &["switch", "-q", "main"]).await;
    fixture.reload().await;
    fixture.wait_for_remote_names().await;
    {
        let picker = fixture.picker();
        fixture
            .fixture
            .wait_for("topic to carry its upstream", |f| {
                picker.read_with(&f.cx, |picker, _| {
                    picker
                        .delegate
                        .data
                        .local
                        .iter()
                        .any(|branch| branch.name() == "topic" && branch.upstream.is_some())
                })
            })
            .await;
    }
    let head_before = tip(&root, "HEAD").await;
    let topic_before = tip(&root, "topic").await;

    fixture.wait_for_remote_names().await;
    // A local fetch can finish before the menu is even opened; set the same
    // running-fetch state `start_fetch` sets, deterministically.
    let git_store = fixture
        .fixture
        .context
        .repository
        .read_with(&fixture.fixture.cx, |repository, _| repository.git_store())
        .expect("the repository has a git store");
    fixture.fixture.cx.update(|_, cx| {
        crate::branches_popup::delegate::mark_fetch_running(&git_store, cx);
    });
    fixture
        .picker()
        .read_with(&fixture.fixture.cx, |picker, cx| {
            assert!(
                picker.delegate.fetching(cx),
                "the popup reports the running fetch"
            );
        });

    fixture.open_menu_for_query("topic").await;
    fixture.draw();
    let plan = repo_refs(&fixture, &RefTarget::local("topic"));
    let update = item_for(&plan, "Update");
    assert!(!update.1, "Update is disabled while fetching: {plan:?}");
    assert_eq!(update.2.as_deref(), Some(FETCH_IN_PROGRESS_TOOLTIP));
    assert!(
        item_for(&plan, "Checkout and Update").1,
        "Checkout and Update stays enabled while fetching: {plan:?}"
    );
    assert!(
        fixture
            .fixture
            .cx
            .debug_bounds("MENU_ITEM-Checkout and Update")
            .is_some()
    );

    fixture.click_menu_item_settled("Update");
    fixture.fixture.cx.run_until_parked();
    assert!(
        menu_is_open(&fixture),
        "clicking disabled Update keeps the menu open"
    );
    assert!(popup_is_modal_open(&fixture));
    assert_eq!(tip(&root, "HEAD").await, head_before);
    assert_eq!(tip(&root, "topic").await, topic_before);

    press_enter_on_entry(&mut fixture, "Update");
    assert!(
        menu_is_open(&fixture),
        "Enter on disabled Update keeps the menu open"
    );
    assert!(popup_is_modal_open(&fixture));
    assert_eq!(tip(&root, "HEAD").await, head_before);
    assert_eq!(tip(&root, "topic").await, topic_before);

    // Checkout and Update is enabled during the fetch: clicking it runs it
    // (checkout topic, then update), so HEAD moves to topic.
    fixture.click_menu_item("Checkout and Update");
    fixture
        .fixture
        .wait_for("topic to be checked out", |f| {
            f.context.repository.read_with(&f.cx, |repository, _| {
                repository
                    .branch
                    .as_ref()
                    .is_some_and(|branch| branch.name() == "topic")
            })
        })
        .await;
    assert_eq!(tip(&root, "HEAD").await, topic_before);
    assert_eq!(tip(&root, "topic").await, topic_before);
    fixture.assert_popup_closed();

    fixture
        .fixture
        .context
        .repository
        .update(&mut fixture.fixture.cx, |repository, _| {
            repository.barrier()
        })
        .await
        .expect("the repository is open");
    fixture.fixture.cx.run_until_parked();
}

#[gpui::test]
async fn an_empty_repository_disables_every_ref_entry_with_the_intellij_reason(
    cx: &mut TestAppContext,
) {
    let directory = real_git_directory(cx, json!({}));
    let root = directory
        .path()
        .canonicalize()
        .expect("the directory exists")
        .join("project");
    initialize_repository(&root).await;
    // Commit once so a real "topic" branch exists, then leave HEAD on an
    // unborn branch: the repository has no HEAD commit, so every ref entry
    // is disabled, while the popup can still open topic's menu.
    std::fs::write(root.join("file.txt"), "base\n").expect("base file");
    git(&root, &["add", "file.txt"]).await;
    git(&root, &["commit", "-q", "-m", "base"]).await;
    git(&root, &["branch", "-q", "topic"]).await;
    git(&root, &["symbolic-ref", "HEAD", "refs/heads/empty"]).await;
    git(&root, &["branch", "-q", "-D", "main"]).await;
    let mut fixture = GitFixture::open(cx, directory).await;
    let repository = fixture.context.repository.clone();
    fixture.cx.run_until_parked();
    let popup = fixture.cx.update(|window, c| {
        c.new(|c| {
            crate::branches_popup::BranchesPopup::new(
                fixture.workspace.downgrade(),
                Some(repository),
                crate::branches_popup::BranchesPopupStyle::Modal,
                window,
                c,
            )
        })
    });
    fixture.cx.run_until_parked();
    let mut fixture = PopupFixture { fixture, popup };

    {
        let picker = fixture.picker();
        fixture
            .fixture
            .wait_for("the topic row in the empty repository", |f| {
                picker.read_with(&f.cx, |picker, _| {
                    picker
                        .delegate
                        .rows()
                        .iter()
                        .any(|row| matches!(row, crate::branches_popup::rows::PopupRow::Ref(entry) if entry.row.target == RefTarget::local("topic")))
                })
            })
            .await;
    }

    let plan = repo_refs(&fixture, &RefTarget::local("topic"));
    assert!(
        !plan.is_empty(),
        "an empty repository still lists its entries: {plan:?}"
    );
    for (label, enabled, tooltip) in &plan {
        assert!(!enabled, "{label} is disabled before the first commit");
        assert_eq!(
            tooltip.as_deref(),
            Some(EMPTY_REPOSITORY_TOOLTIP),
            "{label}"
        );
    }

    fixture.open_menu_for_query("topic").await;
    fixture.draw();
    let rendered: Vec<String> = fixture
        .fixture
        .cx
        .debug_bounds_with_prefix("MENU_ITEM-")
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert!(
        rendered.iter().any(|name| name == "MENU_ITEM-Checkout"),
        "Checkout is rendered in the empty repository: {rendered:?}"
    );
    fixture.click_menu_item_settled("Checkout");
    fixture.fixture.cx.run_until_parked();
    assert!(
        menu_is_open(&fixture),
        "clicking a disabled Checkout keeps the menu open"
    );
    assert!(popup_is_modal_open(&fixture));

    press_enter_on_entry(&mut fixture, "Checkout");
    assert!(
        menu_is_open(&fixture),
        "Enter on a disabled Checkout keeps the menu open"
    );
    assert!(popup_is_modal_open(&fixture));

    let refs = git(&root, &["for-each-ref", "--format=%(refname)"]).await;
    assert_eq!(
        refs, "refs/heads/topic",
        "nothing changed in the empty repository"
    );
}
