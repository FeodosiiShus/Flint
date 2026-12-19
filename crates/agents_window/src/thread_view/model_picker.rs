//! A searchable list of a session's models, grouped by provider the way
//! omp's own model picker is: omp can offer hundreds of models.

use std::{
    rc::Rc,
    sync::{Arc, atomic::AtomicBool},
};

use fuzzy::{StringMatch, StringMatchCandidate};
use gpui::{App, Context, DismissEvent, SharedString, Task, WeakEntity, Window};
use picker::{Picker, PickerDelegate};
use ui::{HighlightedLabel, ListItem, ListItemSpacing, ListSubHeader, prelude::*};

use crate::thread::{AgentThread, OptionChoice, ThreadOption};

/// Enough rows for any filter; the list renders only the visible ones.
const MAX_MATCHES: usize = 1000;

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
    candidates: Arc<Vec<StringMatchCandidate>>,
    pub(crate) entries: Vec<ModelEntry>,
    selected_index: usize,
}

impl ModelPickerDelegate {
    pub(crate) fn new(thread: WeakEntity<AgentThread>, option: &ThreadOption) -> Self {
        let choices: Arc<[OptionChoice]> = option.choices.clone().into();
        // The name is matched first so its letters are the ones highlighted;
        // the group and value let "anthropic" or an id find a model too.
        let candidates = choices
            .iter()
            .enumerate()
            .map(|(index, choice)| {
                let group = choice.group.as_deref().unwrap_or_default();
                StringMatchCandidate::new(
                    index,
                    &format!("{} {group} {}", choice.name, choice.value),
                )
            })
            .collect();
        let mut delegate = Self {
            thread,
            on_pick: None,
            option_id: option.id.clone(),
            current: option.current.clone(),
            choices,
            candidates: Arc::new(candidates),
            entries: Vec::new(),
            selected_index: 0,
        };
        delegate.entries = grouped_entries(&delegate.choices);
        delegate.selected_index = delegate
            .entries
            .iter()
            .position(|entry| matches!(entry, ModelEntry::Choice { index, .. } if delegate.choices.get(*index).is_some_and(|choice| choice.value == delegate.current)))
            .or_else(|| first_choice(&delegate.entries))
            .unwrap_or(0);
        delegate
    }

    /// A picker over the same models whose pick goes to `on_pick`, with
    /// `current` marked.
    pub(crate) fn picking(option: &ThreadOption, current: SharedString, on_pick: OnPick) -> Self {
        let mut delegate = Self::new(WeakEntity::new_invalid(), option);
        delegate.on_pick = Some(on_pick);
        delegate.current = current;
        delegate.selected_index = delegate
            .entries
            .iter()
            .position(|entry| matches!(entry, ModelEntry::Choice { index, .. } if delegate.choices.get(*index).is_some_and(|choice| choice.value == delegate.current)))
            .or_else(|| first_choice(&delegate.entries))
            .unwrap_or(0);
        delegate
    }

    fn choice(&self, entry: &ModelEntry) -> Option<&OptionChoice> {
        match entry {
            ModelEntry::Choice { index, .. } => self.choices.get(*index),
            ModelEntry::Header(_) => None,
        }
    }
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
fn matched_entries(choices: &[OptionChoice], matches: Vec<StringMatch>) -> Vec<ModelEntry> {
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
        self.entries.len()
    }

    fn selected_index(&self) -> usize {
        self.selected_index
    }

    fn set_selected_index(
        &mut self,
        index: usize,
        _window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) {
        self.selected_index = index.min(self.entries.len().saturating_sub(1));
        cx.notify();
    }

    fn can_select(
        &self,
        index: usize,
        _window: &mut Window,
        _cx: &mut Context<Picker<Self>>,
    ) -> bool {
        matches!(self.entries.get(index), Some(ModelEntry::Choice { .. }))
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
        if query.trim().is_empty() {
            self.entries = grouped_entries(&self.choices);
            self.selected_index = first_choice(&self.entries).unwrap_or(0);
            cx.notify();
            return Task::ready(());
        }
        let candidates = self.candidates.clone();
        let executor = cx.background_executor().clone();
        cx.spawn_in(window, async move |picker, cx| {
            let cancel = AtomicBool::new(false);
            let matches = fuzzy::match_strings(
                candidates.as_slice(),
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
                    delegate.entries = matched_entries(&delegate.choices, matches);
                    delegate.selected_index = 0;
                    cx.notify();
                })
                .ok();
        })
    }

    fn confirm(&mut self, _secondary: bool, window: &mut Window, cx: &mut Context<Picker<Self>>) {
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

    fn render_match(
        &self,
        index: usize,
        selected: bool,
        _window: &mut Window,
        _cx: &mut Context<Picker<Self>>,
    ) -> Option<Self::ListItem> {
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
        assert_eq!(matched_entries(&[], Vec::new()), Vec::new());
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
        let entries = matched_entries(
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
        );
        assert_eq!(
            entries,
            [ModelEntry::Choice {
                index: 0,
                positions: vec![0, 1]
            }]
        );
    }
}
