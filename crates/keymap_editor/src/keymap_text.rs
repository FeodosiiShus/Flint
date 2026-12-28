use crate::ProcessedBinding;
use std::sync::Arc;

use gpui::{AnyElement, App, StyledText, Window, prelude::*};
use language::Language;
use ui::{SharedString, Tooltip, prelude::*};

#[derive(Debug, Clone, IntoElement)]
pub(super) struct SyntaxHighlightedText {
    pub(super) text: SharedString,
    language: Arc<Language>,
}

impl SyntaxHighlightedText {
    pub(super) fn new(text: impl Into<SharedString>, language: Arc<Language>) -> Self {
        Self {
            text: text.into(),
            language,
        }
    }
}

impl RenderOnce for SyntaxHighlightedText {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text_style = window.text_style();
        let syntax_theme = cx.theme().syntax();

        let text = self.text.clone();

        let highlights = self
            .language
            .highlight_text(&text.as_ref().into(), 0..text.len());
        let mut runs = Vec::with_capacity(highlights.len());
        let mut offset = 0;

        for (highlight_range, highlight_id) in highlights {
            if highlight_range.start > offset {
                runs.push(text_style.to_run(highlight_range.start - offset));
            }

            let mut run_style = text_style.clone();
            if let Some(highlight_style) = syntax_theme.get(highlight_id).cloned() {
                run_style = run_style.highlight(highlight_style);
            }

            runs.push(run_style.to_run(highlight_range.len()));
            offset = highlight_range.end;
        }

        if offset < text.len() {
            runs.push(text_style.to_run(text.len() - offset));
        }

        StyledText::new(text).with_runs(runs)
    }
}

pub(super) fn muted_styled_text(text: SharedString, cx: &App) -> StyledText {
    let len = text.len();
    StyledText::new(text).with_highlights([(
        0..len,
        gpui::HighlightStyle::color(cx.theme().colors().text_placeholder),
    )])
}

/// The keys as the narrow column writes them: symbols on macOS, names elsewhere.
pub(crate) fn column_keystrokes(
    keystrokes: &[gpui::KeybindingKeystroke],
    cx: &gpui::App,
) -> String {
    if !cfg!(target_os = "macos") {
        return ui::text_for_keybinding_keystrokes(keystrokes, cx);
    }
    keystrokes
        .iter()
        .map(|keystroke| {
            let modifiers = keystroke.modifiers();
            let mut text = String::new();
            for (held, symbol) in [
                (modifiers.control, "⌃"),
                (modifiers.alt, "⌥"),
                (modifiers.shift, "⇧"),
                (modifiers.platform, "⌘"),
            ] {
                if held {
                    text.push_str(symbol);
                }
            }
            text.push_str(&key_symbol(keystroke.key()));
            text
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn key_symbol(key: &str) -> String {
    match key {
        "backspace" => "⌫".into(),
        "delete" => "⌦".into(),
        "enter" => "↩".into(),
        "tab" => "⇥".into(),
        "escape" => "Esc".into(),
        "up" => "↑".into(),
        "down" => "↓".into(),
        "left" => "←".into(),
        "right" => "→".into(),
        _ => {
            let mut characters = key.chars();
            characters
                .next()
                .map(|first| first.to_uppercase().chain(characters).collect())
                .unwrap_or_default()
        }
    }
}

/// One line of text, so that a long chord ends in an ellipsis inside its narrow column.
pub(crate) fn keystrokes_cell(
    binding: &ProcessedBinding,
    index: usize,
    show_tooltip: bool,
    cx: &App,
) -> AnyElement {
    let text: SharedString = binding.key_binding().map_or_else(
        || binding.keystroke_text().cloned().unwrap_or_default(),
        |binding| column_keystrokes(&binding.keystrokes, cx).into(),
    );
    div()
        .id(("keymap keystrokes", index))
        .debug_selector(move || format!("keymap-keystrokes-{index}"))
        .w_full()
        .min_w_0()
        .pr(px(8.))
        .child(Label::new(text.clone()).single_line().truncate())
        .when(show_tooltip && !text.is_empty(), |this| {
            this.tooltip(Tooltip::text(text))
        })
        .into_any_element()
}
