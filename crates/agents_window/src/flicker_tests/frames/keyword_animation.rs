use std::{collections::BTreeSet, sync::Arc, time::Duration};

use gpui::{TestAppContext, TestDispatcher};

use crate::{
    harness::Harness,
    saved_sessions_tests::{app, row as session_row},
    sidebar::tests::{TestWindow, bring_window_to_front, keep_caret_still, silent_agent},
    tests::window::add_session,
    thread_view::composer::keyword_paint::editor_keyword_animations_running,
};

use super::{Frame, ReadableTextSystem, SceneReader, SquareIcons};

const OMP_WORDS: [&str; 5] = [
    "ultrathink",
    "chillax",
    "orchestrate",
    "workflowz",
    "jevify",
];

fn run_keyword_animation(seeds: std::ops::Range<u64>, test: impl AsyncFn(&mut TestAppContext)) {
    for seed in seeds {
        let dispatcher = TestDispatcher::new(seed);
        let mut cx = TestAppContext::build_with_headless_renderer(
            dispatcher.clone(),
            None,
            Arc::new(ReadableTextSystem::default()),
            Arc::new(SquareIcons),
            || {
                Ok(Some(Box::new(SceneReader {
                    atlas: Arc::default(),
                })))
            },
        );
        cx.update(|cx| cx.set_reduce_motion(false));
        let executor = cx.foreground_executor().clone();
        executor.block_test(test(&mut cx));
        cx.run_until_parked();
        cx.update(|cx| {
            cx.background_executor().forbid_parking();
            cx.quit();
        });
        cx.run_until_parked();
        drop(cx);
        dispatcher.drain_tasks();
    }
}

async fn open_keyword_conversation(
    harness: Harness,
    prompt: &str,
    cx: &mut TestAppContext,
) -> TestWindow {
    let app_state = app(cx).await;
    cx.update(|cx| workspace::AppState::set_global(app_state.clone(), cx));
    let mut window = TestWindow::open_with(app_state, silent_agent(), cx);
    add_session(&window.view, harness, prompt, &mut window.cx);
    bring_window_to_front(&mut window);
    window.finish_turn(0);
    window.draw();
    window
}

async fn open_keyword_start_page(cx: &mut TestAppContext) -> TestWindow {
    let app_state = app(cx).await;
    cx.update(|cx| workspace::AppState::set_global(app_state.clone(), cx));
    let mut window = TestWindow::open_with(app_state, silent_agent(), cx);
    bring_window_to_front(&mut window);
    window.click("harness-pill-omp");
    window
}

fn capture_keyword_frame(window: &mut TestWindow) -> Frame {
    window.draw();
    Frame::take(&mut window.cx)
}

fn advance_keyword_clock(window: &mut TestWindow, duration: Duration) -> Frame {
    window.cx.executor().advance_clock(duration);
    window.cx.run_until_parked();
    window.cx.update(|window, cx| {
        window.simulate_next_frame(cx);
    });
    window.cx.run_until_parked();
    window.draw();
    Frame::take(&mut window.cx)
}

fn keyword_word_colours(
    frame: &Frame,
    selector: &str,
    word: &str,
) -> Option<Vec<(char, [i32; 4])>> {
    let letters = frame.letters_in(selector);
    let characters: Vec<char> = letters.iter().map(|letter| letter.character).collect();
    let wanted: Vec<char> = word.chars().collect();
    let start = characters
        .windows(wanted.len())
        .position(|window| window == wanted.as_slice())?;
    Some(
        letters[start..start + wanted.len()]
            .iter()
            .map(|letter| (letter.character, letter.color))
            .collect(),
    )
}

fn require_word_colours(frame: &Frame, selector: &str, word: &str) -> Vec<(char, [i32; 4])> {
    keyword_word_colours(frame, selector, word)
        .unwrap_or_else(|| panic!("{word} is painted in {selector}"))
}

fn assert_keyword_moves(baseline: &Frame, samples: &[Frame], selector: &str, word: &str) {
    let start = require_word_colours(baseline, selector, word);
    let moved = samples.iter().any(|frame| {
        keyword_word_colours(frame, selector, word).is_some_and(|colours| colours != start)
    });
    assert!(moved, "{word} stands still in {selector}");
}

fn assert_keyword_still(frozen: &Frame, samples: &[Frame], selector: &str, word: &str, when: &str) {
    let expected = require_word_colours(frozen, selector, word);
    for (index, frame) in samples.iter().enumerate() {
        assert_eq!(
            keyword_word_colours(frame, selector, word),
            Some(expected.clone()),
            "{word} moves when {when} (sample {index})"
        );
    }
}

fn assert_word_has_distinct_colours(frame: &Frame, selector: &str, word: &str) {
    let colours = require_word_colours(frame, selector, word);
    let distinct: BTreeSet<[i32; 4]> = colours.iter().map(|(_, colour)| *colour).collect();
    assert!(
        distinct.len() > 1,
        "{word} keeps a gradient in {selector}: {colours:?}"
    );
}

fn assert_plain_word_stays(baseline: &Frame, samples: &[Frame], selector: &str, word: &str) {
    let expected = require_word_colours(baseline, selector, word);
    for (index, frame) in samples.iter().enumerate() {
        assert_eq!(
            keyword_word_colours(frame, selector, word),
            Some(expected.clone()),
            "ordinary word {word} moves in sample {index}"
        );
    }
}

fn assert_keyword_still_loops(samples: &[Frame], selector: &str, word: &str) {
    let states: Vec<Vec<(char, [i32; 4])>> = samples
        .iter()
        .map(|frame| require_word_colours(frame, selector, word))
        .collect();
    assert!(
        states.windows(2).any(|pair| pair[0] != pair[1]),
        "{word} stops moving in {selector}: {states:?}"
    );
}

fn assert_omp_keyword_palette(word: &str, colours: &[(char, [i32; 4])]) {
    for &(character, [hue, saturation, lightness, alpha]) in colours {
        assert!(
            alpha >= 95,
            "{word}: {character} keeps its opacity: {alpha}"
        );
        assert!(
            (85..=95).contains(&saturation),
            "{word}: {character} keeps its saturation: {saturation}"
        );
        let hue_kept = match word {
            "ultrathink" => (0..=97).contains(&hue),
            "chillax" => (46..=70).contains(&hue),
            "orchestrate" => (38..=82).contains(&hue),
            "workflowz" => (4..=46).contains(&hue),
            "jevify" => (79..=100).contains(&hue) || hue <= 20,
            _ => panic!("unknown omp keyword {word}"),
        };
        assert!(hue_kept, "{word}: {character} leaves its hue range: {hue}");
        let lightness_kept = if word == "chillax" {
            (42..=64).contains(&lightness)
        } else {
            (59..=65).contains(&lightness)
        };
        assert!(
            lightness_kept,
            "{word}: {character} leaves its lightness range: {lightness}"
        );
    }
}

fn assert_omp_words_painted(frame: &Frame, selector: &str) {
    for word in OMP_WORDS {
        assert_omp_keyword_palette(word, &require_word_colours(frame, selector, word));
        assert_word_has_distinct_colours(frame, selector, word);
    }
}

fn assert_keyword_motion_controls(
    window: &mut TestWindow,
    selector: &str,
    word: &str,
    resumes: bool,
) {
    window.cx.deactivate_window();
    window.draw();
    assert!(
        !window.cx.update(|window, _| window.is_window_active()),
        "the window is inactive"
    );
    let frozen = Frame::take(&mut window.cx);
    let inactive = [
        advance_keyword_clock(window, Duration::from_millis(350)),
        advance_keyword_clock(window, Duration::from_millis(350)),
    ];
    assert_keyword_still(&frozen, &inactive, selector, word, "the window is inactive");
    bring_window_to_front(window);
    assert!(
        window.cx.update(|window, _| window.is_window_active()),
        "the window is active again"
    );
    if resumes {
        let restarted = capture_keyword_frame(window);
        let active = [
            advance_keyword_clock(window, Duration::from_millis(350)),
            advance_keyword_clock(window, Duration::from_millis(350)),
        ];
        assert_keyword_moves(&restarted, &active, selector, word);
    }
    window.cx.update(|_, cx| cx.set_reduce_motion(true));
    window.draw();
    let frozen = Frame::take(&mut window.cx);
    let reduced = [
        advance_keyword_clock(window, Duration::from_millis(350)),
        advance_keyword_clock(window, Duration::from_millis(350)),
    ];
    assert_keyword_still(&frozen, &reduced, selector, word, "Reduce Motion is on");
    window.cx.update(|_, cx| cx.set_reduce_motion(false));
    window.draw();
    if resumes {
        let restarted = Frame::take(&mut window.cx);
        let active = [
            advance_keyword_clock(window, Duration::from_millis(350)),
            advance_keyword_clock(window, Duration::from_millis(350)),
        ];
        assert_keyword_moves(&restarted, &active, selector, word);
    }
}

fn assert_composer_words_shimmer(window: &mut TestWindow, selector: &str) {
    let prompt = "ultrathink chillax orchestrate workflowz jevify about";
    window.type_text(prompt);
    let baseline = capture_keyword_frame(window);
    assert_omp_words_painted(&baseline, selector);
    let early = [
        advance_keyword_clock(window, Duration::from_millis(350)),
        advance_keyword_clock(window, Duration::from_millis(350)),
    ];
    for word in OMP_WORDS {
        assert_keyword_moves(&baseline, &early, selector, word);
        assert_word_has_distinct_colours(&early[1], selector, word);
        assert_omp_keyword_palette(word, &require_word_colours(&early[1], selector, word));
    }
    assert_plain_word_stays(&baseline, &early, selector, "about");
    let late = [
        advance_keyword_clock(window, Duration::from_millis(3300)),
        advance_keyword_clock(window, Duration::from_millis(800)),
        advance_keyword_clock(window, Duration::from_millis(800)),
    ];
    assert_keyword_still_loops(&late, selector, "ultrathink");
    assert_omp_keyword_palette(
        "ultrathink",
        &require_word_colours(&late[2], selector, "ultrathink"),
    );
    assert_keyword_motion_controls(window, selector, "ultrathink", true);
}

fn timeline_keyword_animation_running(window: &TestWindow) -> bool {
    window.view.read_with(&window.cx, |this, cx| {
        let session = this.active_session().expect("a session is shown");
        session
            .view
            .read(cx)
            .timeline
            .read(cx)
            .keyword_shimmer_running()
    })
}

fn step_keyword_clock(window: &mut TestWindow, duration: Duration) {
    window.cx.executor().advance_clock(duration);
    window.cx.run_until_parked();
}

fn assert_chillax_is_not_omp_palette(frame: &Frame, selector: &str) {
    let colours = require_word_colours(frame, selector, "chillax");
    let matches_omp = colours.iter().all(|&(_, [hue, saturation, _, _])| {
        (46..=70).contains(&hue) && (85..=95).contains(&saturation)
    });
    assert!(
        !matches_omp,
        "chillax does not keep omp's palette: {colours:?}"
    );
}

fn assert_word_has_one_colour(frame: &Frame, selector: &str, word: &str) {
    let colours = require_word_colours(frame, selector, word);
    let distinct: BTreeSet<[i32; 4]> = colours.iter().map(|(_, colour)| *colour).collect();
    assert_eq!(
        distinct.len(),
        1,
        "{word} has no keyword colours in {selector}: {colours:?}"
    );
}

#[test]
fn message_field_keywords_shimmer_and_keep_their_own_colours() {
    run_keyword_animation(0..1, async |cx| {
        let mut window = open_keyword_conversation(Harness::Omp, "work", cx).await;
        assert_composer_words_shimmer(&mut window, "thread-composer");
    });
}

#[test]
fn start_page_keywords_shimmer_and_keep_their_own_colours() {
    run_keyword_animation(0..1, async |cx| {
        let mut window = open_keyword_start_page(cx).await;
        assert_composer_words_shimmer(&mut window, "start-session-card");
    });
}

#[test]
fn claude_code_keywords_shimmer_in_the_message_field() {
    run_keyword_animation(0..1, async |cx| {
        let mut window = open_keyword_conversation(Harness::ClaudeCode, "work", cx).await;
        window.type_text("ultrathink ultracode about");
        let selector = "thread-composer";
        let baseline = capture_keyword_frame(&mut window);
        let words = ["ultrathink", "ultracode"];
        for word in words {
            assert_word_has_distinct_colours(&baseline, selector, word);
        }
        let early = [
            advance_keyword_clock(&mut window, Duration::from_millis(350)),
            advance_keyword_clock(&mut window, Duration::from_millis(350)),
        ];
        for word in words {
            assert_keyword_moves(&baseline, &early, selector, word);
            assert_word_has_distinct_colours(&early[1], selector, word);
        }
        assert_plain_word_stays(&baseline, &early, selector, "about");
    });
}

#[test]
fn sent_message_keywords_shimmer_and_keep_their_own_colours() {
    run_keyword_animation(0..1, async |cx| {
        let prompt = "ultrathink chillax orchestrate workflowz jevify about";
        let mut window = open_keyword_conversation(Harness::Omp, prompt, cx).await;
        let selector = "message-text-0";
        let baseline = capture_keyword_frame(&mut window);
        assert_omp_words_painted(&baseline, selector);
        let early = [
            advance_keyword_clock(&mut window, Duration::from_millis(350)),
            advance_keyword_clock(&mut window, Duration::from_millis(350)),
        ];
        for word in OMP_WORDS {
            assert_keyword_moves(&baseline, &early, selector, word);
            assert_omp_keyword_palette(word, &require_word_colours(&early[1], selector, word));
            assert_word_has_distinct_colours(&early[1], selector, word);
        }
        assert_plain_word_stays(&baseline, &early, selector, "about");
        assert_keyword_motion_controls(&mut window, selector, "ultrathink", false);
    });
}

#[test]
fn keywords_in_sight_of_a_folded_message_shimmer() {
    run_keyword_animation(0..1, async |cx| {
        let prompt = format!("ultrathink\n{}", "plain line\n".repeat(20));
        let mut window = open_keyword_conversation(Harness::Omp, &prompt, cx).await;
        let selector = "message-text-0";
        let baseline = capture_keyword_frame(&mut window);
        let early = [
            advance_keyword_clock(&mut window, Duration::from_millis(350)),
            advance_keyword_clock(&mut window, Duration::from_millis(350)),
        ];
        assert_keyword_moves(&baseline, &early, selector, "ultrathink");
    });
}

#[test]
fn hidden_sent_keywords_do_not_keep_the_window_drawing() {
    run_keyword_animation(0..1, async |cx| {
        let plain = "plain line\n".repeat(20);
        let hidden = "ultrathink\n".repeat(20);
        let prompt = format!("{plain}{hidden}");
        let mut window = open_keyword_conversation(Harness::Omp, &prompt, cx).await;
        keep_caret_still(&mut window);
        window.draw();
        window.cx.run_until_parked();
        window.draw();
        let frame = Frame::take(&mut window.cx);
        assert!(
            frame.text_in("message-text-0").contains("plainline"),
            "the message is on screen: {}",
            frame.text_in("message-text-0")
        );
        assert!(
            keyword_word_colours(&frame, "message-text-0", "ultrathink").is_none(),
            "the folded words are out of sight"
        );
        for _ in 0..5 {
            step_keyword_clock(&mut window, Duration::from_millis(100));
            assert!(
                !timeline_keyword_animation_running(&window),
                "hidden words animate"
            );
        }
    });
}

#[test]
fn switching_harness_updates_keyword_animation_rules() {
    run_keyword_animation(0..1, async |cx| {
        let mut window = open_keyword_start_page(cx).await;
        window.type_text_in_prompt("ultrathink chillax about");
        let selector = "start-session-card";
        let omp = capture_keyword_frame(&mut window);
        assert_omp_keyword_palette("chillax", &require_word_colours(&omp, selector, "chillax"));
        let omp_early = [
            advance_keyword_clock(&mut window, Duration::from_millis(350)),
            advance_keyword_clock(&mut window, Duration::from_millis(350)),
        ];
        assert_keyword_moves(&omp, &omp_early, selector, "ultrathink");

        window.click("harness-pill-claude");
        let claude = capture_keyword_frame(&mut window);
        assert_chillax_is_not_omp_palette(&claude, selector);
        let claude_early = [
            advance_keyword_clock(&mut window, Duration::from_millis(350)),
            advance_keyword_clock(&mut window, Duration::from_millis(350)),
        ];
        assert_keyword_moves(&claude, &claude_early, selector, "ultrathink");
        assert_chillax_is_not_omp_palette(&claude_early[1], selector);

        window.click("harness-pill-codex");
        let codex = capture_keyword_frame(&mut window);
        assert_eq!(
            editor_keyword_animations_running(),
            0,
            "a harness without keywords drops the animation"
        );
        assert_word_has_one_colour(&codex, selector, "ultrathink");
        let codex_later = [
            advance_keyword_clock(&mut window, Duration::from_millis(350)),
            advance_keyword_clock(&mut window, Duration::from_millis(350)),
        ];
        assert_keyword_still(
            &codex,
            &codex_later,
            selector,
            "ultrathink",
            "the harness has no keywords",
        );
    });
}

#[test]
fn hidden_start_page_draft_stops_animating_and_resumes() {
    run_keyword_animation(0..1, async |cx| {
        let mut window = open_keyword_start_page(cx).await;
        window.type_text_in_prompt("ultrathink about");
        let selector = "start-session-card";
        let baseline = capture_keyword_frame(&mut window);
        let early = [
            advance_keyword_clock(&mut window, Duration::from_millis(350)),
            advance_keyword_clock(&mut window, Duration::from_millis(350)),
        ];
        assert_keyword_moves(&baseline, &early, selector, "ultrathink");
        assert_eq!(editor_keyword_animations_running(), 1);

        add_session(&window.view, Harness::Omp, "work", &mut window.cx);
        window.finish_turn(0);
        window.draw();
        step_keyword_clock(&mut window, Duration::from_millis(100));
        step_keyword_clock(&mut window, Duration::from_millis(100));
        assert_eq!(
            editor_keyword_animations_running(),
            0,
            "the hidden start page stops animating"
        );

        window.view.update(&mut window.cx, |this, cx| {
            this.active_session = None;
            cx.notify();
        });
        window.draw();
        assert_eq!(
            editor_keyword_animations_running(),
            1,
            "the start page restarts when it is drawn again"
        );
        let restarted = capture_keyword_frame(&mut window);
        let later = [
            advance_keyword_clock(&mut window, Duration::from_millis(350)),
            advance_keyword_clock(&mut window, Duration::from_millis(350)),
        ];
        assert_keyword_moves(&restarted, &later, selector, "ultrathink");
    });
}

#[test]
fn retained_session_keywords_stop_animating_and_resume() {
    run_keyword_animation(0..1, async |cx| {
        let mut window = open_keyword_conversation(Harness::Omp, "first", cx).await;
        window.type_text("ultrathink about");
        let selector = "thread-composer";
        let baseline = capture_keyword_frame(&mut window);
        let early = [
            advance_keyword_clock(&mut window, Duration::from_millis(350)),
            advance_keyword_clock(&mut window, Duration::from_millis(350)),
        ];
        assert_keyword_moves(&baseline, &early, selector, "ultrathink");
        assert_eq!(editor_keyword_animations_running(), 1);
        let first = window.active().expect("the first session is active");

        add_session(&window.view, Harness::KiroCli, "second", &mut window.cx);
        window.draw();
        step_keyword_clock(&mut window, Duration::from_millis(100));
        step_keyword_clock(&mut window, Duration::from_millis(100));
        assert_eq!(
            editor_keyword_animations_running(),
            0,
            "the retained session stops animating"
        );

        window.click(&session_row(first));
        window.draw();
        assert_eq!(window.active(), Some(first));
        assert_eq!(
            editor_keyword_animations_running(),
            1,
            "the session restarts when it is drawn again"
        );
        let restarted = capture_keyword_frame(&mut window);
        let later = [
            advance_keyword_clock(&mut window, Duration::from_millis(350)),
            advance_keyword_clock(&mut window, Duration::from_millis(350)),
        ];
        assert_keyword_moves(&restarted, &later, selector, "ultrathink");
    });
}
