use gpui::{WeakEntity, Window};
use ui::{
    ButtonLike, ButtonSize, ButtonStyle, ChromeRegion, GLASS_RADIUS_MEDIUM, Icon, IconName, Label,
    TITLE_ROW_BUTTON_SIDE, Tooltip, exact_icon_size, prelude::*, waiting_color,
};
use util::ResultExt as _;
use workspace::{ToggleWorktreeSecurity, Workspace};

const RESTRICTED_MODE_PADDING: Pixels = px(8.);
const RESTRICTED_MODE_GAP: Pixels = px(6.);
const RESTRICTED_MODE_ICON_SIDE: Pixels = px(16.);
const WARNING_FILL_OPACITY: f32 = 0.10;
const AMBER_LINE_OPACITY: f32 = 0.4;

pub(crate) fn restricted_mode_button(
    workspace: WeakEntity<Workspace>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let warning = waiting_color(cx);
    let fill = warning.color(cx).opacity(WARNING_FILL_OPACITY);
    let outline = ui::amber().opacity(AMBER_LINE_OPACITY);
    ButtonLike::new("restricted_mode_trigger")
        .style(ButtonStyle::Transparent)
        .size(ButtonSize::Medium)
        .hug_content()
        .height(TITLE_ROW_BUTTON_SIDE.into())
        .chrome_region(ChromeRegion::TitleBar)
        .aria_label("Restricted Mode")
        .tooltip(|_, cx| {
            Tooltip::with_meta(
                "You're in Restricted Mode",
                Some(&ToggleWorktreeSecurity),
                "Mark this project as trusted and unlock all features",
                cx,
            )
        })
        .on_click(move |_, window, cx| {
            workspace
                .update(cx, |workspace, cx| {
                    workspace.show_worktree_trust_security_modal(true, window, cx)
                })
                .log_err();
        })
        .child(
            h_flex()
                .id("restricted_mode_chip")
                .h_full()
                .px(RESTRICTED_MODE_PADDING)
                .gap(RESTRICTED_MODE_GAP)
                .rounded(GLASS_RADIUS_MEDIUM)
                .border_1()
                .border_color(gpui::transparent_black())
                .bg(fill)
                .hover(move |style| style.border_color(outline))
                .child(
                    Icon::new(IconName::Warning)
                        .size(exact_icon_size(
                            RESTRICTED_MODE_ICON_SIDE,
                            window.rem_size(),
                        ))
                        .color(warning),
                )
                .child(Label::new("Restricted Mode").color(warning)),
        )
        .into_any_element()
}
