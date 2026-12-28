use std::rc::Rc;

use ui::{ContextMenu, ContextMenuEntry, DocumentationSide, prelude::*};

use super::{MenuAction, MenuItem, MenuRunner, shortcut_action};

pub(super) fn add_item(
    menu: ContextMenu,
    menu_item: MenuItem,
    runner: &Rc<MenuRunner>,
) -> ContextMenu {
    let shortcut = shortcut_action(&menu_item, runner.handles_delete_shortcut);
    let mut entry = ContextMenuEntry::new(menu_item.label.clone());
    if matches!(menu_item.action, MenuAction::Delete) {
        entry = entry.danger();
    }
    if let Some(shortcut) = shortcut {
        entry = entry.action(shortcut);
    }
    if menu_item.enabled {
        let runner = runner.clone();
        let target = menu_item.target_or(&runner.target).clone();
        let action = menu_item.action;
        entry =
            entry.handler(move |window, cx| runner.run(action.clone(), target.clone(), window, cx));
    } else {
        entry = entry.disabled(true);
        if let Some(tooltip) = menu_item.tooltip {
            entry = entry.documentation_aside(DocumentationSide::Right, move |_| {
                Label::new(tooltip.clone()).into_any_element()
            });
        }
    }
    menu.item(entry)
}
