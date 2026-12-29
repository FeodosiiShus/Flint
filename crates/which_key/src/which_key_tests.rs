use std::{path::PathBuf, time::Duration};

use gpui::{KeyBinding, TestAppContext, UpdateGlobal as _, VisualTestContext, actions};
use settings::SettingsStore;
use workspace::{AppState, MultiWorkspace, open_paths};

actions!(which_key_test, [First]);

#[gpui::test]
async fn a_pending_key_combination_shows_the_popup_after_the_delay(cx: &mut TestAppContext) {
    let app_state = cx.update(|cx| {
        let state = AppState::test(cx);
        crate::init(cx);
        cx.bind_keys([KeyBinding::new("ctrl-k a", First, None)]);
        SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                let which_key = settings.which_key.get_or_insert_default();
                which_key.enabled = Some(true);
                which_key.delay_ms = Some(200);
            });
        });
        state
    });
    cx.update(|cx| {
        open_paths(
            &[PathBuf::from("/")],
            app_state.clone(),
            workspace::OpenOptions::default(),
            cx,
        )
    })
    .await
    .expect("a window opens");
    let window = cx
        .update(|cx| cx.windows()[0].downcast::<MultiWorkspace>())
        .expect("a workspace window");
    let workspace = window
        .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
        .expect("the window is open");
    let cx = &mut VisualTestContext::from_window(window.into(), cx);
    cx.run_until_parked();

    cx.simulate_keystrokes("ctrl-k");
    let shown = |cx: &mut VisualTestContext| {
        workspace.update_in(cx, |workspace, window, cx| {
            workspace.has_active_modal(window, cx)
        })
    };
    assert!(!shown(cx), "the popup waits for the delay");
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    assert!(shown(cx));

    cx.simulate_keystrokes("a");
    cx.run_until_parked();
    assert!(!shown(cx), "finishing the combination closes the popup");
}
