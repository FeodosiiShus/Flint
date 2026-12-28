use super::*;
use crate::thread::omp::scheduling::{countdown, parse_loop_arguments, resolve_schedule_time};
use chrono::TimeZone as _;
use parking_lot::Mutex;
use std::sync::Arc;
use std::time::Duration;

#[test]
fn result_text_empty_content_falls_back_to_shown_output() {
    let mut tool = omp_tool(
        "bash",
        ToolCallStatus::Completed,
        json!({"command": "ls"}),
        Some(json!({"content": []})),
    );
    tool.output = Some("shown".into());
    assert_eq!(result_text(&tool).as_deref(), Some("shown"));
}

#[test]
fn result_text_timing_only_content_falls_back_to_shown_output() {
    let mut tool = omp_tool(
        "bash",
        ToolCallStatus::Completed,
        json!({"command": "ls"}),
        Some(json!({"content": [{"type": "text", "text": "[took 5ms]"}]})),
    );
    tool.output = Some("shown".into());
    assert_eq!(result_text(&tool).as_deref(), Some("shown"));
}

#[test]
fn web_search_null_error_is_not_a_failure() {
    let view = done(
        "web_search",
        json!({"query": "x"}),
        json!({"details": {
            "error": null,
            "response": {"provider": "exa", "sources": [{"url": "https://a.example"}]}
        }}),
    );
    assert_eq!(view.summary.as_deref(), Some("1 source · exa"));
}

#[test]
fn web_search_string_error_is_still_a_failure() {
    let view = done(
        "web_search",
        json!({"query": "x"}),
        json!({"details": {"error": "rate limited", "response": {"provider": "exa"}}}),
    );
    assert_eq!(view.summary.as_deref(), Some("failed"));
}

#[test]
fn loop_duration_overflow_is_rejected_instead_of_panicking() {
    assert_eq!(
        parse_loop_arguments("18446744073709551615 minutes"),
        Err("Loop duration is too long.".to_string())
    );
    assert_eq!(
        parse_loop_arguments("18446744073709551615m"),
        Err("Loop duration is too long.".to_string())
    );
    assert_eq!(
        parse_loop_arguments("1h18446744073709551615s"),
        Err("Loop duration is too long.".to_string())
    );
}

#[test]
fn huge_schedule_duration_is_rejected_instead_of_wrapping() {
    let now = chrono::Local
        .with_ymd_and_hms(2026, 3, 10, 13, 0, 0)
        .unwrap();
    assert_eq!(
        resolve_schedule_time("18446744073709551615s", now, None),
        Err("That time is too far in the future.".to_string())
    );
}

#[test]
fn huge_countdown_does_not_wrap_to_small_seconds() {
    let text = countdown(Duration::from_secs(u64::MAX));
    assert!(text.contains('d'), "a huge countdown reads in days: {text}");
    assert_ne!(text, "0s");
}

#[gpui::test]
async fn loop_too_long_is_reported_and_not_enabled(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| {
        thread.send("/loop 18446744073709551615s".into(), cx)
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(!thread.omp.scheduling.loop_enabled);
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Error }
                if text == "Loop duration is too long."
        )));
    });
}

#[gpui::test]
async fn deferred_btw_runs_once_after_the_turn_finishes(cx: &mut TestAppContext) {
    let work_id = Arc::new(Mutex::new(None::<Value>));
    let pending_work = work_id.clone();
    let launcher = omp_agent(move |message, agent| {
        if method(message) != Some("session/prompt") {
            return;
        }
        let text = message["params"]["prompt"][0]["text"]
            .as_str()
            .unwrap_or_default();
        if text == "work" {
            *pending_work.lock() = Some(message["id"].clone());
            return;
        }
        if let Some(rest) = text.strip_prefix("/flint-btw ")
            && let Ok(arguments) = serde_json::from_str::<Value>(rest)
            && let Some(out) = arguments.get("out").and_then(Value::as_str)
        {
            std::fs::write(out, json!({"answer": "side answer"}).to_string()).unwrap();
        }
        agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
    });
    let thread = start_omp(&launcher, cx);
    add_flint_commands(&launcher, cx);
    thread.update(cx, |thread, cx| thread.send("work".into(), cx));
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.send("/btw later".into(), cx));
    cx.run_until_parked();
    assert_eq!(prompt_texts(&launcher), ["work"]);
    let work = work_id.lock().take().expect("the turn is pending");
    launcher
        .agent()
        .respond(&work, json!({"stopReason": "end_turn"}));
    cx.run_until_parked();
    cx.run_until_parked();
    let texts = prompt_texts(&launcher);
    assert_eq!(texts.len(), 2);
    assert!(texts[0] == "work");
    assert!(texts[1].starts_with("/flint-btw "));
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread
                .entries
                .iter()
                .filter(|entry| matches!(entry, ThreadEntry::User { text } if text.as_ref() == "/btw later"))
                .count(),
            1
        );
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Assistant { text, .. } if text == "side answer"
        )));
        assert!(thread.omp.extension.deferred.is_empty());
        assert_eq!(thread.status, ThreadStatus::Idle);
    });
}
