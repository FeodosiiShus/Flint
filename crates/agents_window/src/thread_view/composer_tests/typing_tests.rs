use super::*;
use crate::typing::painted;
use gpui::UpdateGlobal as _;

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
