use gpui::App;
use ui::{Tooltip, prelude::*};
use workspace::item::TabTooltipContent;

use super::TerminalView;

pub(super) fn tab_tooltip_content(view: &TerminalView, cx: &App) -> Option<TabTooltipContent> {
    Some(TabTooltipContent::Custom(Box::new(Tooltip::element({
        let terminal = view.terminal().read(cx);
        let title = terminal.title(false);
        let pid = terminal.pid_getter()?.fallback_pid();

        move |_, _| {
            v_flex()
                .gap(px(2.))
                .child(Label::new(title.clone()))
                .child(
                    Label::new(format!("Process ID (PID): {}", pid))
                        .color(Color::Placeholder)
                        .size(LabelSize::Small),
                )
                .into_any_element()
        }
    }))))
}
