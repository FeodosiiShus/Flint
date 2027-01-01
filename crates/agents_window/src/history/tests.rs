use chrono::NaiveDate;
use gpui::TestAppContext;

use super::*;
use crate::{
    harness::Harness,
    saved_sessions_tests::{app, open},
    sidebar::tests::TestWindow,
    tests::window::{add_session, echo_agent},
    thread::{ThreadEntry, transcript_tail::TranscriptTail},
};

mod history_rename_tests;

#[test]
fn sessions_fall_into_calendar_weeks() {
    let date = |month, day| NaiveDate::from_ymd_opt(2026, month, day).expect("a day");
    // A Wednesday.
    let today = date(3, 4);
    for (day, bucket) in [
        (date(3, 5), TimeBucket::Today),
        (date(3, 4), TimeBucket::Today),
        (date(3, 3), TimeBucket::Yesterday),
        (date(3, 2), TimeBucket::ThisWeek),
        (date(3, 1), TimeBucket::PastWeek),
        (date(2, 23), TimeBucket::PastWeek),
        (date(2, 22), TimeBucket::Older),
        (date(1, 1), TimeBucket::Older),
    ] {
        assert_eq!(TimeBucket::of(day, today), bucket, "{day}");
    }
}

fn keep_conversation(window: &mut TestWindow, id: ThreadId, messages: &[&str]) {
    let entries = messages
        .iter()
        .map(|text| ThreadEntry::User {
            text: SharedString::from(text.to_string()),
        })
        .collect::<Vec<_>>();
    window.cx.update(|_, cx| {
        ThreadStore::global(cx)
            .read(cx)
            .save_transcript(id, TranscriptTail::of_stopped(&entries, None, &[]))
    });
    window.draw();
}

fn history(window: &mut TestWindow) -> Entity<HistoryView> {
    let view = window.view.clone();
    window.cx.update(|_, cx| {
        view.read(cx)
            .sidebar
            .read(cx)
            .history_view()
            .expect("the history is open")
    })
}

fn listed(window: &mut TestWindow) -> Vec<(ThreadId, Option<SharedString>)> {
    let history = history(window);
    window.cx.update(|_, cx| history.read(cx).listed())
}

fn says_nothing_found(window: &mut TestWindow) -> bool {
    let history = history(window);
    window
        .cx
        .update(|_, cx| history.read(cx).says_nothing_found())
}

fn clear(window: &mut TestWindow) {
    window.press("escape");
}

#[gpui::test]
async fn the_history_finds_sessions_by_what_was_said(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let mut window = open(app_state, echo_agent(), cx);
    let harnesses = [
        Harness::ClaudeCode,
        Harness::Codex,
        Harness::KiroCli,
        Harness::Omp,
    ];
    let sessions = harnesses.map(|harness| {
        let id = add_session(&window.view, harness, "work", &mut window.cx);
        window.draw();
        keep_conversation(&mut window, id, &["Где лежит\nФайл настроек?", "done"]);
        id
    });
    let named = add_session(&window.view, Harness::ClaudeCode, "файл", &mut window.cx);
    window.draw();

    window.press("cmd-shift-h");
    window.type_text("фАЙЛ нАСТ");
    let found = listed(&mut window);
    assert_eq!(found.len(), sessions.len(), "{found:?}");
    for id in sessions {
        assert!(
            found.contains(&(id, Some("Где лежит Файл настроек?".into()))),
            "{found:?}"
        );
    }
    assert!(window.bounds("thread-item-excerpt").is_some());

    clear(&mut window);
    window.type_text("файл");
    let found = listed(&mut window);
    assert_eq!(found.first(), Some(&(named, None)), "a name comes first");
    assert_eq!(found.len(), sessions.len() + 1);

    window.type_text("zz");
    assert_eq!(listed(&mut window), []);
    assert!(says_nothing_found(&mut window));
    assert!(window.bounds("agents-history-empty").is_some());
}

#[gpui::test]
async fn a_new_search_replaces_the_old_one_without_emptying_the_list(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let mut window = open(app_state, echo_agent(), cx);
    let apple = add_session(&window.view, Harness::Omp, "one", &mut window.cx);
    let banana = add_session(&window.view, Harness::Omp, "two", &mut window.cx);
    window.draw();
    keep_conversation(&mut window, apple, &["a ripe apple"]);
    keep_conversation(&mut window, banana, &["a ripe banana"]);
    window.press("cmd-shift-h");
    window.type_text("apple");
    let shown = vec![(apple, Some(SharedString::from("a ripe apple")))];
    assert_eq!(listed(&mut window), shown);

    let history = history(&mut window);
    let editor = window
        .cx
        .update(|_, cx| history.read(cx).filter_editor.clone());
    for query in ["ripe apple", "banana"] {
        window.cx.update(|window, cx| {
            editor.update(cx, |editor, cx| editor.set_text(query, window, cx))
        });
        window.cx.update(|_, cx| {
            assert_eq!(history.read(cx).listed(), shown, "nothing moves yet");
        });
    }
    window.draw();
    assert_eq!(
        listed(&mut window),
        [(banana, Some("a ripe banana".into()))]
    );
    window.press("enter");
    assert_eq!(window.active(), Some(banana));
}

#[gpui::test]
async fn a_conversation_that_cannot_be_read_is_reported(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let mut window = open(app_state, echo_agent(), cx);
    let id = add_session(&window.view, Harness::Omp, "one", &mut window.cx);
    window.draw();
    window
        .cx
        .update(|_, cx| ThreadStore::global(cx).read(cx).damage_transcript(id, cx))
        .await
        .expect("the row can be written");

    window.press("cmd-shift-h");
    window.type_text("zz");
    assert!(window.bounds("agents-history-problem").is_some());
}

#[test]
fn an_excerpt_shows_the_place_of_the_match() {
    let message = "Сначала длинное вступление, а потом нужное СЛОВО и хвост";
    let found = excerpt_for_test(message, "слово").expect("it matches");
    assert_eq!(found.0, "…а потом нужное СЛОВО и хвост");
    assert_eq!(
        found
            .1
            .iter()
            .filter_map(|position| found.0[*position..].chars().next())
            .collect::<String>(),
        "СЛОВО"
    );
}

#[gpui::test]
async fn nothing_found_stays_while_the_conversations_are_searched(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let mut window = open(app_state, echo_agent(), cx);
    let id = add_session(&window.view, Harness::Omp, "one", &mut window.cx);
    window.draw();
    keep_conversation(&mut window, id, &["a ripe apple"]);
    window.press("cmd-shift-h");
    window.type_text("zz");
    assert!(says_nothing_found(&mut window));

    let history = history(&mut window);
    let editor = window
        .cx
        .update(|_, cx| history.read(cx).filter_editor.clone());
    window
        .cx
        .update(|window, cx| editor.update(cx, |editor, cx| editor.set_text("zzz", window, cx)));
    assert!(
        says_nothing_found(&mut window),
        "a search does not clear it"
    );
    window.cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    assert!(
        window.bounds("agents-history-empty").is_some(),
        "the message does not turn back into the loading row"
    );
}
