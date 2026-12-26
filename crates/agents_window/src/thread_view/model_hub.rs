#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1141 lines")
)]
use std::{
    ops::Range,
    sync::{Arc, atomic::AtomicBool},
};

use editor::{Editor, EditorEvent};
use fuzzy::{StringMatch, StringMatchCandidate};
use gpui::{
    AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Focusable, Pixels, ScrollStrategy,
    SharedString, Stateful, Subscription, Task, UniformListScrollHandle, Window, actions, deferred,
    px, uniform_list,
};
use menu::{Cancel, Confirm, SelectFirst, SelectLast, SelectNext, SelectPrevious};
use theme::ActiveTheme as _;
use ui::{
    ContextMenu, HighlightedLabel, IconPosition, PopoverMenu, PopoverMenuHandle, SurfaceMotion,
    Tooltip, prelude::*,
};
use util::ResultExt as _;

use super::{
    composer::ComposerArea,
    format::format_tokens,
    model_picker::{
        ModelEntry, candidate_text, matched_entries_ranked, model_button_label, provider_for_value,
    },
    omp_panel::OmpTab,
    suggestions::stepped_selection,
};
use crate::{
    floating_card,
    harness::Harness,
    text_style::{AgentText, text_field},
    thread::{
        AgentThread, OptionCategory, OptionChoice,
        omp::{
            OmpChooser, catalog::CatalogModel, follows_default, offered_provider_names,
            split_thinking,
        },
    },
};

const MAX_HEIGHT_FRACTION: f32 = 0.6;
const HUB_HEIGHT: Rems = rems(30.);
const PROVIDERS_WIDTH: Rems = rems(12.);
const CONTEXT_WIDTH: Rems = rems(3.5);
const PRICE_WIDTH: Rems = rems(7.);
const ROW_PADDING: Pixels = px(8.);
const PAGE_ROWS: usize = 10;
const MAX_MATCHES: usize = 1000;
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
    search: Entity<Editor>,
    tab: HubTab,
    provider: Option<&'static str>,
    catalog: Option<Arc<[CatalogModel]>>,
    choices: Vec<OptionChoice>,
    candidates: Vec<StringMatchCandidate>,
    providers: Vec<(&'static str, usize)>,
    matches: Vec<ModelEntry>,
    has_inherit_row: bool,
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

impl ModelHub {
    fn new(thread: Entity<AgentThread>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        thread.update(cx, |thread, cx| {
            thread.refresh_omp_config(cx);
            thread.load_omp_catalog(cx);
        });
        let search = cx.new(|cx| {
            let mut editor = Editor::single_line(window, cx);
            editor.set_placeholder_text("Search models…", window, cx);
            editor
        });
        let subscriptions = vec![
            cx.observe_in(&thread, window, |this, _, window, cx| {
                this.refresh(window, cx)
            }),
            cx.subscribe_in(
                &search,
                window,
                |this, _, event: &EditorEvent, window, cx| {
                    if matches!(event, EditorEvent::BufferEdited) {
                        this.filter(window, cx);
                    }
                },
            ),
        ];
        let mut this = Self {
            thread,
            search,
            tab: HubTab::Main,
            provider: None,
            catalog: None,
            choices: Vec::new(),
            candidates: Vec::new(),
            providers: Vec::new(),
            matches: Vec::new(),
            has_inherit_row: false,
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
        let row = h_flex().flex_none().min_w_0().px_3().py_1().gap_2().child(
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
                    .style(ButtonStyle::Subtle)
                    .size(ButtonSize::Compact)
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
            hub_row(("model-hub-tab", tab as usize), tab == self.tab, cx)
                .debug_selector(move || format!("model-hub-tab-{}", tab.id()))
                .child(div().flex_none().child(Label::new(tab.label())))
                .child(
                    Label::new(model)
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .truncate(),
                )
                .on_click(cx.listener(move |this, _, window, cx| this.show_tab(tab, window, cx)))
        });
        h_flex()
            .flex_none()
            .p_1()
            .gap_1()
            .border_b_1()
            .border_color(cx.theme().colors().border_variant)
            .children(tabs)
    }

    fn render_problem(&self, cx: &App) -> Option<AnyElement> {
        let omp = &self.thread.read(cx).omp;
        let (text, color) = match omp.catalog_error.clone().or_else(|| omp.error.clone()) {
            Some(error) => (error, Color::Error),
            None if omp.loading && omp.config.is_none() => {
                ("Reading omp's settings…".into(), Color::Muted)
            }
            None => return None,
        };
        Some(
            div()
                .flex_none()
                .px_3()
                .py_1()
                .debug_selector(|| "model-hub-error".into())
                .child(
                    Label::new(text)
                        .size(LabelSize::Small)
                        .color(color)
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
                .min_w_0()
                .px_3()
                .py_1()
                .gap_2()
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
                                .style(ButtonStyle::Transparent)
                                .size(ButtonSize::Compact)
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

    fn render_provider(&self, position: usize, cx: &mut Context<Self>) -> AnyElement {
        let (label, count) = self
            .provider_at(position)
            .unwrap_or(("All", self.choices.len()));
        hub_row(
            ("model-hub-provider", position),
            position == self.provider_position(),
            cx,
        )
        .debug_selector(move || format!("model-hub-provider-{label}"))
        .child(div().flex_1().min_w_0().child(Label::new(label).truncate()))
        .child(
            Label::new(count.to_string())
                .size(LabelSize::Small)
                .color(Color::Muted),
        )
        .on_click(cx.listener(move |this, _, window, cx| this.show_provider(position, window, cx)))
        .into_any_element()
    }

    fn render_model(&self, row: usize, cx: &mut Context<Self>) -> AnyElement {
        let assigned = self.assigned_model(self.tab, cx);
        let element = hub_row(("model-hub-model", row), row == self.selected, cx).on_click(
            cx.listener(move |this, _, window, cx| {
                window.focus(&this.search.focus_handle(cx), cx);
                this.select_row(row, cx);
                this.take_row(row, cx);
            }),
        );
        let Some((choice, index)) = self.choice_at(row).zip(self.choice_index(row)) else {
            let is_current = assigned.is_none() && self.thread.read(cx).omp.config.is_some();
            return element
                .debug_selector(|| "model-hub-inherit".into())
                .child(check_slot(is_current, "model-hub-current-inherit".into()))
                .child(Label::new(SAME_AS_MAIN))
                .into_any_element();
        };
        let positions = match self
            .matches
            .get(row.saturating_sub(usize::from(self.has_inherit_row)))
        {
            Some(ModelEntry::Choice { positions, .. }) => positions.clone(),
            Some(ModelEntry::Header(_)) | None => Vec::new(),
        };
        let value = choice.value.clone();
        let is_current = assigned.as_ref() == Some(&value);
        let id: SharedString = match value.split_once('/') {
            Some((_, id)) if self.provider.is_some() => id.to_string().into(),
            Some(_) | None => value.clone(),
        };
        let model = self.catalog.as_ref().and_then(|catalog| catalog.get(index));
        let context = model
            .and_then(|model| model.context_window)
            .map(format_tokens);
        let price = model.and_then(|model| {
            Some(format!(
                "{} / {}",
                dollars(model.input_price?),
                dollars(model.output_price?)
            ))
        });
        let selector = format!("model-hub-model-{value}");
        element
            .debug_selector(move || selector)
            .child(check_slot(is_current, format!("model-hub-current-{value}")))
            .child(HighlightedLabel::new(choice.name.clone(), positions))
            .child(
                div().flex_1().min_w_0().child(
                    Label::new(id)
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .truncate(),
                ),
            )
            .child(fact_column(CONTEXT_WIDTH, context))
            .child(fact_column(PRICE_WIDTH, price))
            .into_any_element()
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
        let height = (window.viewport_size().height * MAX_HEIGHT_FRACTION)
            .min(HUB_HEIGHT.to_pixels(window.rem_size()));
        let border = cx.theme().colors().border_variant;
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
            div().flex_none().px_3().py_1().child(
                Label::new("No models")
                    .size(LabelSize::Small)
                    .color(Color::Muted),
            )
        });
        floating_card(cx)
            .debug_selector(|| "model-hub".into())
            .key_context("AgentModelHub")
            .h(height)
            .overflow_hidden()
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
                        div()
                            .flex_none()
                            .w(PROVIDERS_WIDTH)
                            .p_1()
                            .border_r_1()
                            .border_color(border)
                            .child(providers),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .child(
                                div()
                                    .flex_none()
                                    .px_3()
                                    .py_1p5()
                                    .border_b_1()
                                    .border_color(border)
                                    .child(text_field(&self.search, AgentText::Body, cx)),
                            )
                            .children(empty)
                            .child(div().flex_1().min_h_0().p_1().child(models))
                            .child(
                                div()
                                    .flex_none()
                                    .px_3()
                                    .py_1()
                                    .border_t_1()
                                    .border_color(border)
                                    .child(
                                        Label::new(self.details())
                                            .size(LabelSize::Small)
                                            .color(Color::Muted)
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

fn hub_row(id: (&'static str, usize), is_selected: bool, cx: &App) -> Stateful<Div> {
    let colors = cx.theme().colors();
    let selected = colors.element_selected;
    let hovered = colors.element_hover;
    h_flex()
        .id(id)
        .w_full()
        .min_w_0()
        .h(AgentText::Body.row_height(cx) + ROW_PADDING)
        .px_2()
        .gap_2()
        .rounded_md()
        .cursor_pointer()
        .map(|row| {
            if is_selected {
                row.bg(selected)
            } else {
                row.hover(move |style| style.bg(hovered))
            }
        })
}

fn check_slot(is_current: bool, selector: String) -> Div {
    div().flex_none().w(rems(1.)).when(is_current, |slot| {
        slot.child(
            div().debug_selector(move || selector).child(
                Icon::new(IconName::Check)
                    .size(IconSize::Small)
                    .color(Color::Accent),
            ),
        )
    })
}

fn fact_column(width: Rems, fact: Option<String>) -> Div {
    div()
        .flex_none()
        .w(width)
        .children(fact.map(|fact| Label::new(fact).size(LabelSize::Small).color(Color::Muted)))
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
            self.model_menu.show(window, cx);
            return true;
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
        let hub = cx.new(|cx| ModelHub::new(thread, window, cx));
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
                    .pb_2()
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
