use gpui::{AnyElement, App, Context, Focusable as _, Window, deferred, px, relative};
use ui::{SurfaceMotion, prelude::*};

use super::super::composer::ComposerArea;
use super::{ModelHub, ModelHubEvent};
use crate::{
    harness::Harness,
    thread::omp::{OmpChooser, parse_command},
    thread_view::omp_panel::OmpTab,
};

impl ComposerArea {
    pub(in crate::thread_view) fn show_chooser_menu(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if parse_command(text) == Some(("effort", "")) {
            self.effort_menu.show(window, cx);
        } else {
            self.model_menu.show(window, cx);
        }
        true
    }
}

impl ComposerArea {
    pub(in crate::thread_view) fn run_chooser_command(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let thread = self.thread.read(cx);
        if !thread.runs_chooser_command(text) {
            return false;
        }
        if thread.harness != Harness::Omp {
            return self.show_chooser_menu(text, window, cx);
        }
        match thread.omp_chooser(text) {
            Some(OmpChooser::Models) => self.open_model_hub(window, cx),
            Some(OmpChooser::Agents) => self.open_omp_tab(OmpTab::Agents, cx),
            Some(OmpChooser::Extensions) => self.open_omp_tab(OmpTab::Extensions, cx),
            Some(OmpChooser::Effort) => self.effort_menu.show(window, cx),
            None => return false,
        }
        true
    }

    pub(in crate::thread_view) fn open_model_hub(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let thread = self.thread.clone();
        let pulses = self.pulses.clone();
        let hub = cx.new(|cx| ModelHub::new(thread, pulses, self.width.clone(), window, cx));
        let subscription = cx.subscribe_in(&hub, window, |this, _, event, window, cx| {
            this.close_model_hub(*event, window, cx)
        });
        window.focus(&hub.focus_handle(cx), cx);
        self.completion.suggestions = None;
        self.model_hub = Some((hub, subscription));
        cx.notify();
    }

    fn close_model_hub(
        &mut self,
        event: ModelHubEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((hub, _)) = self.model_hub.take() else {
            return;
        };
        if hub.focus_handle(cx).is_focused(window) {
            window.focus(&self.composer.focus_handle(cx), cx);
        }
        match event {
            ModelHubEvent::Closed => {}
            ModelHubEvent::ShowTaskAgents => self.open_omp_tab(OmpTab::Agents, cx),
        }
        cx.notify();
    }

    pub(in crate::thread_view) fn render_model_hub(&self, cx: &App) -> Option<AnyElement> {
        let (hub, _) = self.model_hub.as_ref()?;
        Some(
            deferred(
                div()
                    .absolute()
                    .left_0()
                    .bottom(relative(1.))
                    .w_full()
                    .pb(px(8.))
                    .child(SurfaceMotion::MENU.present(
                        ("model-hub", hub.entity_id()),
                        hub.clone(),
                        cx,
                    )),
            )
            .into_any_element(),
        )
    }
}
