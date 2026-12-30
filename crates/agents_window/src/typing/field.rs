//! What one prompt field offers: asked for after every change, painted behind the cursor,
//! taken or dismissed with actions.

use std::{cell::Cell, path::PathBuf};

use editor::{
    Addon, Editor, EditorEvent, MultiBufferOffset, SelectionEffects, ToOffset as _,
    display_map::ToDisplayPoint,
};
use gpui::{
    AnyElement, App, AppContext as _, Bounds, ContentMask, Context, Entity,
    EntityInputHandler as _, Focusable as _, Font, KeyContext, Pixels, Subscription, Task,
    TextAlign, TextRun, WeakEntity, Window, canvas, point,
};
use predictive_text::{Suggestion, SuggestionKind};
use ui::prelude::*;
use util::ResultExt as _;

use super::{
    AcceptNextWord, AcceptPrediction, DismissPrediction, ForgetWord, NextPrediction,
    PreviousPrediction, code_blocks,
    engine::{engine_of, is_enabled, learn_stored_history},
    links,
};
use crate::{
    text_style::{AgentText, text_field},
    thread_view::Completes,
};

/// The text before the cursor and behind it.
#[derive(Clone, Default, PartialEq)]
struct Place {
    before: String,
    after: String,
}

#[derive(Clone, Debug)]
pub(crate) struct PaintedSegment {
    pub(crate) text: String,
    pub(crate) origin: gpui::Point<Pixels>,
    pub(crate) width: Pixels,
    pub(crate) line_height: Pixels,
    pub(crate) bounds: Bounds<Pixels>,
}
struct Prediction {
    editor: WeakEntity<Editor>,
    place: Option<Place>,
    offers: Vec<Suggestion>,
    selected: usize,
    dismissed: Option<Place>,
    /// A list is open over the field, which gets the keys.
    covered: Cell<bool>,
    /// What the last frame showed behind the cursor.
    painted: Option<String>,
    painted_lines: Vec<PaintedSegment>,
    search: Task<()>,
    _subscriptions: Vec<Subscription>,
}

struct PredictionAddon(Entity<Prediction>);

impl Addon for PredictionAddon {
    fn extend_key_context(&self, key_context: &mut KeyContext, cx: &App) {
        let prediction = self.0.read(cx);
        if !prediction.offers.is_empty() && !prediction.covered.get() {
            key_context.add("has_prediction");
        }
    }

    fn to_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// `editor` as a prompt field that offers what is typed next. While a list of `completion` is
/// open over it, the list gets the keys.
pub(crate) fn field<T: Completes>(owner: &T, cx: &App) -> AnyElement {
    field_with(
        owner.completion_editor(),
        owner.completion().suggestions.is_some(),
        owner.completion_root(cx),
        AgentText::Message,
        cx,
    )
}

pub(crate) fn field_for_editor(
    editor: &Entity<Editor>,
    root: Option<PathBuf>,
    text: AgentText,
    cx: &App,
) -> AnyElement {
    field_with(editor, false, root, text, cx)
}

fn field_with(
    editor: &Entity<Editor>,
    covered: bool,
    root: Option<PathBuf>,
    text: AgentText,
    cx: &App,
) -> AnyElement {
    let field_text = text_field(editor, text, cx);
    let reserved = reserved_height(editor, cx);
    let menu = links::menu(editor, cx);
    let clicked = editor.clone();
    let editor = editor.clone();
    div()
        .relative()
        .pb(reserved)
        .capture_any_mouse_down(move |event, window, cx| links::click(&clicked, event, window, cx))
        .child(field_text)
        .children(menu)
        // Painted after the field, when the field knows where its cursor is.
        .child(
            canvas(
                |_, _, _| (),
                move |_, (), window, cx| {
                    code_blocks::attach(&editor, window, cx);
                    links::attach(&editor, root.clone(), window, cx);
                    let prediction = attach(&editor, window, cx);
                    prediction.read(cx).covered.set(covered);
                    paint(&prediction, &editor, window, cx, text);
                },
            )
            .absolute()
            .size_full(),
        )
        .into_any_element()
}

fn reserved_height(editor: &Entity<Editor>, cx: &App) -> Pixels {
    let Some(addon) = editor.read(cx).addon::<PredictionAddon>() else {
        return px(0.);
    };
    addon
        .0
        .read(cx)
        .painted_lines
        .iter()
        .map(|segment| {
            (segment.origin.y + segment.line_height - segment.bounds.bottom()).max(px(0.))
        })
        .fold(px(0.), |most, height| most.max(height))
}

fn attach(editor: &Entity<Editor>, window: &mut Window, cx: &mut App) -> Entity<Prediction> {
    if let Some(addon) = editor.read(cx).addon::<PredictionAddon>() {
        return addon.0.clone();
    }
    learn_stored_history(cx);
    let prediction = cx.new(|cx| Prediction::new(editor, window, cx));
    editor.update(cx, |editor, _| {
        editor.register_addon(PredictionAddon(prediction.clone()))
    });
    prediction
}

impl Prediction {
    fn new(editor: &Entity<Editor>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut subscriptions = vec![cx.subscribe_in(
            editor,
            window,
            |this, _, event: &EditorEvent, window, cx| {
                if matches!(
                    event,
                    EditorEvent::BufferEdited | EditorEvent::SelectionsChanged { .. }
                ) {
                    this.look(window, cx);
                }
            },
        )];
        let this = cx.entity().downgrade();
        editor.update(cx, |editor, _| {
            macro_rules! on {
                ($action:ty, $method:ident) => {{
                    let this = this.clone();
                    subscriptions.push(editor.register_action(move |_: &$action, window, cx| {
                        this.update(cx, |this, cx| this.$method(window, cx))
                            .log_err();
                    }));
                }};
            }
            on!(AcceptPrediction, accept_all);
            on!(AcceptNextWord, accept_word);
            on!(NextPrediction, next);
            on!(PreviousPrediction, previous);
            on!(DismissPrediction, dismiss);
            on!(ForgetWord, forget);
        });
        Self {
            editor: editor.downgrade(),
            place: None,
            offers: Vec::new(),
            selected: 0,
            dismissed: None,
            covered: Cell::new(false),
            painted: None,
            painted_lines: Vec::new(),
            search: Task::ready(()),
            _subscriptions: subscriptions,
        }
    }

    /// Where something could be offered: at a single cursor, with nothing being composed.
    fn place(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Place> {
        if !is_enabled(cx) {
            return None;
        }
        let editor = self.editor.upgrade()?;
        editor.update(cx, |editor, cx| {
            if editor.marked_text_range(window, cx).is_some() {
                return None;
            }
            let snapshot = editor.display_snapshot(cx);
            if editor.selections.count() != 1 {
                return None;
            }
            let selection = editor.selections.newest::<MultiBufferOffset>(&snapshot);
            if selection.start != selection.end {
                return None;
            }
            let mut before = editor.text(cx);
            if !before.is_char_boundary(selection.head().0) {
                return None;
            }
            if code_blocks::at_cursor(&before, selection.head().0).is_some() {
                return None;
            }
            let after = before.split_off(selection.head().0);
            (!before.is_empty()).then_some(Place { before, after })
        })
    }

    fn look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let place = self.place(window, cx);
        if place == self.place {
            return;
        }
        self.keep_what_is_typed_through(place.as_ref());
        self.place = place.clone();
        self.selected = 0;
        let Some(place) = place.filter(|place| self.dismissed.as_ref() != Some(place)) else {
            self.offers.clear();
            self.search = Task::ready(());
            self.changed(cx);
            return;
        };
        self.dismissed = None;
        self.ask(place, cx);
    }

    /// Asks at once, so that the letter and what follows it are drawn in one frame, and in the
    /// background for what takes longer.
    fn ask(&mut self, place: Place, cx: &mut Context<Self>) {
        let engine = engine_of(cx);
        if let Some((offers, is_all)) = engine.suggest_at_once(&place.before, &place.after) {
            self.offers = offers;
            if is_all {
                self.search = Task::ready(());
                self.changed(cx);
                return;
            }
        }
        self.changed(cx);
        let found = cx.background_spawn(async move { engine.suggest(&place.before, &place.after) });
        self.search = cx.spawn(async move |this, cx| {
            let offers = found.await;
            this.update(cx, |this, cx| {
                if this.offers != offers {
                    this.offers = offers;
                    this.selected = 0;
                    this.changed(cx);
                }
            })
            .log_err();
        });
    }

    /// While the user types the offered letters, the rest stays without a gap.
    fn keep_what_is_typed_through(&mut self, place: Option<&Place>) {
        let typed = match (&self.place, place) {
            (Some(old), Some(new)) if old.after == new.after => {
                new.before.strip_prefix(old.before.as_str())
            }
            _ => None,
        };
        let kept = typed.and_then(|typed| {
            let offer = self.offers.get(self.selected)?;
            let rest = offer.insert.strip_prefix(typed)?;
            (offer.replace == 0 && !rest.is_empty()).then(|| Suggestion {
                insert: rest.to_owned(),
                replace: 0,
                kind: offer.kind,
            })
        });
        self.offers = kept.into_iter().collect();
    }

    fn changed(&self, cx: &mut Context<Self>) {
        self.editor.update(cx, |_, cx| cx.notify()).log_err();
    }

    fn offer(&self) -> Option<&Suggestion> {
        self.offers.get(self.selected)
    }

    fn insert(&mut self, text: &str, replace: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.editor
            .update(cx, |editor, cx| {
                if replace > 0 {
                    let snapshot = editor.display_snapshot(cx);
                    let cursor = editor
                        .selections
                        .newest::<MultiBufferOffset>(&snapshot)
                        .head();
                    let start = MultiBufferOffset(cursor.0.saturating_sub(replace));
                    editor.change_selections(
                        SelectionEffects::default(),
                        window,
                        cx,
                        |selections| selections.select_ranges([start..cursor]),
                    );
                }
                editor.insert(text, window, cx);
            })
            .log_err();
    }

    fn accept_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(offer) = self.offer().cloned() else {
            return;
        };
        self.insert(&offer.insert, offer.replace, window, cx);
    }

    fn accept_word(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(offer) = self.offer().cloned() else {
            return;
        };
        if offer.kind == SuggestionKind::Correction {
            self.insert(&offer.insert, offer.replace, window, cx);
        } else {
            self.insert(offer.first_word(), 0, window, cx);
        }
    }

    fn step(&mut self, step: usize, cx: &mut Context<Self>) {
        if !self.offers.is_empty() {
            self.selected = (self.selected + step) % self.offers.len();
            self.changed(cx);
        }
    }

    fn next(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.step(1, cx);
    }

    fn previous(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.step(self.offers.len().saturating_sub(1), cx);
    }

    fn dismiss(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.dismissed = self.place.clone();
        self.offers.clear();
        self.search = Task::ready(());
        self.changed(cx);
    }

    fn forget(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(place) = self.place.clone() else {
            return;
        };
        let offered = self
            .offer()
            .map(|offer| offer.first_word().to_owned())
            .unwrap_or_default();
        let Some(word) = word_to_forget(&place.before, &offered) else {
            return;
        };
        let engine = engine_of(cx);
        let forgotten = cx.background_spawn(async move { engine.forget(&word) });
        self.offers.clear();
        self.changed(cx);
        self.search = cx.spawn(async move |_, _| forgotten.await);
    }
}

fn is_word_character(character: char) -> bool {
    character.is_alphabetic() || matches!(character, '\'' | '’' | 'ʼ')
}

/// The word the offer belongs to: the one before the cursor with what is offered after it, or
/// with nothing offered the last word typed.
fn word_to_forget(before: &str, offered: &str) -> Option<String> {
    let ends_in_word = before.chars().next_back().is_some_and(is_word_character);
    let typed = before
        .trim_end_matches(|character| !is_word_character(character))
        .rsplit(|character| !is_word_character(character))
        .next()
        .unwrap_or_default();
    let word = match offered.chars().next() {
        None => typed.to_owned(),
        // The offer goes on with the word being typed, or is a whole word of its own.
        Some(first) if ends_in_word && is_word_character(first) => format!("{typed}{offered}"),
        Some(_) => offered
            .trim_matches(|character| !is_word_character(character))
            .to_owned(),
    };
    (!word.is_empty()).then_some(word)
}

fn paint(
    prediction: &Entity<Prediction>,
    editor: &Entity<Editor>,
    window: &mut Window,
    cx: &mut App,
    agent_text: AgentText,
) {
    let shown = shown_text(prediction, editor, window, cx);
    let style = agent_text.text_style(cx.theme().colors().text_placeholder, cx);
    let font_size = style.font_size.to_pixels(window.rem_size());
    let font = style.font();
    let origin = shown
        .as_ref()
        .and_then(|_| cursor_origin(editor, window, cx, &font, font_size));
    let Some((text, (origin, continuation_x, line_height, bounds))) = shown.zip(origin) else {
        prediction.update(cx, |prediction, _| {
            prediction.painted = None;
            prediction.painted_lines.clear();
        });
        return;
    };
    let measure = |candidate: &str| {
        let run = TextRun {
            len: candidate.len(),
            font: font.clone(),
            color: style.color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        window
            .text_system()
            .shape_line(candidate.to_owned().into(), font_size, &[run], None)
            .width
    };
    let first_width = (bounds.right() - origin.x).max(px(0.));
    let rest_width = (bounds.right() - continuation_x).max(px(0.));
    let segments = wrapped_segments(&text, first_width, rest_width, &measure);
    let painted = segments
        .iter()
        .enumerate()
        .map(|(index, (segment, width))| PaintedSegment {
            text: segment.clone(),
            origin: point(
                if index == 0 { origin.x } else { continuation_x },
                origin.y + line_height * (index as f32),
            ),
            width: *width,
            line_height,
            bounds,
        })
        .collect::<Vec<_>>();
    prediction.update(cx, |prediction, _| {
        prediction.painted = Some(text.clone());
        prediction.painted_lines = painted;
    });
    let bottom = (origin.y + line_height * (segments.len() as f32)).max(bounds.bottom());
    let mask = Bounds::new(
        bounds.origin,
        gpui::size(bounds.size.width, bottom - bounds.top()),
    );
    window.with_content_mask(
        Some(ContentMask {
            bounds: mask,
            ..Default::default()
        }),
        |window| {
            for (index, (segment, _)) in segments.iter().enumerate() {
                if segment.is_empty() {
                    continue;
                }
                let run = TextRun {
                    len: segment.len(),
                    font: font.clone(),
                    color: style.color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let line = window.text_system().shape_line(
                    segment.clone().into(),
                    font_size,
                    &[run],
                    None,
                );
                let at = point(
                    if index == 0 { origin.x } else { continuation_x },
                    origin.y + line_height * (index as f32),
                );
                line.paint(at, line_height, TextAlign::Left, None, window, cx)
                    .log_err();
            }
        },
    );
}

fn wrapped_segments(
    text: &str,
    first_width: Pixels,
    rest_width: Pixels,
    measure: &dyn Fn(&str) -> Pixels,
) -> Vec<(String, Pixels)> {
    let mut segments = Vec::new();
    let mut remaining = text;
    let mut width = first_width;
    while !remaining.is_empty() {
        let total = measure(remaining);
        if total <= width {
            segments.push((remaining.to_owned(), total));
            break;
        }
        let fit = fit_prefix(remaining, width, measure);
        if fit == 0 {
            if width < rest_width {
                segments.push((String::new(), px(0.)));
                width = rest_width;
                continue;
            }
            let fit = remaining.chars().next().map_or(0, char::len_utf8);
            let piece = &remaining[..fit];
            segments.push((piece.to_owned(), measure(piece)));
            remaining = &remaining[fit..];
            width = rest_width;
            continue;
        }
        let cut = match remaining[..fit].rfind(' ') {
            Some(space) if space > 0 => space + 1,
            _ => fit,
        };
        segments.push((remaining[..cut].to_owned(), measure(&remaining[..cut])));
        remaining = &remaining[cut..];
        width = rest_width;
    }
    segments
}

fn fit_prefix(text: &str, width: Pixels, measure: &dyn Fn(&str) -> Pixels) -> usize {
    let boundaries = text
        .char_indices()
        .map(|(index, _)| index)
        .chain(std::iter::once(text.len()))
        .collect::<Vec<_>>();
    let mut low = 0;
    let mut high = boundaries.len() - 1;
    while low < high {
        let mid = (low + high + 1) / 2;
        if measure(&text[..boundaries[mid]]) <= width {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    boundaries[low]
}

fn shown_text(
    prediction: &Entity<Prediction>,
    editor: &Entity<Editor>,
    window: &mut Window,
    cx: &mut App,
) -> Option<String> {
    if !editor.focus_handle(cx).is_focused(window) || editor.read(cx).context_menu_visible() {
        return None;
    }
    if editor
        .update(cx, |editor, cx| editor.marked_text_range(window, cx))
        .is_some()
    {
        return None;
    }
    let prediction = prediction.read(cx);
    if prediction.covered.get() {
        return None;
    }
    let offer = prediction.offer()?;
    Some(match offer.kind {
        SuggestionKind::Correction => format!(" → {}", offer.insert.trim_end()),
        SuggestionKind::Completion | SuggestionKind::NextWords => offer.insert.clone(),
    })
}

/// Where the cursor's line goes on, the line's height, and what of the field is visible.
fn cursor_origin(
    editor: &Entity<Editor>,
    window: &mut Window,
    cx: &mut App,
    font: &Font,
    font_size: Pixels,
) -> Option<(gpui::Point<Pixels>, Pixels, Pixels, Bounds<Pixels>)> {
    editor.update(cx, |editor, cx| {
        let metrics = editor.last_text_metrics()?;
        let bounds = *editor.last_bounds()?;
        let snapshot = editor.snapshot(window, cx);
        let cursor = editor.selections.newest_anchor().head();
        let offset = editor.to_pixel_point(cursor, &snapshot, window, cx)?;
        let buffer_snapshot = snapshot.buffer_snapshot();
        let cursor_offset = cursor.to_offset(buffer_snapshot).0;
        let cursor_row = cursor.to_display_point(&snapshot).row();
        let text = editor.text(cx);
        let mut hidden = px(0.);
        for fold in snapshot.folds_in_range(MultiBufferOffset(0)..MultiBufferOffset(cursor_offset))
        {
            if !crate::thread_view::attachments::markers::is_image_placeholder(&fold.placeholder) {
                continue;
            }
            if fold.range.start.to_display_point(&snapshot).row() != cursor_row {
                continue;
            }
            let range_start = fold.range.start.to_offset(buffer_snapshot).0;
            let range_end = fold.range.end.to_offset(buffer_snapshot).0;
            if range_end > cursor_offset
                || text
                    .get(range_start..range_end)
                    .is_some_and(|folded| folded.contains('\n'))
                || text
                    .get(range_end..cursor_offset)
                    .is_some_and(|between| between.contains('\n'))
            {
                continue;
            }
            let placeholder = fold.placeholder.collapsed_text.as_deref().unwrap_or("⋯");
            let run = TextRun {
                len: placeholder.len(),
                font: font.clone(),
                color: gpui::transparent_black(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            hidden += window
                .text_system()
                .shape_line(placeholder.to_owned().into(), font_size, &[run], None)
                .width;
        }
        let start = metrics.content_origin - point(metrics.scroll_x, px(0.));
        let origin = start + offset - point(hidden, px(0.));
        Some((origin, start.x, metrics.line_height, bounds))
    })
}

/// What `editor` showed behind its cursor in the last frame.
#[cfg(test)]
pub(crate) fn painted(editor: &Entity<Editor>, cx: &App) -> Option<String> {
    let addon = editor.read(cx).addon::<PredictionAddon>()?;
    addon.0.read(cx).painted.clone()
}
#[cfg(test)]
pub(crate) fn painted_lines(editor: &Entity<Editor>, cx: &App) -> Vec<PaintedSegment> {
    let Some(addon) = editor.read(cx).addon::<PredictionAddon>() else {
        return Vec::new();
    };
    addon.0.read(cx).painted_lines.clone()
}
