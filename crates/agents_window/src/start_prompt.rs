//! `@` and `/` in the task box of the start page: the list of a session's composer, for the
//! folder and the agent the start page has chosen.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use editor::{Editor, EditorEvent};
use gpui::{
    AnyElement, App, Bounds, Context, Empty, Entity, Global, InteractiveElement, Pixels,
    Subscription, Window, deferred, relative,
};
use ui::{SurfaceKind, prelude::*};

use crate::{
    AgentsWindow, CheckoutMode, StartSession,
    harness::Harness,
    thread::{AgentThread, SlashCommand},
    thread_view::{Completes, Completion, EarlyKey},
    typing::code_blocks,
};

const LIST_GAP: Rems = rems(0.5);

/// The commands each agent announced last in each folder. No agent runs on the start page to ask.
#[derive(Default)]
struct KnownCommands(HashMap<(Harness, PathBuf), Vec<SlashCommand>>);

impl Global for KnownCommands {}

/// Keeps what `thread` announced, for `project`: the folder the start page had chosen, which is
/// not the thread's own when it works in a worktree.
pub(crate) fn remember_commands(thread: &Entity<AgentThread>, project: &Path, cx: &mut App) {
    let thread = thread.read(cx);
    if thread.announced_commands().next().is_none() {
        return;
    }
    let key = (thread.harness, project.to_path_buf());
    let is_known = cx
        .try_global::<KnownCommands>()
        .and_then(|known| known.0.get(&key))
        .is_some_and(|known| known.iter().eq(thread.announced_commands()));
    if !is_known {
        let commands: Vec<_> = thread.announced_commands().cloned().collect();
        cx.default_global::<KnownCommands>().0.insert(key, commands);
    }
}

struct SuggestionPlacement {
    below: bool,
    max_height: Option<Pixels>,
}

pub(crate) struct StartPrompt {
    editor: Entity<Editor>,
    pub(crate) completion: Completion,
    harness: Harness,
    project: Option<PathBuf>,
    /// Where the session will work, whose files `@` lists.
    root: Option<PathBuf>,
    card_bounds: Option<Bounds<Pixels>>,
    _subscriptions: Vec<Subscription>,
}

impl StartPrompt {
    pub(crate) fn new(
        editor: Entity<Editor>,
        agents_window: &Entity<AgentsWindow>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscriptions = vec![
            cx.subscribe_in(
                &editor,
                window,
                |this, editor, event: &EditorEvent, window, cx| {
                    if matches!(event, EditorEvent::BufferEdited) {
                        editor.update(cx, |editor, cx| editor.strip_typed_fence_indent(window, cx));
                    }
                    if matches!(
                        event,
                        EditorEvent::BufferEdited | EditorEvent::SelectionsChanged { .. }
                    ) {
                        this.update_suggestions(cx);
                    }
                },
            ),
            cx.observe(agents_window, Self::follow_choices),
        ];
        Self {
            editor,
            completion: Completion::new(),
            harness: Harness::ClaudeCode,
            project: None,
            root: None,
            card_bounds: None,
            _subscriptions: subscriptions,
        }
    }

    fn follow_choices(&mut self, agents_window: Entity<AgentsWindow>, cx: &mut Context<Self>) {
        let agents_window = agents_window.read(cx);
        let harness = agents_window.selected_harness;
        let project = agents_window.selected_folder.clone();
        let root = match agents_window.checkout_mode {
            CheckoutMode::ExistingWorktree => agents_window.selected_worktree.clone(),
            CheckoutMode::Local | CheckoutMode::NewWorktree => None,
        }
        .or_else(|| project.clone());
        if self.harness == harness && self.project == project && self.root == root {
            return;
        }
        if self.root != root {
            self.completion = Completion::new();
        }
        self.harness = harness;
        self.project = project;
        self.root = root;
        self.update_suggestions(cx);
    }

    fn suggestion_placement(&self, window: &Window) -> SuggestionPlacement {
        let Some(card) = self.card_bounds else {
            return SuggestionPlacement {
                below: false,
                max_height: None,
            };
        };
        let gap = LIST_GAP.to_pixels(window.rem_size());
        let margin = SurfaceKind::Popup.standard().viewport_margin;
        let viewport = window.viewport_size();
        let desired = self.suggestion_list_height();
        let above = (card.top() - gap - margin).max(px(0.));
        let below = (viewport.height - margin - card.bottom() - gap).max(px(0.));
        if desired <= above {
            SuggestionPlacement {
                below: false,
                max_height: None,
            }
        } else if desired <= below {
            SuggestionPlacement {
                below: true,
                max_height: None,
            }
        } else if below >= above {
            SuggestionPlacement {
                below: true,
                max_height: Some(below),
            }
        } else {
            SuggestionPlacement {
                below: false,
                max_height: Some(above),
            }
        }
    }

    /// Whether Enter is for the list, so that it must not start the session.
    fn takes_enter(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // Held down, Enter would choose a suggestion and then send it.
        if window.last_input_was_key_repeat() {
            return true;
        }
        if self.wait_for_files(EarlyKey::Enter, window, cx) {
            return true;
        }
        let takes = self.has_open_suggestions(cx) && self.enter_takes_suggestion();
        if takes {
            self.choose_selected_suggestion(window, cx);
        }
        takes
    }
}

impl Completes for StartPrompt {
    fn completion(&self) -> &Completion {
        &self.completion
    }

    fn completion_mut(&mut self) -> &mut Completion {
        &mut self.completion
    }

    fn completion_editor(&self) -> &Entity<Editor> {
        &self.editor
    }

    fn completion_harness(&self, _: &App) -> Harness {
        self.harness
    }

    fn completion_commands<'a>(&'a self, cx: &'a App) -> &'a [SlashCommand] {
        self.project
            .as_ref()
            .and_then(|project| {
                cx.try_global::<KnownCommands>()?
                    .0
                    .get(&(self.harness, project.clone()))
            })
            .map_or(&[], Vec::as_slice)
    }

    fn completion_root(&self, _: &App) -> Option<PathBuf> {
        self.root.clone()
    }

    fn suggestion_list_max_height(&self, window: &Window, _: &App) -> Option<Pixels> {
        self.suggestion_placement(window).max_height
    }

    fn take_early_key(&mut self, key: EarlyKey, window: &mut Window, cx: &mut Context<Self>) {
        match key {
            EarlyKey::Enter => {
                if !self.takes_enter(window, cx) {
                    window.dispatch_action(Box::new(StartSession), cx);
                }
            }
            EarlyKey::Tab => self.accept_open_suggestion(window, cx),
        }
    }
}

impl Render for StartPrompt {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_searching = self
            .completion
            .suggestions
            .as_ref()
            .is_some_and(|suggestions| suggestions.searching);
        self.completion
            .suggestions_loading
            .set_loading(is_searching, cx);
        let placement = self.suggestion_placement(window);
        match self.render_suggestions(window, cx) {
            // Above the card, which stays where it is.
            Some(list) if !placement.below => div()
                .absolute()
                .left_0()
                .bottom(relative(1.))
                .w_full()
                .pb(LIST_GAP)
                .occlude()
                .child(list)
                .into_any_element(),
            Some(list) => div()
                .absolute()
                .left_0()
                .top(relative(1.))
                .w_full()
                .pt(LIST_GAP)
                .occlude()
                .child(list)
                .into_any_element(),
            None => Empty.into_any_element(),
        }
    }
}

/// The keys that work on an open list, before the editor and the window take them.
pub(crate) fn capture_keys<E: InteractiveElement>(prompt: &Entity<StartPrompt>, element: E) -> E {
    let [up, down, tab, escape, enter, tab_key] = std::array::from_fn(|_| prompt.clone());
    element
        .capture_action(move |_: &zed_actions::editor::MoveUp, _, cx| {
            up.update(cx, |prompt, cx| {
                if prompt.move_suggestion(-1, cx) {
                    cx.stop_propagation();
                }
            })
        })
        .capture_action(move |_: &zed_actions::editor::MoveDown, _, cx| {
            down.update(cx, |prompt, cx| {
                if prompt.move_suggestion(1, cx) {
                    cx.stop_propagation();
                }
            })
        })
        .capture_action(move |_: &menu::SelectNext, window, cx| {
            tab.update(cx, |prompt, cx| {
                if prompt.wait_for_files(EarlyKey::Tab, window, cx) {
                    cx.stop_propagation();
                } else if prompt.has_open_suggestions(cx) {
                    prompt.accept_open_suggestion(window, cx);
                    cx.stop_propagation();
                } else {
                    if code_blocks::cursor_in_code(prompt.completion_editor(), cx) {
                        window.dispatch_action(Box::new(editor::actions::Tab), cx);
                    }
                    cx.stop_propagation();
                }
            })
        })
        .capture_action(move |_: &editor::actions::Tab, window, cx| {
            tab_key.update(cx, |prompt, cx| {
                if prompt.wait_for_files(EarlyKey::Tab, window, cx) {
                    cx.stop_propagation();
                } else if prompt.has_open_suggestions(cx) {
                    prompt.accept_open_suggestion(window, cx);
                    cx.stop_propagation();
                } else if !code_blocks::cursor_in_code(prompt.completion_editor(), cx) {
                    cx.stop_propagation();
                }
            })
        })
        .capture_action(move |_: &editor::actions::Cancel, _, cx| {
            escape.update(cx, |prompt, cx| {
                if prompt.close_suggestions(cx) {
                    cx.stop_propagation();
                }
            })
        })
        .capture_action(move |_: &StartSession, window, cx| {
            enter.update(cx, |prompt, cx| {
                if prompt.takes_enter(window, cx) {
                    cx.stop_propagation();
                }
            })
        })
}

/// `card` with the list over it.
pub(crate) fn with_list(prompt: &Entity<StartPrompt>, card: impl IntoElement) -> AnyElement {
    let bounds_prompt = prompt.downgrade();
    div()
        .relative()
        .on_children_prepainted(move |bounds, window, cx| {
            let Some(card_bounds) = bounds.first().copied() else {
                return;
            };
            if let Ok(true) = bounds_prompt.update(cx, |prompt, _| {
                let changed = prompt.card_bounds != Some(card_bounds);
                prompt.card_bounds = Some(card_bounds);
                changed
            }) {
                window.defer(cx, |window, _| window.refresh());
            }
        })
        .child(card)
        .child(deferred(prompt.clone()))
        .into_any_element()
}

#[cfg(test)]
mod tests;
