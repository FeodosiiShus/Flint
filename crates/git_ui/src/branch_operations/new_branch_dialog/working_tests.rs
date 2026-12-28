use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{DismissEvent, Focusable, SharedString, TestAppContext};
use settings::SettingsStore;

use super::{ExistingBranches, NewBranchDialog, NewBranchDialogOptions, NewBranchRequest};

fn existing(local: &[&str], remote: &[&str]) -> ExistingBranches {
    ExistingBranches {
        local: local.iter().map(|name| name.to_string()).collect(),
        remote: remote.iter().map(|name| name.to_string()).collect(),
    }
}

fn init_test(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        cx.set_global(db::AppDatabase::test_new());
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        editor::init(cx);
    });
}

fn options() -> NewBranchDialogOptions {
    NewBranchDialogOptions {
        title: SharedString::new_static("Create New Branch"),
        confirm_label: SharedString::new_static("Create"),
        initial_name: "feature".to_string(),
        show_checkout_option: true,
    }
}

#[gpui::test]
async fn the_dialog_stays_busy_until_the_result_and_shows_git_errors_under_the_field(
    cx: &mut TestAppContext,
) {
    init_test(cx);
    let slot = Rc::new(RefCell::new(None));
    let (dialog, cx) = cx.add_window_view(|window, cx| {
        let slot = slot.clone();
        NewBranchDialog::new(
            options(),
            existing(&["main"], &[]),
            move |_, _, _, sender| {
                *slot.borrow_mut() = Some(sender);
            },
            window,
            cx,
        )
    });
    let dismissed = Rc::new(Cell::new(false));
    let _subscription = cx.update(|_, cx| {
        let dismissed = dismissed.clone();
        cx.subscribe(&dialog, move |_, _: &DismissEvent, _| dismissed.set(true))
    });
    dialog.update_in(cx, |dialog, window, cx| dialog.submit(window, cx));
    cx.run_until_parked();
    assert!(dialog.read_with(cx, |dialog, _| dialog.working));
    slot.borrow_mut()
        .take()
        .expect("the operation started")
        .send(Err(anyhow::anyhow!("fatal: boom")))
        .ok();
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!(!dialog.read_with(cx, |dialog, _| dialog.working));
    assert!(!dismissed.get(), "a failure keeps the dialog open");
    assert!(cx.debug_bounds("INPUT_FIELD_ERROR").is_some());
}

#[gpui::test]
async fn after_a_git_error_a_corrected_name_pressed_with_enter_creates_the_branch(
    cx: &mut TestAppContext,
) {
    init_test(cx);
    let requests = Rc::new(RefCell::new(Vec::new()));
    let (dialog, cx) = cx.add_window_view(|window, cx| {
        let requests = requests.clone();
        NewBranchDialog::new(
            options(),
            existing(&["main"], &[]),
            move |request, _, _, sender| {
                let mut requests = requests.borrow_mut();
                requests.push(request);
                if requests.len() == 1 {
                    sender.send(Err(anyhow::anyhow!("fatal: boom"))).ok();
                } else {
                    sender.send(Ok(())).ok();
                }
            },
            window,
            cx,
        )
    });
    let dismissed = Rc::new(Cell::new(false));
    let _subscription = cx.update(|_, cx| {
        let dismissed = dismissed.clone();
        cx.subscribe(&dialog, move |_, _: &DismissEvent, _| dismissed.set(true))
    });
    dialog.update_in(cx, |dialog, window, cx| {
        window.focus(&dialog.focus_handle(cx), cx);
    });
    cx.dispatch_action(menu::Confirm);
    cx.run_until_parked();
    assert_eq!(requests.borrow().len(), 1);
    assert!(!dismissed.get(), "the failed branch keeps the dialog open");

    dialog.update_in(cx, |dialog, window, cx| {
        window.focus(&dialog.focus_handle(cx), cx);
    });
    cx.simulate_input("fixed");
    cx.run_until_parked();
    cx.dispatch_action(menu::Confirm);
    cx.run_until_parked();

    let requests: Vec<NewBranchRequest> = requests.borrow().clone();
    assert_eq!(requests.len(), 2, "Enter submits again after the error");
    assert!(
        requests[1].name.contains("fixed"),
        "the corrected name is submitted: {}",
        requests[1].name
    );
    assert!(dismissed.get(), "the created branch closes the dialog");
}

#[gpui::test]
async fn a_successful_new_branch_closes_the_dialog(cx: &mut TestAppContext) {
    init_test(cx);
    let slot = Rc::new(RefCell::new(None));
    let (dialog, cx) = cx.add_window_view(|window, cx| {
        let slot = slot.clone();
        NewBranchDialog::new(
            options(),
            existing(&["main"], &[]),
            move |_, _, _, sender| {
                *slot.borrow_mut() = Some(sender);
            },
            window,
            cx,
        )
    });
    let dismissed = Rc::new(Cell::new(false));
    let _subscription = cx.update(|_, cx| {
        let dismissed = dismissed.clone();
        cx.subscribe(&dialog, move |_, _: &DismissEvent, _| dismissed.set(true))
    });
    dialog.update_in(cx, |dialog, window, cx| dialog.submit(window, cx));
    cx.run_until_parked();
    assert!(dialog.read_with(cx, |dialog, _| dialog.working));
    slot.borrow_mut()
        .take()
        .expect("the operation started")
        .send(Ok(()))
        .ok();
    cx.run_until_parked();
    assert!(dismissed.get(), "success closes the dialog");
}
