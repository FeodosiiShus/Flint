//! A searchable list of a session's models, grouped by provider the way
//! omp's own model picker is: omp can offer hundreds of models.
#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1559 lines")
)]

use std::{
    collections::HashMap,
    rc::Rc,
    sync::{Arc, OnceLock},
};

use fuzzy::{StringMatch, StringMatchCandidate};
use gpui::{App, SharedString, WeakEntity, Window};
use picker::PickerDelegate;

use crate::thread::{
    AgentThread, OptionChoice, ThreadOption,
    omp::unavailable::{RejectedModels, ordered_choices, selected_row},
};

/// How a picker builds its rows from the models it is given, with the ones
/// the provider refused behind the ones that work: every picker that lists
/// omp models goes through this, composer, start page and omp panel alike.
pub(crate) fn ordered_model_entries(
    choices: &[OptionChoice],
    rejected: Option<&RejectedModels>,
    current: &str,
) -> (Vec<ModelEntry>, Vec<OptionChoice>) {
    let ordered = match rejected {
        Some(rejected) => ordered_choices(choices, rejected, current),
        None => choices.to_vec(),
    };
    let entries = grouped_entries(&ordered);
    (entries, ordered)
}

/// Which row a picker starts on: its own model's, else the first that can
/// be chosen — never a refused one, never a header.
pub(crate) fn first_selected_row(
    entries: &[ModelEntry],
    choices: &[OptionChoice],
    current: &str,
    rejected: &RejectedModels,
) -> usize {
    selected_row(entries, choices, current, rejected)
}

pub(crate) mod delegate;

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
        Self::over(thread, option, None, option.current.clone(), None)
    }

    /// A picker over the same models whose pick goes to `on_pick`, with
    /// `current` marked.
    pub(crate) fn picking(option: &ThreadOption, current: SharedString, on_pick: OnPick) -> Self {
        Self::over(
            WeakEntity::new_invalid(),
            option,
            Some(on_pick),
            current,
            None,
        )
    }

    /// The picker over `option`'s choices, refused ones last when `rejected`
    /// is given, starting on `current`'s row.
    pub(crate) fn over(
        thread: WeakEntity<AgentThread>,
        option: &ThreadOption,
        on_pick: Option<OnPick>,
        current: SharedString,
        rejected: Option<&RejectedModels>,
    ) -> Self {
        let (entries, ordered) = ordered_model_entries(&option.choices, rejected, &current);
        let choices: Arc<[OptionChoice]> = ordered.into();
        let selected_index = first_selected_row(
            &entries,
            &choices,
            &current,
            rejected.unwrap_or(&RejectedModels::default()),
        );
        Self {
            thread,
            on_pick,
            option_id: option.id.clone(),
            current,
            candidates: ModelCandidates::new(choices.clone()),
            choices,
            entries,
            selected_index,
            loading: false,
            problem: None,
        }
    }

    pub(crate) fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }

    pub(crate) fn problem(mut self, problem: Option<ModelsProblem>) -> Self {
        self.problem = problem;
        self
    }

    fn matched_entries_for_current(
        &self,
        matches: Vec<StringMatch>,
        rejected: &RejectedModels,
    ) -> Vec<ModelEntry> {
        let preferred = provider_for_value(&self.choices, &self.current);
        let entries = matched_entries_ranked(&self.choices, matches, preferred.as_deref());
        crate::thread::omp::unavailable::refused_last(
            entries,
            &self.choices,
            rejected,
            &self.current,
        )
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

/// The row of the `current` model, else the first model's row that can be
/// chosen — never a refused one, never a header.
fn current_entry(
    entries: &[ModelEntry],
    choices: &[OptionChoice],
    current: &str,
    rejected: &RejectedModels,
) -> usize {
    selected_row(entries, choices, current, rejected)
}

/// Every model in the stored order — refused ones last; see
/// `refresh_unavailable` — under a header whenever the group changes.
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

#[cfg(test)]
fn first_choice(entries: &[ModelEntry]) -> Option<usize> {
    entries
        .iter()
        .position(|entry| matches!(entry, ModelEntry::Choice { .. }))
}

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, rems};
    use picker::Picker;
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

    fn grouped(choices: &[OptionChoice]) -> Vec<ModelEntry> {
        grouped_entries(choices)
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
            grouped(&choices),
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
        assert_eq!(first_choice(&grouped(&choices)), Some(1));
        assert!(grouped(&[]).is_empty());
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
            .choice_at(delegate.selected_index)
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
        let headers = grouped(&choices)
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
            grouped(&choices),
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
        assert_eq!(first_choice(&grouped(&choices)), Some(0));
    }

    #[test]
    fn a_grouped_model_after_ungrouped_ones_gets_a_header() {
        let choices = [choice("x", "X", None), choice("a/1", "One", Some("a"))];
        assert_eq!(grouped(&choices)[1], ModelEntry::Header("a".into()));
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
        let entries = grouped(&choices);
        assert_eq!(
            current_entry(&entries, &choices, "b/2", &RejectedModels::default()),
            3
        );
        assert_eq!(
            current_entry(&entries, &choices, "a/1", &RejectedModels::default()),
            1
        );
    }

    #[test]
    fn an_unknown_current_model_selects_the_first_row() {
        let choices = [choice("a/1", "One", Some("a"))];
        let entries = grouped(&choices);
        assert_eq!(
            current_entry(&entries, &choices, "gone", &RejectedModels::default()),
            1
        );
        assert_eq!(
            current_entry(&entries, &choices, "", &RejectedModels::default()),
            1
        );
        assert_eq!(current_entry(&[], &[], "x", &RejectedModels::default()), 0);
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
        assert_eq!(
            current_entry(
                &entries,
                &[choice("x", "X", None)],
                "x",
                &RejectedModels::default()
            ),
            1
        );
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
            grouped(&choices),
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
        let indices = grouped(&choices)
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
            grouped(&choices),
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
        assert_eq!(grouped(&choices)[2], ModelEntry::Header("g".into()));
    }

    #[test]
    fn grouped_entries_empty_group_string_is_a_header() {
        let choices = [choice("x", "X", Some(""))];
        assert_eq!(
            grouped(&choices),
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
        assert_eq!(grouped(&choices)[0], ModelEntry::Header("провайдер".into()));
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
        let entries = grouped(&choices);
        assert_eq!(
            current_entry(&entries, &choices, "b/3", &RejectedModels::default()),
            4
        );
    }

    #[test]
    fn current_entry_duplicate_values_uses_first_occurrence() {
        let choices = [
            choice("same", "First", None),
            choice("same", "Second", None),
        ];
        let entries = grouped(&choices);
        assert_eq!(
            current_entry(&entries, &choices, "same", &RejectedModels::default()),
            0
        );
    }

    #[test]
    fn current_entry_all_headers_falls_to_zero() {
        let entries = [
            ModelEntry::Header("a".into()),
            ModelEntry::Header("b".into()),
        ];
        assert_eq!(
            current_entry(&entries, &[], "x", &RejectedModels::default()),
            0
        );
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
        assert_eq!(picking.entries, grouped(&option.choices));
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
            delegate
                .matched_entries_for_current(vec![found(0), found(1)], &RejectedModels::default()),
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
            picking
                .matched_entries_for_current(vec![found(0), found(1)], &RejectedModels::default()),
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
            delegate.matched_entries_for_current(
                vec![scored(2, 3.), scored(0, 2.), scored(1, 1.)],
                &RejectedModels::default(),
            ),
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

    /// The values behind `entries`, in order.
    fn entry_values(delegate: &ModelPickerDelegate, entries: &[ModelEntry]) -> Vec<String> {
        entries
            .iter()
            .filter_map(|entry| match entry {
                ModelEntry::Choice { index, .. } => delegate
                    .choices
                    .get(*index)
                    .map(|choice| choice.value.to_string()),
                ModelEntry::Header(_) => None,
            })
            .collect()
    }

    #[gpui::test]
    async fn a_search_puts_a_refused_model_behind_a_worse_match(cx: &mut TestAppContext) {
        let rejected = cx.update(|cx| {
            crate::thread::omp::unavailable::mark_rejected(
                cx,
                "a/refused".into(),
                "HTTP 400: Model refused isn't included in a".into(),
            );
            cx.try_global::<RejectedModels>()
                .cloned()
                .unwrap_or_default()
        });
        let choices = vec![
            choice("a/refused", "Refused", Some("a")),
            choice("b/working", "Working", Some("b")),
        ];
        let option = model_option("gone", choices);
        let delegate = ModelPickerDelegate::over(
            WeakEntity::new_invalid(),
            &option,
            None,
            "gone".into(),
            Some(&rejected),
        );
        let found = |candidate_id: usize, score: f64| StringMatch {
            candidate_id,
            score,
            positions: Vec::new(),
            string: String::new(),
        };
        // Candidate ids are positions in the delegate's own choice order.
        let refused_at = delegate
            .choices
            .iter()
            .position(|choice| choice.value.as_ref() == "a/refused")
            .expect("the refused choice");
        let working_at = delegate
            .choices
            .iter()
            .position(|choice| choice.value.as_ref() == "b/working")
            .expect("the working choice");
        let entries = delegate.matched_entries_for_current(
            vec![found(refused_at, 10.), found(working_at, 1.)],
            &rejected,
        );
        assert_eq!(
            entry_values(&delegate, &entries),
            ["b/working", "a/refused"],
            "a refused model stands behind a working one even when it matches better"
        );
    }

    #[gpui::test]
    async fn a_picker_over_the_refused_models_starts_on_a_working_one(cx: &mut TestAppContext) {
        let rejected = cx.update(|cx| {
            crate::thread::omp::unavailable::mark_rejected(
                cx,
                "a/refused".into(),
                "HTTP 400: Model refused isn't included in a".into(),
            );
            cx.try_global::<RejectedModels>()
                .cloned()
                .unwrap_or_default()
        });
        let choices = vec![
            choice("a/refused", "Refused", Some("a")),
            choice("b/working", "Working", Some("b")),
        ];
        let option = model_option("gone", choices);
        for current in ["gone", ""] {
            let delegate = ModelPickerDelegate::over(
                WeakEntity::new_invalid(),
                &option,
                None,
                current.into(),
                Some(&rejected),
            );
            assert_eq!(
                selected_value(&delegate),
                Some("b/working"),
                "with current {current:?} the picker starts on the working model"
            );
            assert!(
                !delegate.entries.is_empty(),
                "the refused model is still listed"
            );
        }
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
