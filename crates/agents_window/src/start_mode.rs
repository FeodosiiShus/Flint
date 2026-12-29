//! The access mode on the start page: the choice under a conversation's message field, offered
//! before the agent runs from what it offered last.

use std::collections::HashMap;

use db::kvp::KeyValueStore;
use gpui::{Anchor, Context, SharedString};
use ui::{PopoverMenu, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::{
    AgentsWindow, forget,
    harness::Harness,
    remember,
    thread::{self, OptionCategory, OptionChoice, OptionSource, ThreadOption},
    thread_view::composer::{
        choices_menu, option_trigger_colored, option_triggers::option_trigger_label,
    },
};

const OFFERED_MODES_KEY_PREFIX: &str = "agents_window_modes_";
pub(crate) const LAST_MODE_KEY_PREFIX: &str = "agents_window_last_mode_";

pub(crate) struct StartModes {
    offered: HashMap<Harness, ThreadOption>,
    chosen: HashMap<Harness, SharedString>,
}

impl StartModes {
    pub(crate) fn load(store: &KeyValueStore) -> Self {
        let read = |prefix: &str, harness: Harness| {
            store
                .read_kvp(&format!("{prefix}{}", harness.program()))
                .log_err()
                .flatten()
        };
        Self {
            offered: Harness::ALL
                .into_iter()
                .filter_map(|harness| {
                    let stored = read(OFFERED_MODES_KEY_PREFIX, harness)?;
                    Some((harness, serde_json::from_str(&stored).log_err()?))
                })
                .collect(),
            chosen: Harness::ALL
                .into_iter()
                .filter_map(|harness| {
                    let stored = read(LAST_MODE_KEY_PREFIX, harness)?;
                    Some((harness, stored.into()))
                })
                .collect(),
        }
    }

    /// The modes to offer for `harness`: only its default one until it has said what it has.
    fn offered(&self, harness: Harness) -> ThreadOption {
        self.offered
            .get(&harness)
            .cloned()
            .unwrap_or_else(|| default_only(harness))
    }

    /// The mode the user picked for `harness`, if it is still offered.
    pub(crate) fn chosen(&self, harness: Harness) -> Option<SharedString> {
        let chosen = self.chosen.get(&harness)?;
        self.offered(harness)
            .choices
            .iter()
            .any(|choice| choice.value == *chosen)
            .then(|| chosen.clone())
    }

    fn shown(&self, harness: Harness) -> ThreadOption {
        let mut option = self.offered(harness);
        let default = thread::preferred_mode_choice(
            &option,
            thread::default_modes(harness),
            &[option.current.as_ref()],
        );
        if let Some(mode) = self.chosen(harness).or(default) {
            option.current = mode;
        }
        option
    }

    /// Keeps what `harness` offers now, without the modes it left out.
    pub(crate) fn learn(&mut self, harness: Harness, option: &ThreadOption, cx: &gpui::App) {
        if option.choices.is_empty()
            || self
                .offered
                .get(&harness)
                .is_some_and(|known| known.choices == option.choices)
        {
            return;
        }
        if let Some(stored) = serde_json::to_string(option).log_err() {
            remember(
                format!("{OFFERED_MODES_KEY_PREFIX}{}", harness.program()),
                stored,
                cx,
            );
        }
        self.offered.insert(harness, option.clone());
    }

    fn choose(&mut self, harness: Harness, mode: SharedString, cx: &gpui::App) {
        let key = format!("{LAST_MODE_KEY_PREFIX}{}", harness.program());
        // The default is not kept, so that it stays the agent's own.
        let is_default = thread::preferred_mode_choice(
            &self.offered(harness),
            thread::default_modes(harness),
            &[self.offered(harness).current.as_ref()],
        )
        .is_some_and(|default| default == mode);
        if is_default {
            self.chosen.remove(&harness);
            forget(key, cx);
        } else {
            remember(key, mode.to_string(), cx);
            self.chosen.insert(harness, mode);
        }
    }
}

fn default_only(harness: Harness) -> ThreadOption {
    let (value, name) = match harness {
        Harness::ClaudeCode => ("bypassPermissions", "Bypass permissions"),
        Harness::Codex => ("agent-full-access", "Full access"),
        Harness::KiroCli | Harness::Omp => ("yolo", "YOLO"),
    };
    ThreadOption {
        id: "mode".into(),
        name: "Mode".into(),
        category: OptionCategory::Mode,
        current: value.into(),
        choices: vec![OptionChoice {
            value: value.into(),
            name: name.into(),
            description: None,
            group: None,
        }],
        source: OptionSource::ConfigOption,
    }
}

impl AgentsWindow {
    pub(crate) fn render_start_mode_picker(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let harness = self.selected_harness;
        let option = self.start_modes.shown(harness);
        let label = option_trigger_label(&option);
        let tooltip = option.name;
        let weak_this = cx.weak_entity();
        div()
            .min_w_0()
            .debug_selector(|| "start-page-mode-picker".into())
            .child(
                PopoverMenu::new("start-page-mode-menu")
                    .anchor(Anchor::TopLeft)
                    .menu(move |window, cx| {
                        let option = weak_this
                            .read_with(cx, |this, _| this.start_modes.shown(harness))
                            .ok()?;
                        let weak_this = weak_this.clone();
                        Some(choices_menu(
                            option,
                            move |mode, cx| {
                                weak_this
                                    .update(cx, |this, cx| {
                                        this.start_modes.choose(harness, mode, cx);
                                        cx.notify();
                                    })
                                    .ok();
                            },
                            window,
                            cx,
                        ))
                    })
                    .trigger_with_tooltip(
                        option_trigger_colored(
                            "start-page-mode-picker-trigger",
                            label,
                            crate::design::option_color(Color::Default, cx),
                        )
                        .tab_index(3isize),
                        Tooltip::text(tooltip),
                    ),
            )
    }
}

#[cfg(test)]
mod tests;
