use super::super::format::{thought_body_repeats_preview, thought_preview};
use super::*;

impl Timeline {
    pub(super) fn render_thought_single(
        &self,
        index: usize,
        text: &str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let own_key = self.row_key(index);
        let opened = own_key
            .as_ref()
            .is_some_and(|key| self.is_expanded(key, false));
        let line = self.render_step_line(
            index,
            index..index + 1,
            format!("thread-thought-{index}"),
            SharedString::from(format!("thread-thought-{index}")),
            own_key,
            opened,
            None,
            None,
            cx,
        );
        let body = opened.then(|| self.render_thought_body(index, text, cx));
        v_flex()
            .w_full()
            .min_w_0()
            .child(line)
            .children(body)
            .into_any_element()
    }

    pub(super) fn render_thought_step_row(
        &self,
        index: usize,
        text: &str,
        duration: Option<Duration>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let key = self.row_key(index);
        let opened = key.as_ref().is_some_and(|key| self.is_expanded(key, false));
        let running = duration.is_none();
        let icon = if running {
            self.pulses
                .icon(IconName::ToolThink, IconSize::Medium, Color::Muted, cx)
                .into_any_element()
        } else {
            Icon::new(IconName::ToolThink)
                .size(IconSize::Medium)
                .color(Color::Muted)
                .into_any_element()
        };
        let preview = thought_preview(text);
        let repeats = opened
            && preview
                .as_deref()
                .is_some_and(|preview| thought_body_repeats_preview(text, preview));
        let label = match preview {
            Some(preview) => div()
                .debug_selector(move || format!("thread-thought-preview-{index}"))
                .child(
                    Label::new(preview)
                        .size(LabelSize::Default)
                        .color(Color::Muted)
                        .when(!repeats, |label| label.truncate()),
                ),
            None => div().child(
                Label::new("Thought".to_string())
                    .size(LabelSize::Default)
                    .color(Color::Muted)
                    .truncate(),
            ),
        };
        let detail = duration
            .filter(|duration| *duration >= SHORTEST_SHOWN_THOUGHT)
            .map(|duration| {
                div().flex_none().child(
                    Label::new(format_duration(duration))
                        .size(LabelSize::Small)
                        .color(Color::Placeholder),
                )
            });
        let row = h_flex()
            .id(SharedString::from(format!("thread-thought-{index}")))
            .debug_selector(move || format!("thread-thought-{index}"))
            .w_full()
            .min_w_0()
            .min_h(px(28.))
            .gap(px(8.))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(key) = key.as_ref() {
                    this.toggle(key, opened, cx);
                }
            }))
            .child(icon)
            .child(div().flex_1().min_w_0().child(label))
            .children(detail);
        let body = (opened && !repeats).then(|| self.open_thought(index, text, cx).pt(px(4.)));
        v_flex()
            .w_full()
            .min_w_0()
            .child(row)
            .children(body)
            .into_any_element()
    }
}
