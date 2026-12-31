use super::attachment_tests::{external_paths, file_agent};
use super::*;
use crate::typing::{PaintedSegment, painted, painted_lines};
use gpui::{EntityInputHandler as _, UpdateGlobal as _};

/// The composer's keys, with those the base keymap and Flint's overrides add over them.
fn init(cx: &mut TestAppContext) -> Arc<AppState> {
    let app_state = super::init(cx);
    cx.update(|cx| {
        for keymap in [
            include_str!("../../../../../assets/keymaps/macos/jetbrains.json"),
            include_str!("../../../../../assets/keymaps/specific-overrides-macos.json"),
        ] {
            let bindings = match settings::KeymapFile::load(keymap, cx) {
                KeymapFileLoadResult::Success { key_bindings }
                | KeymapFileLoadResult::SomeFailedToLoad { key_bindings, .. } => key_bindings,
                KeymapFileLoadResult::JsonParseFailure { error } => {
                    panic!("the keymap does not parse: {error}")
                }
            };
            cx.bind_keys(bindings);
        }
    });
    app_state
}

fn open_chat<'a>(
    launcher: &Arc<FakeLauncher>,
    cx: &'a mut TestAppContext,
) -> (Entity<ThreadView>, &'a mut VisualTestContext) {
    let app_state = init(cx);
    open(Harness::ClaudeCode, launcher, &app_state, cx)
}

fn say(text: &str, cx: &mut VisualTestContext) {
    cx.simulate_input(text);
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

fn type_text(text: &str, cx: &mut VisualTestContext) {
    cx.simulate_input(text);
    cx.run_until_parked();
}

fn press(keys: &str, cx: &mut VisualTestContext) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
}

/// What is shown behind the cursor.
fn offered(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> Option<String> {
    view.read_with(cx, |view, cx| painted(&view.composer, cx))
}

fn field_height(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> gpui::Pixels {
    view.read_with(cx, |view, cx| {
        let bounds = view.composer.read(cx).last_bounds();
        bounds.expect("the field is drawn").size.height
    })
}

#[gpui::test]
async fn words_of_sent_prompts_are_offered_and_accepted_with_tab(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_chat(&launcher, cx);
    say("please refactor the parser", cx);
    say("please refactor the parser", cx);

    type_text("please refa", cx);
    assert_eq!(offered(&view, cx).as_deref(), Some("ctor"));
    assert_eq!(
        composer_text(&view, cx),
        "please refa",
        "an offer is not part of the text"
    );
    press("tab", cx);
    assert_eq!(composer_text(&view, cx), "please refactor");

    assert_eq!(offered(&view, cx).as_deref(), Some(" the parser"));
    press("tab", cx);
    assert_eq!(composer_text(&view, cx), "please refactor the parser");
}

#[gpui::test]
async fn an_offer_can_be_taken_word_by_word_dismissed_and_is_never_sent(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_chat(&launcher, cx);
    say("please refactor the parser", cx);
    say("please refactor the parser", cx);

    type_text("please refactor", cx);
    let height = field_height(&view, cx);
    press("alt-right", cx);
    assert_eq!(composer_text(&view, cx), "please refactor the");
    assert_eq!(offered(&view, cx).as_deref(), Some(" parser"));
    assert_eq!(field_height(&view, cx), height);

    press("escape", cx);
    assert_eq!(offered(&view, cx), None);
    assert_eq!(composer_text(&view, cx), "please refactor the");

    type_text(" pars", cx);
    assert_eq!(offered(&view, cx).as_deref(), Some("er"));
    press("enter", cx);
    let sent = prompts(&launcher);
    assert_eq!(
        sent.last(),
        Some(&json!([{"type": "text", "text": "please refactor the pars"}]))
    );
}

#[gpui::test]
async fn words_in_cyrillic_are_completed_in_a_mixed_prompt(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_chat(&launcher, cx);
    say("перевір будь ласка refactoring", cx);
    say("перевір будь ласка refactoring", cx);

    type_text("переві", cx);
    assert_eq!(offered(&view, cx).as_deref(), Some("р"));
    press("tab", cx);
    assert_eq!(composer_text(&view, cx), "перевір");
}

#[gpui::test]
async fn nothing_is_offered_in_code_or_when_predictive_typing_is_off(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_chat(&launcher, cx);
    say("please refactor the parser", cx);
    say("please refactor the parser", cx);

    for code in ["`please refa", "see src/refa", "/refa"] {
        clear(&view, cx);
        type_text(code, cx);
        assert_eq!(offered(&view, cx), None, "{code}");
    }

    clear(&view, cx);
    cx.update(|_, cx| {
        settings::SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.workspace.agents_window_predictive_typing = Some(false);
            });
        });
    });
    type_text("please refa", cx);
    assert_eq!(offered(&view, cx), None);
}

#[gpui::test]
async fn learned_words_can_be_forgotten(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_chat(&launcher, cx);
    say("deploy to zorblax", cx);
    say("deploy to zorblax", cx);

    type_text("zorb", cx);
    assert_eq!(offered(&view, cx).as_deref(), Some("lax"));
    press("ctrl-alt-backspace", cx);
    clear(&view, cx);
    type_text("zorb", cx);
    assert_ne!(offered(&view, cx).as_deref(), Some("lax"));
}

struct FakeSpellChecker;

impl predictive_text::SpellChecker for FakeSpellChecker {
    fn correction(&self, _: &str, word: &str) -> Option<String> {
        (word == "recieve").then(|| "receive".to_owned())
    }

    fn completions(&self, _: &str, _: &str) -> Vec<String> {
        Vec::new()
    }
}

#[gpui::test]
async fn a_misspelled_word_is_replaced_only_when_accepted(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let app_state = init(cx);
    cx.update(|cx| crate::typing::use_spell_checker(Arc::new(FakeSpellChecker), cx));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);

    type_text("we recieve ", cx);
    assert_eq!(offered(&view, cx).as_deref(), Some(" → receive"));
    assert_eq!(composer_text(&view, cx), "we recieve ");
    press("tab", cx);
    assert_eq!(composer_text(&view, cx), "we receive ");
}

#[gpui::test]
async fn the_start_page_offers_words_and_starts_without_the_offer(cx: &mut TestAppContext) {
    let app_state = crate::tests::window::init(cx);
    let launcher = crate::tests::window::echo_agent();
    let (window, mut cx) = crate::tests::window::open(app_state, Vec::new(), launcher, cx);
    let cx = &mut cx;
    // The prompts that start sessions are learned as well as those sent in them.
    for _ in 0..2 {
        crate::tests::window::add_session(
            &window,
            Harness::ClaudeCode,
            "please refactor the parser",
            cx,
        );
    }
    cx.dispatch_action(crate::NewSession);
    cx.run_until_parked();
    window.update_in(cx, |this, window, cx| {
        window.focus(&this.prompt_editor.focus_handle(cx), cx)
    });
    cx.run_until_parked();
    let text = |cx: &mut VisualTestContext| {
        window.read_with(cx, |this, cx| this.prompt_editor.read(cx).text(cx))
    };

    type_text("please refa", cx);
    let offer = window.read_with(cx, |this, cx| painted(&this.prompt_editor, cx));
    assert_eq!(offer.as_deref(), Some("ctor"));
    press("tab", cx);
    assert_eq!(text(cx), "please refactor");
    type_text(" ", cx);
    let offer = window.read_with(cx, |this, cx| painted(&this.prompt_editor, cx));
    assert_eq!(offer.as_deref(), Some("the parser"));
}

#[gpui::test]
async fn nothing_is_offered_where_text_follows_on_the_line(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_chat(&launcher, cx);
    say("please refactor the parser", cx);
    say("please refactor the parser", cx);

    type_text("please refa the old one", cx);
    press(&["left"; 12].join(" "), cx);
    assert_eq!(offered(&view, cx), None);
    press("tab", cx);
    let text = composer_text(&view, cx);
    assert!(!text.contains("refactor"), "tab took an offer: {text:?}");
}

// Which of the two tasks runs first differs between seeds.
#[gpui::test(iterations = 20)]
async fn every_prompt_is_learned_when_one_follows_at_once(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_chat(&launcher, cx);
    cx.update(|_, cx| {
        crate::typing::learn("deploy to zorblax", cx);
        crate::typing::learn("deploy to zorblax", cx);
    });
    cx.run_until_parked();

    type_text("zorb", cx);
    assert_eq!(offered(&view, cx).as_deref(), Some("lax"));
}
fn paste_picture(cx: &mut VisualTestContext, bytes: &[u8]) {
    cx.write_to_clipboard(gpui::ClipboardItem::new_image(&gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        bytes.to_vec(),
    )));
    press("cmd-v", cx);
}

fn busy_agent() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {"image": true}}),
            ),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            _ => {}
        }
    }))
}

fn lines_of(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<PaintedSegment> {
    cx.update(|_, cx| painted_lines(editor, cx))
}

fn fill_until_offer_is_shortened(
    editor: &Entity<Editor>,
    cx: &mut VisualTestContext,
) -> Vec<PaintedSegment> {
    let mut last_full: Option<String> = None;
    let mut last_lines: Vec<PaintedSegment> = Vec::new();
    for _ in 0..60 {
        type_text("cart ", cx);
        let lines = lines_of(editor, cx);
        let Some(full) = cx.read(|cx| painted(editor, cx)) else {
            last_lines = lines;
            continue;
        };
        if lines.len() == 1 && lines[0].text.len() < full.len() {
            return lines;
        }
        last_full = Some(full);
        last_lines = lines;
    }
    let text = cx.read(|cx| editor.read(cx).text(cx));
    panic!("the offer was never shortened: full={last_full:?} lines={last_lines:?} text={text:?}");
}

fn learn_carts(cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        for _ in 0..5 {
            crate::typing::learn("cart floccinaucinihilipilification", cx);
        }
    });
    cx.run_until_parked();
}

fn assert_shortened_offer(lines: &[PaintedSegment], full: &str) {
    assert_eq!(lines.len(), 1, "{lines:?}");
    let line = &lines[0];
    assert!(line.text.ends_with('…'), "no ellipsis: {line:?}");
    assert!(
        full.starts_with(line.text.trim_end_matches('…')),
        "the shown part is not the start of the offer: {line:?} in {full:?}"
    );
    assert!(
        line.origin.x + line.width <= line.bounds.right() + px(1.),
        "past the right edge: {line:?}"
    );
    assert!(
        line.origin.y + line.line_height <= line.bounds.bottom() + px(1.),
        "drawn below the field: {line:?}"
    );
}

#[gpui::test]
async fn an_offer_that_reaches_the_right_edge_is_shortened_with_an_ellipsis_in_the_message_field(
    cx: &mut TestAppContext,
) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_chat(&launcher, cx);
    learn_carts(cx);
    draw(cx);
    let before = cx
        .debug_bounds("thread-composer")
        .expect("the composer is drawn")
        .size
        .height;
    let editor = view.read_with(cx, |view, _| view.composer.clone());
    let lines = fill_until_offer_is_shortened(&editor, cx);
    assert!(
        !lines.is_empty(),
        "the offer was never shortened at the right edge"
    );
    draw(cx);
    let lines = lines_of(&editor, cx);
    let full = cx
        .read(|cx| painted(&editor, cx))
        .expect("an offer is shown");
    assert_shortened_offer(&lines, &full);
    let card = cx
        .debug_bounds("thread-composer")
        .expect("the composer is drawn");
    assert!(
        card.size.height <= before + px(1.),
        "the card grew for an offer: {before:?} then {:?}",
        card.size.height
    );

    let before_text = composer_text(&view, cx);
    press("tab", cx);
    let after = composer_text(&view, cx);
    assert!(
        after.len() > before_text.len() && after.starts_with(&before_text),
        "tab took the whole offer: {before_text:?} then {after:?}"
    );
}

#[gpui::test]
async fn an_offer_that_reaches_the_right_edge_is_shortened_with_an_ellipsis_on_the_start_page(
    cx: &mut TestAppContext,
) {
    let app_state = crate::tests::window::init(cx);
    let launcher = crate::tests::window::echo_agent();
    let (window, mut cx) = crate::tests::window::open(app_state, Vec::new(), launcher, cx);
    let cx = &mut cx;
    window.update_in(cx, |this, window, cx| {
        window.focus(&this.prompt_editor.focus_handle(cx), cx)
    });
    cx.run_until_parked();
    learn_carts(cx);
    draw(cx);
    let before = cx
        .debug_bounds("start-session-card")
        .expect("the card is drawn")
        .size
        .height;
    let editor = window.read_with(cx, |this, _| this.prompt_editor.clone());
    let lines = fill_until_offer_is_shortened(&editor, cx);
    assert!(
        !lines.is_empty(),
        "the offer was never shortened at the right edge"
    );
    draw(cx);
    let lines = lines_of(&editor, cx);
    let full = cx
        .read(|cx| painted(&editor, cx))
        .expect("an offer is shown");
    assert_shortened_offer(&lines, &full);
    let card = cx
        .debug_bounds("start-session-card")
        .expect("the card is drawn");
    assert!(
        card.size.height <= before + px(1.),
        "the card grew for an offer: {before:?} then {:?}",
        card.size.height
    );

    let before_text = window.read_with(cx, |this, cx| this.prompt_editor.read(cx).text(cx));
    press("tab", cx);
    let after = window.read_with(cx, |this, cx| this.prompt_editor.read(cx).text(cx));
    assert!(
        after.len() > before_text.len() && after.starts_with(&before_text),
        "tab took the whole offer: {before_text:?} then {after:?}"
    );
}

#[gpui::test]
async fn an_offer_that_reaches_the_right_edge_is_shortened_with_an_ellipsis_in_a_waiting_message(
    cx: &mut TestAppContext,
) {
    let launcher = busy_agent();
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    learn_carts(cx);
    say("first task", cx);
    say("second task", cx);
    click_at(cx, "thread-queue-change-0");
    draw(cx);
    let before = cx
        .debug_bounds("thread-composer")
        .expect("the composer is drawn")
        .size
        .height;
    let editor = view
        .read_with(cx, |view, cx| {
            view.composer_area
                .read(cx)
                .queued_edit
                .as_ref()
                .map(|(editor, _)| editor.clone())
        })
        .expect("the waiting message is being edited");
    let lines = fill_until_offer_is_shortened(&editor, cx);
    assert!(
        !lines.is_empty(),
        "the offer was never shortened at the right edge"
    );
    draw(cx);
    let lines = lines_of(&editor, cx);
    let full = cx
        .read(|cx| painted(&editor, cx))
        .expect("an offer is shown");
    assert_shortened_offer(&lines, &full);
    let card = cx
        .debug_bounds("thread-composer")
        .expect("the composer is drawn");
    assert!(
        card.size.height <= before + px(1.),
        "the card grew for an offer: {before:?} then {:?}",
        card.size.height
    );
}

#[gpui::test]
async fn an_offer_starts_at_the_cursor_with_pictures_attached(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_chat(&launcher, cx);
    say(
        "look at this screenshot and compare the other screenshot carefully and look at this screenshot",
        cx,
    );
    say(
        "look at this screenshot and compare the other screenshot carefully and look at this screenshot",
        cx,
    );
    let long = "look at this screenshot and compare the other screenshot carefully and look at this screensh";
    let origin_x = |view: &Entity<ThreadView>, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| painted_lines(&view.composer, cx)[0].origin.x)
    };

    type_text("look at this screensh", cx);
    assert_eq!(offered(&view, cx).as_deref(), Some("ot"));
    let bare = origin_x(&view, cx);

    press("cmd-a", cx);
    press("backspace", cx);
    type_text(long, cx);
    assert_eq!(offered(&view, cx).as_deref(), Some("ot"));
    let bare_long = origin_x(&view, cx);

    press("cmd-a", cx);
    press("backspace", cx);
    paste_picture(cx, b"one");
    type_text("look at this screensh", cx);
    assert_eq!(offered(&view, cx).as_deref(), Some("ot"));
    let one = origin_x(&view, cx);
    assert!(
        one - bare < px(1.) && one - bare > -px(1.),
        "one picture moves the offer to {one:?} instead of {bare:?}"
    );

    press("cmd-a", cx);
    press("backspace", cx);
    paste_picture(cx, b"two");
    paste_picture(cx, b"three");
    type_text("look at this screensh", cx);
    assert_eq!(offered(&view, cx).as_deref(), Some("ot"));
    assert_eq!(
        composer_text(&view, cx),
        "[Image #1] [Image #2] [Image #3] look at this screensh"
    );
    let composer = view.read_with(cx, |view, _| view.composer.clone());
    let displayed = cx.update(|_, cx| composer.update(cx, |editor, cx| editor.display_text(cx)));
    assert_eq!(displayed, "⋯⋯⋯look at this screensh");
    let two = origin_x(&view, cx);
    assert!(
        two - bare < px(1.) && two - bare > -px(1.),
        "more pictures move the offer to {two:?} instead of {bare:?}"
    );

    press("cmd-a", cx);
    press("backspace", cx);
    type_text(long, cx);
    assert_eq!(offered(&view, cx).as_deref(), Some("ot"));
    let wrapped = origin_x(&view, cx);
    assert!(
        wrapped - bare_long < px(1.) && wrapped - bare_long > -px(1.),
        "on a wrapped row pictures move the offer to {wrapped:?} instead of {bare_long:?}"
    );
}

#[gpui::test]
async fn an_offer_starts_at_the_cursor_after_a_picture_was_removed(cx: &mut TestAppContext) {
    let app_state = init(cx);
    for (prompt, typed, offer) in [
        ("перевір будь ласка", "переві", "р"),
        ("please refactor the parser", "please refa", "ctor"),
    ] {
        for removed_with in ["backspace", "clearing the field"] {
            // A removed picture leaves a trace in its field, so every case gets a new one.
            let launcher = agent(json!([]), json!([]));
            let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
            let composer = view.read_with(cx, |view, _| view.composer.clone());
            say(prompt, cx);
            say(prompt, cx);

            type_text(typed, cx);
            let without_picture = lines_of(&composer, cx);
            assert_eq!(without_picture[0].text, offer);
            clear(&view, cx);

            paste_picture(cx, b"one");
            assert_ne!(composer_text(&view, cx), "", "the picture is attached");
            if removed_with == "backspace" {
                press("backspace", cx);
            } else {
                clear(&view, cx);
            }
            assert_eq!(composer_text(&view, cx), "");

            type_text(typed, cx);
            let lines = lines_of(&composer, cx);
            assert_eq!(lines[0].text, offer);
            assert_eq!(
                lines[0].origin.x, without_picture[0].origin.x,
                "{typed:?} after {removed_with}"
            );
        }
    }
}

#[gpui::test]
async fn selecting_all_and_typing_keeps_the_attached_pictures(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_chat(&launcher, cx);
    paste_picture(cx, b"one");
    paste_picture(cx, b"two");
    type_text("hello world", cx);
    assert_eq!(
        composer_text(&view, cx),
        "[Image #1] [Image #2] hello world"
    );

    press("cmd-a", cx);
    type_text("new text", cx);
    assert_eq!(composer_text(&view, cx), "[Image #1] [Image #2] new text");
    draw(cx);
    assert_bounds(cx, "attached-image-1");
    assert_bounds(cx, "attached-image-2");

    press("cmd-z", cx);
    assert_eq!(composer_text(&view, cx), "[Image #1] [Image #2] new tex");

    press("cmd-a", cx);
    press("backspace", cx);
    assert_eq!(composer_text(&view, cx), "[Image #1] [Image #2] ");

    type_text("again", cx);
    press("cmd-a", cx);
    press("cmd-x", cx);
    assert_eq!(composer_text(&view, cx), "[Image #1] [Image #2] ");
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some("again".to_string())
    );

    type_text("more", cx);
    press("cmd-shift-up", cx);
    press("delete", cx);
    assert_eq!(composer_text(&view, cx), "[Image #1] [Image #2] ");
    draw(cx);
    assert_bounds(cx, "attached-image-1");
}

#[gpui::test]
async fn selecting_all_with_a_picture_in_the_middle_and_typing_keeps_it_once(
    cx: &mut TestAppContext,
) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_chat(&launcher, cx);
    type_text("look at this", cx);
    paste_picture(cx, b"one");
    type_text("and fix it", cx);
    let original = composer_text(&view, cx);
    assert_eq!(original, "look at this[Image #1] and fix it");

    press("cmd-a", cx);
    type_text("new", cx);
    assert_eq!(composer_text(&view, cx), "[Image #1] new");
    draw(cx);
    assert_bounds(cx, "attached-image-1");
    let composer = view.read_with(cx, |view, _| view.composer.clone());
    let displayed = cx.update(|_, cx| composer.update(cx, |editor, cx| editor.display_text(cx)));
    assert!(
        !displayed.contains("[Image #1]"),
        "the marker is shown in the field: {displayed:?}"
    );

    press("cmd-z", cx);
    assert_eq!(composer_text(&view, cx), "[Image #1] ne");

    press("cmd-shift-z", cx);
    assert_eq!(composer_text(&view, cx), "[Image #1] new");
}

#[gpui::test]
async fn selecting_all_with_only_pictures_and_typing_drops_them(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_chat(&launcher, cx);
    paste_picture(cx, b"one");
    paste_picture(cx, b"two");
    assert_eq!(composer_text(&view, cx), "[Image #1] [Image #2] ");

    press("cmd-a", cx);
    type_text("new", cx);
    assert_eq!(composer_text(&view, cx), "new");
    draw(cx);
    assert!(!has_bounds(cx, "attached-image-1"));
    assert!(!has_bounds(cx, "attached-image-2"));
}

#[gpui::test]
async fn pasting_the_same_text_over_all_keeps_the_attached_pictures(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_chat(&launcher, cx);
    paste_picture(cx, b"one");
    type_text("hello world", cx);
    assert_eq!(composer_text(&view, cx), "[Image #1] hello world");

    press("cmd-a", cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("hello world".to_string()));
    press("cmd-v", cx);
    assert_eq!(composer_text(&view, cx), "[Image #1] hello world");
    draw(cx);
    assert_bounds(cx, "attached-image-1");

    press("cmd-a", cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
        "please hello world".to_string(),
    ));
    press("cmd-v", cx);
    assert_eq!(composer_text(&view, cx), "[Image #1] please hello world");
}

#[gpui::test]
async fn pasting_the_same_word_then_typing_over_all_keeps_the_attached_pictures(
    cx: &mut TestAppContext,
) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_chat(&launcher, cx);
    paste_picture(cx, b"one");
    type_text("hello world", cx);

    press("alt-shift-left", cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("world".to_string()));
    press("cmd-v", cx);
    assert_eq!(composer_text(&view, cx), "[Image #1] hello world");

    press("cmd-a", cx);
    type_text("new", cx);
    assert_eq!(composer_text(&view, cx), "[Image #1] new");
    draw(cx);
    assert_bounds(cx, "attached-image-1");
}

#[gpui::test]
async fn composing_with_an_input_method_over_all_text_keeps_the_attached_pictures(
    cx: &mut TestAppContext,
) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_chat(&launcher, cx);
    paste_picture(cx, b"one");
    type_text("hello", cx);
    assert_eq!(composer_text(&view, cx), "[Image #1] hello");

    let composer = view.read_with(cx, |view, _| view.composer.clone());
    press("cmd-a", cx);
    composer.update_in(cx, |editor, window, cx| {
        editor.replace_and_mark_text_in_range(None, "n", None, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "[Image #1] n");

    composer.update_in(cx, |editor, window, cx| {
        editor.replace_and_mark_text_in_range(None, "ni", None, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "[Image #1] ni");

    composer.update_in(cx, |editor, window, cx| {
        editor.replace_text_in_range(None, "ni", window, cx);
    });
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "[Image #1] ni");
    draw(cx);
    assert_bounds(cx, "attached-image-1");
}

#[gpui::test]
async fn backspace_over_all_text_then_behind_the_picture_removes_it(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_chat(&launcher, cx);
    paste_picture(cx, b"one");
    type_text("hello", cx);

    press("cmd-a", cx);
    press("backspace", cx);
    assert_eq!(composer_text(&view, cx), "[Image #1] ");
    draw(cx);
    assert_bounds(cx, "attached-image-1");

    press("backspace", cx);
    assert_eq!(composer_text(&view, cx), "");
    draw(cx);
    assert!(!has_bounds(cx, "attached-image-1"));
}

#[gpui::test]
async fn backspace_over_all_text_then_behind_the_picture_removes_it_on_the_start_page(
    cx: &mut TestAppContext,
) {
    let app_state = crate::tests::window::init(cx);
    let launcher = crate::tests::window::echo_agent();
    let (window, mut cx) = crate::tests::window::open(app_state, Vec::new(), launcher, cx);
    let cx = &mut cx;
    window.update_in(cx, |this, window, cx| {
        window.focus(&this.prompt_editor.focus_handle(cx), cx)
    });
    cx.run_until_parked();
    let text = |cx: &mut VisualTestContext| {
        window.read_with(cx, |this, cx| this.prompt_editor.read(cx).text(cx))
    };

    paste_picture(cx, b"one");
    type_text("hello", cx);
    assert_eq!(text(cx), "[Image #1] hello");

    press("cmd-a", cx);
    press("backspace", cx);
    assert_eq!(text(cx), "[Image #1] ");
    draw(cx);
    assert_bounds(cx, "attached-image-1");

    press("backspace", cx);
    assert_eq!(text(cx), "");
    draw(cx);
    assert!(!has_bounds(cx, "attached-image-1"));
}

#[gpui::test]
async fn one_undo_with_app_grouping_takes_back_typing_over_all_text(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_chat(&launcher, cx);
    paste_picture(cx, b"one");
    type_text("hello world", cx);
    let composer = view.read_with(cx, |view, _| view.composer.clone());
    composer.update(cx, |editor, cx| {
        editor.buffer().update(cx, |buffer, cx| {
            buffer.finalize_last_transaction(cx);
            if let Some(buffer) = buffer.as_singleton() {
                buffer.update(cx, |buffer, _| {
                    buffer.set_group_interval(std::time::Duration::from_millis(300))
                });
            }
        });
    });

    press("cmd-a", cx);
    type_text("new text", cx);
    assert_eq!(composer_text(&view, cx), "[Image #1] new text");

    press("cmd-z", cx);
    assert_eq!(composer_text(&view, cx), "[Image #1] hello world");

    press("cmd-shift-z", cx);
    assert_eq!(composer_text(&view, cx), "[Image #1] new text");
}

#[gpui::test]
async fn removing_a_picture_with_its_cross_then_typing_over_all_text_keeps_it_gone(
    cx: &mut TestAppContext,
) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_chat(&launcher, cx);
    paste_picture(cx, b"one");
    type_text("hello world", cx);

    draw(cx);
    click_at(cx, "remove-attached-image-1");
    assert_eq!(composer_text(&view, cx), "hello world");

    press("cmd-a", cx);
    type_text("new", cx);
    assert_eq!(composer_text(&view, cx), "new");
    draw(cx);
    assert!(!has_bounds(cx, "attached-image-1"));
}

#[gpui::test]
async fn cmd_backspace_keeps_the_attached_pictures(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_chat(&launcher, cx);
    paste_picture(cx, b"one");
    type_text("hello world", cx);

    press("cmd-backspace", cx);
    assert_eq!(composer_text(&view, cx), "[Image #1] ");
    draw(cx);
    assert_bounds(cx, "attached-image-1");
}

#[gpui::test]
async fn shift_left_across_a_picture_and_typing_keeps_it(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_chat(&launcher, cx);
    type_text("look at this", cx);
    paste_picture(cx, b"one");
    type_text("and fix it", cx);
    assert_eq!(
        composer_text(&view, cx),
        "look at this[Image #1] and fix it"
    );

    press(&["shift-left"; 20].join(" "), cx);
    type_text("new", cx);
    assert_eq!(composer_text(&view, cx), "[Image #1] loonew");
    draw(cx);
    assert_bounds(cx, "attached-image-1");
}

#[gpui::test]
async fn dragging_across_a_picture_and_typing_keeps_it(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_chat(&launcher, cx);
    type_text("look at this", cx);
    paste_picture(cx, b"one");
    type_text("and fix it", cx);
    assert_eq!(
        composer_text(&view, cx),
        "look at this[Image #1] and fix it"
    );

    draw(cx);
    let bounds = view.read_with(cx, |view, cx| {
        *view
            .composer
            .read(cx)
            .last_bounds()
            .expect("the field is drawn")
    });
    let start = gpui::point(bounds.left(), bounds.center().y);
    let end = gpui::point(bounds.right(), bounds.center().y);
    cx.simulate_mouse_down(start, gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.simulate_mouse_move(end, Some(gpui::MouseButton::Left), gpui::Modifiers::none());
    cx.simulate_mouse_up(end, gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.run_until_parked();

    type_text("new", cx);
    assert_eq!(composer_text(&view, cx), "[Image #1] new");
    draw(cx);
    assert_bounds(cx, "attached-image-1");
}

#[gpui::test]
async fn copying_and_cutting_never_put_an_image_marker_on_the_clipboard(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_chat(&launcher, cx);
    paste_picture(cx, b"one");
    type_text("hello world", cx);

    press("cmd-a", cx);
    press("cmd-c", cx);
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some("hello world".to_string())
    );
    assert_eq!(
        composer_text(&view, cx),
        "[Image #1] hello world",
        "copy changes nothing in the field"
    );

    press("right", cx);
    type_text("again", cx);
    press("cmd-a", cx);
    press("cmd-x", cx);
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some("hello worldagain".to_string())
    );
    assert_eq!(composer_text(&view, cx), "[Image #1] ");

    press("cmd-v", cx);
    assert_eq!(composer_text(&view, cx), "[Image #1] hello worldagain");
    assert_eq!(composer_text(&view, cx).matches("[Image #1]").count(), 1);
    draw(cx);
    assert_bounds(cx, "attached-image-1");
}

#[gpui::test]
async fn selecting_all_and_typing_keeps_the_start_pages_pictures(cx: &mut TestAppContext) {
    let app_state = crate::tests::window::init(cx);
    let launcher = crate::tests::window::echo_agent();
    let (window, mut cx) = crate::tests::window::open(app_state, Vec::new(), launcher, cx);
    let cx = &mut cx;
    window.update_in(cx, |this, window, cx| {
        window.focus(&this.prompt_editor.focus_handle(cx), cx)
    });
    cx.run_until_parked();
    let text = |cx: &mut VisualTestContext| {
        window.read_with(cx, |this, cx| this.prompt_editor.read(cx).text(cx))
    };

    paste_picture(cx, b"one");
    type_text("hello world", cx);
    press("cmd-a", cx);
    type_text("new text", cx);
    assert_eq!(text(cx), "[Image #1] new text");

    press("cmd-z", cx);
    assert_eq!(text(cx), "[Image #1] new tex");

    press("cmd-a", cx);
    press("backspace", cx);
    assert_eq!(text(cx), "[Image #1] ");
    draw(cx);
    assert_bounds(cx, "attached-image-1");
}

#[gpui::test]
async fn tab_without_an_offer_changes_nothing_in_prose_but_indents_in_code(
    cx: &mut TestAppContext,
) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_chat(&launcher, cx);
    type_text("check xqzw.", cx);
    press("tab", cx);
    assert_eq!(composer_text(&view, cx), "check xqzw.");
    type_text("end", cx);
    assert_eq!(composer_text(&view, cx), "check xqzw.end");

    clear(&view, cx);
    type_text("```", cx);
    press("shift-enter", cx);
    type_text("x", cx);
    press("tab", cx);
    let text = composer_text(&view, cx);
    let line = text.lines().nth(1).unwrap_or_default();
    assert!(
        line.len() > 1 && line.trim() == "x",
        "tab indents in code: {text:?}"
    );
}

#[gpui::test]
async fn tab_without_an_offer_changes_nothing_on_the_start_page(cx: &mut TestAppContext) {
    let app_state = crate::tests::window::init(cx);
    let launcher = crate::tests::window::echo_agent();
    let (window, mut cx) = crate::tests::window::open(app_state, Vec::new(), launcher, cx);
    let cx = &mut cx;
    window.update_in(cx, |this, window, cx| {
        window.focus(&this.prompt_editor.focus_handle(cx), cx)
    });
    cx.run_until_parked();
    let text = |cx: &mut VisualTestContext| {
        window.read_with(cx, |this, cx| this.prompt_editor.read(cx).text(cx))
    };

    type_text("check xqzw.", cx);
    press("tab", cx);
    assert_eq!(text(cx), "check xqzw.");
    let focused = window.update_in(cx, |this, window, cx| {
        this.prompt_editor.focus_handle(cx).is_focused(window)
    });
    assert!(!focused, "tab moved focus on from the prompt field");
    window.update_in(cx, |this, window, cx| {
        window.focus(&this.prompt_editor.focus_handle(cx), cx)
    });
    cx.run_until_parked();

    window.update_in(cx, |this, window, cx| {
        this.prompt_editor
            .update(cx, |editor, cx| editor.set_text("", window, cx));
    });
    cx.run_until_parked();
    type_text("```", cx);
    press("shift-enter", cx);
    type_text("x", cx);
    press("tab", cx);
    let code = text(cx);
    let line = code.lines().nth(1).unwrap_or_default();
    assert!(
        line.len() > 1 && line.trim() == "x",
        "tab indents in code: {code:?}"
    );

    let before = text(cx);
    press("ctrl-n", cx);
    assert_eq!(text(cx), before, "ctrl-n at the end of a code block");
    press("down", cx);
    assert_eq!(text(cx), before, "down at the end of a code block");
}

#[gpui::test]
async fn a_waiting_message_being_edited_offers_words_and_tab_takes_them(cx: &mut TestAppContext) {
    let launcher = busy_agent();
    let app_state = init(cx);
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.update(|_, cx| {
        crate::typing::learn("please add documentation", cx);
        crate::typing::learn("please add documentation", cx);
    });
    cx.run_until_parked();
    say("first task", cx);
    say("second task", cx);

    click_at(cx, "thread-queue-change-0");
    draw(cx);
    let queued_editor = view
        .read_with(cx, |view, cx| {
            view.composer_area
                .read(cx)
                .queued_edit
                .as_ref()
                .map(|(editor, _)| editor.clone())
        })
        .expect("the waiting message is being edited");
    let queued_text =
        |cx: &mut VisualTestContext| queued_editor.read_with(cx, |editor, cx| editor.text(cx));

    type_text(" please add docum", cx);
    assert_eq!(queued_text(cx), "second task please add docum");
    let offered = cx.update(|_, cx| painted(&queued_editor, cx));
    assert_eq!(offered.as_deref(), Some("entation"));
    press("tab", cx);
    assert_eq!(queued_text(cx), "second task please add documentation");

    type_text(" xqzw.", cx);
    press("tab", cx);
    assert_eq!(
        queued_text(cx),
        "second task please add documentation xqzw."
    );
}
#[gpui::test]
async fn removing_one_of_two_adjacent_pictures_keeps_it_removed(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_chat(&launcher, cx);
    paste_picture(cx, b"one");
    paste_picture(cx, b"two");
    type_text("hello", cx);
    assert_eq!(composer_text(&view, cx), "[Image #1] [Image #2] hello");

    draw(cx);
    click_at(cx, "remove-attached-image-1");
    assert_eq!(composer_text(&view, cx), "[Image #2] hello");
    draw(cx);
    assert!(!has_bounds(cx, "attached-image-1"));
    assert_bounds(cx, "attached-image-2");

    click_at(cx, "remove-attached-image-2");
    assert_eq!(composer_text(&view, cx), "hello");
    draw(cx);
    assert!(!has_bounds(cx, "attached-image-2"));
}

#[gpui::test]
async fn undoing_a_picture_and_file_dropped_together_removes_both_and_redo_brings_them_back(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree(
            "/outside",
            json!({"my notes.txt": "notes", "shot.png": "png"}),
        )
        .await;
    let launcher = file_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    draw(cx);
    let position = assert_bounds(cx, "thread-composer").center();
    cx.simulate_event(gpui::FileDropEvent::Entered {
        position,
        paths: external_paths(&["/outside/shot.png", "/outside/my notes.txt"]),
    });
    draw(cx);
    cx.simulate_event(gpui::FileDropEvent::Submit { position });
    cx.run_until_parked();
    assert_eq!(
        composer_text(&view, cx),
        "[Image #1] @\"/outside/my notes.txt\" "
    );
    draw(cx);
    assert_bounds(cx, "attached-image-1");

    press("cmd-z", cx);
    assert_eq!(composer_text(&view, cx), "");

    press("cmd-shift-z", cx);
    assert_eq!(
        composer_text(&view, cx),
        "[Image #1] @\"/outside/my notes.txt\" "
    );
    draw(cx);
    assert_bounds(cx, "attached-image-1");
}
