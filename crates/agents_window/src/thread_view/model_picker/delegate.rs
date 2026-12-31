//! The picker's list: what its rows show, how the keyboard moves over them,
//! and what choosing a model does — including refusing the ones the provider
//! already turned away.

use std::sync::atomic::AtomicBool;

use fuzzy::match_strings;
use gpui::{App, Context, DismissEvent, Task, Window, prelude::*};
use picker::{Picker, PickerDelegate};
use ui::{HighlightedLabel, ListItem, ListSubHeader, Tooltip, prelude::*, separator_color};

use super::{
    LOADING_MODELS, MAX_MATCHES, ModelCandidates, ModelEntry, ModelPickerDelegate, ModelsProblem,
    current_entry, first_selectable, grouped_entries, model_candidates,
};
use crate::thread::{
    OptionChoice,
    omp::unavailable::{RejectedModels, ordered_choices},
};

impl ModelPickerDelegate {
    fn choice_at(&self, index: usize) -> Option<&crate::thread::OptionChoice> {
        match self.entries.get(index) {
            Some(ModelEntry::Choice { index: at, .. }) => self.choices.get(*at),
            _ => None,
        }
    }

    /// Whether the choice at `index` is one the provider refused and the
    /// session is not already on: listed with its reason, but not choosable.
    fn is_unavailable_at(&self, index: usize, rejected: &RejectedModels) -> bool {
        self.choice_at(index)
            .is_some_and(|choice| rejected.blocks_choice(&choice.value, &self.current))
    }

    /// Rebuilds the rows against the models the provider has refused since
    /// this delegate was made: refused ones last, with the reason.
    pub(crate) fn refresh_unavailable(
        &mut self,
        choices: &[OptionChoice],
        rejected: &RejectedModels,
    ) {
        self.choices = ordered_choices(choices, rejected, &self.current).into();
        self.candidates = ModelCandidates::new(self.choices.clone());
        self.entries = grouped_entries(&self.choices);
        self.selected_index = current_entry(&self.entries, &self.choices, &self.current, rejected);
    }
}

impl PickerDelegate for ModelPickerDelegate {
    type ListItem = AnyElement;

    fn name() -> &'static str {
        "agent session model picker"
    }

    fn match_count(&self) -> usize {
        if self.loading { 1 } else { self.entries.len() }
    }

    fn selected_index(&self) -> usize {
        if self.loading { 0 } else { self.selected_index }
    }

    fn set_selected_index(
        &mut self,
        index: usize,
        _window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) {
        if self.loading {
            return;
        }
        self.selected_index = index.min(self.entries.len().saturating_sub(1));
        cx.notify();
    }

    fn can_select(
        &self,
        index: usize,
        _window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> bool {
        if self.loading {
            return false;
        }
        match self.entries.get(index) {
            Some(ModelEntry::Choice { .. }) => {
                let rejected = cx.try_global::<RejectedModels>();
                rejected.is_none_or(|rejected| !self.is_unavailable_at(index, rejected))
            }
            _ => false,
        }
    }

    fn placeholder_text(&self, _window: &mut Window, _cx: &mut App) -> std::sync::Arc<str> {
        "Search models…".into()
    }

    fn update_matches(
        &mut self,
        query: String,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Task<()> {
        if self.loading {
            self.selected_index = 0;
            cx.notify();
            return Task::ready(());
        }
        if query.trim().is_empty() {
            let rejected = cx
                .try_global::<RejectedModels>()
                .cloned()
                .unwrap_or_default();
            self.entries = grouped_entries(&self.choices);
            self.selected_index =
                current_entry(&self.entries, &self.choices, &self.current, &rejected);
            cx.notify();
            return Task::ready(());
        }
        let candidates = self.candidates.clone();
        let executor = cx.background_executor().clone();
        cx.spawn_in(window, async move |picker, cx| {
            let built = match candidates.built.get() {
                Some(built) => built.clone(),
                None => {
                    let choices = candidates.choices.clone();
                    std::sync::Arc::new(
                        cx.background_executor()
                            .spawn(async move { model_candidates(&choices) })
                            .await,
                    )
                }
            };
            let cancel = AtomicBool::new(false);
            let matches = match_strings(
                built.as_slice(),
                query.trim(),
                false,
                true,
                MAX_MATCHES,
                &cancel,
                executor,
            )
            .await;
            picker
                .update(cx, |picker, cx| {
                    let delegate = &mut picker.delegate;
                    delegate.candidates.built.get_or_init(|| built);
                    let entries = delegate.matched_entries_for_current(matches);
                    delegate.entries = entries;
                    let rejected = cx
                        .try_global::<RejectedModels>()
                        .cloned()
                        .unwrap_or_default();
                    delegate.selected_index = first_selectable(
                        &delegate.entries,
                        &delegate.choices,
                        &rejected,
                        &delegate.current,
                    )
                    .unwrap_or(0);
                    cx.notify();
                })
                .ok();
        })
    }

    fn confirm(&mut self, _secondary: bool, window: &mut Window, cx: &mut Context<Picker<Self>>) {
        if self.loading {
            return;
        }
        let rejected = cx
            .try_global::<RejectedModels>()
            .cloned()
            .unwrap_or_default();
        let Some(choice) = self
            .choice_at(self.selected_index)
            .filter(|choice| !rejected.blocks_choice(&choice.value, &self.current))
        else {
            return;
        };
        let value = choice.value.clone();
        if let Some(on_pick) = self.on_pick.clone() {
            on_pick(value, window, cx);
        } else {
            let option_id = self.option_id.clone();
            self.thread
                .update(cx, |thread, cx| thread.set_option(&option_id, value, cx))
                .ok();
        }
        self.dismissed(window, cx);
    }

    fn dismissed(&mut self, _window: &mut Window, cx: &mut Context<Picker<Self>>) {
        cx.emit(DismissEvent);
    }

    fn render_footer(
        &self,
        _window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Option<AnyElement> {
        let ModelsProblem { text, on_retry } = self.problem.clone().filter(|_| !self.loading)?;
        Some(
            h_flex()
                .w_full()
                .h(px(40.))
                .px(px(14.))
                .gap(px(8.))
                .border_t_1()
                .border_color(separator_color(cx))
                .child(
                    div()
                        .id("model-picker-problem")
                        .debug_selector(|| "model-picker-problem".into())
                        .flex_1()
                        .min_w_0()
                        .tooltip(Tooltip::text(text.clone()))
                        .child(
                            Label::new(text)
                                .size(LabelSize::Small)
                                .color(Color::Muted)
                                .truncate(),
                        ),
                )
                .child(
                    div().debug_selector(|| "model-picker-retry".into()).child(
                        Button::new("model-picker-retry", "Retry")
                            .style(ButtonStyle::Secondary)
                            .on_click(move |_, _, cx| on_retry(cx)),
                    ),
                )
                .into_any_element(),
        )
    }

    fn render_match(
        &self,
        index: usize,
        selected: bool,
        _window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Option<Self::ListItem> {
        if self.loading {
            return Some(
                ListItem::new(index)
                    .inset(true)
                    .selectable(false)
                    .child(
                        div()
                            .debug_selector(|| "model-picker-loading".into())
                            .child(
                                Label::new(LOADING_MODELS)
                                    .size(LabelSize::Small)
                                    .color(Color::Muted),
                            ),
                    )
                    .into_any_element(),
            );
        }
        let entry = self.entries.get(index)?;
        let (choice, positions) = match entry {
            ModelEntry::Header(group) => {
                return Some(
                    ListSubHeader::new(group.clone())
                        .inset(true)
                        .into_any_element(),
                );
            }
            ModelEntry::Choice {
                index: at,
                positions,
            } => (self.choices.get(*at)?, positions),
        };
        let is_current = choice.value == self.current;
        let rejected = cx
            .try_global::<RejectedModels>()
            .cloned()
            .unwrap_or_default();
        let unavailable_reason = rejected.reason(&choice.value);
        let unavailable = rejected.blocks_choice(&choice.value, &self.current);
        let row_selector = format!("model-choice-{}", choice.value);
        // The detail a refused row shows, with the row's own id first, so a
        // test can name the exact sentence painted for that model; the row
        // selector above keeps `model-choice-` for the model list alone.
        let detail_selector = format!("model-detail-{}", choice.value);
        let detail = unavailable_reason
            .as_ref()
            .map(|reason| {
                let head = reason.split('—').next().unwrap_or(reason.as_ref());
                SharedString::from(format!("· not available — {head}"))
            })
            .or_else(|| choice.description.clone())
            .filter(|description| *description != choice.name)
            .or_else(|| (choice.value != choice.name).then(|| choice.value.clone()));
        Some(
            ListItem::new(index)
                .inset(true)
                .toggle_state(selected)
                .disabled(unavailable)
                // `Color::Hidden` still paints a faint mark, so other rows keep the
                // column but draw nothing in it.
                .start_slot(
                    div()
                        .child(
                            Icon::new(IconName::Check)
                                .size(IconSize::Medium)
                                .color(Color::Accent),
                        )
                        .when(!is_current, |slot| slot.invisible()),
                )
                .child(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .gap(px(8.))
                        .debug_selector(move || row_selector)
                        .child(HighlightedLabel::new(
                            choice.name.clone(),
                            positions.clone(),
                        ))
                        .when_some(detail, |this, detail| {
                            let shown = detail.clone();
                            this.child(
                                div()
                                    .debug_selector(move || format!("{detail_selector}: {shown}"))
                                    .child(
                                        Label::new(detail)
                                            .size(LabelSize::Small)
                                            .color(Color::Muted)
                                            .truncate(),
                                    ),
                            )
                        }),
                )
                .into_any_element(),
        )
    }
}
