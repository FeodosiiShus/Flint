//! The composer's model button: a searchable list grouped by provider, as
//! omp offers hundreds of models.

use gpui::{AnyElement, SharedString};
use picker::{Picker, RelativeHeight, RelativeWidth};
use ui::{PopoverMenu, Tooltip, prelude::*};

use super::option_triggers::{find_option, without_claude_prefix};
use super::{ComposerArea, MIN_OPTION_WIDTH, model_trigger};
use crate::{
    harness::Harness,
    thread::{ThreadOption, omp::unavailable::RejectedModels},
    thread_view::model_picker::{ModelPickerDelegate, model_button_label},
};

impl ComposerArea {
    /// Models go in a searchable list grouped by provider: omp offers
    /// hundreds.
    pub(super) fn render_model_picker(
        &self,
        option: &ThreadOption,
        with_effort: bool,
    ) -> AnyElement {
        let thread = self.thread.downgrade();
        let option_id = option.id.clone();
        let full = model_button_label(&option.choices, &option.current).text();
        let shown = without_claude_prefix(full.clone());
        div()
            .min_w(MIN_OPTION_WIDTH)
            .flex_shrink(1000.)
            .debug_selector(|| "thread-model-picker".into())
            .child(
                PopoverMenu::new(SharedString::from(format!("thread-option-{}", option.id)))
                    .with_handle(self.model_menu.clone())
                    .menu(move |window, cx| {
                        let delegate = thread
                            .read_with(cx, |current, _| {
                                let option = find_option(current, &option_id)?;
                                let mut delegate = ModelPickerDelegate::new(thread.clone(), option);
                                // The provider refused some of omp's models
                                // since this session began: show them as not
                                // available, after the ones that work.
                                if current.harness == Harness::Omp
                                    && let Some(rejected) = cx.try_global::<RejectedModels>()
                                {
                                    delegate.refresh_unavailable(&option.choices, rejected);
                                }
                                Some(delegate)
                            })
                            .ok()
                            .flatten()?;
                        Some(cx.new(|cx| {
                            Picker::list(delegate, window, cx)
                                .popover()
                                .initial_width(RelativeWidth::pixels(px(416.)))
                                .max_height(RelativeHeight::pixels(px(448.)))
                        }))
                    })
                    .trigger_with_tooltip(
                        model_trigger("model-picker-trigger", shown, !with_effort),
                        Tooltip::text(full),
                    )
                    .anchor(gpui::Anchor::BottomRight),
            )
            .into_any_element()
    }
}
