use crate::prelude::*;
use crate::{KeyBinding, keys_color};
use gpui::{AnyElement, App, IntoElement, Window};

/// The keys of an action with words around them, such as "Esc Cancel".
///
/// # Examples
///
/// ```no_run
/// use gpui::{KeybindingKeystroke, Keystroke};
/// use ui::prelude::*;
/// use ui::{KeyBinding, KeybindingHint};
///
/// # fn example() {
/// let hint = KeybindingHint::new(
///     KeyBinding::from_keystrokes(vec![KeybindingKeystroke::from_keystroke(Keystroke::parse("ctrl-s").unwrap())].into(), false),
/// )
///     .prefix("Save:");
/// # }
/// ```
#[derive(Debug, IntoElement, RegisterComponent)]
pub struct KeybindingHint {
    prefix: Option<SharedString>,
    suffix: Option<SharedString>,
    keybinding: KeyBinding,
}

impl KeybindingHint {
    pub fn new(keybinding: KeyBinding) -> Self {
        Self {
            prefix: None,
            suffix: None,
            keybinding,
        }
    }

    /// Sets the words before the keys.
    pub fn prefix(mut self, prefix: impl Into<SharedString>) -> Self {
        self.prefix = Some(prefix.into());
        self
    }

    /// Sets the words after the keys.
    pub fn suffix(mut self, suffix: impl Into<SharedString>) -> Self {
        self.suffix = Some(suffix.into());
        self
    }
}

impl RenderOnce for KeybindingHint {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        h_flex()
            .gap(px(6.))
            .font_ui(cx)
            .text_ui_sm(cx)
            .text_color(keys_color(cx).color(cx))
            .children(self.prefix.map(|prefix| {
                Label::new(prefix)
                    .size(LabelSize::Small)
                    .color(Color::Muted)
            }))
            .child(self.keybinding)
            .children(self.suffix.map(|suffix| {
                Label::new(suffix)
                    .size(LabelSize::Small)
                    .color(Color::Muted)
            }))
    }
}

impl Component for KeybindingHint {
    fn scope() -> ComponentScope {
        ComponentScope::DataDisplay
    }

    fn description() -> &'static str {
        "Keys with words around them, for a hint that stands on its own."
    }

    fn preview(_window: &mut Window, _cx: &mut App) -> AnyElement {
        let keys = |source: &str| {
            let keystrokes = gpui::Keystroke::parse(source)
                .ok()
                .map(gpui::KeybindingKeystroke::from_keystroke)
                .into_iter()
                .collect::<Vec<_>>();
            KeyBinding::from_keystrokes(keystrokes.into(), false)
                .platform_style(crate::PlatformStyle::Mac)
        };
        example_group(vec![
            single_example(
                "Words after",
                KeybindingHint::new(keys("escape"))
                    .suffix("Cancel")
                    .into_any_element(),
            ),
            single_example(
                "Words before",
                KeybindingHint::new(keys("cmd-enter"))
                    .prefix("Commit:")
                    .into_any_element(),
            ),
            single_example(
                "Both",
                KeybindingHint::new(keys("enter"))
                    .prefix("Press")
                    .suffix("to open the file")
                    .into_any_element(),
            ),
        ])
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{KeybindingKeystroke, Keystroke, TestAppContext};

    struct Probe;

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let keystroke = Keystroke::parse("escape").expect("the keystroke is valid");
            let keys = KeyBinding::from_keystrokes(
                [KeybindingKeystroke::from_keystroke(keystroke)].into(),
                false,
            );
            div()
                .size_full()
                .child(KeybindingHint::new(keys).suffix("Cancel"))
        }
    }

    #[gpui::test]
    fn a_hint_draws_no_box_around_its_keys(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings = settings::SettingsStore::test(cx);
            cx.set_global(settings);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
        });
        let (_, cx) = cx.add_window_view(|_, _| Probe);
        let (boxes, shadows) =
            cx.update(|window, _| (window.painted_quads().len(), window.painted_shadows().len()));
        assert_eq!((boxes, shadows), (0, 0));
    }
}
