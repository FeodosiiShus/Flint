//! A UI interface for managing the [`TrustedWorktrees`] data.

use std::{
    borrow::Cow,
    path::{Path, PathBuf},
    sync::Arc,
};

use collections::{HashMap, HashSet};
use gpui::{
    ClickEvent, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, Pixels, ScrollHandle,
    WeakEntity,
};

use project::{
    WorktreeId,
    trusted_worktrees::{PathTrust, RemoteHostLocation, TrustedWorktrees},
    worktree_store::WorktreeStore,
};
use smallvec::SmallVec;
use theme::ActiveTheme;
use ui::{
    AlertModal, Checkbox, DialogWidth, FluentBuilder, KeyBinding, ModalFooter, ToggleState,
    Tooltip, WithScrollbar, prelude::*, waiting_color,
};
use ui_input::InputField;

use util::paths::PathStyle;

use crate::{DismissDecision, ModalView, ToggleWorktreeSecurity};

/// The header, the footer and the outline of the dialog.
const HEADER_AND_FOOTER_HEIGHT: Pixels = px(94.);
const MIN_BODY_HEIGHT: Pixels = px(64.);

pub struct SecurityModal {
    restricted_paths: HashMap<WorktreeId, RestrictedPath>,
    home_dir: Option<PathBuf>,
    trust_parents: bool,
    worktree_store: WeakEntity<WorktreeStore>,
    remote_host: Option<RemoteHostLocation>,
    focus_handle: FocusHandle,
    project_list_scroll_handle: ScrollHandle,
    body_scroll_handle: ScrollHandle,
    trusted: Option<bool>,
    /// Editable trust scope shown inline with the checkbox when a single
    /// project is being prompted for; read-only until the checkbox is ticked.
    trust_path_input: Entity<InputField>,
}

#[derive(Debug, PartialEq, Eq)]
struct RestrictedPath {
    abs_path: Arc<Path>,
    is_file: bool,
    host: Option<RemoteHostLocation>,
}

impl Focusable for SecurityModal {
    fn focus_handle(&self, _: &ui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<DismissEvent> for SecurityModal {}

impl ModalView for SecurityModal {
    fn fade_out_background(&self) -> bool {
        true
    }

    fn on_before_dismiss(&mut self, _: &mut Window, _: &mut Context<Self>) -> DismissDecision {
        match self.trusted {
            Some(_) => DismissDecision::Dismiss(true),
            // Block dismiss via escape or clicking outside; user must pick an action
            None => DismissDecision::Dismiss(false),
        }
    }
}

fn security_bullet(label: &'static str, cx: &App) -> impl IntoElement {
    h_flex()
        .h(px(24.))
        .gap(px(8.))
        .child(
            h_flex().w(px(16.)).flex_none().justify_center().child(
                h_flex()
                    .w(px(4.))
                    .h(px(4.))
                    .flex_none()
                    .rounded_full()
                    .bg(cx.theme().colors().text_placeholder),
            ),
        )
        .child(Label::new(label).color(Color::Muted))
}

impl Render for SecurityModal {
    #[expect(clippy::too_many_lines, reason = "Has to be split")]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.restricted_paths.is_empty() {
            self.dismiss(cx);
            return v_flex().into_any_element();
        }

        let restricted_count = self.restricted_paths.len();
        let header_label: SharedString = if restricted_count == 1 {
            SharedString::new_static("Unrecognized Project")
        } else {
            format!("Unrecognized Projects ({})", restricted_count).into()
        };

        let trust_label = self.build_trust_label();

        // The editable trust-scope field is shown only when a single project is
        // being prompted for (Delta opens one worktree per thread).
        let trust_input = self
            .single_trustable_path()
            .is_some()
            .then(|| self.trust_path_input.clone());

        let paths = self
            .restricted_paths
            .iter()
            .filter_map(|(worktree_id, restricted_path)| {
                let abs_path = if restricted_path.is_file {
                    restricted_path.abs_path.parent()
                } else {
                    Some(restricted_path.abs_path.as_ref())
                }?;
                let label: SharedString = match &restricted_path.host {
                    Some(remote_host) => match &remote_host.user_name {
                        Some(user_name) => format!(
                            "{} ({}@{})",
                            self.shorten_path(abs_path).display(),
                            user_name,
                            remote_host.host_identifier
                        ),
                        None => format!(
                            "{} ({})",
                            self.shorten_path(abs_path).display(),
                            remote_host.host_identifier
                        ),
                    },
                    None => self.shorten_path(abs_path).display().to_string(),
                }
                .into();
                let row_id = worktree_id.to_usize();
                Some(
                    h_flex()
                        .id(("security-path", row_id))
                        .debug_selector(move || format!("security_path_row_{row_id}"))
                        .h(px(24.))
                        .w_full()
                        .gap(px(8.))
                        .tooltip(Tooltip::element({
                            let label = label.clone();
                            move |_, _| {
                                let tooltip_label = label.clone();
                                let tooltip_selector =
                                    format!("security_path_tooltip_{tooltip_label}");
                                div()
                                    .debug_selector(move || tooltip_selector)
                                    .child(Label::new(tooltip_label))
                                    .into_any_element()
                            }
                        }))
                        .child(
                            Icon::new(IconName::Folder)
                                .size(IconSize::Medium)
                                .color(Color::Muted),
                        )
                        .child(Label::new(label).truncate()),
                )
            })
            .collect::<Vec<_>>();

        let body = v_flex()
            .w_full()
            .gap(px(12.))
            .child(
                div()
                    .w_full()
                    .vertical_scrollbar_for(
                        &self.project_list_scroll_handle,
                        window,
                        cx,
                    )
                    .child(
                        v_flex()
                            .id("paths_container")
                            .debug_selector(|| "security_paths".into())
                            .w_full()
                            .max_h(px(96.))
                            .overflow_y_scroll()
                            .track_scroll(&self.project_list_scroll_handle)
                            .children(paths),
                    ),
            )
            .child(
                v_flex()
                    .child(
                        Label::new(
                            "Untrusted projects are opened in Restricted Mode to protect your system.",
                        )
                        .color(Color::Muted),
                    )
                    .child(
                        Label::new(
                            "Review .zed/settings.json for any extensions or commands configured by this project.",
                        )
                        .color(Color::Muted),
                    ),
            )
            .child(
                v_flex()
                    .child(Label::new("Restricted Mode prevents:").color(Color::Muted))
                    .child(security_bullet(
                        "Project settings from being applied",
                        cx,
                    ))
                    .child(security_bullet("Language servers from running", cx))
                    .child(security_bullet(
                        "MCP Server integrations from installing",
                        cx,
                    )),
            )
            .map(|this| {
                let Some(trust_label) = trust_label else {
                    return this;
                };
                match trust_input {
                    // Single project: the editable scope field replaces
                    // the static folder name, inline with the checkbox.
                    Some(input) => this.child(
                        // Top-aligned so the field's validation error
                        // grows downward without shifting the checkbox;
                        // the checkbox sits in a fixed-height box matching
                        // the input row.
                        h_flex()
                            .w_full()
                            .items_start()
                            .gap(px(8.))
                            .child(
                                self.render_trust_checkbox(
                                    SharedString::new_static("Trust all projects in"),
                                    cx,
                                ),
                            )
                            .child(div().flex_1().min_w_0().child(input)),
                    ),
                    // Zero or several projects: keep the static label.
                    None => this.child(
                        self.render_trust_checkbox(
                            SharedString::from(trust_label),
                            cx,
                        ),
                    ),
                }
            });

        AlertModal::new("security-modal")
            .width(DialogWidth::Medium)
            .key_context("SecurityModal")
            .track_focus(&self.focus_handle(cx))
            .on_action(cx.listener(|this, _: &menu::Confirm, _window, cx| {
                this.trust_and_dismiss(cx);
            }))
            .on_action(
                cx.listener(|security_modal, _: &ToggleWorktreeSecurity, _window, cx| {
                    security_modal.trusted = Some(false);
                    security_modal.dismiss(cx);
                }),
            )
            .icon(Icon::new(IconName::Warning).color(waiting_color(cx)))
            .title(header_label)
            .child(self.scrollable_body(body, window, cx))
            .footer(
                ModalFooter::new()
                    .end_button(
                        Button::new("rm", "Stay in Restricted Mode")
                            .style(ButtonStyle::Secondary)
                            .size(ButtonSize::Medium)
                            .key_binding(KeyBinding::for_action(&ToggleWorktreeSecurity, cx))
                            .on_click(cx.listener(move |security_modal, _, _, cx| {
                                security_modal.trusted = Some(false);
                                security_modal.dismiss(cx);
                                cx.stop_propagation();
                            })),
                    )
                    .end_button(
                        Button::new("tc", "Trust and Continue")
                            .style(ButtonStyle::Primary)
                            .size(ButtonSize::Medium)
                            .key_binding(KeyBinding::for_action(&menu::Confirm, cx))
                            .on_click(cx.listener(move |security_modal, _, _, cx| {
                                security_modal.trust_and_dismiss(cx);
                                cx.stop_propagation();
                            })),
                    ),
            )
            .into_any_element()
    }
}

impl SecurityModal {
    /// A low window scrolls what the dialog says, so that its answers stay in view.
    fn scrollable_body(
        &self,
        body: impl IntoElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let margin = ui::SurfaceKind::Dialog.standard().viewport_margin;
        let around = ui::DIALOG_TOP_OFFSET + margin + HEADER_AND_FOOTER_HEIGHT;
        let height = (window.viewport_size().height - around).max(MIN_BODY_HEIGHT);
        div()
            .w_full()
            .vertical_scrollbar_for(&self.body_scroll_handle, window, cx)
            .child(
                div()
                    .id("security-body")
                    .debug_selector(|| "security_body".into())
                    .w_full()
                    .max_h(height)
                    .overflow_y_scroll()
                    .track_scroll(&self.body_scroll_handle)
                    .child(body),
            )
    }

    pub fn new(
        worktree_store: WeakEntity<WorktreeStore>,
        remote_host: Option<impl Into<RemoteHostLocation>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let trust_path_input = cx.new(|cx| InputField::new(window, cx, "Folder to trust"));
        let mut this = Self {
            worktree_store,
            remote_host: remote_host.map(|host| host.into()),
            restricted_paths: HashMap::default(),
            focus_handle: cx.focus_handle(),
            project_list_scroll_handle: ScrollHandle::new(),
            body_scroll_handle: ScrollHandle::new(),
            trust_parents: false,
            home_dir: std::env::home_dir(),
            trusted: None,
            trust_path_input,
        };
        this.refresh_restricted_paths(cx);

        // Pre-fill with the single project's parent folder (today's static
        // scope), read-only until the checkbox is ticked.
        if let Some(project) = this.single_trustable_path() {
            let default_scope = project.parent().unwrap_or(&project).to_path_buf();
            let prefill = this.shorten_path(&default_scope).display().to_string();
            this.trust_path_input.update(cx, |field, cx| {
                field.set_text(&prefill, window, cx);
            });
        }
        let editor = this.trust_path_input.read(cx).editor().clone();
        editor.set_read_only(!this.trust_parents, cx);

        this
    }

    fn render_trust_checkbox(
        &self,
        label: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        h_flex()
            .id("trust-parents-row")
            .h(px(28.))
            .flex_none()
            .gap(px(8.))
            .cursor_pointer()
            .on_click(cx.listener(|security_modal, _: &ClickEvent, _, cx| {
                security_modal.set_trust_parents(!security_modal.trust_parents, cx);
            }))
            .child(
                Checkbox::new("trust-parents", ToggleState::from(self.trust_parents)).on_click(
                    cx.listener(|security_modal, state: &ToggleState, _, cx| {
                        security_modal.set_trust_parents(state.selected(), cx);
                    }),
                ),
            )
            .child(Label::new(label.into()).truncate())
    }

    fn set_trust_parents(&mut self, trust_parents: bool, cx: &mut Context<Self>) {
        self.trust_parents = trust_parents;
        let input = self.trust_path_input.clone();
        let editor = input.read(cx).editor().clone();
        editor.set_read_only(!trust_parents, cx);
        if !trust_parents {
            input.update(cx, |input, cx| input.set_error(None::<SharedString>, cx));
        }
        cx.notify();
        cx.stop_propagation();
    }

    fn build_trust_label(&self) -> Option<Cow<'static, str>> {
        let mut has_restricted_files = false;
        let available_parents = self
            .restricted_paths
            .values()
            .filter(|restricted_path| {
                has_restricted_files |= restricted_path.is_file;
                !restricted_path.is_file
            })
            .filter_map(|restricted_path| restricted_path.abs_path.parent())
            .collect::<SmallVec<[_; 2]>>();
        match available_parents.len() {
            0 => {
                if has_restricted_files {
                    Some(Cow::Borrowed("Trust all single files"))
                } else {
                    None
                }
            }
            1 => Some(Cow::Owned(format!(
                "Trust all projects in the {:} folder",
                self.shorten_path(available_parents[0]).display()
            ))),
            _ => Some(Cow::Borrowed("Trust all projects in the parent folders")),
        }
    }

    fn shorten_path<'a>(&self, path: &'a Path) -> Cow<'a, Path> {
        match &self.home_dir {
            Some(home_dir) => path
                .strip_prefix(home_dir)
                .map(|stripped| Path::new("~").join(stripped))
                .map(Cow::Owned)
                .unwrap_or(Cow::Borrowed(path)),
            None => Cow::Borrowed(path),
        }
    }

    /// The user-edited trust scope, when an editable field is shown. `Ok(None)`
    /// means fall back to the default per-parent behavior; `Err` is a validation
    /// message to surface on the field.
    fn edited_trust_scope(&self, cx: &App) -> Result<Option<PathBuf>, SharedString> {
        if !self.trust_parents {
            return Ok(None);
        }
        let Some(project) = self.single_trustable_path() else {
            return Ok(None);
        };
        let typed = self.trust_path_input.read(cx).text(cx);
        let path_style = self
            .worktree_store
            .upgrade()
            .map(|store| store.read(cx).path_style())
            .unwrap_or_else(PathStyle::local);
        validate_trust_scope(&typed, &project, self.home_dir.as_deref(), path_style).map(Some)
    }

    fn trust_and_dismiss(&mut self, cx: &mut Context<Self>) {
        let scope_override = match self.edited_trust_scope(cx) {
            Ok(scope) => scope,
            Err(error) => {
                // Invalid path: flag the field and keep the modal open.
                self.trust_path_input
                    .update(cx, |input, cx| input.set_error(Some(error), cx));
                return;
            }
        };

        if let Some((trusted_worktrees, worktree_store)) =
            TrustedWorktrees::try_get_global(cx).zip(self.worktree_store.upgrade())
        {
            trusted_worktrees.update(cx, |trusted_worktrees, cx| {
                let mut paths_to_trust = self
                    .restricted_paths
                    .keys()
                    .copied()
                    .map(PathTrust::Worktree)
                    .collect::<HashSet<_>>();
                if self.trust_parents {
                    if let Some(scope) = scope_override {
                        paths_to_trust.insert(PathTrust::AbsPath(scope));
                    } else {
                        paths_to_trust.extend(self.restricted_paths.values().filter_map(
                            |restricted_paths| {
                                if restricted_paths.is_file {
                                    None
                                } else {
                                    let parent_abs_path =
                                        restricted_paths.abs_path.parent()?.to_owned();
                                    Some(PathTrust::AbsPath(parent_abs_path))
                                }
                            },
                        ));
                    }
                }
                trusted_worktrees.trust(&worktree_store, paths_to_trust, cx);
            });
        }

        self.trusted = Some(true);
        self.dismiss(cx);
    }

    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    /// The sole untrusted, non-file project, when exactly one is being prompted
    /// for. This is the case where the trust scope can be edited (Delta opens
    /// one worktree per thread); with zero or several we keep the static label.
    fn single_trustable_path(&self) -> Option<Arc<Path>> {
        let mut projects = self
            .restricted_paths
            .values()
            .filter(|restricted_path| !restricted_path.is_file)
            .map(|restricted_path| restricted_path.abs_path.clone());
        let only = projects.next()?;
        projects.next().is_none().then_some(only)
    }

    pub fn refresh_restricted_paths(&mut self, cx: &mut Context<Self>) {
        if let Some(trusted_worktrees) = TrustedWorktrees::try_get_global(cx) {
            if let Some(worktree_store) = self.worktree_store.upgrade() {
                let new_restricted_worktrees = trusted_worktrees
                    .read(cx)
                    .restricted_worktrees(&worktree_store, cx)
                    .into_iter()
                    .filter_map(|(worktree_id, abs_path)| {
                        let worktree = worktree_store.read(cx).worktree_for_id(worktree_id, cx)?;
                        Some((
                            worktree_id,
                            RestrictedPath {
                                abs_path,
                                is_file: worktree.read(cx).is_single_file(),
                                host: self.remote_host.clone(),
                            },
                        ))
                    })
                    .collect::<HashMap<_, _>>();

                if self.restricted_paths != new_restricted_worktrees {
                    self.trust_parents = false;
                    self.restricted_paths = new_restricted_worktrees;
                    if self.restricted_paths.is_empty() {
                        self.trusted = Some(true);
                        self.dismiss(cx);
                    } else {
                        cx.notify();
                    }
                }
            }
        } else if !self.restricted_paths.is_empty() {
            self.restricted_paths.clear();
            cx.notify();
        }
    }
}

/// Validates a user-edited trust-scope path. Returns the absolute folder to
/// trust when `typed` is an ancestor of (or equal to) `project`; otherwise an
/// error message suitable for display. A leading `~` is expanded via `home_dir`.
fn validate_trust_scope(
    typed: &str,
    project: &Path,
    home_dir: Option<&Path>,
    path_style: PathStyle,
) -> Result<PathBuf, SharedString> {
    let trimmed = typed.trim();
    if trimmed.is_empty() {
        return Err(SharedString::new_static("Enter a folder to trust"));
    }
    let expanded = match (trimmed.strip_prefix('~'), home_dir) {
        (Some(rest), Some(home_dir)) => home_dir.join(
            rest.strip_prefix(path_style.primary_separator())
                .unwrap_or(rest),
        ),
        _ => PathBuf::from(trimmed),
    };
    if !util::paths::is_absolute(&expanded.to_string_lossy(), path_style) {
        return Err(SharedString::new_static("Enter an absolute folder path"));
    }
    if !project.starts_with(&expanded) {
        return Err(SharedString::new_static(
            "Must be a parent folder of the project",
        ));
    }
    Ok(expanded)
}

#[cfg(all(test, unix))]
mod tests {
    use std::{any::Any, time::Duration};

    use fs::FakeFs;
    use gpui::{
        AnyElement, App, Bounds, FocusHandle, Modifiers, MouseButton, Pixels, ScrollDelta,
        ScrollWheelEvent, Subscription, TestAppContext, TouchPhase, VisualTestContext, Window, div,
        point, px, size,
    };
    use parking_lot::Mutex;
    use project::Project;
    use ui_input::{ErasedEditor, ErasedEditorEvent};

    use crate::tests::init_test;

    use super::*;

    struct FakeEditor {
        text: Mutex<String>,
        focus_handle: FocusHandle,
    }

    impl FakeEditor {
        fn new(focus_handle: FocusHandle) -> Self {
            Self {
                text: Mutex::new(String::new()),
                focus_handle,
            }
        }
    }

    impl ErasedEditor for FakeEditor {
        fn text(&self, _: &App) -> String {
            self.text.lock().clone()
        }

        fn has_text(&self, _: &App) -> bool {
            !self.text.lock().is_empty()
        }

        fn set_text(&self, text: &str, _: &mut Window, _: &mut App) {
            *self.text.lock() = text.to_owned();
        }

        fn clear(&self, _: &mut Window, _: &mut App) {
            self.text.lock().clear();
        }

        fn set_placeholder_text(&self, _: &str, _: &mut Window, _: &mut App) {}

        fn move_selection_to_end(&self, _: &mut Window, _: &mut App) {}

        fn select_all(&self, _: &mut Window, _: &mut App) {}

        fn set_masked(&self, _: bool, _: &mut Window, _: &mut App) {}

        fn set_read_only(&self, _: bool, _: &mut App) {}

        fn set_multiline(&self, _: Option<usize>, _: &mut Window, _: &mut App) {}

        fn focus_handle(&self, _: &App) -> FocusHandle {
            self.focus_handle.clone()
        }

        fn subscribe(
            &self,
            _: Box<dyn FnMut(ErasedEditorEvent, &mut Window, &mut App) + 'static>,
            _: &mut Window,
            _: &mut App,
        ) -> Subscription {
            Subscription::new(|| {})
        }

        fn render(&self, _: &mut Window, _: &App) -> AnyElement {
            div().into_any_element()
        }

        fn as_any(&self) -> &dyn Any {
            self
        }
    }

    async fn open_security_modal<'a>(
        cx: &'a mut TestAppContext,
        paths: &[String],
    ) -> &'a mut VisualTestContext {
        init_test(cx);
        let fs = FakeFs::new(cx.executor());
        let project = Project::test(fs, [], cx).await;
        let worktree_store = project.read_with(cx, |project, _| project.worktree_store());
        let restricted_paths = paths
            .iter()
            .enumerate()
            .map(|(index, path)| {
                (
                    WorktreeId::from_usize(index + 1),
                    RestrictedPath {
                        abs_path: Arc::from(Path::new(path.as_str())),
                        is_file: false,
                        host: None,
                    },
                )
            })
            .collect::<HashMap<_, _>>();
        let (_, cx) = cx.add_window_view(move |window, cx| {
            let trust_path_input = cx.new(|cx| {
                let focus_handle = cx.focus_handle();
                InputField::with_editor(
                    Arc::new(FakeEditor::new(focus_handle)),
                    "Folder to trust",
                    window,
                    cx,
                )
            });
            SecurityModal {
                restricted_paths,
                home_dir: None,
                trust_parents: false,
                worktree_store: worktree_store.downgrade(),
                remote_host: None,
                focus_handle: cx.focus_handle(),
                project_list_scroll_handle: ScrollHandle::new(),
                body_scroll_handle: ScrollHandle::new(),
                trusted: None,
                trust_path_input,
            }
        });
        cx.simulate_resize(size(px(900.), px(700.)));
        cx.run_until_parked();
        cx
    }

    fn lowest_row(cx: &mut VisualTestContext) -> Bounds<Pixels> {
        cx.debug_bounds_with_prefix("security_path_row_")
            .into_iter()
            .map(|(_, bounds)| bounds)
            .reduce(|lowest, row| {
                if row.bottom() > lowest.bottom() {
                    row
                } else {
                    lowest
                }
            })
            .expect("rows are painted")
    }

    #[gpui::test]
    async fn a_low_window_keeps_the_answers_under_the_body(cx: &mut TestAppContext) {
        let paths = (0..3)
            .map(|index| format!("/projects/project-{index}"))
            .collect::<Vec<_>>();
        let cx = open_security_modal(cx, &paths).await;
        let height = px(360.);
        cx.simulate_resize(size(px(600.), height));
        cx.run_until_parked();

        let body = cx.debug_bounds("security_body").expect("the body is drawn");
        let dialog = cx
            .debug_bounds(ui::SurfaceKind::Dialog.debug_selector())
            .expect("the dialog is drawn");
        let footer = px(52.);
        assert!(
            body.bottom() + footer <= dialog.bottom(),
            "{body:?} {dialog:?}"
        );
    }

    #[gpui::test]
    async fn the_wheel_brings_the_last_restricted_path_into_view(cx: &mut TestAppContext) {
        let paths = (0..10)
            .map(|index| format!("/projects/project-{index:02}"))
            .collect::<Vec<_>>();
        let cx = open_security_modal(cx, &paths).await;
        let list = cx
            .debug_bounds("security_paths")
            .expect("the list is painted");
        assert!(
            lowest_row(cx).bottom() > list.bottom() + px(0.5),
            "more rows are listed than fit"
        );
        cx.simulate_event(ScrollWheelEvent {
            position: list.center(),
            delta: ScrollDelta::Pixels(point(px(0.), px(-1000.))),
            modifiers: Modifiers::none(),
            touch_phase: TouchPhase::Moved,
        });
        cx.run_until_parked();
        let last = lowest_row(cx);
        assert!(
            last.bottom() <= list.bottom() + px(0.5),
            "the wheel brings the last row into view: {last:?} vs {list:?}"
        );
        assert!(
            last.top() >= list.top() - px(0.5),
            "the last row is fully visible: {last:?} vs {list:?}"
        );
    }

    #[gpui::test]
    async fn a_cut_off_restricted_path_shows_its_full_path_in_a_tooltip(cx: &mut TestAppContext) {
        let full_path =
            "/Users/someone/workspace/an-extremely-long-project-name-that-is-cut-off-in-the-row";
        let cx = open_security_modal(cx, &[full_path.to_string()]).await;
        let row = cx
            .debug_bounds("security_path_row_1")
            .expect("the row is painted");
        let outside = point(px(1.), px(1.));
        for position in [outside, row.center()] {
            cx.simulate_mouse_move(position, None::<MouseButton>, Modifiers::none());
            cx.run_until_parked();
        }
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
        let tooltip_selector = format!("security_path_tooltip_{full_path}");
        assert!(
            cx.debug_bounds_with_prefix(&tooltip_selector)
                .iter()
                .any(|(painted, _)| painted == &tooltip_selector),
            "the tooltip shows the full path"
        );
    }

    #[test]
    fn accepts_ancestor_or_equal() {
        let project = Path::new("/Users/me/dev/delta/wt/t1");
        let style = PathStyle::Unix;
        assert_eq!(
            validate_trust_scope("/Users/me/dev/delta/wt", project, None, style).unwrap(),
            PathBuf::from("/Users/me/dev/delta/wt"),
        );
        // Equal to the project itself is allowed.
        assert_eq!(
            validate_trust_scope("/Users/me/dev/delta/wt/t1", project, None, style).unwrap(),
            PathBuf::from("/Users/me/dev/delta/wt/t1"),
        );
        // A distant ancestor is allowed.
        assert!(validate_trust_scope("/Users/me/dev", project, None, style).is_ok());
    }

    #[test]
    fn rejects_non_ancestor_relative_or_empty() {
        let project = Path::new("/Users/me/dev/delta/wt/t1");
        let style = PathStyle::Unix;
        assert!(validate_trust_scope("/Users/other", project, None, style).is_err());
        assert!(validate_trust_scope("relative/path", project, None, style).is_err());
        assert!(validate_trust_scope("   ", project, None, style).is_err());
        // Deeper than the project is not an ancestor.
        assert!(
            validate_trust_scope("/Users/me/dev/delta/wt/t1/sub", project, None, style).is_err()
        );
    }

    #[test]
    fn expands_leading_tilde() {
        let home = Path::new("/Users/me");
        let project = Path::new("/Users/me/dev/wt/t1");
        let style = PathStyle::Unix;
        assert_eq!(
            validate_trust_scope("~/dev/wt", project, Some(home), style).unwrap(),
            PathBuf::from("/Users/me/dev/wt"),
        );
        assert_eq!(
            validate_trust_scope("~", project, Some(home), style).unwrap(),
            PathBuf::from("/Users/me"),
        );
    }
}
