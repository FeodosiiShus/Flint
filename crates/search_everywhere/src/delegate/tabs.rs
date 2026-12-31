use gpui::{Context, Window};
use picker::Picker;
use zed_actions::search_everywhere::Tab;

use super::SearchEverywhereDelegate;
use crate::symbols::SymbolScope;

pub(crate) const TABS: [Tab; 6] = [
    Tab::All,
    Tab::Classes,
    Tab::Files,
    Tab::Symbols,
    Tab::Actions,
    Tab::Text,
];

pub(crate) fn tab_label(tab: Tab) -> &'static str {
    match tab {
        Tab::All => "All",
        Tab::Classes => "Classes",
        Tab::Files => "Files",
        Tab::Symbols => "Symbols",
        Tab::Actions => "Actions",
        Tab::Text => "Text",
    }
}

pub(crate) fn adjacent_tab(tab: Tab, forward: bool) -> Tab {
    let current = TABS
        .iter()
        .position(|candidate| *candidate == tab)
        .unwrap_or_default();
    let next = if forward {
        (current + 1) % TABS.len()
    } else {
        (current + TABS.len() - 1) % TABS.len()
    };
    TABS.get(next).copied().unwrap_or_default()
}

pub(crate) fn activate_tab(
    picker: &mut Picker<SearchEverywhereDelegate>,
    tab: Tab,
    window: &mut Window,
    cx: &mut Context<Picker<SearchEverywhereDelegate>>,
) {
    picker.delegate.set_tab(tab);
    picker.refresh_placeholder(window, cx);
    picker.refresh(window, cx);
}

pub(super) fn searches_files(tab: Tab) -> bool {
    matches!(tab, Tab::All | Tab::Files)
}

pub(super) fn searches_actions(tab: Tab) -> bool {
    matches!(tab, Tab::All | Tab::Actions)
}

pub(super) fn searches_text(tab: Tab) -> bool {
    matches!(tab, Tab::All | Tab::Text)
}

pub(super) fn symbol_scope(tab: Tab) -> Option<SymbolScope> {
    match tab {
        Tab::All => Some(SymbolScope::ClassesAndOthers),
        Tab::Classes => Some(SymbolScope::ClassesOnly),
        Tab::Symbols => Some(SymbolScope::Everything),
        Tab::Files | Tab::Actions | Tab::Text => None,
    }
}
