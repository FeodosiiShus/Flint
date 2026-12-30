use super::*;

impl ModelHub {
    pub(super) fn render_problem(&self, cx: &App) -> Option<AnyElement> {
        let omp = &self.thread.read(cx).omp;
        let (text, is_error) = match omp.catalog_error.clone().or_else(|| omp.error.clone()) {
            Some(error) => (error, true),
            None if omp.loading && omp.config.is_none() => {
                (SharedString::new_static("Reading omp's settings…"), false)
            }
            None => return None,
        };
        Some(
            h_flex()
                .flex_none()
                .w_full()
                .min_w_0()
                .h(px(36.))
                .px(px(14.))
                .gap(px(8.))
                .border_b_1()
                .border_color(ui::separator_color(cx))
                .debug_selector(|| "model-hub-error".into())
                .when(is_error, |row| {
                    row.child(
                        Icon::new(IconName::XCircle)
                            .size(IconSize::Medium)
                            .color(Color::Custom(ui::danger_color(cx))),
                    )
                })
                .when(!is_error, |row| {
                    row.child(
                        h_flex()
                            .w(px(16.))
                            .h(px(16.))
                            .flex_none()
                            .justify_center()
                            .child(self.pulses.spinner(IconSize::Small, Color::Muted, cx)),
                    )
                })
                .child(
                    Label::new(text)
                        .size(LabelSize::Small)
                        .color(if is_error {
                            Color::Custom(ui::danger_color(cx))
                        } else {
                            Color::Muted
                        })
                        .truncate(),
                )
                .into_any_element(),
        )
    }
}
