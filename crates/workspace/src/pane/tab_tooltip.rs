use language::Capability;
use ui::{PillTab, Tooltip, prelude::*};

use crate::item::TabTooltipContent;

pub(super) fn with_tab_tooltip(
    tab: PillTab,
    content: Option<TabTooltipContent>,
    capability: Capability,
) -> PillTab {
    match content {
        Some(TabTooltipContent::Text(text)) => {
            if capability.editable() {
                tab.tooltip(Tooltip::text(text))
            } else {
                tab.tooltip(move |_, cx| {
                    let text = text.clone();
                    Tooltip::with_meta(text, None, "Read-Only Tab", cx)
                })
            }
        }
        Some(TabTooltipContent::Custom(element_fn)) => {
            tab.tooltip(move |window, cx| element_fn(window, cx))
        }
        None => tab,
    }
}
