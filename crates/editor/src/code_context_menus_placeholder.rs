use super::*;
use ui::{ActivityIndicator, ActivityIndicatorKind, IconSize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompletionMenuPlaceholder {
    Loading,
    NoSuggestions,
}

impl CompletionsMenu {
    pub(crate) fn set_placeholder(&mut self, placeholder: CompletionMenuPlaceholder) {
        self.placeholder = Some(placeholder);
        self.placeholder_visible = placeholder != CompletionMenuPlaceholder::Loading;
    }

    pub(crate) fn is_loading_placeholder(&self) -> bool {
        self.placeholder == Some(CompletionMenuPlaceholder::Loading)
    }

    pub(crate) fn is_placeholder(&self) -> bool {
        self.placeholder.is_some()
    }

    pub(crate) fn reveal_placeholder(&mut self) {
        self.placeholder_visible = true;
    }

    pub(super) fn render_placeholder(
        placeholder: CompletionMenuPlaceholder,
        cx: &mut Context<Editor>,
    ) -> AnyElement {
        let (label, loading, selector) = match placeholder {
            CompletionMenuPlaceholder::Loading => {
                ("Loading…", true, "completion-placeholder-loading")
            }
            CompletionMenuPlaceholder::NoSuggestions => (
                "No suggestions",
                false,
                "completion-placeholder-no-suggestions",
            ),
        };
        let lead = loading.then(|| {
            div()
                .w(px(16.))
                .h(px(16.))
                .flex()
                .justify_center()
                .items_center()
                .child(ActivityIndicator::new(ActivityIndicatorKind::Running).size(IconSize::Small))
                .into_any_element()
        });
        let row = ListItem::new(0usize)
            .spacing(ListItemSpacing::ExtraDense)
            .rounded()
            .horizontal_padding(px(8.), px(8.))
            .child(
                h_flex()
                    .flex_grow_1()
                    .gap(px(8.))
                    .when_some(lead, |this, lead| this.child(lead))
                    .child(Label::new(label).color(Color::Placeholder)),
            );
        v_flex()
            .id("completion-placeholder")
            .debug_selector(move || selector.into())
            .p(COMPLETION_MENU_POPOVER_PADDING)
            .popup_surface(cx)
            .child(
                div()
                    .min_w(COMPLETION_MENU_MIN_WIDTH - COMPLETION_MENU_CONTENT_INSET)
                    .max_w(COMPLETION_MENU_MAX_WIDTH - COMPLETION_MENU_CONTENT_INSET)
                    .child(row),
            )
            .into_any_element()
    }
}
