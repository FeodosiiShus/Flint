use gpui::{Hsla, WeakEntity, Window};
use ui::{
    ButtonLike, ButtonSize, ButtonStyle, ChromeRegion, GLASS_RADIUS_MEDIUM, Icon, IconName, Label,
    TITLE_ROW_BUTTON_SIDE, Tooltip, exact_icon_size, prelude::*, waiting_color,
};
use util::ResultExt as _;
use workspace::{ToggleWorktreeSecurity, Workspace};

const RESTRICTED_MODE_PADDING: Pixels = px(7.);
const RESTRICTED_MODE_GAP: Pixels = px(6.);
const RESTRICTED_MODE_ICON_SIDE: Pixels = px(16.);
/// In a narrower window the words give their room to the branch, and the tooltip says them.
const COMPACT_BELOW_WINDOW_WIDTH: Pixels = px(800.);
const WARNING_FILL_OPACITY: f32 = 0.10;
const LIGHT_WARNING_FILL_OPACITY: f32 = 0.12;
const AMBER_LINE_OPACITY: f32 = 0.4;
const LIGHT_AMBER_LINE_OPACITY: f32 = 0.5;
const LIGHT_WARNING_HUE: u32 = 0xa48819;

fn warning_line_color(cx: &App) -> Hsla {
    if cx.theme().appearance().is_light() {
        gpui::rgb(LIGHT_WARNING_HUE).into()
    } else {
        ui::amber()
    }
}

pub(crate) fn restricted_mode_button(
    workspace: WeakEntity<Workspace>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let warning = waiting_color(cx);
    let line = warning_line_color(cx);
    let fill = if cx.theme().appearance().is_light() {
        line.opacity(LIGHT_WARNING_FILL_OPACITY)
    } else {
        line.opacity(WARNING_FILL_OPACITY)
    };
    let outline = if cx.theme().appearance().is_light() {
        line.opacity(LIGHT_AMBER_LINE_OPACITY)
    } else {
        line.opacity(AMBER_LINE_OPACITY)
    };
    let compact = window.viewport_size().width < COMPACT_BELOW_WINDOW_WIDTH;
    let button = ButtonLike::new("restricted_mode_trigger")
        .style(ButtonStyle::Transparent)
        .size(ButtonSize::Medium)
        .hug_content()
        .height(TITLE_ROW_BUTTON_SIDE.into())
        .chrome_region(ChromeRegion::TitleBar)
        .tab_index(0_isize)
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
                .when(!compact, |chip| {
                    chip.child(Label::new("Restricted Mode").color(warning))
                }),
        );
    div()
        .flex_none()
        .debug_selector(|| "RESTRICTED_MODE".into())
        .child(button)
        .into_any_element()
}
