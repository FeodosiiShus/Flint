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
async fn shift_enter_opens_a_code_block(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_field(&launcher, cx);
    for (typed, opened) in [
        ("```", "```\nx\n```"),
        ("~~~", "~~~\nx\n~~~"),
        ("````", "````\nx\n````"),
        ("```rs", "```rs\nx\n```"),
        ("```nonsense", "```nonsense\nx\n```"),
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
        press("shift-enter", cx);
        type_text("x", cx);
        assert_eq!(composer_text(&view, cx), opened, "after {typed:?}");
    }
    assert_eq!(sent(&launcher), Vec::<String>::new());
}

/// Types `steps`, in which "shift-enter" is that key.
fn write(steps: &[&str], cx: &mut VisualTestContext) {
    for step in steps {
        if *step == "shift-enter" {
            press(step, cx);
        } else {
            type_text(step, cx);
        }
    }
}

#[gpui::test]
async fn enter_sends_what_is_in_the_field_also_in_and_around_code(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_field(&launcher, cx);
    let cases: [(&[&str], &str); 6] = [
        (&["```"], "```"),
        (&["see ```"], "see ```"),
        // The list of languages is open here.
        (&["```rs"], "```rs"),
        (&["```typ"], "```typ"),
        (&["```", "shift-enter", "a"], "```\na\n```"),
        (&["```", "shift-enter", "a", "shift-enter"], "```\na\n\n```"),
    ];
    for key in ["enter", "cmd-enter"] {
        for (steps, text) in cases {
            write(steps, cx);
            press(key, cx);
            assert_eq!(
                sent(&launcher).last().map(String::as_str),
                Some(text),
                "{key}"
            );
            assert_eq!(composer_text(&view, cx), "", "{key} after {steps:?}");
        }
    }
}

#[gpui::test]
async fn shift_enter_writes_indented_lines_and_code_completes_nothing(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_field(&launcher, cx);
    write(
        &["```", "shift-enter", "    x", "shift-enter", "@Override"],
        cx,
    );
    assert_eq!(suggested(&view, cx), Vec::<String>::new());
    assert_eq!(composer_text(&view, cx), "```\n    x\n    @Override\n```");

    clear(&view, cx);
    write(
        &["```", "shift-enter", "a", "shift-enter", "shift-enter", "b"],
        cx,
    );
    assert_eq!(composer_text(&view, cx), "```\na\n\nb\n```");
}

#[gpui::test]
async fn a_typed_closing_fence_takes_the_place_of_the_added_one(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_field(&launcher, cx);
    write(&["```", "shift-enter", "a", "shift-enter", "```"], cx);
    assert_eq!(composer_text(&view, cx), "```\na\n```");
}

#[gpui::test]
async fn down_in_the_last_line_leaves_the_block(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_field(&launcher, cx);
    write(&["```", "shift-enter", "b"], cx);
    press("down", cx);
    type_text("below", cx);
    assert_eq!(composer_text(&view, cx), "```\nb\n```\nbelow");
}

#[gpui::test]
async fn a_closing_fence_that_is_there_is_not_added_again(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_field(&launcher, cx);
    write(&["```", "shift-enter", "a"], cx);
    press("up", cx);
    press("end", cx);
    press("shift-enter", cx);
    assert_eq!(composer_text(&view, cx), "```\n\na\n```");
}

#[gpui::test]
async fn undo_takes_an_opened_block_back_in_one_step(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_field(&launcher, cx);
    write(&["see ```", "shift-enter"], cx);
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
    press("shift-enter", cx);
    type_text("    ", cx);
    cx.write_to_clipboard(ClipboardItem::new_string("if a:\n  b()\nc()".into()));
    press("cmd-v", cx);
    assert_eq!(composer_text(&view, cx), "```\n    if a:\n  b()\nc()\n```");

    clear(&view, cx);
    type_text("```", cx);
    press("shift-enter", cx);
    cx.write_to_clipboard(ClipboardItem::new_string("```sh\nls\n```".into()));
    press("cmd-v", cx);
    assert_eq!(composer_text(&view, cx), "````\n```sh\nls\n```\n````");

    clear(&view, cx);
    cx.write_to_clipboard(ClipboardItem::new_string("```sh\nls\n```".into()));
    press("cmd-v", cx);
    assert_eq!(composer_text(&view, cx), "```sh\nls\n```");
}

#[gpui::test]
async fn a_language_is_taken_with_tab_or_a_click(cx: &mut TestAppContext) {
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open_field(&launcher, cx);
    type_text("```", cx);
    assert_eq!(suggested(&view, cx), ["Python", "Rust", "TypeScript"]);
    type_text("py", cx);
    assert_eq!(suggested(&view, cx), ["Python"]);
    press("tab", cx);
    type_text("x", cx);
    assert_eq!(composer_text(&view, cx), "```python\nx\n```");

    clear(&view, cx);
    type_text("```typ", cx);
    draw(cx);
    click_at(cx, "suggestion-0");
    cx.run_until_parked();
    type_text("x", cx);
    assert_eq!(composer_text(&view, cx), "```typescript\nx\n```");

    // Nothing pops up for the closing fence, and nothing was sent.
    clear(&view, cx);
    write(&["```", "shift-enter", "a", "shift-enter", "```"], cx);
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
    press("shift-enter", cx);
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
    press("shift-enter", cx);
    assert_eq!(colored(cx), Vec::<String>::new());
    type_text("fn main() {}", cx);
    let words = colored(cx);
    assert!(words.contains(&"main".into()), "{words:?}");
    assert_eq!(words.iter().filter(|word| *word == "fn").count(), 1);
}
