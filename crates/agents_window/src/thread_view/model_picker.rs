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
use gpui::{App, Context, DismissEvent, SharedString, Task, WeakEntity, Window};
use picker::{Picker, PickerDelegate};
use ui::{HighlightedLabel, ListItem, ListItemSpacing, ListSubHeader, Tooltip, prelude::*};

use crate::thread::{AgentThread, OptionChoice, ThreadOption};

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

    pub(crate) fn problem(mut self, problem: Option<ModelsProblem>) -> Self {
        self.problem = problem;
        self
    }

    fn matched_entries_for_current(&self, matches: Vec<StringMatch>) -> Vec<ModelEntry> {
        let preferred = provider_for_value(&self.choices, &self.current);
        matched_entries_ranked(&self.choices, matches, preferred.as_deref())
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
    let mut entries = Vec::with_capacity(choices.len());
    let mut last_group: Option<&SharedString> = None;
    for (index, choice) in choices.iter().enumerate() {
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

    fn can_select(
        &self,
        index: usize,
        _window: &mut Window,
        _cx: &mut Context<Picker<Self>>,
    ) -> bool {
        !self.loading && matches!(self.entries.get(index), Some(ModelEntry::Choice { .. }))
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
        if query.trim().is_empty() {
            self.entries = grouped_entries(&self.choices);
            self.selected_index = current_entry(&self.entries, &self.choices, &self.current);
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
                    let entries = delegate.matched_entries_for_current(matches);
                    delegate.entries = entries;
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
                .p_1p5()
                .gap_2()
                .border_t_1()
                .border_color(cx.theme().colors().border_variant)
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
                            .size(ButtonSize::Compact)
                            .label_size(LabelSize::Small)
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
        let row_selector = format!("model-choice-{}", choice.value);
        let detail = choice
            .description
            .clone()
            .filter(|description| *description != choice.name)
            .or_else(|| (choice.value != choice.name).then(|| choice.value.clone()));
        Some(
            ListItem::new(index)
                .inset(true)
                .spacing(ListItemSpacing::Sparse)
                .toggle_state(selected)
                // `Color::Hidden` still paints a faint mark, so other rows keep the
                // column but draw nothing in it.
                .start_slot(
                    div()
                        .child(
                            Icon::new(IconName::Check)
                                .size(IconSize::Small)
                                .color(Color::Accent),
                        )
                        .when(!is_current, |slot| slot.invisible()),
                )
                .child(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .gap_2()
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
                        }),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use workspace::AppState;

    use super::*;

    fn choice(value: &str, name: &str, group: Option<&str>) -> OptionChoice {
        OptionChoice {
            value: value.to_string().into(),
            name: name.to_string().into(),
            description: None,
            group: group.map(|group| group.to_string().into()),
        }
    }

    #[test]
    fn models_are_listed_under_their_provider() {
        let choices = [
            choice("anthropic/opus", "Opus", Some("anthropic")),
            choice("anthropic/haiku", "Haiku", Some("anthropic")),
            choice("openai/gpt", "GPT", Some("openai")),
            choice("auto", "Auto", None),
        ];
        assert_eq!(
            grouped_entries(&choices),
            [
                ModelEntry::Header("anthropic".into()),
                ModelEntry::Choice {
                    index: 0,
                    positions: Vec::new()
                },
                ModelEntry::Choice {
                    index: 1,
                    positions: Vec::new()
                },
                ModelEntry::Header("openai".into()),
                ModelEntry::Choice {
                    index: 2,
                    positions: Vec::new()
                },
                ModelEntry::Choice {
                    index: 3,
                    positions: Vec::new()
                },
            ]
        );
        assert_eq!(first_choice(&grouped_entries(&choices)), Some(1));
        assert!(grouped_entries(&[]).is_empty());
    }

    fn model_option(current: &str, choices: Vec<OptionChoice>) -> ThreadOption {
        ThreadOption {
            id: "model".into(),
            name: "Model".into(),
            category: crate::thread::OptionCategory::Model,
            current: current.to_string().into(),
            choices,
            source: crate::thread::OptionSource::ConfigOption,
        }
    }

    fn selected_value(delegate: &ModelPickerDelegate) -> Option<&str> {
        delegate
            .entries
            .get(delegate.selected_index)
            .and_then(|entry| delegate.choice(entry))
            .map(|choice| choice.value.as_ref())
    }

    #[test]
    fn the_current_model_is_selected_and_a_removed_one_falls_back_to_the_first() {
        let choices = vec![
            choice("anthropic/opus", "Opus", Some("anthropic")),
            choice("openai/gpt", "GPT", Some("openai")),
        ];
        let delegate = ModelPickerDelegate::new(
            WeakEntity::new_invalid(),
            &model_option("openai/gpt", choices.clone()),
        );
        assert_eq!(delegate.selected_index, 3);
        assert_eq!(selected_value(&delegate), Some("openai/gpt"));

        let delegate = ModelPickerDelegate::new(
            WeakEntity::new_invalid(),
            &model_option("anthropic/retired-model", choices.clone()),
        );
        assert_eq!(
            selected_value(&delegate),
            Some("anthropic/opus"),
            "a model the agent no longer offers selects the first row, not a header"
        );

        let picking = ModelPickerDelegate::picking(
            &model_option("anthropic/opus", choices),
            "openai/gpt".into(),
            Rc::new(|_, _, _| {}),
        );
        assert_eq!(
            selected_value(&picking),
            Some("openai/gpt"),
            "a role's own model is marked, not the session's"
        );
        assert_eq!(picking.current.as_ref(), "openai/gpt");
    }

    #[test]
    fn an_empty_model_list_has_nothing_to_pick() {
        let delegate = ModelPickerDelegate::new(
            WeakEntity::new_invalid(),
            &model_option("anything", Vec::new()),
        );
        assert!(delegate.entries.is_empty());
        assert_eq!(delegate.selected_index, 0);
        assert_eq!(selected_value(&delegate), None);
        assert_eq!(matched_entries_ranked(&[], Vec::new(), None), Vec::new());
    }

    #[test]
    fn the_search_keys_of_the_models_wait_for_a_query() {
        let choices = vec![
            choice("anthropic/opus", "Opus", Some("anthropic")),
            choice("openai/gpt", "GPT", Some("openai")),
        ];
        let delegate = ModelPickerDelegate::new(
            WeakEntity::new_invalid(),
            &model_option("anthropic/opus", choices),
        );
        assert!(
            !delegate.candidates.is_built(),
            "no search keys are made for a list nobody searches"
        );
        assert_eq!(delegate.entries.len(), 4);
    }

    #[test]
    fn models_named_alike_stay_apart_under_their_providers() {
        let choices = vec![
            choice(
                "anthropic/claude-opus-4-5",
                "Claude Opus 4.5",
                Some("anthropic"),
            ),
            choice(
                "bedrock/claude-opus-4-5",
                "Claude Opus 4.5",
                Some("bedrock"),
            ),
            choice("plain-id", "plain-id", None),
        ];
        let delegate = ModelPickerDelegate::new(
            WeakEntity::new_invalid(),
            &model_option("bedrock/claude-opus-4-5", choices),
        );
        assert_eq!(
            delegate.entries,
            [
                ModelEntry::Header("anthropic".into()),
                ModelEntry::Choice {
                    index: 0,
                    positions: Vec::new()
                },
                ModelEntry::Header("bedrock".into()),
                ModelEntry::Choice {
                    index: 1,
                    positions: Vec::new()
                },
                ModelEntry::Choice {
                    index: 2,
                    positions: Vec::new()
                },
            ]
        );
        assert_eq!(
            selected_value(&delegate),
            Some("bedrock/claude-opus-4-5"),
            "the current model is told apart by its id, not its name"
        );
        assert_eq!(
            delegate
                .candidates
                .iter()
                .map(|candidate| candidate.string.as_str())
                .collect::<Vec<_>>(),
            [
                "Claude Opus 4.5 anthropic anthropic/claude-opus-4-5",
                "Claude Opus 4.5 bedrock bedrock/claude-opus-4-5",
                "plain-id  plain-id",
            ],
            "the provider makes alike names searchable apart"
        );
    }

    #[test]
    fn matches_highlight_only_the_name() {
        let choices = [choice("anthropic/opus", "Opus", Some("anthropic"))];
        let entries = matched_entries_ranked(
            &choices,
            vec![
                StringMatch {
                    candidate_id: 0,
                    score: 1.,
                    positions: vec![0, 1, 6, 7],
                    string: "Opus anthropic anthropic/opus".into(),
                },
                StringMatch {
                    candidate_id: 7,
                    score: 1.,
                    positions: Vec::new(),
                    string: "gone".into(),
                },
            ],
            None,
        );
        assert_eq!(
            entries,
            [ModelEntry::Choice {
                index: 0,
                positions: vec![0, 1]
            }]
        );
    }

    #[test]
    fn a_group_that_comes_back_gets_its_header_again() {
        let choices = [
            choice("a/1", "One", Some("a")),
            choice("b/2", "Two", Some("b")),
            choice("a/3", "Three", Some("a")),
        ];
        let headers = grouped_entries(&choices)
            .into_iter()
            .filter_map(|entry| match entry {
                ModelEntry::Header(group) => Some(group.to_string()),
                ModelEntry::Choice { .. } => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(headers, ["a", "b", "a"]);
    }

    #[test]
    fn ungrouped_models_have_no_headers() {
        let choices = [choice("x", "X", None), choice("y", "Y", None)];
        assert_eq!(
            grouped_entries(&choices),
            [
                ModelEntry::Choice {
                    index: 0,
                    positions: Vec::new()
                },
                ModelEntry::Choice {
                    index: 1,
                    positions: Vec::new()
                },
            ]
        );
        assert_eq!(first_choice(&grouped_entries(&choices)), Some(0));
    }

    #[test]
    fn a_grouped_model_after_ungrouped_ones_gets_a_header() {
        let choices = [choice("x", "X", None), choice("a/1", "One", Some("a"))];
        assert_eq!(grouped_entries(&choices)[1], ModelEntry::Header("a".into()));
    }

    #[test]
    fn a_list_of_headers_only_has_no_first_choice() {
        assert_eq!(first_choice(&[ModelEntry::Header("a".into())]), None);
        assert_eq!(first_choice(&[]), None);
    }

    #[test]
    fn models_are_found_by_name_group_and_value() {
        assert_eq!(
            candidate_text(&choice("anthropic/opus", "Opus", Some("anthropic"))),
            "Opus anthropic anthropic/opus"
        );
        assert_eq!(candidate_text(&choice("auto", "Auto", None)), "Auto  auto");
    }

    #[test]
    fn the_current_models_row_is_selected() {
        let choices = [
            choice("a/1", "One", Some("a")),
            choice("b/2", "Two", Some("b")),
        ];
        let entries = grouped_entries(&choices);
        assert_eq!(current_entry(&entries, &choices, "b/2"), 3);
        assert_eq!(current_entry(&entries, &choices, "a/1"), 1);
    }

    #[test]
    fn an_unknown_current_model_selects_the_first_row() {
        let choices = [choice("a/1", "One", Some("a"))];
        let entries = grouped_entries(&choices);
        assert_eq!(current_entry(&entries, &choices, "gone"), 1);
        assert_eq!(current_entry(&entries, &choices, ""), 1);
        assert_eq!(current_entry(&[], &[], "x"), 0);
    }

    #[test]
    fn rows_that_name_missing_models_are_skipped() {
        let entries = [
            ModelEntry::Choice {
                index: 9,
                positions: Vec::new(),
            },
            ModelEntry::Choice {
                index: 0,
                positions: Vec::new(),
            },
        ];
        assert_eq!(current_entry(&entries, &[choice("x", "X", None)], "x"), 1);
    }

    #[test]
    fn matches_keep_the_order_of_their_scores() {
        let choices = [choice("a", "A", None), choice("b", "B", None)];
        let found = |candidate_id: usize| StringMatch {
            candidate_id,
            score: 1.,
            positions: Vec::new(),
            string: String::new(),
        };
        assert_eq!(
            matched_entries_ranked(&choices, vec![found(1), found(0)], None),
            [
                ModelEntry::Choice {
                    index: 1,
                    positions: Vec::new()
                },
                ModelEntry::Choice {
                    index: 0,
                    positions: Vec::new()
                },
            ]
        );
        assert!(matched_entries_ranked(&choices, Vec::new(), None).is_empty());
    }

    #[test]
    fn highlights_of_unicode_names_stop_at_the_names_bytes() {
        let choices = [choice("x/опус", "Опус", None)];
        let entries = matched_entries_ranked(
            &choices,
            vec![StringMatch {
                candidate_id: 0,
                score: 1.,
                positions: vec![0, 2, 7, 9],
                string: String::new(),
            }],
            None,
        );
        assert_eq!(
            entries,
            [ModelEntry::Choice {
                index: 0,
                positions: vec![0, 2, 7]
            }],
            "\"Опус\" is eight bytes long"
        );
    }

    #[test]
    fn candidate_text_for_grouped_choice_includes_desc() {
        let choice = OptionChoice {
            value: "p/id".into(),
            name: "Name".into(),
            description: None,
            group: Some("provider".into()),
        };
        assert_eq!(candidate_text(&choice), "Name provider p/id");
    }

    #[test]
    fn candidate_text_for_ungrouped_choice_has_empty_group() {
        let choice = OptionChoice {
            value: "p/id".into(),
            name: "Name".into(),
            description: None,
            group: None,
        };
        assert_eq!(candidate_text(&choice), "Name  p/id");
    }

    #[test]
    fn grouped_entries_single_group_has_one_header() {
        let choices = [
            choice("a/1", "One", Some("a")),
            choice("a/2", "Two", Some("a")),
            choice("a/3", "Three", Some("a")),
        ];
        assert_eq!(
            grouped_entries(&choices),
            [
                ModelEntry::Header("a".into()),
                ModelEntry::Choice {
                    index: 0,
                    positions: Vec::new()
                },
                ModelEntry::Choice {
                    index: 1,
                    positions: Vec::new()
                },
                ModelEntry::Choice {
                    index: 2,
                    positions: Vec::new()
                },
            ]
        );
    }

    #[test]
    fn grouped_entries_indices_follow_choice_order() {
        let choices = [
            choice("b/1", "B1", Some("b")),
            choice("a/2", "A2", Some("a")),
            choice("b/3", "B3", Some("b")),
        ];
        let indices = grouped_entries(&choices)
            .into_iter()
            .filter_map(|entry| match entry {
                ModelEntry::Choice { index, .. } => Some(index),
                ModelEntry::Header(_) => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(indices, [0, 1, 2]);
    }

    #[test]
    fn grouped_entries_none_group_between_groups_reopens_header() {
        let choices = [
            choice("a/1", "One", Some("a")),
            choice("plain", "Plain", None),
            choice("a/2", "Two", Some("a")),
        ];
        assert_eq!(
            grouped_entries(&choices),
            [
                ModelEntry::Header("a".into()),
                ModelEntry::Choice {
                    index: 0,
                    positions: Vec::new()
                },
                ModelEntry::Choice {
                    index: 1,
                    positions: Vec::new()
                },
                ModelEntry::Header("a".into()),
                ModelEntry::Choice {
                    index: 2,
                    positions: Vec::new()
                },
            ]
        );
    }

    #[test]
    fn grouped_entries_ungrouped_then_grouped_adds_header_after() {
        let choices = [
            choice("plain1", "P1", None),
            choice("plain2", "P2", None),
            choice("g/1", "G1", Some("g")),
        ];
        assert_eq!(grouped_entries(&choices)[2], ModelEntry::Header("g".into()));
    }

    #[test]
    fn grouped_entries_empty_group_string_is_a_header() {
        let choices = [choice("x", "X", Some(""))];
        assert_eq!(
            grouped_entries(&choices),
            [
                ModelEntry::Header("".into()),
                ModelEntry::Choice {
                    index: 0,
                    positions: Vec::new()
                }
            ]
        );
    }

    #[test]
    fn grouped_entries_unicode_group_header() {
        let choices = [choice("x", "X", Some("провайдер"))];
        assert_eq!(
            grouped_entries(&choices)[0],
            ModelEntry::Header("провайдер".into())
        );
    }

    #[test]
    fn matched_entries_filters_position_at_name_length() {
        let choices = [choice("p/abc", "Abc", None)];
        let entries = matched_entries_ranked(
            &choices,
            vec![StringMatch {
                candidate_id: 0,
                score: 1.,
                positions: vec![0, 2, 3],
                string: String::new(),
            }],
            None,
        );
        assert_eq!(
            entries,
            [ModelEntry::Choice {
                index: 0,
                positions: vec![0, 2]
            }]
        );
    }

    #[test]
    fn matched_entries_empty_name_has_no_highlight_positions() {
        let choices = [choice("p/empty", "", None)];
        let entries = matched_entries_ranked(
            &choices,
            vec![StringMatch {
                candidate_id: 0,
                score: 1.,
                positions: vec![0, 1],
                string: String::new(),
            }],
            None,
        );
        assert_eq!(
            entries,
            [ModelEntry::Choice {
                index: 0,
                positions: Vec::new()
            }]
        );
    }

    #[test]
    fn matched_entries_keeps_position_order() {
        let choices = [choice("p/abcd", "Abcd", None)];
        let entries = matched_entries_ranked(
            &choices,
            vec![StringMatch {
                candidate_id: 0,
                score: 1.,
                positions: vec![3, 0, 2],
                string: String::new(),
            }],
            None,
        );
        assert_eq!(
            entries,
            [ModelEntry::Choice {
                index: 0,
                positions: vec![3, 0, 2]
            }]
        );
    }

    #[test]
    fn matched_entries_skips_out_of_range_candidate() {
        let choices = [choice("a", "A", None)];
        let entries = matched_entries_ranked(
            &choices,
            vec![StringMatch {
                candidate_id: 5,
                score: 1.,
                positions: vec![0],
                string: String::new(),
            }],
            None,
        );
        assert!(entries.is_empty());
    }

    #[test]
    fn matched_entries_mixed_valid_and_invalid_ids() {
        let choices = [choice("a", "A", None), choice("b", "B", None)];
        let entries = matched_entries_ranked(
            &choices,
            vec![
                StringMatch {
                    candidate_id: 1,
                    score: 1.,
                    positions: Vec::new(),
                    string: String::new(),
                },
                StringMatch {
                    candidate_id: 9,
                    score: 1.,
                    positions: Vec::new(),
                    string: String::new(),
                },
            ],
            None,
        );
        assert_eq!(
            entries,
            [ModelEntry::Choice {
                index: 1,
                positions: Vec::new()
            }]
        );
    }

    #[test]
    fn matched_entries_preserves_match_input_order() {
        let choices = [
            choice("a", "A", None),
            choice("b", "B", None),
            choice("c", "C", None),
        ];
        let found = |id: usize| StringMatch {
            candidate_id: id,
            score: 1.,
            positions: Vec::new(),
            string: String::new(),
        };
        assert_eq!(
            matched_entries_ranked(&choices, vec![found(2), found(0)], None),
            [
                ModelEntry::Choice {
                    index: 2,
                    positions: Vec::new()
                },
                ModelEntry::Choice {
                    index: 0,
                    positions: Vec::new()
                },
            ]
        );
    }

    #[test]
    fn matched_entries_empty_matches_is_empty() {
        let choices = [choice("a", "A", None)];
        assert!(matched_entries_ranked(&choices, Vec::new(), None).is_empty());
    }

    #[test]
    fn current_entry_finds_current_after_headers() {
        let choices = [
            choice("a/1", "One", Some("a")),
            choice("b/2", "Two", Some("b")),
            choice("b/3", "Three", Some("b")),
        ];
        let entries = grouped_entries(&choices);
        assert_eq!(current_entry(&entries, &choices, "b/3"), 4);
    }

    #[test]
    fn current_entry_duplicate_values_uses_first_occurrence() {
        let choices = [
            choice("same", "First", None),
            choice("same", "Second", None),
        ];
        let entries = grouped_entries(&choices);
        assert_eq!(current_entry(&entries, &choices, "same"), 0);
    }

    #[test]
    fn current_entry_all_headers_falls_to_zero() {
        let entries = [
            ModelEntry::Header("a".into()),
            ModelEntry::Header("b".into()),
        ];
        assert_eq!(current_entry(&entries, &[], "x"), 0);
    }

    #[test]
    fn first_choice_skips_any_number_of_headers() {
        let entries = [
            ModelEntry::Header("a".into()),
            ModelEntry::Header("b".into()),
            ModelEntry::Choice {
                index: 0,
                positions: Vec::new(),
            },
        ];
        assert_eq!(first_choice(&entries), Some(2));
    }

    #[test]
    fn first_choice_returns_first_when_no_headers() {
        let entries = [
            ModelEntry::Choice {
                index: 0,
                positions: Vec::new(),
            },
            ModelEntry::Choice {
                index: 1,
                positions: Vec::new(),
            },
        ];
        assert_eq!(first_choice(&entries), Some(0));
    }

    #[test]
    fn delegate_entries_group_models_and_mark_current() {
        let choices = vec![
            choice("a/1", "One", Some("a")),
            choice("a/2", "Two", Some("a")),
            choice("b/3", "Three", Some("b")),
        ];
        let delegate =
            ModelPickerDelegate::new(WeakEntity::new_invalid(), &model_option("a/2", choices));
        assert_eq!(delegate.match_count(), 5);
        assert_eq!(delegate.selected_index(), 2);
        assert_eq!(selected_value(&delegate), Some("a/2"));
        assert_eq!(
            <ModelPickerDelegate as picker::PickerDelegate>::name(),
            "agent session model picker"
        );
    }

    #[test]
    fn delegate_selected_index_lands_on_choice_not_header() {
        let choices = vec![
            choice("a/1", "One", Some("a")),
            choice("b/2", "Two", Some("b")),
        ];
        let delegate =
            ModelPickerDelegate::new(WeakEntity::new_invalid(), &model_option("b/2", choices));
        assert!(matches!(
            delegate.entries.get(delegate.selected_index),
            Some(ModelEntry::Choice { index: 1, .. })
        ));
    }

    #[test]
    fn delegate_unknown_current_selects_first_model() {
        let choices = vec![
            choice("a/1", "One", Some("a")),
            choice("a/2", "Two", Some("a")),
        ];
        let delegate =
            ModelPickerDelegate::new(WeakEntity::new_invalid(), &model_option("gone", choices));
        assert_eq!(delegate.selected_index(), 1);
        assert_eq!(selected_value(&delegate), Some("a/1"));
    }

    #[test]
    fn delegate_empty_choices_has_no_entries_or_selection() {
        let delegate =
            ModelPickerDelegate::new(WeakEntity::new_invalid(), &model_option("x", Vec::new()));
        assert_eq!(delegate.match_count(), 0);
        assert_eq!(delegate.selected_index(), 0);
        assert_eq!(selected_value(&delegate), None);
    }

    #[test]
    fn delegate_picking_overrides_current_and_keeps_entries() {
        let choices = vec![
            choice("a/1", "One", Some("a")),
            choice("b/2", "Two", Some("b")),
        ];
        let option = model_option("a/1", choices);
        let picking = ModelPickerDelegate::picking(&option, "b/2".into(), Rc::new(|_, _, _| {}));
        assert_eq!(picking.current.as_ref(), "b/2");
        assert_eq!(selected_value(&picking), Some("b/2"));
        assert_eq!(picking.entries, grouped_entries(&option.choices));
        assert!(picking.on_pick.is_some());
    }

    #[test]
    fn delegate_new_has_no_on_pick_callback() {
        let choices = vec![choice("a/1", "One", Some("a"))];
        let delegate =
            ModelPickerDelegate::new(WeakEntity::new_invalid(), &model_option("a/1", choices));
        assert!(delegate.on_pick.is_none());
    }

    #[test]
    fn delegate_candidates_join_name_group_and_value() {
        let choices = vec![
            choice("a/1", "One", Some("a")),
            choice("auto", "Auto", None),
        ];
        let delegate =
            ModelPickerDelegate::new(WeakEntity::new_invalid(), &model_option("a/1", choices));
        let texts = delegate
            .candidates
            .iter()
            .map(|candidate| candidate.string.as_str())
            .collect::<Vec<_>>();
        assert_eq!(texts, ["One a a/1", "Auto  auto"]);
    }

    #[test]
    fn delegate_options_with_all_ungrouped_models_have_no_headers() {
        let choices = vec![choice("1", "One", None), choice("2", "Two", None)];
        let delegate =
            ModelPickerDelegate::new(WeakEntity::new_invalid(), &model_option("2", choices));
        assert!(
            delegate
                .entries
                .iter()
                .all(|entry| matches!(entry, ModelEntry::Choice { .. }))
        );
        assert_eq!(delegate.selected_index(), 1);
    }

    #[test]
    fn delegate_candidates_count_matches_choices_even_with_headers() {
        let choices = vec![
            choice("a/1", "One", Some("a")),
            choice("b/2", "Two", Some("b")),
            choice("c/3", "Three", Some("c")),
        ];
        let delegate =
            ModelPickerDelegate::new(WeakEntity::new_invalid(), &model_option("c/3", choices));
        assert_eq!(delegate.candidates.len(), 3);
        assert_eq!(delegate.choices.len(), 3);
    }

    #[test]
    fn the_button_names_the_provider_only_when_names_alike() {
        let choices = vec![
            choice(
                "anthropic/claude-haiku-5-5",
                "Claude Haiku 5.5",
                Some("anthropic"),
            ),
            choice(
                "opencode-go/claude-haiku-5-5",
                "Claude Haiku 5.5",
                Some("opencode-go"),
            ),
            choice("openai/gpt", "GPT", Some("openai")),
        ];
        assert_eq!(
            model_button_label(&choices, "anthropic/claude-haiku-5-5"),
            ModelButtonLabel {
                name: "Claude Haiku 5.5".into(),
                provider: Some("anthropic".into()),
            }
        );
        assert_eq!(
            model_button_label(&choices, "opencode-go/claude-haiku-5-5"),
            ModelButtonLabel {
                name: "Claude Haiku 5.5".into(),
                provider: Some("opencode-go".into()),
            }
        );
        assert_eq!(
            model_button_label(&choices, "openai/gpt"),
            ModelButtonLabel {
                name: "GPT".into(),
                provider: None,
            }
        );
        assert_eq!(
            model_button_label(&choices, "removed/model"),
            ModelButtonLabel {
                name: "removed/model".into(),
                provider: None,
            }
        );
    }

    #[test]
    fn search_ranks_the_current_or_remembered_provider_first() {
        let choices = vec![
            choice(
                "anthropic/claude-haiku-5-5",
                "Claude Haiku 5.5",
                Some("anthropic"),
            ),
            choice(
                "opencode-go/claude-haiku-5-5",
                "Claude Haiku 5.5",
                Some("opencode-go"),
            ),
        ];
        let found = |candidate_id: usize| StringMatch {
            candidate_id,
            score: 1.,
            positions: Vec::new(),
            string: String::new(),
        };
        let delegate = ModelPickerDelegate::new(
            WeakEntity::new_invalid(),
            &model_option("opencode-go/claude-haiku-5-5", choices.clone()),
        );
        assert_eq!(
            delegate.matched_entries_for_current(vec![found(0), found(1)]),
            [
                ModelEntry::Choice {
                    index: 1,
                    positions: Vec::new(),
                },
                ModelEntry::Choice {
                    index: 0,
                    positions: Vec::new(),
                },
            ]
        );
        let picking = ModelPickerDelegate::picking(
            &model_option("anthropic/claude-haiku-5-5", choices),
            "opencode-go/claude-haiku-5-5".into(),
            Rc::new(|_, _, _| {}),
        );
        assert_eq!(
            picking.matched_entries_for_current(vec![found(0), found(1)]),
            [
                ModelEntry::Choice {
                    index: 1,
                    positions: Vec::new(),
                },
                ModelEntry::Choice {
                    index: 0,
                    positions: Vec::new(),
                },
            ]
        );

        let delegate = ModelPickerDelegate::new(
            WeakEntity::new_invalid(),
            &model_option(
                "opencode-go/claude-haiku-5-5",
                vec![
                    choice(
                        "anthropic/claude-haiku-5-5",
                        "Claude Haiku 5.5",
                        Some("anthropic"),
                    ),
                    choice(
                        "opencode-go/claude-haiku-5-5",
                        "Claude Haiku 5.5",
                        Some("opencode-go"),
                    ),
                    choice("anthropic/claude-haiku", "Claude Haiku", Some("anthropic")),
                ],
            ),
        );
        let scored = |candidate_id: usize, score: f64| StringMatch {
            score,
            ..found(candidate_id)
        };
        assert_eq!(
            delegate
                .matched_entries_for_current(vec![scored(2, 3.), scored(0, 2.), scored(1, 1.),]),
            [
                ModelEntry::Choice {
                    index: 2,
                    positions: Vec::new(),
                },
                ModelEntry::Choice {
                    index: 1,
                    positions: Vec::new(),
                },
                ModelEntry::Choice {
                    index: 0,
                    positions: Vec::new(),
                },
            ],
            "a better match stays first, and alike names put the current provider first"
        );
    }

    #[gpui::test]
    async fn loading_models_shows_one_muted_row(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let app_state = AppState::test(cx);
            editor::init(cx);
            AppState::set_global(app_state, cx);
        });
        let option = model_option(
            "auto",
            vec![
                choice("auto", "Auto", None),
                choice("a/1", "One", Some("a")),
            ],
        );
        let picked = Rc::new(std::cell::Cell::new(false));
        let picked_flag = picked.clone();
        let on_pick: OnPick = Rc::new(move |_, _, _| picked_flag.set(true));
        let (picker, cx) = cx.add_window_view(move |window, cx| {
            let delegate =
                ModelPickerDelegate::picking(&option, "auto".into(), on_pick).loading(true);
            Picker::list(delegate, window, cx).max_height(rems(24.))
        });
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        cx.run_until_parked();
        assert_eq!(
            picker.read_with(cx, |picker, _| picker.delegate.match_count()),
            1
        );
        assert!(
            cx.debug_bounds("model-picker-loading").is_some(),
            "the only row says the models are loading"
        );
        assert!(
            cx.debug_bounds("model-choice-auto").is_none(),
            "the default model row does not stand in for the loading one"
        );
        picker.update_in(cx, |picker, window, cx| {
            assert!(!picker.delegate.can_select(0, window, cx));
            picker.delegate.confirm(false, window, cx);
        });
        cx.run_until_parked();
        assert!(!picked.get());
    }
}
