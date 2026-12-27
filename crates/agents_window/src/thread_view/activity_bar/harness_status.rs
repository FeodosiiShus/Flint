use gpui::{AnyElement, App, Context, SharedString, Window};
use ui::{ButtonLink, LabelSize, prelude::*};

use super::super::composer::ComposerArea;
use super::super::named;

pub(crate) struct HarnessStatus {
    pub(crate) text: SharedString,
    pub(crate) working: bool,
    pub(crate) action: Option<HarnessStatusAction>,
}

pub(crate) struct HarnessStatusAction {
    pub(crate) id: &'static str,
    pub(crate) label: SharedString,
    pub(crate) on_click: Box<dyn Fn(&mut Window, &mut App)>,
}

impl ComposerArea {
    pub(super) fn render_harness_status(&self, cx: &Context<Self>) -> Option<HarnessStatus> {
        self.render_kiro_status(cx)
            .or_else(|| self.render_omp_status(cx))
    }

    pub(super) fn render_harness_status_text(
        &self,
        status: &HarnessStatus,
        cx: &Context<Self>,
    ) -> AnyElement {
        let mark = status.working.then(|| {
            h_flex()
                .w(px(16.))
                .h(px(16.))
                .flex_none()
                .justify_center()
                .child(self.pulses.spinner(IconSize::Small, Color::Muted, cx))
        });
        h_flex()
            .flex_none()
            .gap(px(8.))
            .children(mark)
            .child(
                Label::new(status.text.clone())
                    .size(LabelSize::Small)
                    .color(Color::Muted)
                    .truncate(),
            )
            .into_any_element()
    }

    pub(super) fn render_harness_action(
        &self,
        action: HarnessStatusAction,
        _cx: &Context<Self>,
    ) -> AnyElement {
        let on_click = action.on_click;
        named(
            action.id,
            ButtonLink::action(action.id, action.label, move |_, window, cx| {
                on_click(window, cx)
            }),
        )
        .into_any_element()
    }
}
