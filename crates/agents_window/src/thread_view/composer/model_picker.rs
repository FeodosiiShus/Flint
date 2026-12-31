use gpui::AnyElement;
use picker::{Picker, RelativeHeight, RelativeWidth};
use ui::{PopoverMenu, Tooltip, prelude::*};

use super::{ComposerArea, MIN_OPTION_WIDTH, find_option, model_trigger, without_claude_prefix};
use crate::{
    harness::Harness,
    thread::ThreadOption,
    thread_view::model_picker::{ModelPickerDelegate, model_button_label},
};

impl ComposerArea {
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
                                Some({
                                    let delegate = ModelPickerDelegate::new(thread.clone(), option);
                                    if current.harness == Harness::Omp {
                                        delegate.refused(cx)
                                    } else {
                                        delegate
                                    }
                                })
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
