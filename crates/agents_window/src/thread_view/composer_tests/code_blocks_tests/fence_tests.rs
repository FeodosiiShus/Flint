//! Code blocks written in the message field, with the keys a person presses.

use super::super::*;
use language::{Language, LanguageConfig, LanguageMatcher};

fn register(app_state: &Arc<AppState>, name: &'static str, suffixes: &[&str]) {
    app_state.languages.add(Arc::new(Language::new(
        LanguageConfig {
            name: name.into(),
            grammar: Some(name.to_lowercase().into()),
            matcher: Arc::new(LanguageMatcher {
                path_suffixes: suffixes.iter().map(|suffix| suffix.to_string()).collect(),
                ..Default::default()
            }),
            ..Default::default()
        },
        None,
    )));
}

fn open_field<'a>(
    launcher: &Arc<FakeLauncher>,
    cx: &'a mut TestAppContext,
) -> (Entity<ThreadView>, &'a mut VisualTestContext) {
    let app_state = init(cx);
    register(&app_state, "Python", &["py"]);
    register(&app_state, "Rust", &["rs"]);
    register(&app_state, "TypeScript", &["ts"]);
    open(Harness::ClaudeCode, launcher, &app_state, cx)
}

fn type_text(text: &str, cx: &mut VisualTestContext) {
    cx.simulate_input(text);
    cx.run_until_parked();
}

fn press(keys: &str, cx: &mut VisualTestContext) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
}

fn sent(launcher: &Arc<FakeLauncher>) -> Vec<String> {
    prompts(launcher)
        .iter()
        .filter_map(|prompt| prompt[0]["text"].as_str().map(String::from))
        .collect()
}

#[gpui::test]
async fn enter_opens_a_code_block_instead_of_sending(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_field(&launcher, cx);
    for (typed, opened) in [
        ("```", "```\nx\n```"),
        ("~~~", "~~~\nx\n~~~"),
        ("````", "````\nx\n````"),
        ("```rs", "```rs\nx\n```"),
        ("- a list\n```", "- a list\n```\nx\n```"),
        ("Look at this ```", "Look at this\n```\nx\n```"),
        ("Look at this ```py", "Look at this\n```py\nx\n```"),
    ] {
        clear(&view, cx);
        for (index, line) in typed.split('\n').enumerate() {
            if index > 0 {
                press("shift-enter", cx);
            }
            type_text(line, cx);
        }
        press("enter", cx);
        type_text("x", cx);
        assert_eq!(
            composer_text(&view, cx),
            opened,
            "after {typed:?} and Enter"
        );
    }
    assert_eq!(sent(&launcher), Vec::<String>::new());
}

#[gpui::test]
async fn enter_writes_lines_inside_a_code_block_and_cmd_enter_sends_them(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_field(&launcher, cx);
    type_text("```", cx);
    press("enter", cx);
    type_text("    let a = 1;", cx);
    press("enter", cx);
    type_text("@Override", cx);
    assert_eq!(suggested(&view, cx), Vec::<String>::new());
    assert_eq!(sent(&launcher), Vec::<String>::new());
    press("cmd-enter", cx);
    assert_eq!(sent(&launcher), ["```\n    let a = 1;\n    @Override\n```"]);
}

#[gpui::test]
async fn enter_on_an_empty_last_line_or_down_leaves_the_block(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_field(&launcher, cx);
    type_text("```", cx);
    press("enter", cx);
    type_text("a", cx);
    press("enter", cx);
    press("enter", cx);
    type_text("after", cx);
    assert_eq!(composer_text(&view, cx), "```\na\n```\nafter");
    press("enter", cx);
    assert_eq!(sent(&launcher), ["```\na\n```\nafter"]);

    clear(&view, cx);
    type_text("```", cx);
    press("enter", cx);
    type_text("b", cx);
    press("down", cx);
    type_text("below", cx);
    assert_eq!(composer_text(&view, cx), "```\nb\n```\nbelow");
}

#[gpui::test]
async fn a_closing_fence_that_is_there_is_not_added_again_and_enter_after_it_sends(
    cx: &mut TestAppContext,
) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_field(&launcher, cx);
    type_text("```", cx);
    press("shift-enter", cx);
    press("shift-enter", cx);
    type_text("```", cx);
    press("enter", cx);
    assert_eq!(sent(&launcher), ["```\n\n```"]);

    clear(&view, cx);
    type_text("```", cx);
    press("enter", cx);
    type_text("a", cx);
    press("up", cx);
    press("end", cx);
    press("enter", cx);
    assert_eq!(composer_text(&view, cx), "```\n\na\n```");
}

#[gpui::test]
async fn undo_takes_an_opened_block_back_in_one_step(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_field(&launcher, cx);
    type_text("see ```", cx);
    press("enter", cx);
    assert_eq!(composer_text(&view, cx), "see\n```\n\n```");
    press("cmd-z", cx);
    assert_eq!(composer_text(&view, cx), "see ```");
}

#[gpui::test]
async fn pasted_code_stays_as_it_is_and_fences_in_it_lengthen_the_outer_ones(
    cx: &mut TestAppContext,
) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_field(&launcher, cx);
    type_text("```", cx);
    press("enter", cx);
    type_text("    ", cx);
    cx.write_to_clipboard(ClipboardItem::new_string("if a:\n  b()\nc()".into()));
    press("cmd-v", cx);
    assert_eq!(composer_text(&view, cx), "```\n    if a:\n  b()\nc()\n```");

    clear(&view, cx);
    type_text("```", cx);
    press("enter", cx);
    cx.write_to_clipboard(ClipboardItem::new_string("```sh\nls\n```".into()));
    press("cmd-v", cx);
    assert_eq!(composer_text(&view, cx), "````\n```sh\nls\n```\n````");

    clear(&view, cx);
    cx.write_to_clipboard(ClipboardItem::new_string("```sh\nls\n```".into()));
    press("cmd-v", cx);
    assert_eq!(composer_text(&view, cx), "```sh\nls\n```");
}

#[gpui::test]
async fn a_language_is_offered_after_an_opening_fence(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_field(&launcher, cx);
    type_text("```", cx);
    assert_eq!(suggested(&view, cx), ["Python", "Rust", "TypeScript"]);
    type_text("py", cx);
    assert_eq!(suggested(&view, cx), ["Python"]);
    press("tab", cx);
    type_text("x", cx);
    assert_eq!(composer_text(&view, cx), "```python\nx\n```");

    // A name that is not finished is completed by Enter; a short name and an unknown word stay.
    for (typed, opened) in [
        ("```typ", "```typescript\nx\n```"),
        ("```ts", "```ts\nx\n```"),
        ("```nonsense", "```nonsense\nx\n```"),
    ] {
        clear(&view, cx);
        type_text(typed, cx);
        press("enter", cx);
        type_text("x", cx);
        assert_eq!(
            composer_text(&view, cx),
            opened,
            "after {typed:?} and Enter"
        );
    }

    // Nothing pops up for the closing fence, and nothing was sent.
    clear(&view, cx);
    type_text("```", cx);
    press("enter", cx);
    type_text("a", cx);
    press("shift-enter", cx);
    type_text("```", cx);
    assert_eq!(suggested(&view, cx), Vec::<String>::new());
    assert_eq!(sent(&launcher), Vec::<String>::new());
}

#[gpui::test]
async fn no_text_is_offered_inside_a_code_block(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_field(&launcher, cx);
    for _ in 0..2 {
        type_text("please refactor the parser", cx);
        press("enter", cx);
    }
    type_text("please refa", cx);
    let offered = view.read_with(cx, |view, cx| crate::typing::painted(&view.composer, cx));
    assert!(offered.is_some(), "outside code the word is offered");
    clear(&view, cx);
    type_text("```", cx);
    press("enter", cx);
    type_text("please refa", cx);
    let offered = view.read_with(cx, |view, cx| crate::typing::painted(&view.composer, cx));
    assert_eq!(offered, None);
}

#[gpui::test]
async fn the_code_of_a_block_has_the_colours_of_its_language(cx: &mut TestAppContext) {
    let app_state = init(cx);
    cx.update(|cx| app_state.languages.set_theme(cx.theme().clone()));
    app_state.languages.add(language::rust_lang());
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let colored = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            crate::typing::code_blocks::colored(&view.composer, cx)
        })
    };
    type_text("fn outside ```rust", cx);
    press("enter", cx);
    assert_eq!(colored(cx), Vec::<String>::new());
    type_text("fn main() {}", cx);
    let words = colored(cx);
    assert!(words.contains(&"main".into()), "{words:?}");
    assert_eq!(words.iter().filter(|word| *word == "fn").count(), 1);
}
