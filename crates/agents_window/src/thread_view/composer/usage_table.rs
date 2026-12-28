use gpui::{DismissEvent, FocusHandle};
use menu::Cancel;
use ui::ProgressBar;

use super::*;

const USAGE_CARD_WIDTH: Pixels = px(330.);

#[derive(Clone)]
pub(super) struct UsageLimit {
    name: SharedString,
    reset: Option<SharedString>,
    percent: SharedString,
    used_percent: f32,
}

#[derive(Clone)]
pub(super) struct UsageCardData {
    heading: SharedString,
    limits: Vec<UsageLimit>,
    rows: Vec<(SharedString, SharedString)>,
}

pub(super) struct UsageCard {
    data: UsageCardData,
    focus_handle: FocusHandle,
}

impl UsageCard {
    pub(super) fn new(data: UsageCardData, cx: &mut Context<Self>) -> Self {
        Self {
            data,
            focus_handle: cx.focus_handle(),
        }
    }
}

impl EventEmitter<DismissEvent> for UsageCard {}

impl Focusable for UsageCard {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for UsageCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let data = self.data.clone();
        v_flex()
            .track_focus(&self.focus_handle)
            .key_context("UsageCard")
            .on_action(cx.listener(|_, _: &Cancel, _, cx| cx.emit(DismissEvent)))
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(DismissEvent)))
            .w(USAGE_CARD_WIDTH)
            .flex_none()
            .px(px(11.))
            .py(px(11.))
            .gap(px(8.))
            .popup_surface(cx)
            .child(
                h_flex()
                    .debug_selector(|| "usage-card".into())
                    .h(px(20.))
                    .flex_none()
                    .gap(px(8.))
                    .child(
                        Label::new(data.heading.clone())
                            .color(Color::Custom(ui::strong_text(cx)))
                            .weight(gpui::FontWeight::SEMIBOLD)
                            .truncate(),
                    ),
            )
            .children(
                data.limits
                    .iter()
                    .enumerate()
                    .map(|(index, limit)| render_limit(index, limit, cx)),
            )
            .when(!data.rows.is_empty(), |this| {
                this.child(
                    h_flex()
                        .flex_none()
                        .w_full()
                        .h(px(1.))
                        .bg(ui::separator_color(cx)),
                )
            })
            .children(data.rows.iter().map(|(label, value)| {
                h_flex()
                    .h(px(24.))
                    .flex_none()
                    .w_full()
                    .child(Label::new(label.clone()).color(Color::Muted))
                    .child(div().flex_1().min_w_0())
                    .child(Label::new(value.clone()))
            }))
    }
}

fn render_limit(index: usize, limit: &UsageLimit, cx: &App) -> impl IntoElement {
    let percent_color = if limit.used_percent >= 80. {
        Color::Custom(ui::danger_color(cx))
    } else if limit.used_percent >= 50. {
        ui::waiting_color(cx)
    } else {
        Color::Default
    };
    let bar = ProgressBar::new(("usage-limit", index), limit.used_percent.max(0.), 100., cx);
    let bar = if limit.used_percent >= 80. {
        bar.fill_color(ui::danger_color(cx))
    } else {
        bar
    };
    v_flex()
        .w_full()
        .min_w_0()
        .gap(px(4.))
        .child(
            h_flex()
                .h(px(20.))
                .flex_none()
                .gap(px(8.))
                .child(Label::new(limit.name.clone()).color(Color::Muted))
                .child(div().flex_1().min_w_0())
                .when_some(limit.reset.clone(), |this, reset| {
                    this.child(
                        Label::new(reset)
                            .size(LabelSize::Small)
                            .color(Color::Placeholder),
                    )
                })
                .child(
                    h_flex()
                        .w(px(36.))
                        .flex_none()
                        .justify_end()
                        .child(Label::new(limit.percent.clone()).color(percent_color)),
                ),
        )
        .child(bar)
}

fn limit_name(label: &SharedString) -> SharedString {
    match label.as_ref() {
        "5h" => "5 hours".into(),
        "7d" => "7 days".into(),
        "mo" => "Month".into(),
        _ => label.clone(),
    }
}

impl ComposerArea {
    pub(super) fn usage_card(
        &self,
        details: &[(SharedString, SharedString)],
        cx: &App,
    ) -> Option<UsageCardData> {
        if details.is_empty() {
            return None;
        }
        let thread = self.thread.read(cx);
        let quota = self.quota(cx);
        let now = Utc::now();
        let heading: SharedString = quota
            .as_ref()
            .and_then(|quota| quota.plan.clone())
            .unwrap_or_else(|| thread.harness.name().into());
        let limits = quota
            .as_ref()
            .map(|quota| {
                quota
                    .windows
                    .iter()
                    .map(|window| {
                        let label: SharedString = usage::quota_label(window).into();
                        UsageLimit {
                            name: limit_name(&label),
                            reset: usage::quota_reset(window, now)
                                .map(|reset| format!("resets in {reset}").into()),
                            percent: usage::quota_percent(window).into(),
                            used_percent: window.used_percent,
                        }
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let limit_labels = quota
            .as_ref()
            .map(|quota| {
                quota
                    .windows
                    .iter()
                    .map(|window| SharedString::from(usage::quota_label(window)))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let rows = details
            .iter()
            .filter(|(label, value)| !value.is_empty() && !limit_labels.contains(label))
            .cloned()
            .collect();
        Some(UsageCardData {
            heading,
            limits,
            rows,
        })
    }
}
