use gpui::{App, Entity, EntityId, SharedString, WeakEntity, Window};
use ui::{ContextMenu, ContextMenuEntry, IconPosition};
use util::ResultExt;

use crate::Pane;

pub(super) struct HiddenTab {
    pub(super) item_id: EntityId,
    pub(super) label: SharedString,
    pub(super) is_active: bool,
    pub(super) icon_path: Option<SharedString>,
}

pub(super) fn build_hidden_tabs_menu(
    weak_pane: &WeakEntity<Pane>,
    window: &mut Window,
    cx: &mut App,
) -> Option<Entity<ContextMenu>> {
    let hidden_tabs = weak_pane.upgrade()?.read(cx).hidden_tabs(window, cx);
    if hidden_tabs.is_empty() {
        return None;
    }
    let weak_pane = weak_pane.clone();
    Some(ContextMenu::build(window, cx, move |mut menu, _, _| {
        for hidden_tab in hidden_tabs {
            let weak_pane = weak_pane.clone();
            let item_id = hidden_tab.item_id;
            let mut entry = ContextMenuEntry::new(hidden_tab.label);
            if let Some(icon_path) = hidden_tab.icon_path {
                entry = entry.custom_icon_path(icon_path);
            }
            if hidden_tab.is_active {
                entry = entry
                    .toggleable(IconPosition::End, true)
                    .icon_position(IconPosition::End);
            }
            menu = menu.item(entry.handler(move |window, cx| {
                weak_pane
                    .update(cx, |pane, cx| {
                        if let Some(index) = pane.index_for_item_id(item_id) {
                            pane.activate_item(index, true, true, window, cx);
                        }
                    })
                    .log_err();
            }));
        }
        menu
    }))
}
