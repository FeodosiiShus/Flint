use super::*;

mod files;

/// One text node of the commit dialog, in scaled coordinates like the accessibility tree reports.
#[derive(Debug, Clone)]
struct DialogNode {
    text: String,
    center_x: f64,
    center_y: f64,
}

fn dialog_nodes(harness: &mut Harness) -> Vec<DialogNode> {
    harness.cx.update(|window, _| window.refresh());
    harness.cx.run_until_parked();
    let dialog = harness
        .cx
        .debug_bounds(ui::SurfaceKind::Dialog.debug_selector())
        .expect("the commit dialog is painted");
    let scale = f64::from(harness.cx.update(|window, _| window.scale_factor()));
    let left = f64::from(dialog.left().as_f32()) * scale;
    let right = f64::from(dialog.right().as_f32()) * scale;
    let top = f64::from(dialog.top().as_f32()) * scale;
    let bottom = f64::from(dialog.bottom().as_f32()) * scale;
    harness.cx.update(|window, cx| {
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
                let text = node.value().or(node.label())?.to_string();
                Some(DialogNode {
                    text,
                    center_x,
                    center_y,
                })
            })
            .collect()
    })
}

fn dialog_texts(harness: &mut Harness) -> Vec<String> {
    dialog_nodes(harness)
        .into_iter()
        .map(|node| node.text)
        .collect()
}

fn assert_commit_button_reachable_in_small_window(
    harness: &mut Harness,
    height: Pixels,
    show_field: bool,
    show_file: bool,
) {
    harness.cx.simulate_resize(gpui::size(px(685.), height));
    harness.cx.run_until_parked();
    harness.cx.update(|window, _| window.refresh());
    harness.cx.run_until_parked();

    let viewport = harness
        .cx
        .update(|window, _| gpui::Bounds::new(gpui::Point::default(), window.viewport_size()));
    let mut names = vec![
        ui::SurfaceKind::Dialog.debug_selector(),
        "commit-modal-commit-button",
        "commit-modal-commit-and-push-button",
    ];
    if show_field {
        names.insert(1, "INPUT_FIELD");
    }
    for name in names {
        let bounds = harness
            .cx
            .debug_bounds(name)
            .unwrap_or_else(|| panic!("{name} is painted in a {height:?} high window"));
        assert!(
            bounds.top() >= viewport.top()
                && bounds.bottom() <= viewport.bottom() + px(0.5)
                && bounds.left() >= viewport.left()
                && bounds.right() <= viewport.right() + px(0.5),
            "{name} fits in a {height:?} high window: {bounds:?} in {viewport:?}"
        );
    }

    let dialog = harness
        .cx
        .debug_bounds(ui::SurfaceKind::Dialog.debug_selector())
        .expect("the dialog is painted");
    let commit = harness
        .cx
        .debug_bounds(COMMIT_BUTTON)
        .expect("the commit button is painted");
    assert!(
        commit.bottom() <= dialog.bottom() + px(0.5),
        "the commit button is inside the dialog in a {height:?} high window: {commit:?} in {dialog:?}"
    );

    // Cancel is seen, not only laid out below the fold; at this height the file being
    // committed is seen too (at the smallest height it may need a scroll first).
    let scale = f64::from(harness.cx.update(|window, _| window.scale_factor()));
    let nodes = dialog_nodes(harness);
    let mut wanted = vec!["Cancel"];
    if show_file {
        wanted.insert(0, "file.txt");
    }
    for wanted in wanted {
        assert!(
            nodes.iter().any(|node| {
                node.text.contains(wanted)
                    && node.center_x >= 0.
                    && node.center_x <= f64::from(viewport.right().as_f32()) * scale
                    && node.center_y >= 0.
                    && node.center_y <= f64::from(viewport.bottom().as_f32()) * scale
            }),
            "{wanted} is visible in a {height:?} high window: {nodes:?}"
        );
    }
    harness.click(COMMIT_BUTTON);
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
    assert!(
        harness.workspace.read_with(&harness.cx, |workspace, cx| {
            workspace.active_modal::<CommitModal>(cx).is_none()
        }),
        "a successful commit closes the dialog"
    );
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
    assert!(
        harness.workspace.read_with(&harness.cx, |workspace, cx| {
            workspace.active_modal::<CommitModal>(cx).is_none()
        }),
        "a successful commit closes the dialog"
    );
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

#[gpui::test]
async fn undoing_in_the_dialog_after_a_repository_switch_keeps_drafts_apart(
    cx: &mut TestAppContext,
) {
    let (directory, first) = new_repository(cx);
    let second = directory.path().join("second");
    initialize(&second);
    for root in [&first, &second] {
        commit_file(root, "file.txt", "one\n", "first");
        write(root, "file.txt", "two\n");
    }
    let mut harness = Harness::open_roots(cx, directory, &["project", "second"]).await;
    harness.activate_repository("project");
    harness.wait_for_commit_buffer().await;
    harness.set_message("Draft of the first");
    harness.wait_for_changes(1).await;
    harness.open_commit_modal().await;

    harness.activate_repository("second");
    harness.wait_for_commit_buffer().await;
    harness.wait_for_changes(1).await;
    harness.wait_for_button(COMMIT_BUTTON).await;
    harness.cx.dispatch_action(editor::actions::Undo);
    harness.cx.run_until_parked();

    assert_eq!(harness.message(), "");
    harness.activate_repository("project");
    harness.wait_for_commit_buffer().await;
    assert_eq!(harness.message(), "Draft of the first");
}

#[gpui::test]
async fn typing_in_the_dialog_is_one_undo_history_with_the_panel(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "file.txt", "one\n", "first");
    write(&root, "file.txt", "two\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.open_commit_modal().await;

    harness.cx.simulate_input("ab");
    assert_eq!(harness.message(), "ab");
    harness.cx.dispatch_action(menu::Cancel);
    harness.cx.run_until_parked();
    harness.open_commit_modal().await;

    harness.cx.dispatch_action(editor::actions::Undo);
    harness.cx.run_until_parked();

    assert_eq!(harness.message(), "a");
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
                .commit_message
                .buffer()
                .clone()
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
            *saved.borrow_mut() = Some(panel.read_with(cx, |panel, cx| {
                panel.commit_message.serialized_commit_messages(panel, cx)
            }));
        }
    });
    harness.cx.run_until_parked();

    let saved = saved.borrow_mut().take().expect("the drafts were saved");
    let draft = saved
        .get(second.to_string_lossy().as_ref())
        .and_then(|draft| draft.message.as_deref());
    assert_eq!(draft, Some("Draft of the second"));
}

#[gpui::test]
async fn the_message_field_has_a_fixed_height_while_one_types(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "file.txt", "one\n", "first");
    write(&root, "file.txt", "two\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.open_commit_modal().await;

    let field_height = |harness: &mut Harness| {
        harness.cx.update(|window, _| window.refresh());
        harness.cx.run_until_parked();
        harness
            .cx
            .debug_bounds("INPUT_FIELD")
            .expect("the message field is painted")
            .size
            .height
    };
    assert_eq!(field_height(&mut harness), px(248.));
    let long_message = "a commit message long enough to wrap onto another line ".repeat(4);
    harness.cx.simulate_input(&long_message);
    assert_eq!(field_height(&mut harness), px(248.));
}

#[gpui::test]
async fn the_message_follows_the_git_commit_font_size(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "file.txt", "one\n", "first");
    write(&root, "file.txt", "two\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.open_commit_modal().await;

    let text_height = |harness: &mut Harness| {
        harness.cx.update(|window, _| window.refresh());
        harness.cx.run_until_parked();
        harness
            .cx
            .debug_bounds("INPUT_FIELD_TEXT")
            .expect("the message text is painted")
            .size
            .height
    };
    let before = text_height(&mut harness);
    harness
        .cx
        .dispatch_action(zed_actions::IncreaseBufferFontSize { persist: false });
    assert!(text_height(&mut harness) > before);
}

#[gpui::test]
async fn the_branch_button_of_the_commit_dialog_is_as_wide_as_its_name(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "file.txt", "one\n", "first");
    write(&root, "file.txt", "two\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.open_commit_modal().await;
    harness.cx.run_until_parked();

    let branch = harness
        .cx
        .debug_bounds("commit-modal-branch")
        .expect("the branch button is painted");
    let options = harness
        .cx
        .debug_bounds("commit-modal-options")
        .expect("the options button is painted");
    assert!(
        branch.size.width < (options.left() - branch.left()) / 2.,
        "{branch:?} fills the row up to {options:?}"
    );
}

#[gpui::test]
async fn the_commit_dialog_fits_into_a_narrow_window(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "file.txt", "one\n", "first");
    git(
        &root,
        &[
            "checkout",
            "-b",
            "feature/a-name-that-is-longer-than-its-room",
        ],
    );
    write(&root, "file.txt", "two\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.open_commit_modal().await;

    let margin = ui::SurfaceKind::Dialog.standard().viewport_margin;
    for width in [px(460.), px(1200.)] {
        harness.cx.simulate_resize(gpui::size(width, px(700.)));
        harness.cx.run_until_parked();
        for name in [
            ui::SurfaceKind::Dialog.debug_selector(),
            "commit-modal-branch",
            "commit-modal-commit-button",
            "commit-modal-commit-and-push-button",
            "commit-modal-options",
        ] {
            let bounds = harness
                .cx
                .debug_bounds(name)
                .unwrap_or_else(|| panic!("{name} is painted at {width:?}"));
            assert!(
                bounds.left() >= margin && bounds.right() <= width - margin,
                "{name} is at {bounds:?} in a window of {width:?}"
            );
            assert!(
                bounds.size.width >= px(20.),
                "{name} has room at {width:?}: {bounds:?}"
            );
        }
    }
}

#[gpui::test]
async fn the_commit_dialog_keeps_its_buttons_visible_in_a_small_window(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "file.txt", "one\n", "first");
    write(&root, "file.txt", "two\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.set_message("Small window commit");
    harness.open_commit_modal().await;

    assert_commit_button_reachable_in_small_window(&mut harness, px(400.), true, true);
    harness.wait_for_idle().await;
    assert_eq!(
        git(&root, &["log", "-1", "--format=%s"]),
        "Small window commit"
    );
}

#[gpui::test]
async fn the_commit_dialog_keeps_its_buttons_visible_in_the_smallest_window(
    cx: &mut TestAppContext,
) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "file.txt", "one\n", "first");
    write(&root, "file.txt", "two\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.set_message("Smallest window commit");
    harness.open_commit_modal().await;

    // At the smallest window the field may stay tall inside a scrolling middle; only the
    // dialog and its buttons have to fit, and the file and Cancel have to be reachable.
    assert_commit_button_reachable_in_small_window(&mut harness, px(277.), false, false);
    harness.wait_for_idle().await;
    assert_eq!(
        git(&root, &["log", "-1", "--format=%s"]),
        "Smallest window commit"
    );
}

#[gpui::test]
async fn a_failed_commit_keeps_the_dialog_open_and_shows_the_error_banner(cx: &mut TestAppContext) {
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
    assert!(
        harness.workspace.read_with(&harness.cx, |workspace, cx| {
            workspace.active_modal::<CommitModal>(cx).is_some()
        }),
        "a failed commit keeps the dialog open"
    );
    assert!(
        harness
            .cx
            .debug_bounds("commit-modal-error-banner")
            .is_some(),
        "the error is shown in the dialog"
    );
}

#[gpui::test]
async fn an_empty_commit_keeps_the_ordinary_dialog_open_with_the_message(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "a\n", "base");
    write(&root, "a.txt", "changed\n");
    git(&root, &["add", "a.txt"]);
    let before = head(&root);
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.set_message("Nothing left of it");
    harness.open_commit_modal().await;
    git(&root, &["reset", "--hard", "HEAD"]);
    harness.click(COMMIT_BUTTON);
    harness.wait_for_idle().await;
    harness.cx.run_until_parked();
    harness.cx.update(|window, _| window.refresh());
    harness.cx.run_until_parked();

    assert_eq!(head(&root), before);
    assert!(
        harness
            .cx
            .debug_bounds("commit-modal-error-banner")
            .is_some(),
        "the dialog stays open and shows why nothing was committed"
    );
    assert_eq!(harness.message(), "Nothing left of it");
}

#[gpui::test]
async fn a_batch_commit_gets_exactly_one_answer_on_success_failure_and_escape(
    cx: &mut TestAppContext,
) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "a\n", "base");
    write(&root, "a.txt", "changed\n");
    git(&root, &["add", "a.txt"]);
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.set_message("Batch commit");
    harness.open_commit_modal().await;
    let modal = harness
        .workspace
        .read_with(&harness.cx, |workspace, cx| {
            workspace.active_modal::<CommitModal>(cx)
        })
        .expect("the commit modal is open");
    let repository = harness.repository();
    let (sender, mut receiver) = futures::channel::oneshot::channel();
    modal.update(&mut harness.cx, |modal, cx| {
        modal.set_completion(repository, sender);
        cx.notify();
    });
    harness.click(COMMIT_BUTTON);
    harness.wait_for_idle().await;
    harness.cx.run_until_parked();
    receiver
        .try_recv()
        .expect("the sender answered")
        .expect("the commit answered")
        .expect("the commit succeeds");
    assert!(
        receiver.try_recv().is_err(),
        "the batch gets exactly one answer"
    );
    assert!(
        harness.workspace.read_with(&harness.cx, |workspace, cx| {
            workspace.active_modal::<CommitModal>(cx).is_none()
        }),
        "success closes the dialog"
    );

    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "a\n", "base");
    install_hook(&root, "pre-commit", "exit 1");
    write(&root, "a.txt", "changed\n");
    git(&root, &["add", "a.txt"]);
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.set_message("Batch commit that fails");
    harness.open_commit_modal().await;
    let modal = harness
        .workspace
        .read_with(&harness.cx, |workspace, cx| {
            workspace.active_modal::<CommitModal>(cx)
        })
        .expect("the commit modal is open");
    let repository = harness.repository();
    let (sender, mut receiver) = futures::channel::oneshot::channel();
    modal.update(&mut harness.cx, |modal, cx| {
        modal.set_completion(repository, sender);
        cx.notify();
    });
    harness.click(COMMIT_BUTTON);
    harness.wait_for_idle().await;
    harness.cx.run_until_parked();
    assert!(
        matches!(receiver.try_recv(), Ok(None)),
        "failure keeps the completion in the dialog"
    );
    assert!(
        harness.workspace.read_with(&harness.cx, |workspace, cx| {
            workspace.active_modal::<CommitModal>(cx).is_some()
        }),
        "the dialog stays open with the error"
    );
    harness.cx.update(|window, _| window.refresh());
    harness.cx.run_until_parked();
    assert!(
        harness
            .cx
            .debug_bounds("commit-modal-error-banner")
            .is_some()
    );
    install_hook(&root, "pre-commit", "exit 0");
    harness.click(COMMIT_BUTTON);
    harness.wait_for_idle().await;
    harness.cx.run_until_parked();
    receiver
        .try_recv()
        .expect("the sender answered the retry")
        .expect("the commit answered the retry")
        .expect("the retry commits");
    assert!(
        harness.workspace.read_with(&harness.cx, |workspace, cx| {
            workspace.active_modal::<CommitModal>(cx).is_none()
        }),
        "the successful retry closes the dialog"
    );

    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "a\n", "base");
    install_hook(&root, "pre-commit", "exit 1");
    write(&root, "a.txt", "changed\n");
    git(&root, &["add", "a.txt"]);
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.open_commit_modal().await;
    let modal = harness
        .workspace
        .read_with(&harness.cx, |workspace, cx| {
            workspace.active_modal::<CommitModal>(cx)
        })
        .expect("the commit modal is open");
    let repository = harness.repository();
    let (sender, mut receiver) = futures::channel::oneshot::channel();
    modal.update(&mut harness.cx, |modal, cx| {
        modal.set_completion(repository, sender);
        cx.notify();
    });
    harness.click(COMMIT_BUTTON);
    harness.wait_for_idle().await;
    harness.cx.run_until_parked();
    assert!(matches!(receiver.try_recv(), Ok(None)));
    harness.cx.dispatch_action(menu::Cancel);
    harness.cx.run_until_parked();
    assert!(
        receiver.try_recv().is_err(),
        "closing the dialog answers the batch caller once"
    );
    assert!(
        harness.workspace.read_with(&harness.cx, |workspace, cx| {
            workspace.active_modal::<CommitModal>(cx).is_none()
        }),
        "closing the dialog ends the batch commit"
    );
}

#[gpui::test]
async fn committing_without_a_message_keeps_the_commit_dialog_open(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "a\n", "base");
    commit_file(&root, "b.txt", "b\n", "base");
    write(&root, "a.txt", "changed a\n");
    write(&root, "b.txt", "changed b\n");
    let before = head(&root);
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(2).await;
    harness.open_commit_modal().await;
    assert_eq!(harness.message(), "");

    harness.cx.dispatch_action(git::Commit);
    harness.cx.run_until_parked();

    assert!(
        harness.workspace.read_with(&harness.cx, |workspace, cx| {
            workspace.active_modal::<CommitModal>(cx).is_some()
        }),
        "an empty message keeps the dialog open"
    );
    assert_eq!(head(&root), before);
}

#[gpui::test]
async fn closing_a_running_amend_that_fails_keeps_the_edited_message(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "a\n", "base");
    write(&root, "a.txt", "changed\n");
    install_hook(&root, "pre-commit", "sleep 1\nexit 1");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.run(git::Amend);
    harness.wait_for_button(COMMIT_BUTTON).await;
    harness.set_message("Amended message");

    harness.click(COMMIT_BUTTON);
    assert!(
        harness
            .panel
            .read_with(&harness.cx, |panel, _| panel.pending.commit_running()),
        "the amend is running"
    );
    harness.cx.dispatch_action(menu::Cancel);
    harness.cx.run_until_parked();
    assert!(
        harness.workspace.read_with(&harness.cx, |workspace, cx| {
            workspace.active_modal::<CommitModal>(cx).is_none()
        }),
        "Escape closes the dialog while the amend runs"
    );

    harness.wait_for_idle().await;
    assert!(
        harness
            .panel
            .read_with(&harness.cx, |panel, _| AmendAndToggles::amend_pending(
                panel
            )),
        "the failed amend keeps amend mode"
    );
    assert_eq!(harness.message(), "Amended message");
}

#[gpui::test]
async fn escape_closes_the_commit_dialog_without_cancelling_the_running_commit(
    cx: &mut TestAppContext,
) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "a\n", "base");
    install_hook(&root, "pre-commit", "sleep 1");
    write(&root, "a.txt", "changed\n");
    let before = head(&root);
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness.set_message("Runs while the dialog closes");
    harness.open_commit_modal().await;
    harness.click(COMMIT_BUTTON);
    assert!(
        harness
            .panel
            .read_with(&harness.cx, |panel, _| panel.pending.commit_running()),
        "the commit is running"
    );
    assert!(
        harness.workspace.read_with(&harness.cx, |workspace, cx| {
            workspace.active_modal::<CommitModal>(cx).is_some()
        }),
        "the dialog stays open while the commit runs"
    );

    harness.cx.dispatch_action(menu::Cancel);
    harness.cx.run_until_parked();
    assert!(
        harness.workspace.read_with(&harness.cx, |workspace, cx| {
            workspace.active_modal::<CommitModal>(cx).is_none()
        }),
        "Escape closes the dialog"
    );
    harness.wait_for_idle().await;
    assert_ne!(head(&root), before, "the commit was not cancelled");
}
