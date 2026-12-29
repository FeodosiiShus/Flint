//! The words of a message that are painted in colors.

use std::{collections::hash_map::Entry, time::Instant};

use gpui::{Rgba, hsla, rgb};

use super::*;
use crate::AgentsWindow;

const KEYWORD_PERIOD: Duration = Duration::from_secs(4);
const KEYWORD_FRAME: Duration = Duration::from_millis(33);
const KEYWORD_IDLE: Duration = Duration::from_millis(120);
const KEYWORD_SENT_DURATION: Duration = Duration::from_secs(2);

struct EditorKeywords {
    epoch: Instant,
    previous_stops: Vec<usize>,
    harness: Harness,
    generation: u64,
    running: bool,
    rendered: bool,
}

thread_local! {
    static EDITOR_KEYWORDS: RefCell<HashMap<EntityId, EditorKeywords>> =
        RefCell::new(HashMap::new());
    static NEXT_EDITOR_GENERATION: Cell<u64> = const { Cell::new(0) };
}

fn next_editor_generation() -> u64 {
    NEXT_EDITOR_GENERATION.with(|generation| {
        let next = generation.get().wrapping_add(1);
        generation.set(next);
        next
    })
}

#[derive(Clone, Default)]
pub(crate) struct KeywordShimmer {
    phase: Rc<Cell<f32>>,
    generation: Rc<Cell<u64>>,
    running: Rc<Cell<bool>>,
    rendered: Rc<Cell<bool>>,
    pending: Rc<Cell<bool>>,
    expired: Rc<Cell<bool>>,
}

impl KeywordShimmer {
    pub(crate) fn phase(&self) -> f32 {
        self.phase.get()
    }

    #[cfg(test)]
    pub(crate) fn is_running(&self) -> bool {
        self.running.get()
    }

    pub(crate) fn request(&self) {
        self.generation.set(self.generation.get().wrapping_add(1));
        self.phase.set(0.);
        self.running.set(false);
        self.rendered.set(false);
        self.pending.set(true);
        self.expired.set(false);
    }

    pub(crate) fn frame_begun(&self) {
        self.rendered.set(false);
    }

    pub(crate) fn show<V: 'static>(&self, id: EntityId, weak: WeakEntity<V>, cx: &mut Context<V>) {
        self.rendered.set(true);
        if self.running.replace(true) {
            return;
        }
        if !self.pending.get() || self.expired.get() {
            self.running.set(false);
            return;
        }
        let generation = self.generation.get();
        let shimmer = self.clone();
        cx.spawn(async move |_, cx| {
            let started = cx.background_executor().now();
            let mut wait = KEYWORD_FRAME;
            loop {
                cx.background_executor().timer(wait).await;
                if shimmer.generation.get() != generation {
                    break;
                }
                let elapsed = cx
                    .background_executor()
                    .now()
                    .saturating_duration_since(started);
                if elapsed >= KEYWORD_SENT_DURATION {
                    shimmer.running.set(false);
                    shimmer.pending.set(false);
                    shimmer.expired.set(true);
                    break;
                }
                let active = cx.update(|app| keywords_move(app, id));
                if !active {
                    wait = KEYWORD_IDLE;
                    continue;
                }
                if !shimmer.rendered.replace(false) {
                    shimmer.running.set(false);
                    break;
                }
                shimmer
                    .phase
                    .set((elapsed.as_secs_f32() / KEYWORD_PERIOD.as_secs_f32()).fract());
                if weak.update(cx, |_, cx| cx.notify()).is_err() {
                    shimmer.running.set(false);
                    break;
                }
                wait = KEYWORD_FRAME;
            }
        })
        .detach();
    }
}

fn keyword_phase(now: Instant, epoch: Instant) -> f32 {
    let elapsed = now.saturating_duration_since(epoch);
    (elapsed.as_secs_f32() / KEYWORD_PERIOD.as_secs_f32()).fract()
}

fn keywords_move(app: &mut App, id: EntityId) -> bool {
    !app.reduce_motion()
        && app
            .with_window(id, |window, _| {
                window.is_window_active() && window.is_visible()
            })
            .unwrap_or(false)
}

/// Whether a message shows a keyword, when folded to its first `rows`. A row
/// of the conversation holds at least 40 bytes, so later ones may be cut off.
pub(crate) fn has_keyword_in_view(harness: Harness, text: &str, rows: Option<usize>) -> bool {
    let end = rows.map_or(text.len(), |rows| {
        let lines = text.split_inclusive('\n').take(rows);
        lines.map(str::len).sum::<usize>().min(rows * 40)
    });
    keywords::keyword_letters(harness, text)
        .iter()
        .any(|letter| letter.range.start < end)
}

pub(crate) fn animated_keyword_letters(
    harness: Harness,
    letters: Vec<keywords::KeywordLetter>,
    phase: f32,
) -> Vec<keywords::KeywordLetter> {
    let phase = phase.rem_euclid(1.);
    letters
        .into_iter()
        .map(|letter| {
            let color = match harness {
                Harness::Omp => omp_keyword_color(&letter, phase),
                Harness::ClaudeCode => claude_keyword_color(&letter, phase),
                Harness::Codex | Harness::KiroCli => letter.color,
            };
            keywords::KeywordLetter { color, ..letter }
        })
        .collect()
}

fn omp_keyword_color(letter: &keywords::KeywordLetter, phase: f32) -> Hsla {
    let keyword_index = letter.stop / keywords::OMP_STOPS;
    let keyword = &keywords::OMP_KEYWORDS[keyword_index % keywords::OMP_KEYWORDS.len()];
    let base = (letter.stop % keywords::OMP_STOPS) as f32 / keywords::OMP_STOPS as f32;
    let position = (base + phase).rem_euclid(1.);
    let hue = (keyword.hue.0 + position * (keyword.hue.1 - keyword.hue.0)) % 360.;
    let lightness = keyword.lightness.0 + position * (keyword.lightness.1 - keyword.lightness.0);
    hsla(hue / 360., keywords::OMP_SATURATION, lightness / 100., 1.)
}

fn claude_keyword_color(letter: &keywords::KeywordLetter, phase: f32) -> Hsla {
    let count = keywords::CLAUDE_RAINBOW.len();
    let position = (letter.stop as f32 + phase * count as f32).rem_euclid(count as f32);
    let lower = position.floor() as usize % count;
    let upper = (lower + 1) % count;
    let blend = position.fract();
    let from = rgb(keywords::CLAUDE_RAINBOW[lower]);
    let to = rgb(keywords::CLAUDE_RAINBOW[upper]);
    let blended = Rgba {
        r: from.r + (to.r - from.r) * blend,
        g: from.g + (to.g - from.g) * blend,
        b: from.b + (to.b - from.b) * blend,
        a: 1.,
    };
    Hsla::from(blended)
}

pub(crate) fn animated_keyword_highlights(
    harness: Harness,
    letters: Vec<keywords::KeywordLetter>,
    phase: f32,
) -> Vec<(Range<usize>, HighlightStyle)> {
    animated_keyword_letters(harness, letters, phase)
        .into_iter()
        .map(|letter| {
            (
                letter.range,
                HighlightStyle {
                    color: Some(letter.color),
                    ..HighlightStyle::default()
                },
            )
        })
        .collect()
}

/// Paints the words `harness` acts on in `editor`, the way its terminal does, and returns the
/// colour layers now in use so the next call can clear the ones a change left unused.
pub(crate) fn paint_keywords(
    editor: &Entity<Editor>,
    harness: Harness,
    previous_stops: Vec<usize>,
    cx: &mut App,
) -> Vec<usize> {
    let id = editor.entity_id();
    let now = cx.background_executor().now();
    let epoch = EDITOR_KEYWORDS
        .with(|states| {
            states
                .borrow()
                .get(&id)
                .filter(|state| state.running)
                .map(|state| state.epoch)
        })
        .unwrap_or(now);
    let phase = if cx.reduce_motion() {
        0.
    } else {
        keyword_phase(now, epoch)
    };
    let painted = editor.update(cx, |editor, cx| {
        paint_editor_keywords(editor, harness, phase, previous_stops, cx)
    });
    let mut start = None;
    EDITOR_KEYWORDS.with(|states| {
        let mut states = states.borrow_mut();
        match states.entry(id) {
            Entry::Vacant(entry) => {
                if !painted.is_empty() {
                    let generation = next_editor_generation();
                    entry.insert(EditorKeywords {
                        epoch: now,
                        previous_stops: painted.clone(),
                        harness,
                        generation,
                        running: true,
                        rendered: true,
                    });
                    start = Some(generation);
                }
            }
            Entry::Occupied(mut entry) => {
                if painted.is_empty() {
                    entry.remove();
                } else {
                    let restart = !entry.get().running;
                    let generation = if restart {
                        let generation = next_editor_generation();
                        Some(generation)
                    } else {
                        None
                    };
                    let state = entry.get_mut();
                    state.harness = harness;
                    state.previous_stops = painted.clone();
                    state.rendered = true;
                    if let Some(generation) = generation {
                        state.epoch = now;
                        state.generation = generation;
                        state.running = true;
                        start = Some(generation);
                    }
                }
            }
        }
    });
    if let Some(generation) = start {
        spawn_editor_keywords(editor.downgrade(), id, generation, cx);
    }
    painted
}

pub(crate) fn editor_rendered(editor: &Entity<Editor>, harness: Harness, cx: &mut App) {
    let id = editor.entity_id();
    let now = cx.background_executor().now();
    let mut start = None;
    EDITOR_KEYWORDS.with(|states| {
        let mut states = states.borrow_mut();
        let Some(state) = states.get_mut(&id) else {
            return;
        };
        state.rendered = true;
        state.harness = harness;
        if state.running {
            return;
        }
        let generation = next_editor_generation();
        state.epoch = now;
        state.generation = generation;
        state.running = true;
        start = Some(generation);
    });
    if let Some(generation) = start {
        spawn_editor_keywords(editor.downgrade(), id, generation, cx);
    }
}

pub(crate) fn paint_prompt_keywords(view: &mut AgentsWindow, cx: &mut Context<AgentsWindow>) {
    let previous_stops = std::mem::take(&mut view.prompt_keyword_stops);
    view.prompt_keyword_stops = paint_keywords(
        &view.prompt_editor,
        view.selected_harness,
        previous_stops,
        cx,
    );
}

fn spawn_editor_keywords(weak: WeakEntity<Editor>, id: EntityId, generation: u64, cx: &mut App) {
    cx.spawn(async move |cx| {
        let mut wait = KEYWORD_FRAME;
        loop {
            cx.background_executor().timer(wait).await;
            let active = cx.update(|app| keywords_move(app, id));
            if !active {
                if weak.upgrade().is_none() {
                    remove_editor_keywords(id, generation);
                    break;
                }
                let running = EDITOR_KEYWORDS.with(|states| {
                    states
                        .borrow()
                        .get(&id)
                        .is_some_and(|state| state.generation == generation && state.running)
                });
                if !running {
                    break;
                }
                wait = KEYWORD_IDLE;
                continue;
            }
            let now = cx.background_executor().now();
            let next = EDITOR_KEYWORDS.with(|states| {
                let mut states = states.borrow_mut();
                let state = states.get_mut(&id)?;
                if state.generation != generation || !state.running {
                    return None;
                }
                if !state.rendered {
                    state.running = false;
                    return None;
                }
                state.rendered = false;
                let previous = std::mem::take(&mut state.previous_stops);
                Some((state.harness, keyword_phase(now, state.epoch), previous))
            });
            let Some((harness, phase, previous)) = next else {
                break;
            };
            let painted = weak.update(cx, |editor, cx| {
                paint_editor_keywords(editor, harness, phase, previous, cx)
            });
            match painted {
                Ok(painted) if !painted.is_empty() => {
                    EDITOR_KEYWORDS.with(|states| {
                        let mut states = states.borrow_mut();
                        if let Some(state) = states.get_mut(&id)
                            && state.generation == generation
                        {
                            state.previous_stops = painted;
                        }
                    });
                    wait = KEYWORD_FRAME;
                }
                Ok(_) | Err(_) => {
                    remove_editor_keywords(id, generation);
                    break;
                }
            }
        }
    })
    .detach();
}

fn remove_editor_keywords(id: EntityId, generation: u64) {
    EDITOR_KEYWORDS.with(|states| {
        let mut states = states.borrow_mut();
        if let Entry::Occupied(entry) = states.entry(id) {
            if entry.get().generation == generation {
                entry.remove();
            }
        }
    });
}

fn paint_editor_keywords(
    editor: &mut Editor,
    harness: Harness,
    phase: f32,
    previous_stops: Vec<usize>,
    cx: &mut Context<Editor>,
) -> Vec<usize> {
    let text = editor.text(cx);
    let letters =
        animated_keyword_letters(harness, keywords::keyword_letters(harness, &text), phase);
    let snapshot = editor.buffer().read(cx).snapshot(cx);
    let mut by_stop: Vec<(usize, Hsla, Vec<Range<editor::Anchor>>)> = Vec::new();
    for letter in letters {
        let range = snapshot.anchor_after(MultiBufferOffset(letter.range.start))
            ..snapshot.anchor_before(MultiBufferOffset(letter.range.end));
        match by_stop.iter_mut().find(|(stop, _, _)| *stop == letter.stop) {
            Some((_, _, ranges)) => ranges.push(range),
            None => by_stop.push((letter.stop, letter.color, vec![range])),
        }
    }
    let mut painted_stops = Vec::new();
    for (stop, color, ranges) in by_stop {
        editor.highlight_text(
            keyword_highlight_key(stop),
            ranges,
            HighlightStyle {
                color: Some(color),
                ..HighlightStyle::default()
            },
            cx,
        );
        painted_stops.push(stop);
    }
    for stop in previous_stops {
        if !painted_stops.contains(&stop) {
            editor.clear_highlights(keyword_highlight_key(stop), cx);
        }
    }
    painted_stops
}

#[cfg(test)]
pub(crate) fn editor_keyword_animations_running() -> usize {
    EDITOR_KEYWORDS.with(|states| {
        states
            .borrow()
            .values()
            .filter(|state| state.running)
            .count()
    })
}

/// The composer never shows a console, so the console's numbered highlight
/// layers give each keyword colour a layer of its own.
pub(crate) fn keyword_highlight_key(stop: usize) -> HighlightKey {
    HighlightKey::ConsoleAnsiHighlight(stop)
}
