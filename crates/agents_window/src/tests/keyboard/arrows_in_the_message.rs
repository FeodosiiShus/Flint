use super::*;

#[gpui::test]
async fn an_arrow_past_the_message_keeps_the_keyboard_in_it(cx: &mut TestAppContext) {
    let Setup {
        app_state: _app_state,
        code_window,
        launcher: _launcher,
    } = setup_with_files(json!({".git": {}, "a.rs": "a\n"}), cx).await;
    press(code_window, "cmd-i", cx);
    let agents = agents_window(cx);
    let window: AnyWindowHandle = agents.into();
    install_kiro(agents, cx);
    VisualTestContext::from_window(window, cx).simulate_input("go");
    press(window, "enter", cx);
    // "up" recalls the message that was sent, so only "down" runs out of lines here.
    for key in ["down", "down"] {
        press(window, key, cx);
        VisualTestContext::from_window(window, cx).simulate_input("!");
        cx.run_until_parked();
    }
    read(agents, cx, |this, cx| {
        let session = this.active_session().expect("a session started");
        let composer = session.view.read(cx).composer().read(cx).text(cx);
        assert_eq!(composer.matches('!').count(), 2, "{composer:?}");
    });
}
