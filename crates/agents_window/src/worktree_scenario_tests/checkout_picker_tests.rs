use git_ui_core::worktree_dialog::{NewWorktreeRequest, WorktreeBranch};
use git_ui_core::worktree_service::RemoteBranchName;
use gpui::{Role, TestAppContext, Toggled};
use picker::PickerDelegate as _;
use settings::{KeymapFile, KeymapFileLoadResult};

use super::{AgentsTest, Fixture, git};
use crate::{CheckoutMode, StartSession};

fn path_text(path: &std::path::Path) -> String {
    path.to_string_lossy().into_owned()
}

async fn wait_for_bounds(test: &mut AgentsTest, selector: &str) {
    for _ in 0..200 {
        test.cx.run_until_parked();
        if test.bounds(selector).is_some() {
            return;
        }
        test.cx
            .executor()
            .timer(std::time::Duration::from_millis(10))
            .await;
    }
    panic!("{selector} is never painted");
}

fn bind_shipped_keymaps(test: &mut AgentsTest) {
    test.cx.update(|_, cx| {
        let bindings = match KeymapFile::load(
            include_str!("../../../../assets/keymaps/default-macos.json"),
            cx,
        ) {
            KeymapFileLoadResult::Success { key_bindings }
            | KeymapFileLoadResult::SomeFailedToLoad { key_bindings, .. } => key_bindings,
            KeymapFileLoadResult::JsonParseFailure { error } => {
                panic!("the default keymap does not parse: {error}")
            }
        };
        cx.bind_keys(bindings);
    });
}

fn open_checkout_menu(test: &mut AgentsTest) {
    test.click("agent-checkout");
    for _ in 0..8 {
        test.cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.simulate_next_frame(cx);
        });
        test.cx.run_until_parked();
        test.draw();
        if test.view.update_in(&mut test.cx, |this, window, cx| {
            this.checkout_menu.is_focused(window, cx)
        }) {
            break;
        }
    }
    test.cx.run_until_parked();
}

fn thirty_worktrees_and_forty_branches(fixture: &Fixture) {
    for index in 0..30 {
        let branch = format!("topic-{index:02}");
        let path = path_text(&fixture.root.join(format!("trees/alpha-{index:02}")));
        git(&fixture.app, &["worktree", "add", "-b", &branch, &path]);
    }
    for index in 0..10 {
        let branch = format!("plain-{index:02}");
        git(&fixture.app, &["branch", &branch]);
    }
    let head = git(&fixture.app, &["rev-parse", "HEAD"]);
    for index in 0..3 {
        let path = path_text(&fixture.root.join(format!("trees/loose-{index:02}")));
        git(&fixture.app, &["worktree", "add", "--detach", &path, &head]);
    }
}

#[gpui::test]
async fn the_checkout_menu_shows_five_branches_and_searches_by_branch_name(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    thirty_worktrees_and_forty_branches(&fixture);
    let mut test = AgentsTest::open(&fixture.app, cx).await;

    open_checkout_menu(&mut test);
    wait_for_bounds(&mut test, "checkout-branch-plain-00").await;
    test.draw();
    let rows = test.cx.debug_bounds_with_prefix("checkout-branch-").len()
        + test.cx.debug_bounds_with_prefix("checkout-detached-").len();
    assert_eq!(
        rows, 5,
        "without a search at most five branches and worktrees are shown"
    );
    assert!(test.bounds("checkout-local").is_some());
    assert!(test.bounds("checkout-new-worktree").is_some());

    test.cx.simulate_input("plain-07");
    wait_for_bounds(&mut test, "checkout-branch-plain-07").await;
    assert!(
        test.bounds("checkout-branch-plain-00").is_none(),
        "the five shown without a search are replaced by the matches"
    );
    assert!(
        test.bounds("checkout-local").is_some(),
        "Work in the folder stays while searching"
    );
    assert!(
        test.bounds("checkout-new-worktree").is_some(),
        "New worktree stays while searching"
    );
}

#[gpui::test]
async fn searching_by_worktree_path_and_clicking_starts_the_session_there(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let worktree = fixture.root.join("trees/alpha-topic");
    git(
        &fixture.app,
        &["worktree", "add", "-b", "topic", &path_text(&worktree)],
    );
    git(&fixture.app, &["branch", "other"]);
    let mut test = AgentsTest::open(&fixture.app, cx).await;

    open_checkout_menu(&mut test);
    test.cx.simulate_input("alpha-topic");
    wait_for_bounds(&mut test, "checkout-branch-topic").await;
    test.click("checkout-branch-topic");
    test.start().await;

    let session = test.session();
    assert_eq!(session.directory, worktree);
    assert_eq!(session.branch.as_deref(), Some("topic"));
}

#[gpui::test]
async fn the_keyboard_chooses_a_branch_without_a_worktree_and_starting_creates_one(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    git(&fixture.app, &["branch", "review-one"]);
    git(&fixture.app, &["branch", "review-two"]);
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    bind_shipped_keymaps(&mut test);

    open_checkout_menu(&mut test);
    test.cx.simulate_input("review-two");
    wait_for_bounds(&mut test, "checkout-branch-review-two").await;
    test.cx.simulate_keystrokes("enter");
    test.cx.run_until_parked();
    assert!(
        test.bounds("agent-new-worktree").is_none(),
        "choosing the branch does not open the new worktree form"
    );
    test.start().await;

    let session = test.session();
    assert_eq!(session.branch.as_deref(), Some("review-two"));
    assert_eq!(
        session.directory,
        fixture.root.join("worktrees/app/review-two")
    );
    assert_eq!(
        git(&fixture.app, &["branch", "--show-current"]),
        "main",
        "the folder keeps its branch"
    );
    assert!(
        git(&fixture.app, &["worktree", "list"]).contains(&path_text(&session.directory)),
        "the chosen branch has a worktree of its own"
    );
}

#[gpui::test]
async fn a_remote_only_branch_gets_a_worktree_on_a_local_branch(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    fixture.publish("remote-topic");
    fixture.fetch();
    let mut test = AgentsTest::open(&fixture.app, cx).await;

    open_checkout_menu(&mut test);
    test.cx.simulate_input("remote-topic");
    wait_for_bounds(&mut test, "checkout-branch-origin/remote-topic").await;
    test.click("checkout-branch-origin/remote-topic");
    test.start().await;

    let session = test.session();
    assert_eq!(session.branch.as_deref(), Some("remote-topic"));
    assert_eq!(
        session.directory,
        fixture.root.join("worktrees/app/remote-topic")
    );
    assert_eq!(
        git(&fixture.app, &["branch", "--show-current"]),
        "main",
        "the folder keeps its branch"
    );
}

#[gpui::test]
async fn a_branch_whose_worktree_folder_is_gone_gets_a_new_worktree(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let gone = fixture.root.join("trees/gone-topic");
    git(
        &fixture.app,
        &["worktree", "add", "-b", "gone-topic", &path_text(&gone)],
    );
    std::fs::remove_dir_all(&gone).expect("the worktree folder is deleted");
    let mut test = AgentsTest::open(&fixture.app, cx).await;

    open_checkout_menu(&mut test);
    test.cx.simulate_input("gone-topic");
    wait_for_bounds(&mut test, "checkout-branch-gone-topic").await;
    test.click("checkout-branch-gone-topic");
    test.start().await;

    let session = test.session();
    assert_eq!(session.branch.as_deref(), Some("gone-topic"));
    assert_eq!(
        session.directory,
        fixture.root.join("worktrees/app/gone-topic")
    );
}

#[gpui::test]
async fn a_detached_worktree_is_named_by_its_folder_and_starts_a_session(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let detached = fixture.root.join("trees/detached-one");
    let head = git(&fixture.app, &["rev-parse", "HEAD"]);
    git(
        &fixture.app,
        &["worktree", "add", "--detach", &path_text(&detached), &head],
    );
    let mut test = AgentsTest::open(&fixture.app, cx).await;

    open_checkout_menu(&mut test);
    test.cx.simulate_input("detached-one");
    wait_for_bounds(&mut test, "checkout-detached-detached-one").await;
    test.click("checkout-detached-detached-one");
    test.start().await;

    let session = test.session();
    assert_eq!(session.directory, detached);
    assert_eq!(session.branch, None);
}

#[gpui::test]
async fn the_search_field_sits_below_the_fixed_choices(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    git(&fixture.app, &["branch", "plain-one"]);
    let mut test = AgentsTest::open(&fixture.app, cx).await;

    open_checkout_menu(&mut test);
    wait_for_bounds(&mut test, "checkout-branch-plain-one").await;
    let local = test.expect_bounds("checkout-local");
    let new_worktree = test.expect_bounds("checkout-new-worktree");
    let field = test.expect_bounds("checkout-search");
    let branch = test.expect_bounds("checkout-branch-plain-one");
    assert!(
        local.bottom() <= field.top(),
        "Work in the folder is above the search field: {local:?} vs {field:?}"
    );
    assert!(
        new_worktree.bottom() <= field.top(),
        "New worktree is above the search field: {new_worktree:?} vs {field:?}"
    );
    assert!(
        field.top() <= branch.top(),
        "the search field is above the branches: {field:?} vs {branch:?}"
    );
}

#[gpui::test]
async fn a_failed_branch_worktree_creation_keeps_its_error(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    fixture.publish("remote-topic");
    fixture.fetch();
    fixture.break_remote();
    let mut test = AgentsTest::open(&fixture.app, cx).await;

    open_checkout_menu(&mut test);
    test.click("checkout-new-worktree");
    test.wait("the new worktree form is loaded", |this, cx| {
        this.worktree_form
            .as_ref()
            .is_some_and(|form| form.read(cx).loaded_refs().is_some())
    })
    .await;
    open_checkout_menu(&mut test);
    test.cx.simulate_input("remote-topic");
    wait_for_bounds(&mut test, "checkout-branch-origin/remote-topic").await;
    test.click("checkout-branch-origin/remote-topic");
    // Captured before the start: the re-read it triggers on failure may already
    // have been shown by the time the error is visible.
    let shows_before = test.view.read_with(&test.cx, |this, _| this.checkout_shows);
    test.start().await;
    assert!(test.error().is_some(), "the failed fetch is shown");

    // The failed start re-reads the folder's checkouts (`select_folder` →
    // `read_checkouts` → `show_checkouts`); wait until that re-read has been
    // shown before judging whether it kept the error. Showing is counted in
    // tests because an unchanged listing replaces neither the checkouts nor
    // the form's refs, so only the count proves the re-read landed.
    for _ in 0..500 {
        if test.view.read_with(&test.cx, |this, _| this.checkout_shows) > shows_before {
            break;
        }
        test.let_time_pass().await;
    }
    let shows_after = test.view.read_with(&test.cx, |this, _| this.checkout_shows);
    assert!(
        shows_after > shows_before,
        "the checkouts are read again after the failed start ({shows_before} -> {shows_after})"
    );
    test.draw();
    assert!(
        test.error().is_some(),
        "the error is still shown after the checkouts are read again"
    );
    assert!(
        test.bounds("start-session-error").is_some(),
        "the error line is painted"
    );
}

#[gpui::test]
async fn a_typed_search_survives_a_ref_change_outside_flint(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    git(&fixture.app, &["branch", "review-one"]);
    git(&fixture.app, &["branch", "review-two"]);
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    bind_shipped_keymaps(&mut test);

    open_checkout_menu(&mut test);
    test.cx.simulate_input("review-two");
    wait_for_bounds(&mut test, "checkout-branch-review-two").await;
    git(&fixture.app, &["branch", "review-three"]);
    test.wait("review-three has arrived", |this, _| {
        this.checkouts
            .branches
            .iter()
            .any(|branch| branch.name() == "review-three")
    })
    .await;
    test.cx.run_until_parked();
    test.cx.simulate_keystrokes("enter");
    test.cx.run_until_parked();
    test.start().await;

    let session = test.session();
    assert_eq!(session.branch.as_deref(), Some("review-two"));
    assert_eq!(
        session.directory,
        fixture.root.join("worktrees/app/review-two")
    );
}

#[gpui::test]
async fn a_leftover_folder_moves_the_new_worktree_to_the_next_free_path(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    git(&fixture.app, &["branch", "topic/x"]);
    let leftover = fixture.root.join("worktrees/app/topic_x");
    std::fs::create_dir_all(&leftover).expect("the leftover folder is made");
    std::fs::write(leftover.join("mine.txt"), "mine").expect("the leftover file is written");
    let mut test = AgentsTest::open(&fixture.app, cx).await;

    open_checkout_menu(&mut test);
    test.cx.simulate_input("topic/x");
    wait_for_bounds(&mut test, "checkout-branch-topic/x").await;
    test.click("checkout-branch-topic/x");
    test.start().await;

    let session = test.session();
    assert_eq!(session.branch.as_deref(), Some("topic/x"));
    assert_eq!(
        session.directory,
        fixture.root.join("worktrees/app/topic_x-2")
    );
    assert!(
        leftover.join("mine.txt").exists(),
        "the leftover folder is kept"
    );
}

#[gpui::test]
async fn the_chosen_branch_follows_the_worktree_made_for_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    git(&fixture.app, &["branch", "review-x"]);
    let made_elsewhere = fixture.root.join("trees/review-x");
    let mut test = AgentsTest::open(&fixture.app, cx).await;

    open_checkout_menu(&mut test);
    test.cx.simulate_input("review-x");
    wait_for_bounds(&mut test, "checkout-branch-review-x").await;
    test.click("checkout-branch-review-x");
    git(
        &fixture.app,
        &["worktree", "add", &path_text(&made_elsewhere), "review-x"],
    );
    let expected = made_elsewhere.clone();
    test.wait("the choice follows its worktree", |this, _| {
        this.selected_worktree.as_deref() == Some(expected.as_path())
    })
    .await;
    test.start().await;

    let session = test.session();
    assert_eq!(session.directory, made_elsewhere);
    assert_eq!(session.branch.as_deref(), Some("review-x"));
}

#[gpui::test]
async fn a_search_without_a_match_says_so_and_enter_chooses_nothing(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    git(&fixture.app, &["branch", "plain-one"]);
    let mut test = AgentsTest::open(&fixture.app, cx).await;

    open_checkout_menu(&mut test);
    test.cx.simulate_input("zzzz-no-match");
    wait_for_bounds(&mut test, "checkout-no-matches").await;
    test.cx.simulate_keystrokes("enter");
    test.cx.run_until_parked();
    test.draw();
    assert!(
        test.bounds("checkout-local").is_some(),
        "the menu is still open after Enter on the no-matches row"
    );
    let mode = test.view.read_with(&test.cx, |this, _| this.checkout_mode);
    assert_eq!(mode, CheckoutMode::Local);
}

fn checkbox_menu_items(test: &mut AgentsTest) -> Vec<(String, bool)> {
    test.draw();
    test.cx.update(|window, cx| {
        window
            .read_accessibility_tree(cx)
            .into_iter()
            .filter(|node| node.role() == Role::MenuItemCheckBox)
            .map(|node| {
                (
                    node.label().unwrap_or_default().to_string(),
                    node.toggled() == Some(Toggled::True),
                )
            })
            .collect()
    })
}

#[gpui::test]
async fn the_checkout_menu_rows_are_checkbox_menu_items(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let worktree = fixture.root.join("trees/alpha-topic");
    git(
        &fixture.app,
        &["worktree", "add", "-b", "topic", &path_text(&worktree)],
    );
    let mut test = AgentsTest::open(&fixture.app, cx).await;

    open_checkout_menu(&mut test);
    let rows = checkbox_menu_items(&mut test);
    assert!(
        rows.iter()
            .any(|(label, checked)| label == "Work in the folder" && *checked),
        "Work in the folder is the checked menu item: {rows:?}"
    );
    assert!(
        rows.iter()
            .any(|(label, checked)| label.starts_with("topic") && !checked),
        "the branch is an unchecked menu item: {rows:?}"
    );
    assert!(
        rows.iter()
            .any(|(label, checked)| label == "New worktree" && !checked),
        "New worktree is an unchecked menu item: {rows:?}"
    );

    test.click("checkout-branch-topic");
    open_checkout_menu(&mut test);
    let rows = checkbox_menu_items(&mut test);
    assert!(
        rows.iter()
            .any(|(label, checked)| label.starts_with("topic") && *checked),
        "the chosen branch is the checked menu item: {rows:?}"
    );
    assert!(
        rows.iter()
            .any(|(label, checked)| label == "Work in the folder" && !checked),
        "Work in the folder is no longer checked: {rows:?}"
    );
}

#[gpui::test]
async fn a_choice_changed_while_the_fetch_hangs_is_not_offered_the_local_branch(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    fixture.publish("alpha-topic");
    fixture.publish("beta-topic");
    fixture.fetch();
    fixture.remote_behind_a_gate("exit 1");
    let mut test = AgentsTest::open(&fixture.app, cx).await;

    open_checkout_menu(&mut test);
    test.cx.simulate_input("alpha-topic");
    wait_for_bounds(&mut test, "checkout-branch-origin/alpha-topic").await;
    test.click("checkout-branch-origin/alpha-topic");
    test.cx.dispatch_action(StartSession);
    test.wait("the fetch is running", |this, _| this.starting)
        .await;

    test.view.update_in(&mut test.cx, |this, _, cx| {
        this.checkout_mode = CheckoutMode::BranchWorktree;
        this.selected_worktree = None;
        this.selected_branch_worktree = Some(NewWorktreeRequest {
            repository: fixture.app.clone(),
            path: fixture.root.join("worktrees/app/beta-topic"),
            branch: WorktreeBranch::Tracking {
                remote: RemoteBranchName::parse("origin/beta-topic").expect("a remote branch name"),
            },
        });
        cx.notify();
    });
    fixture.open_gate();
    test.wait_until_started_or_refused().await;

    let error = test.error().expect("the start is refused");
    assert!(
        error.contains("git fetch failed for origin/alpha-topic"),
        "{error}"
    );
    assert!(
        !test.offers_local_base(),
        "the local branch of the branch that failed is not offered for the branch now chosen"
    );
}

#[gpui::test]
async fn the_fixed_choices_are_reached_with_the_arrow_keys(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    git(&fixture.app, &["branch", "plain-one"]);
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    bind_shipped_keymaps(&mut test);

    open_checkout_menu(&mut test);
    test.cx.simulate_keystrokes("down");
    test.cx.simulate_keystrokes("enter");
    test.cx.run_until_parked();
    assert!(
        test.bounds("agent-new-worktree").is_some(),
        "Down and Enter choose New worktree"
    );

    open_checkout_menu(&mut test);
    test.cx.simulate_keystrokes("up");
    test.cx.simulate_keystrokes("enter");
    test.cx.run_until_parked();
    test.draw();
    assert!(
        test.bounds("agent-new-worktree").is_none(),
        "Up and Enter choose Work in the folder"
    );
}

#[gpui::test]
async fn searching_for_the_exact_branch_name_puts_it_first(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    fixture.publish("claude/animations-inputs");
    fixture.fetch();
    git(&fixture.app, &["branch", "mainland"]);
    git(&fixture.app, &["checkout", "-b", "folder-branch"]);
    let main_tree = fixture.root.join("trees/main-tree");
    git(
        &fixture.app,
        &["worktree", "add", &path_text(&main_tree), "main"],
    );
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    bind_shipped_keymaps(&mut test);

    open_checkout_menu(&mut test);
    test.cx.simulate_input("main");
    test.wait(
        "the search has replaced the first five branches",
        |this, cx| {
            this.checkout_picker.as_ref().is_some_and(|picker| {
                picker
                    .read_with(cx, |picker, _| picker.delegate.selected_index())
                    .is_ok_and(|selected| selected == 2)
            })
        },
    )
    .await;
    test.draw();
    let exact = test.expect_bounds("checkout-branch-main");
    let prefixed = test.expect_bounds("checkout-branch-mainland");
    let other = test.expect_bounds("checkout-branch-origin/claude/animations-inputs");
    assert!(
        exact.top() < prefixed.top(),
        "the exact branch comes before a name starting with it: {exact:?} vs {prefixed:?}"
    );
    assert!(
        prefixed.top() < other.top(),
        "a name starting with the search comes before the other matches: {prefixed:?} vs {other:?}"
    );
    test.cx.simulate_keystrokes("enter");
    test.cx.run_until_parked();
    test.start().await;

    let session = test.session();
    assert_eq!(session.directory, main_tree);
    assert_eq!(session.branch.as_deref(), Some("main"));
}
