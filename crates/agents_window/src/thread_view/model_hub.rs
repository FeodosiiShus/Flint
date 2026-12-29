use std::{
    ops::Range,
    sync::{Arc, atomic::AtomicBool},
};

use editor::{Editor, EditorEvent};
use fuzzy::{StringMatch, StringMatchCandidate};
use gpui::{
    AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Focusable, Pixels, ScrollStrategy,
    SharedString, Subscription, Task, UniformListScrollHandle, Window, actions, deferred, px,
    uniform_list,
};
use menu::{Cancel, Confirm, SelectFirst, SelectLast, SelectNext, SelectPrevious};
use ui::{
    ContextMenu, IconPosition, ListItem, PopoverMenu, PopoverMenuHandle, SurfaceMotion, Tooltip,
    prelude::*,
};
use ui_input::InputField;
use util::ResultExt as _;

use super::{
    composer::ComposerArea,
    format::format_tokens,
    model_picker::{
        ModelEntry, candidate_text, matched_entries_ranked, model_button_label, provider_for_value,
    },
    omp_panel::OmpTab,
    pulse::Pulses,
    suggestions::stepped_selection,
};
use crate::{
    harness::Harness,
    thread::{
        AgentThread, OptionCategory, OptionChoice,
        omp::{
            OmpChooser, catalog::CatalogModel, follows_default, offered_provider_names,
            split_thinking,
        },
    },
};

const MAX_HEIGHT_FRACTION: f32 = 0.6;
const HUB_HEIGHT: Pixels = px(420.);
const PROVIDERS_WIDTH: Pixels = px(180.);
const CONTEXT_WIDTH: Pixels = px(64.);
const PRICE_WIDTH: Pixels = px(88.);
const PAGE_ROWS: usize = 10;
const MAX_MATCHES: usize = 1000;

mod chooser;
mod rows;
const SAME_AS_MAIN: &str = "Same as the main model";
/// Without a `:level` each of omp's agents thinks as its own file says.
const AGENTS_OWN_EFFORT: &str = "Agent's default";
/// omp's efforts, weakest first.
const EFFORT_RANKS: [&str; 7] = [
    "minimal",
    "low",
    "medium",
    "high",
    "xhigh",
    "max",
    "persistent",
];

actions!(
    agents_window,
    [
        ModelHubPreviousProvider,
        ModelHubNextProvider,
        ModelHubNextTab,
        ModelHubPageUp,
        ModelHubPageDown,
        /// Choose the reasoning effort of subagents.
        ModelHubEffort,
    ]
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ModelHubEvent {
    Closed,
    ShowTaskAgents,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HubTab {
    Main,
    Subagents,
}

impl HubTab {
    fn role(self) -> &'static str {
        match self {
            HubTab::Main => "default",
            HubTab::Subagents => "task",
        }
    }

    fn id(self) -> &'static str {
        match self {
            HubTab::Main => "main",
            HubTab::Subagents => "subagents",
        }
    }

    fn label(self) -> &'static str {
        match self {
            HubTab::Main => "Main model",
            HubTab::Subagents => "Subagents",
        }
    }

    fn other(self) -> Self {
        match self {
            HubTab::Main => HubTab::Subagents,
            HubTab::Subagents => HubTab::Main,
        }
    }
}

pub(super) struct ModelHub {
    thread: Entity<AgentThread>,
    pulses: Pulses,
    search: Entity<InputField>,
    tab: HubTab,
    provider: Option<&'static str>,
    catalog: Option<Arc<[CatalogModel]>>,
    choices: Vec<OptionChoice>,
    candidates: Vec<StringMatchCandidate>,
    providers: Vec<(&'static str, usize)>,
    matches: Vec<ModelEntry>,
    has_inherit_row: bool,
    has_query: bool,
    selected: usize,
    has_moved: bool,
    is_searching: bool,
    confirm_when_found: bool,
    search_task: Task<()>,
    provider_scroll: UniformListScrollHandle,
    model_scroll: UniformListScrollHandle,
    effort_menu: PopoverMenuHandle<ContextMenu>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ModelHubEvent> for ModelHub {}

impl Focusable for ModelHub {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.search.focus_handle(cx)
    }
}

fn input_field_editor(field: &Entity<InputField>, cx: &App) -> Option<Entity<Editor>> {
    field
        .read(cx)
        .editor()
        .as_any()
        .downcast_ref::<Entity<Editor>>()
        .cloned()
}

impl ModelHub {
    fn new(
        thread: Entity<AgentThread>,
        pulses: Pulses,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        thread.update(cx, |thread, cx| {
            thread.refresh_omp_config(cx);
            thread.load_omp_catalog(cx);
        });
        let search = cx.new(|cx| InputField::new(window, cx, "Search models…").search());
        let mut subscriptions = vec![cx.observe_in(&thread, window, |this, _, window, cx| {
            this.refresh(window, cx)
        })];
        if let Some(editor) = input_field_editor(&search, cx) {
            subscriptions.push(cx.subscribe_in(
                &editor,
                window,
                |this, _, event: &EditorEvent, window, cx| {
                    if matches!(event, EditorEvent::BufferEdited) {
                        this.filter(window, cx);
                    }
                },
            ));
        }
        let mut this = Self {
            thread,
            pulses,
            search,
            tab: HubTab::Main,
            provider: None,
            catalog: None,
            choices: Vec::new(),
            candidates: Vec::new(),
            providers: Vec::new(),
            matches: Vec::new(),
            has_inherit_row: false,
            has_query: false,
            selected: 0,
            has_moved: false,
            is_searching: false,
            confirm_when_found: false,
            search_task: Task::ready(()),
            provider_scroll: UniformListScrollHandle::new(),
            model_scroll: UniformListScrollHandle::new(),
            effort_menu: PopoverMenuHandle::default(),
            _subscriptions: subscriptions,
        };
        this.sync_data(cx);
        this.filter(window, cx);
        this
    }

    fn sync_data(&mut self, cx: &App) -> bool {
        let thread = self.thread.read(cx);
        let catalog = thread
            .omp
            .catalog
            .as_ref()
            .filter(|catalog| !catalog.is_empty());
        let session = thread
            .option(OptionCategory::Model)
            .map(|option| option.choices.as_slice())
            .unwrap_or_default();
        let is_unchanged = match (catalog, &self.catalog) {
            (Some(catalog), Some(known)) => Arc::ptr_eq(catalog, known),
            (None, None) => self.choices == session,
            (Some(_), None) | (None, Some(_)) => false,
        };
        if is_unchanged {
            return false;
        }
        self.catalog = catalog.cloned();
        self.choices = match &self.catalog {
            Some(catalog) => catalog
                .iter()
                .map(|model| OptionChoice {
                    value: model.selector.clone(),
                    name: model.name.clone(),
                    description: None,
                    group: Some(model.provider.into()),
                })
                .collect(),
            None => session.to_vec(),
        };
        self.candidates = self
            .choices
            .iter()
            .enumerate()
            .map(|(index, choice)| StringMatchCandidate::new(index, &candidate_text(choice)))
            .collect();
        self.providers = offered_provider_names()
            .filter_map(|provider| {
                let count = self
                    .choices
                    .iter()
                    .filter(|choice| choice.group.as_deref() == Some(provider))
                    .count();
                (count > 0).then_some((provider, count))
            })
            .collect();
        if self
            .provider
            .is_some_and(|provider| !self.providers.iter().any(|(name, _)| *name == provider))
        {
            self.provider = None;
        }
        true
    }

    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let moved_to = self
            .has_moved
            .then(|| {
                self.choice_at(self.selected)
                    .map(|choice| choice.value.clone())
            })
            .flatten();
        if self.sync_data(cx) {
            self.filter(window, cx);
            if let Some(row) = moved_to.and_then(|model| self.row_of(&model)) {
                self.select_row(row, cx);
            }
        } else if !self.has_moved && self.query(cx).is_empty() {
            let row = self.current_row(cx);
            if row != self.selected {
                self.selected = row;
                self.model_scroll
                    .scroll_to_item(row, ScrollStrategy::Center);
            }
        }
        cx.notify();
    }

    fn query(&self, cx: &App) -> String {
        self.search.read(cx).text(cx).trim().to_string()
    }

    fn assigned_model(&self, tab: HubTab, cx: &App) -> Option<SharedString> {
        let thread = self.thread.read(cx);
        match tab {
            HubTab::Main => thread
                .option(OptionCategory::Model)
                .map(|option| option.current.clone()),
            HubTab::Subagents => thread
                .omp
                .config
                .as_ref()?
                .role(tab.role())
                .filter(|value| !follows_default(value))
                .map(|value| SharedString::from(split_thinking(value).0.to_string())),
        }
    }

    fn row_count(&self) -> usize {
        self.matches.len() + usize::from(self.has_inherit_row)
    }

    fn choice_index(&self, row: usize) -> Option<usize> {
        let entry = self
            .matches
            .get(row.checked_sub(usize::from(self.has_inherit_row))?)?;
        match entry {
            ModelEntry::Choice { index, .. } => Some(*index),
            ModelEntry::Header(_) => None,
        }
    }

    fn choice_at(&self, row: usize) -> Option<&OptionChoice> {
        self.choices.get(self.choice_index(row)?)
    }

    fn row_of(&self, model: &str) -> Option<usize> {
        (0..self.row_count()).find(|row| {
            self.choice_at(*row)
                .is_some_and(|choice| choice.value.as_ref() == model)
        })
    }

    fn current_row(&self, cx: &App) -> usize {
        match self.assigned_model(self.tab, cx) {
            Some(model) => self
                .row_of(&model)
                .unwrap_or(usize::from(self.has_inherit_row)),
            None => 0,
        }
    }

    fn filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.query(cx);
        self.has_moved = false;
        self.confirm_when_found = false;
        self.has_query = !query.is_empty();
        self.has_inherit_row = self.tab == HubTab::Subagents && query.is_empty();
        let pool = (0..self.choices.len()).filter(|index| {
            self.provider.is_none_or(|provider| {
                self.choices
                    .get(*index)
                    .and_then(|choice| choice.group.as_deref())
                    == Some(provider)
            })
        });
        if query.is_empty() {
            self.matches = pool
                .map(|index| ModelEntry::Choice {
                    index,
                    positions: Vec::new(),
                })
                .collect();
            self.is_searching = false;
            self.search_task = Task::ready(());
            self.selected = self.current_row(cx);
            self.model_scroll
                .scroll_to_item(self.selected, ScrollStrategy::Center);
            cx.notify();
            return;
        }
        let candidates = pool
            .filter_map(|index| self.candidates.get(index).cloned())
            .collect::<Vec<_>>();
        self.is_searching = true;
        let executor = cx.background_executor().clone();
        self.search_task = cx.spawn_in(window, async move |this, cx| {
            let cancel = AtomicBool::new(false);
            let found = fuzzy::match_strings(
                candidates.as_slice(),
                &query,
                false,
                true,
                MAX_MATCHES,
                &cancel,
                executor,
            )
            .await;
            this.update(cx, |this, cx| this.show_matches(found, cx))
                .log_err();
        });
    }

    fn show_matches(&mut self, found: Vec<StringMatch>, cx: &mut Context<Self>) {
        let preferred = self
            .assigned_model(HubTab::Main, cx)
            .and_then(|current| provider_for_value(&self.choices, &current));
        self.matches = matched_entries_ranked(&self.choices, found, preferred.as_deref());
        self.is_searching = false;
        self.selected = 0;
        self.model_scroll.scroll_to_item(0, ScrollStrategy::Top);
        if std::mem::take(&mut self.confirm_when_found) {
            self.take_row(self.selected, cx);
        }
        cx.notify();
    }

    fn select_row(&mut self, row: usize, cx: &mut Context<Self>) {
        self.selected = row;
        self.has_moved = true;
        self.model_scroll
            .scroll_to_item(row, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn step_row(&mut self, step: isize, cx: &mut Context<Self>) {
        self.select_row(stepped_selection(self.selected, step, self.row_count()), cx);
    }

    fn take_row(&mut self, row: usize, cx: &mut Context<Self>) {
        let model = match self.choice_at(row) {
            Some(choice) => Some(choice.value.clone()),
            None if self.has_inherit_row && row == 0 => None,
            None => return,
        };
        let role = self.tab.role();
        let is_saved = self.thread.update(cx, |thread, cx| {
            let Some(config) = &thread.omp.config else {
                return false;
            };
            let level = config.role(role).and_then(|value| split_thinking(value).1);
            // Without a saved main model there is nothing for a level to go with.
            let level = level.filter(|_| model.is_some() || config.role("default").is_some());
            let value = role_value(model.as_deref(), level);
            thread.set_model_role(role, value, cx);
            true
        });
        if is_saved {
            cx.emit(ModelHubEvent::Closed);
        }
    }

    fn set_task_level(&mut self, level: Option<&str>, cx: &mut Context<Self>) {
        let role = HubTab::Subagents.role();
        self.thread.update(cx, |thread, cx| {
            let Some(config) = &thread.omp.config else {
                return;
            };
            let model = config
                .role(role)
                .filter(|value| !follows_default(value))
                .map(|value| split_thinking(value).0);
            let value = role_value(model, level);
            thread.set_model_role(role, value, cx);
        });
    }

    /// What omp will do to `level` in this thread, when it is not to use it.
    fn effort_cap(&self, level: Option<&str>, cx: &App) -> Option<String> {
        let thread = self.thread.read(cx);
        if !thread.omp.config.as_ref()?.caps_effort_at_parent {
            return None;
        }
        // A model that can't reason reads as `off` and caps nothing.
        let main = &thread.option(OptionCategory::Model)?.current;
        let reasons = self.catalog.as_ref().is_some_and(|catalog| {
            catalog
                .iter()
                .any(|model| model.selector == *main && !model.efforts.is_empty())
        });
        if !reasons {
            return None;
        }
        let ceiling = thread.option(OptionCategory::Thinking)?.current.as_ref();
        if ceiling == "off" {
            return (level != Some("off"))
                .then(|| "This thread's effort is off, so subagents run with it off.".into());
        }
        let level = level.filter(|level| *level != "off")?;
        let rank = |level: &str| EFFORT_RANKS.iter().position(|known| *known == level);
        match rank(level).zip(rank(ceiling)) {
            Some((level, limit)) if level <= limit => None,
            Some(_) => Some(format!("omp caps this at the thread's effort, {ceiling}.")),
            None => Some("omp caps this at the thread's effort.".into()),
        }
    }

    fn render_effort(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.tab != HubTab::Subagents {
            return None;
        }
        let config = self.thread.read(cx).omp.config.as_ref()?;
        let value = config.role(self.tab.role());
        let level: Option<SharedString> = value
            .and_then(|value| split_thinking(value).1)
            .map(|level| level.to_string().into());
        let model = value
            .filter(|value| !follows_default(value))
            .or_else(|| config.role("default"))
            .map(|value| split_thinking(value).0);
        let row = h_flex()
            .flex_none()
            .w_full()
            .min_w_0()
            .h(px(36.))
            .px(px(14.))
            .gap(px(8.))
            .border_b_1()
            .border_color(ui::separator_color(cx))
            .child(
                Label::new("Reasoning effort")
                    .size(LabelSize::Small)
                    .color(Color::Muted),
            );
        let Some(model) = model else {
            return Some(
                row.debug_selector(|| "model-hub-effort-needs-main-model".into())
                    .child(
                        Label::new("Choose a main model first")
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                    .into_any_element(),
            );
        };
        let efforts = self
            .catalog
            .as_ref()
            .and_then(|catalog| {
                catalog
                    .iter()
                    .find(|known| known.selector.as_ref() == model)
            })
            .map(|model| model.efforts.clone())
            .unwrap_or_default();
        if efforts.is_empty() && level.is_none() {
            return None;
        }
        let cap = self.effort_cap(level.as_deref(), cx);
        let label = level
            .as_deref()
            .map_or(AGENTS_OWN_EFFORT, effort_name)
            .to_string();
        let selector = format!("model-hub-effort-{label}");
        let hub = cx.weak_entity();
        let menu = PopoverMenu::new("model-hub-effort")
            .with_handle(self.effort_menu.clone())
            .menu(move |window, cx| {
                let hub = hub.clone();
                let level = level.clone();
                let efforts = efforts.clone();
                Some(ContextMenu::build(window, cx, move |mut menu, _, _| {
                    let thinking: &[&str] = if efforts.is_empty() {
                        &[]
                    } else {
                        &["off", "auto"]
                    };
                    let choices = std::iter::once(None)
                        .chain(
                            thinking
                                .iter()
                                .map(|level| Some(SharedString::from(*level))),
                        )
                        .chain(efforts.into_iter().map(Some));
                    for choice in choices {
                        let name = choice
                            .as_deref()
                            .map_or(AGENTS_OWN_EFFORT, effort_name)
                            .to_string();
                        let is_current = choice == level;
                        let hub = hub.clone();
                        menu = menu.toggleable_entry(
                            name,
                            is_current,
                            IconPosition::Start,
                            None,
                            move |_, cx| {
                                hub.update(cx, |hub, cx| hub.set_task_level(choice.as_deref(), cx))
                                    .log_err();
                            },
                        );
                    }
                    menu
                }))
            })
            .trigger_with_tooltip(
                Button::new("model-hub-effort-button", label)
                    .style(ButtonStyle::Ghost)
                    .size(ButtonSize::Medium)
                    .label_size(LabelSize::Small),
                Tooltip::for_action_title("Reasoning effort of subagents", &ModelHubEffort),
            );
        let row = row
            .child(div().debug_selector(move || selector).child(menu))
            .children(cap.map(|cap| {
                div()
                    .min_w_0()
                    .debug_selector(|| "model-hub-effort-capped".into())
                    .child(
                        Label::new(cap)
                            .size(LabelSize::Small)
                            .color(Color::Warning)
                            .truncate(),
                    )
            }));
        Some(row.into_any_element())
    }

    fn confirm(&mut self, _: &Confirm, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_searching {
            self.confirm_when_found = true;
            return;
        }
        self.take_row(self.selected, cx);
    }

    fn show_tab(&mut self, tab: HubTab, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.search.focus_handle(cx), cx);
        if tab != self.tab {
            self.tab = tab;
            self.filter(window, cx);
        }
    }

    fn provider_position(&self) -> usize {
        self.provider
            .and_then(|provider| {
                self.providers
                    .iter()
                    .position(|(name, _)| *name == provider)
            })
            .map_or(0, |index| index + 1)
    }

    fn provider_at(&self, position: usize) -> Option<(&'static str, usize)> {
        self.providers.get(position.checked_sub(1)?).copied()
    }

    fn show_provider(&mut self, position: usize, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.search.focus_handle(cx), cx);
        self.provider = self.provider_at(position).map(|(provider, _)| provider);
        self.provider_scroll
            .scroll_to_item(position, ScrollStrategy::Nearest);
        self.filter(window, cx);
    }

    fn step_provider(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        if !self.search.read(cx).text(cx).is_empty() {
            cx.propagate();
            return;
        }
        let position = stepped_selection(self.provider_position(), step, self.providers.len() + 1);
        self.show_provider(position, window, cx);
    }

    fn render_tabs(&self, cx: &mut Context<Self>) -> Div {
        let tabs = [HubTab::Main, HubTab::Subagents].map(|tab| {
            let model = match self.assigned_model(tab, cx) {
                Some(model) => model_button_label(&self.choices, &model).text(),
                None if tab == HubTab::Subagents && self.thread.read(cx).omp.config.is_some() => {
                    SAME_AS_MAIN.into()
                }
                None => SharedString::default(),
            };
            div()
                .flex_1()
                .min_w_0()
                .debug_selector(move || format!("model-hub-tab-{}", tab.id()))
                .child(
                    ListItem::new(("model-hub-tab", tab as usize))
                        .horizontal_padding(px(8.), px(8.))
                        .rounded()
                        .toggle_state(tab == self.tab)
                        .aria_label(tab.label())
                        .child(div().flex_none().child(Label::new(tab.label())))
                        .child(
                            Label::new(model)
                                .size(LabelSize::Small)
                                .color(Color::Muted)
                                .truncate(),
                        )
                        .on_click(
                            cx.listener(move |this, _, window, cx| this.show_tab(tab, window, cx)),
                        ),
                )
        });
        h_flex()
            .flex_none()
            .w_full()
            .min_w_0()
            .px(px(5.))
            .pt(px(5.))
            .pb(px(5.))
            .gap(px(4.))
            .border_b_1()
            .border_color(ui::separator_color(cx))
            .children(tabs)
    }

    fn render_problem(&self, cx: &App) -> Option<AnyElement> {
        let omp = &self.thread.read(cx).omp;
        let (text, is_error) = match omp.catalog_error.clone().or_else(|| omp.error.clone()) {
            Some(error) => (error, true),
            None if omp.loading && omp.config.is_none() => {
                (SharedString::new_static("Reading omp's settings…"), false)
            }
            None => return None,
        };
        Some(
            h_flex()
                .flex_none()
                .w_full()
                .min_w_0()
                .h(px(36.))
                .px(px(14.))
                .gap(px(8.))
                .border_b_1()
                .border_color(ui::separator_color(cx))
                .debug_selector(|| "model-hub-error".into())
                .when(is_error, |row| {
                    row.child(
                        Icon::new(IconName::XCircle)
                            .size(IconSize::Medium)
                            .color(Color::Custom(ui::danger_color(cx))),
                    )
                })
                .when(!is_error, |row| {
                    row.child(
                        h_flex()
                            .w(px(16.))
                            .h(px(16.))
                            .flex_none()
                            .justify_center()
                            .child(self.pulses.spinner(IconSize::Small, Color::Muted, cx)),
                    )
                })
                .child(
                    Label::new(text)
                        .size(LabelSize::Small)
                        .color(if is_error {
                            Color::Custom(ui::danger_color(cx))
                        } else {
                            Color::Muted
                        })
                        .truncate(),
                )
                .into_any_element(),
        )
    }

    fn render_agents_apart(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.tab != HubTab::Subagents {
            return None;
        }
        let config = self.thread.read(cx).omp.config.as_ref()?;
        let apart = config
            .agents
            .iter()
            .filter(|agent| {
                !config
                    .disabled_agents
                    .iter()
                    .any(|disabled| disabled.as_str() == agent.name.as_ref())
                    && !config.follows_task_role(agent)
            })
            .map(|agent| agent.name.as_ref())
            .collect::<Vec<_>>();
        let verb = match apart.len() {
            0 => return None,
            1 => "doesn't",
            _ => "don't",
        };
        let text = format!("{} {verb} use this model.", apart.join(", "));
        Some(
            h_flex()
                .flex_none()
                .w_full()
                .min_w_0()
                .h(px(36.))
                .px(px(14.))
                .gap(px(8.))
                .debug_selector(|| "model-hub-agents-apart".into())
                .child(
                    div().min_w_0().child(
                        Label::new(text)
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .truncate(),
                    ),
                )
                .child(
                    div()
                        .flex_none()
                        .debug_selector(|| "model-hub-task-agents".into())
                        .child(
                            Button::new("model-hub-task-agents", "Task agents")
                                .style(ButtonStyle::Ghost)
                                .size(ButtonSize::Medium)
                                .label_size(LabelSize::Small)
                                .color(Color::Accent)
                                .on_click(cx.listener(|_, _, _, cx| {
                                    cx.emit(ModelHubEvent::ShowTaskAgents)
                                })),
                        ),
                )
                .into_any_element(),
        )
    }

    fn details(&self) -> String {
        let Some((choice, index)) = self
            .choice_at(self.selected)
            .zip(self.choice_index(self.selected))
        else {
            return String::new();
        };
        let mut details = vec![choice.value.to_string()];
        if let Some(model) = self.catalog.as_ref().and_then(|catalog| catalog.get(index)) {
            if let Some(context) = model.context_window {
                details.push(format!("{} context", format_tokens(context)));
            }
            if let Some(output) = model.max_tokens {
                details.push(format!("{} output", format_tokens(output)));
            }
            if let Some((input, output)) = model.input_price.zip(model.output_price) {
                details.push(format!(
                    "{} in, {} out per 1M tokens",
                    dollars(input),
                    dollars(output)
                ));
            }
            if model.reasoning == Some(true) {
                details.push("reasoning".to_string());
            }
            if model.vision == Some(true) {
                details.push("vision".to_string());
            }
        }
        details.join(" · ")
    }
}

impl Render for ModelHub {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let height = (window.viewport_size().height * MAX_HEIGHT_FRACTION).min(HUB_HEIGHT);
        let border = ui::separator_color(cx);
        let providers = uniform_list(
            "model-hub-providers",
            self.providers.len() + 1,
            cx.processor(|this, range: Range<usize>, _, cx| {
                range
                    .map(|position| this.render_provider(position, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.provider_scroll)
        .size_full();
        let models = uniform_list(
            "model-hub-models",
            self.row_count(),
            cx.processor(|this, range: Range<usize>, _, cx| {
                range
                    .map(|row| this.render_model(row, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.model_scroll)
        .size_full();
        let empty = (self.row_count() == 0 && !self.is_searching).then(|| {
            div().flex_none().h(px(28.)).px(px(8.)).child(
                Label::new("No models")
                    .size(LabelSize::Small)
                    .color(Color::Placeholder),
            )
        });
        v_flex()
            .debug_selector(|| "model-hub".into())
            .w_full()
            .key_context("AgentModelHub")
            .h(height)
            .overflow_hidden()
            .popup_surface(cx)
            .occlude()
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(|_, _: &Cancel, _, cx| cx.emit(ModelHubEvent::Closed)))
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| this.step_row(-1, cx)))
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.step_row(1, cx)))
            .on_action(cx.listener(|this, _: &SelectFirst, _, cx| this.select_row(0, cx)))
            .on_action(cx.listener(|this, _: &SelectLast, _, cx| {
                this.select_row(this.row_count().saturating_sub(1), cx)
            }))
            .on_action(cx.listener(|this, _: &ModelHubPageUp, _, cx| {
                this.select_row(this.selected.saturating_sub(PAGE_ROWS), cx)
            }))
            .on_action(cx.listener(|this, _: &ModelHubPageDown, _, cx| {
                let last = this.row_count().saturating_sub(1);
                this.select_row((this.selected + PAGE_ROWS).min(last), cx)
            }))
            .on_action(
                cx.listener(|this, _: &ModelHubPreviousProvider, window, cx| {
                    this.step_provider(-1, window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &ModelHubNextProvider, window, cx| {
                this.step_provider(1, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ModelHubNextTab, window, cx| {
                this.show_tab(this.tab.other(), window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &ModelHubEffort, window, cx| {
                    this.effort_menu.show(window, cx)
                }),
            )
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                // The effort menu can reach past the card.
                if !this.effort_menu.is_deployed() {
                    cx.emit(ModelHubEvent::Closed)
                }
            }))
            .child(self.render_tabs(cx))
            .children(self.render_problem(cx))
            .children(self.render_effort(cx))
            .children(self.render_agents_apart(cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(
                        v_flex()
                            .flex_none()
                            .w(PROVIDERS_WIDTH)
                            .h_full()
                            .pl(px(5.))
                            .pr(px(6.))
                            .pt(px(6.))
                            .pb(px(5.))
                            .border_r_1()
                            .border_color(border)
                            .child(providers),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .pl(px(5.))
                            .pr(px(5.))
                            .pt(px(6.))
                            .pb(px(5.))
                            .gap(px(6.))
                            .child(self.search.clone())
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .min_h_0()
                                    .overflow_hidden()
                                    .when(!self.has_query && !self.choices.is_empty(), |this| {
                                        this.child(rows::column_headings())
                                    })
                                    .children(empty)
                                    .child(div().flex_1().min_h_0().child(models)),
                            )
                            .child(
                                h_flex()
                                    .flex_none()
                                    .w_full()
                                    .min_w_0()
                                    .h(px(24.))
                                    .px(px(8.))
                                    .child(
                                        Label::new(self.details())
                                            .size(LabelSize::Small)
                                            .color(Color::Placeholder)
                                            .truncate(),
                                    ),
                            ),
                    ),
            )
    }
}

/// A role's value in omp's settings. A level without a model of its own goes
/// with the alias of the main model.
fn role_value(model: Option<&str>, level: Option<&str>) -> Option<String> {
    match (model, level) {
        (Some(model), Some(level)) => Some(format!("{model}:{level}")),
        (Some(model), None) => Some(model.to_string()),
        (None, Some(level)) => Some(format!("@default:{level}")),
        (None, None) => None,
    }
}

/// What the main model's effort menu calls a level.
fn effort_name(level: &str) -> &str {
    match level {
        "off" => "Off",
        "auto" => "Auto",
        level => level,
    }
}

fn dollars(amount: f64) -> String {
    let amount = format!("{amount:.2}");
    format!("${}", amount.trim_end_matches('0').trim_end_matches('.'))
}

impl ComposerArea {
    pub(super) fn run_chooser_command(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let thread = self.thread.read(cx);
        if !thread.runs_chooser_command(text) {
            return false;
        }
        if thread.harness != Harness::Omp {
            return self.show_chooser_menu(text, window, cx);
        }
        match thread.omp_chooser(text) {
            Some(OmpChooser::Models) => self.open_model_hub(window, cx),
            Some(OmpChooser::Agents) => self.open_omp_tab(OmpTab::Agents, cx),
            Some(OmpChooser::Extensions) => self.open_omp_tab(OmpTab::Extensions, cx),
            Some(OmpChooser::Effort) => self.effort_menu.show(window, cx),
            None => return false,
        }
        true
    }

    pub(super) fn open_model_hub(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let thread = self.thread.clone();
        let pulses = self.pulses.clone();
        let hub = cx.new(|cx| ModelHub::new(thread, pulses, window, cx));
        let subscription = cx.subscribe_in(&hub, window, |this, _, event, window, cx| {
            this.close_model_hub(*event, window, cx)
        });
        window.focus(&hub.focus_handle(cx), cx);
        self.completion.suggestions = None;
        self.model_hub = Some((hub, subscription));
        cx.notify();
    }

    fn close_model_hub(
        &mut self,
        event: ModelHubEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((hub, _)) = self.model_hub.take() else {
            return;
        };
        if hub.focus_handle(cx).is_focused(window) {
            window.focus(&self.composer.focus_handle(cx), cx);
        }
        match event {
            ModelHubEvent::Closed => {}
            ModelHubEvent::ShowTaskAgents => self.open_omp_tab(OmpTab::Agents, cx),
        }
        cx.notify();
    }

    pub(super) fn render_model_hub(&self, cx: &App) -> Option<AnyElement> {
        let (hub, _) = self.model_hub.as_ref()?;
        Some(
            deferred(
                div()
                    .absolute()
                    .left_0()
                    .bottom(relative(1.))
                    .w_full()
                    .pb(px(8.))
                    .child(SurfaceMotion::MENU.present(
                        ("model-hub", hub.entity_id()),
                        hub.clone(),
                        cx,
                    )),
            )
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests;
