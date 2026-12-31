//! A searchable list of a session's models, grouped by provider the way
//! omp's own model picker is: omp can offer hundreds of models.
#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1559 lines")
)]

use std::{
    collections::HashMap,
    rc::Rc,
    sync::{Arc, OnceLock, atomic::AtomicBool},
};

use fuzzy::{StringMatch, StringMatchCandidate};
use gpui::{App, Context, DismissEvent, SharedString, Subscription, Task, WeakEntity, Window};
use picker::{Picker, PickerDelegate};
use ui::{HighlightedLabel, ListItem, ListSubHeader, Tooltip, prelude::*, separator_color};

use crate::thread::{AgentThread, OptionChoice, ThreadOption, omp::unavailable};

/// Enough rows for any filter; the list renders only the visible ones.
const MAX_MATCHES: usize = 1000;

const LOADING_MODELS: &str = "Loading models…";

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ModelButtonLabel {
    pub(crate) name: SharedString,
    pub(crate) provider: Option<SharedString>,
}

impl ModelButtonLabel {
    pub(crate) fn text(self) -> SharedString {
        match self.provider {
            Some(provider) => format!("{} · {provider}", self.name).into(),
            None => self.name,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ModelEntry {
    Header(SharedString),
    Choice { index: usize, positions: Vec<usize> },
}

/// What picking a model does instead of switching the session's model, as
/// for one of omp's roles.
pub(crate) type OnPick = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;

pub(crate) struct ModelPickerDelegate {
    thread: WeakEntity<AgentThread>,
    on_pick: Option<OnPick>,
    option_id: SharedString,
    current: SharedString,
    choices: Arc<[OptionChoice]>,
    candidates: ModelCandidates,
    pub(crate) entries: Vec<ModelEntry>,
    selected_index: usize,
    loading: bool,
    problem: Option<ModelsProblem>,
    /// Whether this picker belongs to an omp session, so the models a
    /// provider refused this run are shown after the ones that work and
    /// cannot be chosen. Every other harness's picker ignores them.
    watches_refusals: bool,
    /// The query the entries were built for, so a refusal learned while
    /// the picker is open can rebuild the same list.
    query: String,
    /// The searched entries before any refused models moved last, so
    /// clearing a refusal restores the search's own order instead of
    /// leaving the model where the refusal put it.
    ranked_entries: Vec<ModelEntry>,
}

/// Why the list is missing or old, and what tries again.
#[derive(Clone)]
pub(crate) struct ModelsProblem {
    pub(crate) text: SharedString,
    pub(crate) on_retry: Rc<dyn Fn(&mut App)>,
}

impl ModelPickerDelegate {
    pub(crate) fn new(thread: WeakEntity<AgentThread>, option: &ThreadOption) -> Self {
        let choices: Arc<[OptionChoice]> = option.choices.clone().into();
        let mut delegate = Self {
            thread,
            on_pick: None,
            option_id: option.id.clone(),
            current: option.current.clone(),
            candidates: ModelCandidates::new(choices.clone()),
            choices,
            entries: Vec::new(),
            selected_index: 0,
            loading: false,
            problem: None,
            watches_refusals: false,
            query: String::new(),
            ranked_entries: Vec::new(),
        };
        delegate.entries = grouped_entries(&delegate.choices);
        delegate.selected_index =
            current_entry(&delegate.entries, &delegate.choices, &delegate.current);
        delegate
    }

    /// A picker over the same models whose pick goes to `on_pick`, with
    /// `current` marked.
    pub(crate) fn picking(option: &ThreadOption, current: SharedString, on_pick: OnPick) -> Self {
        let mut delegate = Self::new(WeakEntity::new_invalid(), option);
        delegate.on_pick = Some(on_pick);
        delegate.current = current;
        delegate.selected_index =
            current_entry(&delegate.entries, &delegate.choices, &delegate.current);
        delegate
    }

    pub(crate) fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }

    /// For an omp session's picker: the models a provider refused this
    /// run move after the models that work (except the session's own,
    /// which stays in its place) and cannot be chosen. Callers in other
    /// harnesses' sessions must not call this.
    pub(crate) fn refused(mut self, cx: &App) -> Self {
        self.watches_refusals = true;
        self.rebuild_grouped(cx);
        self
    }

    fn rebuild_grouped(&mut self, cx: &App) {
        let refused = if self.watches_refusals {
            unavailable::refused_models(
                self.choices.iter().map(|choice| choice.value.as_ref()),
                Some(&self.current),
                cx,
            )
        } else {
            Vec::new()
        };
        self.entries = grouped_entries_with(&self.choices, &refused);
        self.selected_index = current_entry(&self.entries, &self.choices, &self.current);
    }

    /// Rebuilds the open list after the refused set changes, keeping the
    /// selection on the same model value where it still stands.
    pub(crate) fn refusals_changed(&mut self, cx: &App) {
        if !self.watches_refusals || self.loading {
            return;
        }
        let selected_value = self
            .entries
            .get(self.selected_index)
            .and_then(|entry| self.choice(entry))
            .map(|choice| choice.value.clone());
        if self.query.trim().is_empty() {
            self.rebuild_grouped(cx);
        } else {
            // Re-rank from the matches as the search found them: refused
            // models move after the ones that work, and a model whose
            // refusal cleared returns to the place the search gave it.
            // Sorting the live entries instead could never undo a move.
            let ranked = if self.ranked_entries.is_empty() {
                self.entries.clone()
            } else {
                self.ranked_entries.clone()
            };
            self.entries = self.matched_entries_from_ranked(ranked, cx);
        }
        if let Some(value) = selected_value
            && let Some(row) = self.entries.iter().position(|entry| {
                matches!(entry, ModelEntry::Choice { index, .. }
                    if self.choices.get(*index).is_some_and(|choice| choice.value == value))
            })
        {
            self.selected_index = row;
        }
    }

    pub(crate) fn problem(mut self, problem: Option<ModelsProblem>) -> Self {
        self.problem = problem;
        self
    }

    /// The matches as the search ranked them, before refused models move
    /// last; `refusals_changed` re-ranks from these.
    fn ranked_entries_for_current(&self, matches: Vec<StringMatch>) -> Vec<ModelEntry> {
        let preferred = provider_for_value(&self.choices, &self.current);
        matched_entries_ranked(&self.choices, matches, preferred.as_deref())
    }

    fn matched_entries_from_ranked(
        &self,
        mut entries: Vec<ModelEntry>,
        cx: &App,
    ) -> Vec<ModelEntry> {
        if self.watches_refusals && unavailable::any_refused(cx) {
            entries.sort_by_key(|entry| match entry {
                ModelEntry::Choice { index, .. } => {
                    self.choices.get(*index).is_some_and(|choice| {
                        unavailable::is_refused_except(&choice.value, Some(&self.current), cx)
                    })
                }
                ModelEntry::Header(_) => false,
            });
        }
        entries
    }

    fn choice(&self, entry: &ModelEntry) -> Option<&OptionChoice> {
        match entry {
            ModelEntry::Choice { index, .. } => self.choices.get(*index),
            ModelEntry::Header(_) => None,
        }
    }
}

/// What a model is found by: its name first, so its letters are the ones
/// highlighted, then its group and value.
pub(super) fn candidate_text(choice: &OptionChoice) -> String {
    let group = choice.group.as_deref().unwrap_or_default();
    format!("{} {group} {}", choice.name, choice.value)
}

#[derive(Clone)]
struct ModelCandidates {
    choices: Arc<[OptionChoice]>,
    built: Arc<OnceLock<Arc<Vec<StringMatchCandidate>>>>,
}

impl ModelCandidates {
    fn new(choices: Arc<[OptionChoice]>) -> Self {
        Self {
            choices,
            built: Arc::default(),
        }
    }
}

#[cfg(test)]
impl ModelCandidates {
    fn get(&self) -> &[StringMatchCandidate] {
        self.built
            .get_or_init(|| Arc::new(model_candidates(&self.choices)))
    }

    fn iter(&self) -> std::slice::Iter<'_, StringMatchCandidate> {
        self.get().iter()
    }

    fn len(&self) -> usize {
        self.get().len()
    }

    fn is_built(&self) -> bool {
        self.built.get().is_some()
    }
}

fn model_candidates(choices: &[OptionChoice]) -> Vec<StringMatchCandidate> {
    choices
        .iter()
        .enumerate()
        .map(|(index, choice)| StringMatchCandidate::new(index, &candidate_text(choice)))
        .collect()
}

fn choice_provider(choice: &OptionChoice) -> Option<&str> {
    choice
        .group
        .as_deref()
        .filter(|group| !group.is_empty())
        .or_else(|| {
            choice
                .value
                .split_once('/')
                .map(|(provider, _)| provider)
                .filter(|provider| !provider.is_empty())
        })
}

pub(super) fn provider_for_value(choices: &[OptionChoice], value: &str) -> Option<SharedString> {
    let provider = choices
        .iter()
        .find(|choice| choice.value == value)
        .and_then(choice_provider);
    provider.map(SharedString::from).or_else(|| {
        value
            .split_once('/')
            .map(|(provider, _)| provider)
            .filter(|provider| !provider.is_empty())
            .map(SharedString::from)
    })
}

pub(crate) fn model_button_label(choices: &[OptionChoice], value: &str) -> ModelButtonLabel {
    let Some(choice) = choices.iter().find(|choice| choice.value == value) else {
        return ModelButtonLabel {
            name: value.to_string().into(),
            provider: None,
        };
    };
    let provider = choice_provider(choice).filter(|provider| {
        choices.iter().any(|other| {
            other.name == choice.name
                && choice_provider(other).is_some_and(|other| other != *provider)
        })
    });
    ModelButtonLabel {
        name: choice.name.clone(),
        provider: provider.map(SharedString::from),
    }
}

/// The row of the `current` model, else the first model's row.
fn current_entry(entries: &[ModelEntry], choices: &[OptionChoice], current: &str) -> usize {
    entries
        .iter()
        .position(|entry| {
            matches!(entry, ModelEntry::Choice { index, .. }
                if choices.get(*index).is_some_and(|choice| choice.value.as_ref() == current))
        })
        .or_else(|| first_choice(entries))
        .unwrap_or(0)
}

/// Every model in the agent's order, under a header whenever the group
/// changes.
fn grouped_entries(choices: &[OptionChoice]) -> Vec<ModelEntry> {
    grouped_entries_with(choices, &[])
}

fn grouped_entries_with(choices: &[OptionChoice], refused: &[SharedString]) -> Vec<ModelEntry> {
    let mut order: Vec<usize> = (0..choices.len()).collect();
    order.sort_by_key(|index| match choices.get(*index) {
        Some(choice) => refused.iter().any(|value| value == &choice.value),
        None => false,
    });
    let mut entries = Vec::with_capacity(choices.len());
    let mut last_group: Option<&SharedString> = None;
    for index in order {
        let Some(choice) = choices.get(index) else {
            continue;
        };
        if let Some(group) = &choice.group
            && last_group != Some(group)
        {
            entries.push(ModelEntry::Header(group.clone()));
        }
        last_group = choice.group.as_ref();
        entries.push(ModelEntry::Choice {
            index,
            positions: Vec::new(),
        });
    }
    entries
}

/// The best matches first; positions only cover the model's name, which is
/// the part shown highlighted.
pub(super) fn matched_entries_ranked(
    choices: &[OptionChoice],
    mut matches: Vec<StringMatch>,
    preferred_provider: Option<&str>,
) -> Vec<ModelEntry> {
    if let Some(preferred_provider) = preferred_provider {
        let mut best_scores_by_name = HashMap::new();
        for found in &matches {
            if let Some(choice) = choices.get(found.candidate_id) {
                let best_score = best_scores_by_name
                    .entry(&choice.name)
                    .or_insert(found.score);
                *best_score = found.score.max(*best_score);
            }
        }
        let rank = |found: &StringMatch| {
            let choice = choices.get(found.candidate_id);
            let score = choice
                .and_then(|choice| best_scores_by_name.get(&choice.name))
                .copied()
                .unwrap_or(found.score);
            let is_other_provider = choice.and_then(choice_provider) != Some(preferred_provider);
            (score, is_other_provider)
        };
        matches.sort_by(|left, right| {
            let (left_score, left_is_other_provider) = rank(left);
            let (right_score, right_is_other_provider) = rank(right);
            right_score
                .total_cmp(&left_score)
                .then(left_is_other_provider.cmp(&right_is_other_provider))
        });
    }
    matches
        .into_iter()
        .filter_map(|found| {
            let name_length = choices.get(found.candidate_id)?.name.len();
            Some(ModelEntry::Choice {
                index: found.candidate_id,
                positions: found
                    .positions
                    .into_iter()
                    .filter(|position| *position < name_length)
                    .collect(),
            })
        })
        .collect()
}

fn first_choice(entries: &[ModelEntry]) -> Option<usize> {
    entries
        .iter()
        .position(|entry| matches!(entry, ModelEntry::Choice { .. }))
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

    fn subscriptions(&mut self, cx: &mut Context<Picker<Self>>) -> Vec<Subscription> {
        if !self.watches_refusals {
            return Vec::new();
        }
        // When what a provider refused changes in any omp session,
        // rebuild this open list, as the model hub does for its own.
        vec![
            cx.observe_global::<unavailable::UnavailableModels>(|picker, cx| {
                picker.delegate.refusals_changed(cx);
                cx.notify();
            }),
        ]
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
            Some(entry) => match self.choice(entry) {
                Some(choice) => {
                    !(self.watches_refusals
                        && unavailable::refused_reason(&choice.value, cx).is_some())
                }
                None => false,
            },
            None => false,
        }
    }

    fn placeholder_text(&self, _window: &mut Window, _cx: &mut App) -> Arc<str> {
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
        self.query = query.clone();
        if query.trim().is_empty() {
            self.rebuild_grouped(cx);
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
                    Arc::new(
                        cx.background_executor()
                            .spawn(async move { model_candidates(&choices) })
                            .await,
                    )
                }
            };
            let cancel = AtomicBool::new(false);
            let matches = fuzzy::match_strings(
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
                    delegate.ranked_entries = delegate.ranked_entries_for_current(matches);
                    let ranked = delegate.ranked_entries.clone();
                    delegate.entries = delegate.matched_entries_from_ranked(ranked, cx);
                    delegate.selected_index = 0;
                    cx.notify();
                })
                .ok();
        })
    }

    fn confirm(&mut self, _secondary: bool, window: &mut Window, cx: &mut Context<Picker<Self>>) {
        if self.loading {
            return;
        }
        let Some(choice) = self
            .entries
            .get(self.selected_index)
            .and_then(|entry| self.choice(entry))
        else {
            return;
        };
        if self.watches_refusals && unavailable::refused_reason(&choice.value, cx).is_some() {
            return;
        }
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
        _cx: &mut Context<Picker<Self>>,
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
            ModelEntry::Choice { index, positions } => (self.choices.get(*index)?, positions),
        };
        let is_current = choice.value == self.current;
        let reason = self
            .watches_refusals
            .then(|| unavailable::refused_reason(&choice.value, _cx))
            .flatten();
        let row_selector = format!("model-choice-{}", choice.value);
        let detail = choice
            .description
            .clone()
            .filter(|description| *description != choice.name)
            .or_else(|| (choice.value != choice.name).then(|| choice.value.clone()));
        Some(
            ListItem::new(index)
                .inset(true)
                .disabled(reason.is_some())
                .toggle_state(selected)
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
                            this.child(
                                Label::new(detail)
                                    .size(LabelSize::Small)
                                    .color(Color::Muted)
                                    .truncate(),
                            )
                        })
                        .when_some(reason, |this, reason| {
                            this.child(
                                div()
                                    .debug_selector(|| "model-choice-unavailable".into())
                                    .child(
                                        Label::new(reason)
                                            .size(LabelSize::Small)
                                            .color(Color::Warning)
                                            .truncate(),
                                    ),
                            )
                        }),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests;
