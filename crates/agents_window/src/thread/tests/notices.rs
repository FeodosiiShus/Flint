use super::*;
use serde_json::json;

#[gpui::test]
async fn a_turn_that_hits_the_limit_says_so_in_plain_words(cx: &mut TestAppContext) {
    let launcher = quota_agent(|message, agent| match method(message) {
        Some("quota/status") => agent.respond(
            &message["id"],
            json!({"pools": crate::usage::tests::claude_pools()}),
        ),
        Some("session/prompt") => agent.send(json!({
            "jsonrpc": "2.0", "id": message["id"], "error": {
                "code": -32003, "message": "Quota exceeded", "data": {
                    "poolId": "plan", "meterId": "five_hour",
                    "resetsAt": "2099-12-25T05:50:00.000Z", "errorKind": "rate_limit",
                    "rateLimit": {"status": "rejected", "rateLimitType": "five_hour"}}}})),
        _ => {}
    });
    let thread = start_harness(Harness::ClaudeCode, &launcher, None, None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("go".into(), cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let Some(ThreadEntry::Notice { text, kind }) = thread.entries.last() else {
            panic!("no notice: {:?}", summary(thread));
        };
        assert_eq!(*kind, crate::thread::NoticeKind::LimitReached);
        assert!(
            text.starts_with("Claude Code reached its usage limit (5h). It resets on "),
            "{text}"
        );
        assert!(
            !text.contains("32003") && !text.contains("rejected"),
            "{text}"
        );
    });
}

#[path = "stopped_turn_tests.rs"]
mod stopped_turn_tests;
