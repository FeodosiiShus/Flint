use ui::HighlightedLabel;

use super::*;

impl ModelHub {
    pub(super) fn render_provider(&self, position: usize, cx: &mut Context<Self>) -> AnyElement {
        let (label, count) = self
            .provider_at(position)
            .unwrap_or(("All", self.choices.len()));
        div()
            .w_full()
            .min_w_0()
            .debug_selector(move || format!("model-hub-provider-{label}"))
            .child(
                ListItem::new(("model-hub-provider", position))
                    .horizontal_padding(px(8.), px(8.))
                    .rounded()
                    .toggle_state(position == self.provider_position())
                    .aria_label(label)
                    .child(div().flex_1().min_w_0().child(Label::new(label).truncate()))
                    .child(
                        Label::new(count.to_string())
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.show_provider(position, window, cx)
                    })),
            )
            .into_any_element()
    }

    pub(super) fn render_model(
        &self,
        row: usize,
        show_context: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let assigned = self.assigned_model(self.tab, cx);
        let element = ListItem::new(("model-hub-model", row))
            .horizontal_padding(px(8.), px(8.))
            .rounded()
            .toggle_state(row == self.selected)
            .on_click(cx.listener(move |this, _, window, cx| {
                window.focus(&this.search.focus_handle(cx), cx);
                this.select_row(row, cx);
                this.take_row(row, cx);
            }));
        let Some(choice) = self.choice_at(row) else {
            let is_current = assigned.is_none() && self.thread.read(cx).omp.config.is_some();
            return div()
                .w_full()
                .min_w_0()
                .debug_selector(|| "model-hub-inherit".into())
                .child(
                    element.aria_label(SAME_AS_MAIN).child(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .gap(px(8.))
                            .child(check_slot(is_current, "model-hub-current-inherit".into()))
                            .child(Label::new(SAME_AS_MAIN)),
                    ),
                )
                .into_any_element();
        };
        let positions = match self
            .matches
            .get(row.saturating_sub(usize::from(self.has_inherit_row)))
        {
            Some(ModelEntry::Choice { positions, .. }) => positions.clone(),
            Some(ModelEntry::Header(_)) | None => Vec::new(),
        };
        let value = choice.value.clone();
        let is_current = assigned.as_ref() == Some(&value);
        let id: SharedString = match value.split_once('/') {
            Some((_, id)) if self.provider.is_some() => id.to_string().into(),
            Some(_) | None => value.clone(),
        };
        let refused = cx
            .try_global::<crate::thread::omp::unavailable::RejectedModels>()
            .and_then(|rejected| rejected.refusal_detail(&value));
        let element = element.when(refused.is_some() && !is_current, |this| {
            this.toggle_state(false)
        });
        let model = self.catalog_model_for(&value);
        let context = show_context
            .then(|| model.and_then(|model| model.context_window))
            .flatten()
            .map(format_tokens);
        let price = model.and_then(|model| {
            Some(format!(
                "{} / {}",
                dollars(model.input_price?),
                dollars(model.output_price?)
            ))
        });
        let selector = format!("model-hub-model-{value}");
        div()
            .w_full()
            .min_w_0()
            .debug_selector(move || selector)
            .child(
                element.aria_label(choice.name.clone()).child(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .gap(px(8.))
                        .child(check_slot(is_current, format!("model-hub-current-{value}")))
                        .child(HighlightedLabel::new(choice.name.clone(), positions).truncate())
                        .child(
                            div().flex_1().min_w_0().child(
                                Label::new(id)
                                    .size(LabelSize::Small)
                                    .color(Color::Muted)
                                    .truncate(),
                            ),
                        )
                        .when_some(refused, |this, reason| {
                            let selector = format!("model-hub-detail-{value}: {reason}");
                            this.child(
                                div().debug_selector(move || selector).child(
                                    Label::new(reason)
                                        .size(LabelSize::Small)
                                        .color(Color::Muted)
                                        .truncate(),
                                ),
                            )
                        })
                        .when(show_context, |this| {
                            this.child(fact_column(CONTEXT_WIDTH, context))
                        })
                        .child(fact_column(PRICE_WIDTH, price)),
                ),
            )
            .into_any_element()
    }
}

pub(super) fn column_headings(show_context: bool) -> Div {
    h_flex()
        .w_full()
        .flex_none()
        .h(px(24.))
        .px(px(8.))
        .gap(px(8.))
        .child(div().flex_none().w(px(16.)))
        .child(
            Label::new("Model")
                .size(LabelSize::Small)
                .color(Color::Placeholder)
                .truncate(),
        )
        .child(div().flex_1())
        .when(show_context, |this| {
            this.child(
                h_flex().w(CONTEXT_WIDTH).flex_none().justify_end().child(
                    Label::new("Context")
                        .size(LabelSize::Small)
                        .color(Color::Placeholder),
                ),
            )
        })
        .child(
            h_flex().w(PRICE_WIDTH).flex_none().justify_end().child(
                Label::new("In / out")
                    .size(LabelSize::Small)
                    .color(Color::Placeholder),
            ),
        )
        .debug_selector(|| "model-hub-columns".into())
}

fn check_slot(is_current: bool, selector: String) -> Div {
    div().flex_none().w(px(16.)).when(is_current, |slot| {
        slot.child(
            div().debug_selector(move || selector).child(
                Icon::new(IconName::Check)
                    .size(IconSize::Medium)
                    .color(Color::Accent),
            ),
        )
    })
}

fn fact_column(width: Pixels, fact: Option<String>) -> Div {
    h_flex()
        .flex_none()
        .w(width)
        .justify_end()
        .children(fact.map(|fact| Label::new(fact).size(LabelSize::Small).color(Color::Muted)))
}
