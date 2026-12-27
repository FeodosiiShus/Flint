use super::*;

#[test]
fn test_backspace_and_delete_have_distinct_icons() {
    for platform_style in [
        PlatformStyle::Mac,
        PlatformStyle::Linux,
        PlatformStyle::Windows,
    ] {
        let backspace = icon_for_key("backspace", platform_style);
        let delete = icon_for_key("delete", platform_style);
        assert!(backspace.is_some());
        assert!(delete.is_some());
        assert_ne!(backspace, delete);
    }
}

#[test]
fn test_single_multibyte_key_renders_as_single_glyph() {
    for key in ["C", "Ä", "Ї", "§", "⌘"] {
        assert!(is_single_glyph(key), "{key}");
    }
    for key in ["", "F1", "Esc", "Ctrl"] {
        assert!(!is_single_glyph(key), "{key}");
    }
}

#[test]
fn test_text_for_keystroke() {
    let keystroke = Keystroke::parse("cmd-c").unwrap();
    assert_eq!(
        keystroke_text(
            &keystroke.modifiers,
            &keystroke.key,
            PlatformStyle::Mac,
            false
        ),
        "Command-C".to_string()
    );
    assert_eq!(
        keystroke_text(
            &keystroke.modifiers,
            &keystroke.key,
            PlatformStyle::Linux,
            false
        ),
        "Super-C".to_string()
    );
    assert_eq!(
        keystroke_text(
            &keystroke.modifiers,
            &keystroke.key,
            PlatformStyle::Windows,
            false
        ),
        "Win-C".to_string()
    );

    let keystroke = Keystroke::parse("ctrl-alt-delete").unwrap();
    assert_eq!(
        keystroke_text(
            &keystroke.modifiers,
            &keystroke.key,
            PlatformStyle::Mac,
            false
        ),
        "Control-Option-Delete".to_string()
    );
    assert_eq!(
        keystroke_text(
            &keystroke.modifiers,
            &keystroke.key,
            PlatformStyle::Linux,
            false
        ),
        "Ctrl-Alt-Delete".to_string()
    );
    assert_eq!(
        keystroke_text(
            &keystroke.modifiers,
            &keystroke.key,
            PlatformStyle::Windows,
            false
        ),
        "Ctrl-Alt-Delete".to_string()
    );

    let keystroke = Keystroke::parse("shift-pageup").unwrap();
    assert_eq!(
        keystroke_text(
            &keystroke.modifiers,
            &keystroke.key,
            PlatformStyle::Mac,
            false
        ),
        "Shift-PageUp".to_string()
    );
    assert_eq!(
        keystroke_text(
            &keystroke.modifiers,
            &keystroke.key,
            PlatformStyle::Linux,
            false,
        ),
        "Shift-PageUp".to_string()
    );
    assert_eq!(
        keystroke_text(
            &keystroke.modifiers,
            &keystroke.key,
            PlatformStyle::Windows,
            false
        ),
        "Shift-PageUp".to_string()
    );
}

#[test]
fn test_mac_modifier_glyphs_follow_apple_order() {
    let all_modifiers = Modifiers {
        function: true,
        control: true,
        alt: true,
        platform: true,
        shift: true,
    };
    assert_eq!(
        enabled_modifier_keys(&all_modifiers, PlatformStyle::Mac),
        vec![
            ModifierKey::Function,
            ModifierKey::Control,
            ModifierKey::Alt,
            ModifierKey::Shift,
            ModifierKey::Platform,
        ]
    );
    assert_eq!(
        enabled_modifier_keys(&Modifiers::command_shift(), PlatformStyle::Mac),
        vec![ModifierKey::Shift, ModifierKey::Platform]
    );
    let option_command = Modifiers {
        alt: true,
        platform: true,
        ..Default::default()
    };
    assert_eq!(
        enabled_modifier_keys(&option_command, PlatformStyle::Mac),
        vec![ModifierKey::Alt, ModifierKey::Platform]
    );
}

#[test]
fn test_linux_and_windows_modifier_order_is_unchanged() {
    for platform_style in [PlatformStyle::Linux, PlatformStyle::Windows] {
        assert_eq!(
            enabled_modifier_keys(&Modifiers::command_shift(), platform_style),
            vec![ModifierKey::Platform, ModifierKey::Shift]
        );
    }
}

#[test]
fn test_mac_modifier_labels_render_apple_symbols() {
    let labels = [
        (ModifierKey::Control, "⌃"),
        (ModifierKey::Alt, "⌥"),
        (ModifierKey::Shift, "⇧"),
        (ModifierKey::Platform, "⌘"),
    ];
    for (modifier, expected) in labels {
        match modifier_key_or_icon(modifier, PlatformStyle::Mac, KeyBindingStyle::Label) {
            KeyOrIcon::Key(label) => assert_eq!(label, expected),
            KeyOrIcon::Plus | KeyOrIcon::Icon(_) => panic!("expected a text label"),
        }
    }
}
struct Probe(fn() -> KeyBinding);

impl Render for Probe {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        h_flex().size_full().items_start().child((self.0)())
    }
}

fn keys(source: &str) -> KeyBinding {
    let keystroke = Keystroke::parse(source).expect("the keystroke is valid");
    KeyBinding::from_keystrokes(
        Rc::from([KeybindingKeystroke::from_keystroke(keystroke)]),
        false,
    )
}

fn draw(
    binding: fn() -> KeyBinding,
    cx: &mut gpui::TestAppContext,
) -> &mut gpui::VisualTestContext {
    cx.update(|cx| {
        let settings = settings::SettingsStore::test(cx);
        cx.set_global(settings);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| Probe(binding));
    cx
}

fn drawn_bounds(cx: &mut gpui::VisualTestContext) -> gpui::Bounds<Pixels> {
    cx.debug_bounds_with_prefix("KEY_BINDING-")
        .into_iter()
        .next()
        .expect("the keys are drawn")
        .1
}

#[gpui::test]
fn the_symbols_and_letters_of_keys_are_as_large_as_small_text(cx: &mut gpui::TestAppContext) {
    let cx = draw(|| keys("cmd-s").platform_style(PlatformStyle::Mac), cx);
    let small = cx.update(|_, cx| TextSize::Small.pixels(cx));
    assert_eq!(drawn_bounds(cx).size.width, small * 2.);
}

#[gpui::test]
fn keys_draw_no_boxes(cx: &mut gpui::TestAppContext) {
    let cx = draw(|| keys("cmd-s").platform_style(PlatformStyle::Mac), cx);
    assert_eq!(cx.update(|window, _| window.painted_quads().len()), 0);
}
