use gpui::{Bounds, Pixels, px};

use super::{HOVER_POPOVER_CLEARANCE, HoverState};

impl HoverState {
    fn popover_bounds(&self) -> Vec<Bounds<Pixels>> {
        let mut popover_bounds = Vec::new();
        for info_popover in &self.info_popovers {
            if let Some(bounds) = info_popover.last_bounds.get() {
                popover_bounds.push(bounds);
            }
        }
        if let Some(diagnostic_popover) = &self.diagnostic_popover {
            if let Some(bounds) = diagnostic_popover.last_bounds.get() {
                popover_bounds.push(bounds);
            }
        }
        popover_bounds
    }

    fn popover_reach(bounds: Bounds<Pixels>) -> Bounds<Pixels> {
        Bounds::new(
            gpui::point(
                bounds.origin.x - HOVER_POPOVER_CLEARANCE,
                bounds.origin.y - HOVER_POPOVER_CLEARANCE,
            ),
            gpui::size(
                bounds.size.width + HOVER_POPOVER_CLEARANCE * 2.,
                bounds.size.height + HOVER_POPOVER_CLEARANCE * 2.,
            ),
        )
    }

    pub(super) fn mouse_within_popover_reach(&self, mouse_position: gpui::Point<Pixels>) -> bool {
        self.popover_bounds()
            .into_iter()
            .map(Self::popover_reach)
            .any(|bounds| bounds.contains(&mouse_position))
    }

    pub(super) fn is_mouse_getting_closer(&mut self, mouse_position: gpui::Point<Pixels>) -> bool {
        if !self.visible() {
            return false;
        }

        let popover_bounds = self.popover_bounds();
        if popover_bounds.is_empty() {
            return false;
        }

        let distance = popover_bounds
            .into_iter()
            .map(|bounds| {
                self.distance_from_point_to_bounds(mouse_position, Self::popover_reach(bounds))
            })
            .min_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
            .unwrap_or(px(f32::MAX));

        if let Some(closest_distance) = self.closest_mouse_distance {
            if distance > closest_distance + px(4.0) {
                return false;
            }
        }

        self.closest_mouse_distance =
            Some(distance.min(self.closest_mouse_distance.unwrap_or(distance)));
        true
    }

    fn distance_from_point_to_bounds(
        &self,
        point: gpui::Point<Pixels>,
        bounds: Bounds<Pixels>,
    ) -> Pixels {
        let center_x = bounds.origin.x + bounds.size.width / 2.;
        let center_y = bounds.origin.y + bounds.size.height / 2.;
        let dx: f32 = ((point.x - center_x).abs() - bounds.size.width / 2.)
            .max(px(0.0))
            .into();
        let dy: f32 = ((point.y - center_y).abs() - bounds.size.height / 2.)
            .max(px(0.0))
            .into();
        px((dx.powi(2) + dy.powi(2)).sqrt())
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        editor_tests::{init_test, update_test_editor_settings},
        hover_popover::{get_hover_popover_delay, hover_at},
        test::editor_lsp_test_context::EditorLspTestContext,
    };
    use futures::StreamExt as _;
    use gpui::{BorrowAppContext as _, Bounds, px};
    use indoc::indoc;
    use settings::{DelayMs, SettingsStore};
    use std::time::Duration;
    use text::Bias;

    #[gpui::test]
    async fn hover_popover_stays_while_mouse_crosses_the_gap(cx: &mut gpui::TestAppContext) {
        init_test(cx, |_| {});
        update_test_editor_settings(cx, &|settings| {
            settings.hover_popover_enabled = Some(true);
        });
        cx.update(|cx| {
            cx.update_global::<SettingsStore, _>(|settings, cx| {
                settings.update_user_settings(cx, |settings| {
                    settings.editor.hover_popover_sticky = Some(true);
                    settings.editor.hover_popover_hiding_delay = Some(DelayMs(10));
                });
            });
        });

        let mut cx = EditorLspTestContext::new_rust(
            lsp::ServerCapabilities {
                hover_provider: Some(lsp::HoverProviderCapability::Simple(true)),
                ..Default::default()
            },
            cx,
        )
        .await;
        cx.set_state(indoc! {"
            fn ˇtest() { println!(); }
        "});
        let hover_point = cx.display_point(indoc! {"
            fn test() { printˇln!(); }
        "});
        let symbol_range = cx.lsp_range(indoc! {"
            fn test() { «println!»(); }
        "});
        let mut requests =
            cx.set_request_handler::<lsp::request::HoverRequest, _, _>(move |_, _, _| async move {
                Ok(Some(lsp::Hover {
                    contents: lsp::HoverContents::Markup(lsp::MarkupContent {
                        kind: lsp::MarkupKind::Markdown,
                        value: "some basic docs".to_string(),
                    }),
                    range: Some(symbol_range),
                }))
            });
        cx.update_editor(|editor, window, cx| {
            let snapshot = editor.snapshot(window, cx);
            let anchor = snapshot
                .buffer_snapshot()
                .anchor_before(hover_point.to_offset(&snapshot, Bias::Left));
            hover_at(editor, Some(anchor), None, window, cx)
        });
        cx.background_executor
            .advance_clock(Duration::from_millis(get_hover_popover_delay(&cx) + 100));
        requests.next().await;
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });

        let (editor_bounds, popover_bounds) = cx.update_editor(|editor, _, _| {
            let editor_bounds = editor.last_bounds.expect("editor is laid out");
            let text_bottom = editor
                .last_position_map
                .as_ref()
                .expect("editor position map")
                .text_hitbox
                .bounds
                .bottom();
            let popover_bounds = Bounds::new(
                gpui::point(editor_bounds.left() + px(40.), text_bottom + px(20.)),
                gpui::size(px(120.), px(40.)),
            );
            editor
                .hover_state
                .info_popovers
                .first()
                .unwrap()
                .last_bounds
                .set(Some(popover_bounds));
            (editor_bounds, popover_bounds)
        });
        assert!(popover_bounds.bottom() > editor_bounds.bottom() + px(20.));

        let word_point = gpui::point(
            popover_bounds.left() + px(20.),
            popover_bounds.bottom() + px(10.),
        );
        let gap_point = gpui::point(
            popover_bounds.left() + px(20.),
            popover_bounds.bottom() + px(2.),
        );
        cx.simulate_mouse_move(word_point, None, gpui::Modifiers::none());
        cx.simulate_mouse_move(gap_point, None, gpui::Modifiers::none());
        cx.background_executor
            .advance_clock(Duration::from_millis(50));
        cx.background_executor.run_until_parked();
        cx.editor(|editor, _, _| {
            assert!(
                editor.hover_state.visible(),
                "the popover stays while the mouse crosses the 4 px gap"
            );
        });

        cx.simulate_mouse_move(popover_bounds.center(), None, gpui::Modifiers::none());
        cx.background_executor
            .advance_clock(Duration::from_millis(50));
        cx.background_executor.run_until_parked();
        cx.editor(|editor, _, _| {
            assert!(
                editor.hover_state.visible(),
                "the popover stays once the mouse is on it"
            );
        });
    }
}
