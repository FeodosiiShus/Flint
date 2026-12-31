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

/// A refusal whose transport also reports a used-up limit: the notice says
/// the limit, but the model is still the refused one.
#[gpui::test]
async fn a_provider_refusal_behind_a_limit_still_marks_the_model(cx: &mut TestAppContext) {
    let options = json!([{
        "id": "model", "name": "Model", "category": "model", "type": "select",
        "currentValue": "opencode-go/deepseek-v4-flash",
        "options": [{
            "value": "opencode-go/deepseek-v4-flash",
            "name": "DeepSeek V4 Flash"}]}]);
    let launcher = scripted_agent(
        json!({"protocolVersion": 1, "agentCapabilities": {"quota": {}}}),
        json!({"sessionId": "session-1", "configOptions": options}),
        |message, agent| match method(message) {
            Some("quota/status") => agent.respond(
                &message["id"],
                json!({"pools": crate::usage::tests::claude_pools()}),
            ),
            Some("session/prompt") => agent.send(json!({
                "jsonrpc": "2.0", "id": message["id"], "error": {
                    "code": -32003,
                    "message": "HTTP 400: Model deepseek-v4-flash isn't included in OpenCode Go",
                    "data": {
                        "poolId": "plan", "meterId": "five_hour",
                        "resetsAt": "2099-12-25T05:50:00.000Z", "errorKind": "rate_limit",
                        "rateLimit": {"status": "rejected", "rateLimitType": "five_hour"}}}})),
            _ => {}
        },
    );
    let thread = start_harness(Harness::Omp, &launcher, None, None, cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("go".into(), cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, cx| {
        assert!(thread.last_turn_failed());
        let Some(ThreadEntry::Notice { text, kind }) = thread.entries.last() else {
            panic!("no notice: {:?}", summary(thread));
        };
        assert_eq!(*kind, crate::thread::NoticeKind::LimitReached);
        assert!(
            text.starts_with("omp reached its usage limit (5h). It resets on "),
            "{text}"
        );
        let rejected = cx
            .try_global::<crate::thread::omp::unavailable::RejectedModels>()
            .expect("the refusal leaves its mark");
        let model = thread
            .chosen_model()
            .expect("the session is on a model")
            .to_string();
        assert!(
            rejected.is_rejected(&model),
            "the session's model is remembered as refused: {model}"
        );
        assert_eq!(
            rejected.reason(&model).as_deref(),
            Some("HTTP 400: Model deepseek-v4-flash isn't included in OpenCode Go"),
            "the reason keeps what the provider said"
        );
    });
}
