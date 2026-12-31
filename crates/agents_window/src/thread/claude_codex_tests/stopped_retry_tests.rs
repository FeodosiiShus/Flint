use super::*;

#[gpui::test]
async fn a_stopped_turn_no_longer_says_that_it_retries(cx: &mut TestAppContext) {
    let launcher = replaying_agent(adapter(CODEX_SESSION), Vec::new(), |_, _| false);
    let thread = start(Harness::Codex, &launcher, Some("Hi"), cx);
    cx.run_until_parked();
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "session_info_update",
            "_meta": {"codex": {"error": {"message": "Overloaded", "willRetry": true}}}}),
    );
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        assert_eq!(thread.retry_line().as_deref(), Some("Retrying: Overloaded"));
        thread.stop_turn(cx);
        assert_eq!(thread.retry_line(), None);
    });
}
