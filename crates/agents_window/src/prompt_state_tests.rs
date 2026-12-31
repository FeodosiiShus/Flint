use super::*;

use crate::tests::simple_tool;

#[test]
fn unanswered_prompt_is_none_for_empty_entries() {
    assert_eq!(unanswered_prompt(&[]), None);
}

#[test]
fn unanswered_prompt_returns_the_first_user_message() {
    let entries = [thread::ThreadEntry::User {
        text: "fix the build".into(),
    }];
    assert_eq!(
        unanswered_prompt(&entries).as_deref(),
        Some("fix the build")
    );
}

#[test]
fn unanswered_prompt_skips_leading_notices_for_the_user_message() {
    let entries = [
        thread::ThreadEntry::Notice {
            text: "starting".into(),
            kind: crate::thread::NoticeKind::Info,
        },
        thread::ThreadEntry::User {
            text: "run tests".into(),
        },
    ];
    assert_eq!(unanswered_prompt(&entries).as_deref(), Some("run tests"));
}

#[test]
fn unanswered_prompt_needs_exactly_one_user_message() {
    let entries = [
        thread::ThreadEntry::User {
            text: "first".into(),
        },
        thread::ThreadEntry::User {
            text: "second".into(),
        },
    ];
    assert_eq!(unanswered_prompt(&entries), None);
}

#[test]
fn unanswered_prompt_is_none_once_a_tool_ran() {
    let entries = [
        thread::ThreadEntry::User { text: "fix".into() },
        thread::ThreadEntry::Tool(simple_tool()),
    ];
    assert_eq!(unanswered_prompt(&entries), None);
}

#[test]
fn unanswered_prompt_is_none_once_a_thought_streamed() {
    let entries = [
        thread::ThreadEntry::User { text: "fix".into() },
        thread::ThreadEntry::Thought {
            text: "thinking".into(),
            started: std::time::Instant::now(),
            duration: None,
        },
    ];
    assert_eq!(unanswered_prompt(&entries), None);
}

#[test]
fn unanswered_prompt_is_none_once_a_turn_ended() {
    let entries = [
        thread::ThreadEntry::User { text: "fix".into() },
        thread::ThreadEntry::TurnEnd(thread::TurnStats::default()),
    ];
    assert_eq!(unanswered_prompt(&entries), None);
}

#[test]
fn unanswered_prompt_is_none_once_a_subagent_started() {
    let entries = [
        thread::ThreadEntry::User { text: "fix".into() },
        thread::ThreadEntry::Subagent("child".into()),
    ];
    assert_eq!(unanswered_prompt(&entries), None);
}

#[test]
fn unanswered_prompt_is_none_with_only_notices() {
    let entries = [thread::ThreadEntry::Notice {
        text: "error".into(),
        kind: crate::thread::NoticeKind::Error,
    }];
    assert_eq!(unanswered_prompt(&entries), None);
}

#[test]
fn is_alive_reports_running_and_idle_sessions() {
    assert!(is_alive(&thread::ThreadStatus::Starting));
    assert!(is_alive(&thread::ThreadStatus::Idle));
    assert!(is_alive(&thread::ThreadStatus::NeedsApproval));
    assert!(is_alive(&thread::ThreadStatus::Working {
        since: std::time::Instant::now()
    }));
}

#[test]
fn is_alive_reports_failed_and_closed_sessions_dead() {
    assert!(!is_alive(&thread::ThreadStatus::Failed("boom".into())));
    assert!(!is_alive(&thread::ThreadStatus::Closed("bye".into())));
}
