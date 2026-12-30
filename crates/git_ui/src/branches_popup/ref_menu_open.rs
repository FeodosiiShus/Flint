//! Opening a ref's menu from the keyboard.

use gpui::{Context, Window};
use picker::Picker;
use ui::{ContextMenu, PopoverMenuHandle};

use super::delegate::BranchesDelegate;

impl BranchesDelegate {
    /// Opens a ref's menu from the keyboard, with its first entry selected so Enter runs it.
    pub(super) fn open_ref_menu(
        &self,
        menu_handle: &PopoverMenuHandle<ContextMenu>,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) {
        menu_handle.show(window, cx);
        let Some(menu) = menu_handle.deployed_menu() else {
            return;
        };
        menu.update(cx, |menu, cx| {
            menu.select_first(&menu::SelectFirst, window, cx);
        });
    }
}
