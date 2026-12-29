use cocoa::{
    appkit::NSEventModifierFlags,
    base::{id, nil},
};
use gpui::{Action, KeyBinding, Keymap, MenuItem, actions};
use objc::{msg_send, rc::autoreleasepool, sel, sel_impl};

use crate::{NSStringExt as _, platform::MacPlatform};

actions!(
    test_only,
    [
        OpenKeymapFileCommand,
        RecentFilesCommand,
        CommandPaletteCommand,
        EditorOrKeymapCommand,
        DualContextCommand,
        ModeFullCommand,
        ModeFullFirstCommand,
        EditorFirstCommand,
    ]
);

fn menu_item_shortcut(
    title: &str,
    action: impl Action,
    keymap: &Keymap,
) -> (String, NSEventModifierFlags) {
    let item = MenuItem::action(title, action);
    autoreleasepool(|| unsafe {
        let mut actions: Vec<Box<dyn Action>> = Vec::new();
        let ns_item = MacPlatform::create_menu_item(&item, nil, &mut actions, keymap);
        let key_equivalent: id = msg_send![ns_item, keyEquivalent];
        let modifier_mask: NSEventModifierFlags = msg_send![ns_item, keyEquivalentModifierMask];
        (key_equivalent.to_str().to_owned(), modifier_mask)
    })
}

#[test]
fn menu_items_show_only_shortcuts_active_in_the_editor_context() {
    let keymap = Keymap::new(vec![
        KeyBinding::new("cmd-e", OpenKeymapFileCommand, Some("KeymapEditor")),
        KeyBinding::new("cmd-e", RecentFilesCommand, Some("Editor")),
        KeyBinding::new("cmd-shift-p", CommandPaletteCommand, None),
        KeyBinding::new(
            "cmd-alt-k",
            EditorOrKeymapCommand,
            Some("KeymapEditor || Editor"),
        ),
        KeyBinding::new("cmd-e", DualContextCommand, Some("KeymapEditor")),
        KeyBinding::new("cmd-shift-e", DualContextCommand, Some("Editor")),
        KeyBinding::new("cmd-f", ModeFullCommand, Some("Editor && mode == full")),
        KeyBinding::new(
            "cmd-1",
            ModeFullFirstCommand,
            Some("Editor && mode == full"),
        ),
        KeyBinding::new("cmd-2", ModeFullFirstCommand, Some("Editor")),
        KeyBinding::new("cmd-3", EditorFirstCommand, Some("Editor")),
        KeyBinding::new("cmd-4", EditorFirstCommand, Some("Editor && mode == full")),
    ]);

    let (key_equivalent, _) =
        menu_item_shortcut("Open Keymap File", OpenKeymapFileCommand, &keymap);
    assert_eq!(
        key_equivalent, "",
        "a shortcut bound only to KeymapEditor must not appear in the editor menu"
    );

    let (key_equivalent, modifiers) =
        menu_item_shortcut("Recent Files", RecentFilesCommand, &keymap);
    assert_eq!(key_equivalent, "e");
    assert_eq!(modifiers, NSEventModifierFlags::NSCommandKeyMask);

    let (key_equivalent, modifiers) =
        menu_item_shortcut("Command Palette", CommandPaletteCommand, &keymap);
    assert_eq!(key_equivalent, "p");
    assert_eq!(
        modifiers,
        NSEventModifierFlags::NSCommandKeyMask | NSEventModifierFlags::NSShiftKeyMask
    );

    let (key_equivalent, modifiers) =
        menu_item_shortcut("Editor or Keymap Command", EditorOrKeymapCommand, &keymap);
    assert_eq!(key_equivalent, "k");
    assert_eq!(
        modifiers,
        NSEventModifierFlags::NSCommandKeyMask | NSEventModifierFlags::NSAlternateKeyMask
    );

    let (key_equivalent, modifiers) =
        menu_item_shortcut("Dual Context Command", DualContextCommand, &keymap);
    assert_eq!(key_equivalent, "e");
    assert_eq!(
        modifiers,
        NSEventModifierFlags::NSCommandKeyMask | NSEventModifierFlags::NSShiftKeyMask
    );

    let (key_equivalent, modifiers) =
        menu_item_shortcut("Mode Full Command", ModeFullCommand, &keymap);
    assert_eq!(key_equivalent, "f");
    assert_eq!(modifiers, NSEventModifierFlags::NSCommandKeyMask);

    let (key_equivalent, modifiers) =
        menu_item_shortcut("Mode Full First Command", ModeFullFirstCommand, &keymap);
    assert_eq!(key_equivalent, "1");
    assert_eq!(modifiers, NSEventModifierFlags::NSCommandKeyMask);

    let (key_equivalent, modifiers) =
        menu_item_shortcut("Editor First Command", EditorFirstCommand, &keymap);
    assert_eq!(key_equivalent, "3");
    assert_eq!(modifiers, NSEventModifierFlags::NSCommandKeyMask);
}
