use super::*;

/// Makes the stored models of Claude Code look `age` old.
pub(super) fn age_models(window: &mut TestWindow, age: Duration) {
    window.view.update(&mut window.cx, |this, cx| {
        this.store.update(cx, |store, _| {
            let mut catalog = store
                .model_catalog(Harness::ClaudeCode)
                .cloned()
                .expect("the models are stored");
            catalog.fetched_at = chrono::Utc::now() - age;
            store.save_model_catalog(Harness::ClaudeCode, catalog);
        });
    });
}

pub(super) fn wait(window: &mut TestWindow, time: Duration) {
    window.cx.executor().advance_clock(time);
    window.cx.run_until_parked();
    window.draw();
}

pub(super) fn start_label(window: &TestWindow) -> String {
    window.view.read_with(&window.cx, |this, _| {
        let harness = this.selected_harness;
        this.start_model_label(harness, this.model_catalogs.get(&harness))
            .to_string()
    })
}

#[gpui::test]
async fn old_models_are_fetched_without_touching_the_open_list(cx: &mut TestAppContext) {
    let launcher = agent_with_models(Harness::ClaudeCode, &["default", "sonnet"]);
    let mut window = window_with_stored_models(launcher.clone(), cx).await;
    assert_eq!(start_label(&window), "Model opus");
    wait(&mut window, crate::CLOCK_TICK * 3);
    assert_eq!(launch_count(&launcher), 0, "they were listed just now");

    age_models(&mut window, crate::OPENED_MODELS_MAX_AGE * 2);
    wait(&mut window, crate::CLOCK_TICK * 3);
    assert_eq!(launch_count(&launcher), 0, "nobody looks at them");
    window.click("start-page-model-picker");
    let_menu_open(&mut window);
    assert_eq!(launch_count(&launcher), 1);
    assert_eq!(
        listed_models(&mut window),
        ["default", "opus"],
        "the open list stays as it is"
    );
    window
        .view
        .update(&mut window.cx, |this, cx| this.model_menu.hide(cx));
    window.draw();
    window.click("start-page-model-picker");
    let_menu_open(&mut window);
    assert_eq!(listed_models(&mut window), ["default", "sonnet"]);
    assert_eq!(launch_count(&launcher), 1);
    assert_eq!(
        start_label(&window),
        "Model default",
        "the chosen model is gone"
    );
}
