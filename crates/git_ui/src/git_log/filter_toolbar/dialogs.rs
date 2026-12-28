use gpui::{
    App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, MouseDownEvent,
    SharedString, Subscription, Task, Window, px,
};
use menu::{Cancel, Confirm, SecondaryConfirm, SelectNext, SelectPrevious};
use project::git_store::Repository;
use time::{Date, Month, OffsetDateTime, UtcOffset};
use ui::{
    Checkbox, DIALOG_METRICS, DialogButton, DialogWidth, Modal, ModalFooter, ModalHeader,
    SurfaceMotion, ToggleState, prelude::*, separator_color,
};
use ui_input::{ErasedEditorEvent, InputField};
use util::ResultExt as _;
use workspace::ModalView;

use super::model::{self, DateField, REFERENCE_DATE, SECONDS_PER_DAY};
use crate::branch_operations::manage::settle;
use crate::branch_operations::ref_suggestions::{
    HighlightMove, MAX_SUGGESTIONS, RefSuggestion, highlighted_suggestion, move_highlight,
    render_suggestion_list, revision_candidates, suggest, suggestion_for_tab,
};
use crate::git_log::log_dates;
use crate::git_log::properties::HEAD_REVISION;

const VALUES_KEY_CONTEXT: &str = "GitLogFilterValuesPopup";
const VALUES_POPUP_WIDTH: f32 = 320.;
const VALUES_MINIMUM_LINES: usize = 4;
const VALUES_MAXIMUM_LINES: usize = 10;
const SELECT_PERIOD_TITLE: &str = "Select Period";
const AFTER_LABEL: &str = "After";
const BEFORE_LABEL: &str = "Before";
const OK_LABEL: &str = "OK";
const AFTER_ERROR: &str = "Date After must be a valid date";
const BEFORE_ERROR: &str = "Date Before must be a valid date";
const GO_TO_LABEL: &str = "Enter hash or branch/tag name:";
const NOON_HOUR: u8 = 12;

fn subscribe_input<T: 'static>(
    input: &Entity<InputField>,
    window: &mut Window,
    cx: &mut Context<T>,
    mut on_edit: impl FnMut(&mut T, &mut Context<T>) + 'static,
) -> Subscription {
    let entity = cx.entity().downgrade();
    let editor = input.read(cx).editor().clone();
    editor.subscribe(
        Box::new(move |event, _window, cx| {
            if event == ErasedEditorEvent::BufferEdited {
                entity.update(cx, |this, cx| on_edit(this, cx)).ok();
            }
        }),
        window,
        cx,
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ValuesCompletion {
    None,
    Values,
    Branches,
}

pub(super) enum ValuesPopupEvent {
    Confirmed(Vec<String>),
}

pub(super) struct ValuesPopup {
    input: Entity<InputField>,
    completion: ValuesCompletion,
    candidates: Vec<String>,
    separators: &'static [char],
    suggestions: Vec<RefSuggestion>,
    highlighted: Option<usize>,
    suppressed_text: Option<String>,
    advertisement: SharedString,
    _subscription: Subscription,
}

impl ValuesPopup {
    pub(super) fn new(
        initial_text: String,
        candidates: Vec<String>,
        completion: ValuesCompletion,
        separators: &'static [char],
        advertisement: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            let field =
                InputField::new(window, cx, "").lines(VALUES_MINIMUM_LINES..=VALUES_MAXIMUM_LINES);
            field.set_text(&initial_text, window, cx);
            field
        });
        let subscription = subscribe_input(&input, window, cx, |this, cx| {
            this.refresh_suggestions(cx);
            cx.notify();
        });
        Self {
            input,
            completion,
            candidates,
            separators,
            suggestions: Vec::new(),
            highlighted: None,
            suppressed_text: None,
            advertisement,
            _subscription: subscription,
        }
    }

    fn completion_query(&self, text: &str) -> Option<(usize, String)> {
        match self.completion {
            ValuesCompletion::None => None,
            ValuesCompletion::Values => {
                let start = model::completion_token_start(text, &["|", "\n"]);
                let token = text.get(start..)?.trim_start();
                Some((text.len() - token.len(), token.to_string()))
            }
            ValuesCompletion::Branches => {
                let start = model::completion_token_start(text, &["|", "\n", ".."]);
                let token = text.get(start..)?.trim_start().trim_start_matches('-');
                Some((text.len() - token.len(), token.to_string()))
            }
        }
    }

    fn refresh_suggestions(&mut self, cx: &App) {
        let text = self.input.read(cx).text(cx);
        self.suggestions = match self.completion_query(&text) {
            Some((_, query)) if self.suppressed_text.as_deref() != Some(text.as_str()) => {
                suggest(&query, &self.candidates, MAX_SUGGESTIONS)
            }
            _ => Vec::new(),
        };
        self.highlighted = None;
    }

    fn accept_suggestion_at(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(suggestion) = self.suggestions.get(index).cloned() else {
            return;
        };
        let text = self.input.read(cx).text(cx);
        let Some((start, _)) = self.completion_query(&text) else {
            return;
        };
        let mut new_text = text.get(..start).unwrap_or_default().to_string();
        new_text.push_str(&suggestion.text);
        self.suppressed_text = Some(new_text.clone());
        self.suggestions.clear();
        self.highlighted = None;
        self.input.update(cx, |input, cx| {
            input.set_text(&new_text, window, cx);
            input.editor().move_selection_to_end(window, cx);
        });
        cx.notify();
    }

    fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        if self.suggestions.is_empty() {
            cx.propagate();
            return;
        }
        let index = self.highlighted.unwrap_or(0);
        self.accept_suggestion_at(index, window, cx);
    }

    fn finish(&mut self, _: &SecondaryConfirm, _: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).text(cx);
        cx.emit(ValuesPopupEvent::Confirmed(model::parse_values(
            &text,
            self.separators,
        )));
        cx.emit(DismissEvent);
    }

    fn cancel(&mut self, _: &Cancel, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    fn dismiss_on_click_outside(
        &mut self,
        _: &MouseDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.emit(DismissEvent);
    }
}

impl EventEmitter<DismissEvent> for ValuesPopup {}
impl EventEmitter<ValuesPopupEvent> for ValuesPopup {}

impl Focusable for ValuesPopup {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }
}

impl Render for ValuesPopup {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let suggestion_list = (!self.suggestions.is_empty()).then(|| {
            div().px(px(6.)).pb(px(6.)).child(render_suggestion_list(
                &self.suggestions,
                Some(self.highlighted.unwrap_or(0)),
                "git-log-filter-values-suggestions",
                Self::accept_suggestion_at,
                cx,
            ))
        });
        let popup = v_flex()
            .id("git-log-values-popup")
            .key_context(VALUES_KEY_CONTEXT)
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::finish))
            .on_action(cx.listener(Self::cancel))
            .on_mouse_down_out(cx.listener(Self::dismiss_on_click_outside))
            .popup_surface(cx)
            .w(px(VALUES_POPUP_WIDTH))
            .child(
                div()
                    .w_full()
                    .px(px(12.))
                    .py(px(12.))
                    .child(self.input.clone()),
            )
            .children(suggestion_list)
            .child(
                div()
                    .w_full()
                    .px(px(14.))
                    .pt(px(7.))
                    .pb(px(8.))
                    .border_t_1()
                    .border_color(separator_color(cx))
                    .child(
                        Label::new(self.advertisement.clone())
                            .size(LabelSize::Small)
                            .color(Color::Placeholder),
                    ),
            );
        SurfaceMotion::MENU.present(("git-log-values-popup", cx.entity_id()), popup, cx)
    }
}

type DateHandler = Box<dyn FnOnce(Option<i64>, Option<i64>, &mut Window, &mut App)>;

pub(super) struct DatePeriodDialog {
    focus_handle: FocusHandle,
    after_enabled: bool,
    before_enabled: bool,
    after_input: Entity<InputField>,
    before_input: Entity<InputField>,
    order: [DateField; 3],
    error: Option<SharedString>,
    on_confirm: Option<DateHandler>,
}

fn local_offset() -> UtcOffset {
    UtcOffset::current_local_offset().unwrap_or(UtcOffset::UTC)
}

fn local_unix_seconds(year: i32, month: u8, day: u8, hour: u8) -> Option<i64> {
    let month = Month::try_from(month).ok()?;
    let date = Date::from_calendar_date(year, month, day).ok()?;
    let date_time = date.with_hms(hour, 0, 0).ok()?;
    Some(date_time.assume_offset(local_offset()).unix_timestamp())
}

impl DatePeriodDialog {
    pub(super) fn new(
        after: Option<i64>,
        before: Option<i64>,
        on_confirm: impl FnOnce(Option<i64>, Option<i64>, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (reference_year, reference_month, reference_day) = REFERENCE_DATE;
        let order = local_unix_seconds(reference_year, reference_month, reference_day, NOON_HOUR)
            .map(|seconds| model::date_field_order(&log_dates::format_date(seconds)))
            .unwrap_or_else(|| model::date_field_order(""));
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let create_input = |value: Option<i64>, window: &mut Window, cx: &mut Context<Self>| {
            let text = log_dates::format_date(value.unwrap_or(now)).to_string();
            cx.new(|cx| {
                let input = InputField::new(window, cx, "").label_min_width(px(0.));
                input.set_text(&text, window, cx);
                input
            })
        };
        let after_input = create_input(after, window, cx);
        let before_input = create_input(before, window, cx);
        after_input.update(cx, |input, cx| {
            input.set_disabled(after.is_none(), cx);
        });
        before_input.update(cx, |input, cx| {
            input.set_disabled(before.is_none(), cx);
        });
        Self {
            focus_handle: cx.focus_handle(),
            after_enabled: after.is_some(),
            before_enabled: before.is_some(),
            after_input,
            before_input,
            order,
            error: None,
            on_confirm: Some(Box::new(on_confirm)),
        }
    }

    fn parse(&self, input: &Entity<InputField>, cx: &App) -> Option<i64> {
        let text = input.read(cx).text(cx);
        let current_year = OffsetDateTime::now_utc().to_offset(local_offset()).year();
        let (year, month, day) = model::parse_date(&text, self.order, current_year)?;
        local_unix_seconds(year, month, day, 0)
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let after = if self.after_enabled {
            match self.parse(&self.after_input, cx) {
                Some(after) => Some(after),
                None => {
                    self.error = Some(AFTER_ERROR.into());
                    cx.notify();
                    return;
                }
            }
        } else {
            None
        };
        let before = if self.before_enabled {
            match self.parse(&self.before_input, cx) {
                Some(before) => Some(before + SECONDS_PER_DAY - 1),
                None => {
                    self.error = Some(BEFORE_ERROR.into());
                    cx.notify();
                    return;
                }
            }
        } else {
            None
        };
        cx.emit(DismissEvent);
        if after.is_none() && before.is_none() {
            return;
        }
        if let Some(on_confirm) = self.on_confirm.take() {
            on_confirm(after, before, window, cx);
        }
    }

    fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        self.submit(window, cx);
    }

    fn cancel(&mut self, _: &Cancel, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    fn render_date_field(
        &self,
        id: &'static str,
        label: &'static str,
        enabled: bool,
        input: &Entity<InputField>,
        set_enabled: fn(&mut Self, bool),
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let dialog = cx.weak_entity();
        let checkbox_input = input.clone();
        h_flex()
            .flex_1()
            .min_w_0()
            .gap(px(8.))
            .child(
                h_flex().h(px(28.)).flex_none().items_center().child(
                    Checkbox::new(id, ToggleState::from(enabled))
                        .label(label)
                        .on_click(move |state: &ToggleState, _, cx| {
                            let selected = state.selected();
                            dialog
                                .update(cx, |dialog, cx| {
                                    set_enabled(dialog, selected);
                                    dialog.error = None;
                                    cx.notify();
                                })
                                .ok();
                            checkbox_input.update(cx, |input, cx| {
                                input.set_disabled(!selected, cx);
                            });
                        }),
                ),
            )
            .child(
                div()
                    .debug_selector(move || format!("{id}-field"))
                    .flex_1()
                    .min_w_0()
                    .child(input.clone()),
            )
    }
}

impl EventEmitter<DismissEvent> for DatePeriodDialog {}

impl ModalView for DatePeriodDialog {}

impl Focusable for DatePeriodDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for DatePeriodDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let after = self.render_date_field(
            "git-log-date-after",
            AFTER_LABEL,
            self.after_enabled,
            &self.after_input,
            |dialog, enabled| dialog.after_enabled = enabled,
            cx,
        );
        let before = self.render_date_field(
            "git-log-date-before",
            BEFORE_LABEL,
            self.before_enabled,
            &self.before_input,
            |dialog, enabled| dialog.before_enabled = enabled,
            cx,
        );
        v_flex()
            .key_context("GitLogSelectPeriodDialog")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .dialog_surface(DialogWidth::Small, window, cx)
            .child(
                Modal::new("git-log-select-period-dialog", None)
                    .header(
                        ModalHeader::new()
                            .headline(SELECT_PERIOD_TITLE)
                            .show_dismiss_button(true),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .px(DIALOG_METRICS.padding_x)
                            .gap(px(12.))
                            .child(h_flex().flex_none().gap(px(16.)).child(after).child(before))
                            .when_some(self.error.clone(), |this, error| {
                                this.child(
                                    Label::new(error).size(LabelSize::Small).color(Color::Error),
                                )
                            }),
                    )
                    .footer(
                        ModalFooter::new().end_button(
                            DialogButton::new("git-log-date-ok", OK_LABEL)
                                .default_button(true)
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.submit(window, cx)),
                                ),
                        ),
                    ),
            )
    }
}

type RevisionHandler = Box<dyn FnOnce(String, &mut Window, &mut App)>;

pub(super) struct GoToPopup {
    input: Entity<InputField>,
    branches: Vec<String>,
    tags: Vec<String>,
    candidates: Vec<String>,
    suggestions: Vec<RefSuggestion>,
    highlighted: Option<usize>,
    on_submit: Option<RevisionHandler>,
    _load_tags_task: Task<()>,
    _subscription: Subscription,
}

impl GoToPopup {
    pub(super) fn new(
        repository: Entity<Repository>,
        branches: Vec<String>,
        on_submit: impl FnOnce(String, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputField::new(window, cx, ""));
        let subscription = subscribe_input(&input, window, cx, |this, cx| {
            this.refresh_suggestions(cx);
            cx.notify();
        });
        let tags_receiver = repository.update(cx, |repository, _| repository.tags());
        let load_tags_task = cx.spawn(async move |this, cx| {
            let Some(tags) = settle(tags_receiver).await.log_err() else {
                return;
            };
            this.update(cx, |this, cx| {
                this.tags = tags.into_iter().map(|tag| tag.name.to_string()).collect();
                this.rebuild_candidates();
                this.refresh_suggestions(cx);
                cx.notify();
            })
            .ok();
        });
        let mut popup = Self {
            input,
            branches,
            tags: Vec::new(),
            candidates: Vec::new(),
            suggestions: Vec::new(),
            highlighted: None,
            on_submit: Some(Box::new(on_submit)),
            _load_tags_task: load_tags_task,
            _subscription: subscription,
        };
        popup.rebuild_candidates();
        popup
    }

    fn rebuild_candidates(&mut self) {
        let mut candidates = vec![HEAD_REVISION.to_string()];
        candidates.extend(revision_candidates(
            self.branches.iter().map(String::as_str),
            std::iter::empty(),
            self.tags.iter().map(String::as_str),
        ));
        candidates.dedup();
        self.candidates = candidates;
    }

    fn refresh_suggestions(&mut self, cx: &App) {
        let text = self.input.read(cx).text(cx);
        self.suggestions = suggest(&text, &self.candidates, MAX_SUGGESTIONS);
        self.highlighted = None;
    }

    fn submit_text(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.trim().to_string();
        if text.is_empty() {
            return;
        }
        let Some(on_submit) = self.on_submit.take() else {
            return;
        };
        cx.emit(DismissEvent);
        on_submit(text, window, cx);
    }

    fn accept_suggestion_at(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(suggestion) = self.suggestions.get(index).cloned() {
            self.submit_text(suggestion.text, window, cx);
        }
    }

    fn select_next(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        self.move_highlight(HighlightMove::Next, cx);
    }

    fn select_previous(&mut self, _: &SelectPrevious, _: &mut Window, cx: &mut Context<Self>) {
        self.move_highlight(HighlightMove::Previous, cx);
    }

    fn move_highlight(&mut self, direction: HighlightMove, cx: &mut Context<Self>) {
        if self.suggestions.is_empty() {
            cx.propagate();
            return;
        }
        self.highlighted = move_highlight(self.highlighted, self.suggestions.len(), direction);
        cx.notify();
    }

    fn accept_first(
        &mut self,
        _: &editor::actions::Tab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(suggestion) = suggestion_for_tab(&self.suggestions, self.highlighted).cloned()
        else {
            cx.propagate();
            return;
        };
        self.submit_text(suggestion.text, window, cx);
    }

    fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        let text = highlighted_suggestion(&self.suggestions, self.highlighted)
            .map(|suggestion| suggestion.text.clone())
            .unwrap_or_else(|| self.input.read(cx).text(cx));
        self.submit_text(text, window, cx);
    }

    fn cancel(&mut self, _: &Cancel, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }
}

impl EventEmitter<DismissEvent> for GoToPopup {}

impl ModalView for GoToPopup {}

impl Focusable for GoToPopup {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }
}

impl Render for GoToPopup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let suggestion_list = (!self.suggestions.is_empty()).then(|| {
            render_suggestion_list(
                &self.suggestions,
                self.highlighted,
                "git-log-go-to-suggestions",
                Self::accept_suggestion_at,
                cx,
            )
        });
        v_flex()
            .key_context("GitLogGoToPopup")
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::accept_first))
            .dialog_surface(DialogWidth::Small, window, cx)
            .child(
                Modal::new("git-log-go-to-dialog", None)
                    .header(
                        ModalHeader::new()
                            .headline(GO_TO_LABEL)
                            .show_dismiss_button(true),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .px(DIALOG_METRICS.padding_x)
                            .pb(px(12.))
                            .gap(px(12.))
                            .child(self.input.clone())
                            .children(suggestion_list),
                    ),
            )
    }
}

#[cfg(test)]
mod motion_tests {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    async fn a_values_popup_fades_in(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings = settings::SettingsStore::test(cx);
            cx.set_global(settings);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
            editor::init(cx);
            ui::enable_surface_motion(true, cx);
        });
        let (_, cx) = cx.add_window_view(|window, cx| {
            ValuesPopup::new(
                String::new(),
                Vec::new(),
                ValuesCompletion::None,
                &[','],
                "".into(),
                window,
                cx,
            )
        });
        ui::assert_fades_in(cx, |_| {});
        ui::assert_stands_still(cx);
    }
}
