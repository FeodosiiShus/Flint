use gpui::TestAppContext;
use serde_json::json;

use crate::{
    harness::Harness,
    thread::{
        ThreadEntry,
        events_tests::{chunk, edit, steering_agent, update},
        lifecycle_tests::{messages, send, start_with},
    },
};

#[gpui::test]
async fn an_omp_follow_up_stays_below_the_answer_it_did_not_shape(cx: &mut TestAppContext) {
    let part = |id: &str, text: &str| {
        let mut part = chunk(text);
        part["messageId"] = json!(id);
        part
    };
    let launcher = steering_agent("injected");
    let thread = start_with(Harness::Omp, None, None, &launcher, cx);
    cx.run_until_parked();
    send(&thread, "third line?", cx);
    send(&thread, "fourth line?", cx);
    send(&thread, "and the fifth?", cx);
    update(&launcher, part("one", "gam"), cx);
    update(&launcher, part("one", "ma"), cx);
    update(&launcher, part("two", "delta"), cx);
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            messages(thread),
            [
                "> third line?",
                "gamma",
                "> fourth line?",
                "> and the fifth?",
                "delta",
            ]
        );
    });

    let launcher = steering_agent("injected");
    let thread = start_with(Harness::Omp, None, None, &launcher, cx);
    cx.run_until_parked();
    send(&thread, "look", cx);
    send(&thread, "also this", cx);
    update(&launcher, edit("read", "completed", "b\n"), cx);
    update(&launcher, part("one", "Both."), cx);
    thread.read_with(cx, |thread, _| {
        assert_eq!(messages(thread), ["> look", "> also this", "Both."]);
        // omp takes the message after the tool of the call that was running.
        assert!(matches!(
            thread.entries.iter().rev().nth(1),
            Some(ThreadEntry::User { .. })
        ));
    });
}
