use editor::{
    DiffStyleControls, Direction, SplittableEditor,
    actions::{FoldAll, GoToHunk, GoToPreviousHunk, UnfoldAll},
};
use gpui::EntityId;
use language::{BufferId, Point};
use search::{
    BufferSearchBar,
    buffer_search::{DivRegistrar, Event as BufferSearchEvent},
};
use workspace::ToolbarItemView as _;

use super::*;

pub(super) struct PanelToolbar {
    pub(super) search_bar: Entity<BufferSearchBar>,
    pub(super) commit_button: Entity<super::commit_button::CommitButton>,
    shown_editor: Option<EntityId>,
    _subscriptions: Vec<Subscription>,
}

fn search_bar_of<'a, 'b>(
    inspector: &'a Inspector,
    _: &'a mut Window,
    _: &mut Context<'b, Inspector>,
) -> Option<Entity<BufferSearchBar>> {
    Some(inspector.toolbar.search_bar.clone())
}

impl PanelToolbar {
    pub(super) fn new(
        language_registry: Option<Arc<LanguageRegistry>>,
        thread: Entity<crate::thread::AgentThread>,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) -> Self {
        let search_bar: Entity<BufferSearchBar> =
            cx.new(|cx| BufferSearchBar::new(language_registry, window, cx));
        search_bar.update(cx, |search_bar, cx| {
            search_bar.set_host_provides_diff_controls(true, cx);
        });
        let inspector = cx.entity();
        let subscriptions = vec![
            cx.observe_in(&inspector, window, |inspector, _, window, cx| {
                inspector.sync_toolbar(window, cx);
            }),
            cx.subscribe_in(&search_bar, window, |_, _, _: &BufferSearchEvent, _, cx| {
                cx.notify()
            }),
        ];
        cx.defer_in(window, |inspector, window, cx| {
            inspector.sync_toolbar(window, cx);
        });
        let commit_button =
            cx.new(|cx| super::commit_button::CommitButton::new(thread.clone(), cx));
        Self {
            search_bar,
            commit_button,
            shown_editor: None,
            _subscriptions: subscriptions,
        }
    }

    pub(super) fn set_commit_state(
        &self,
        state: crate::folder_changes::following::SessionCommitState,
        cx: &mut gpui::App,
    ) {
        self.commit_button
            .update(cx, |button, cx| button.set_session_state(state, cx));
    }

    pub(super) fn is_searching(&self, cx: &App) -> bool {
        !self.search_bar.read(cx).is_dismissed()
    }
}

impl Inspector {
    pub(crate) fn set_commit_state(
        &self,
        state: crate::folder_changes::following::SessionCommitState,
        cx: &mut App,
    ) {
        self.toolbar.set_commit_state(state, cx);
    }

    pub(super) fn shown_editor(&self, cx: &App) -> Option<Entity<SplittableEditor>> {
        if let Some(shown_file) = &self.active_file {
            let tab = self.tabs.iter().find(|tab| &tab.path == shown_file)?;
            match &tab.content {
                FileContent::Loaded { editor, .. } => Some(editor.clone()),
                FileContent::Loading
                | FileContent::Image(_)
                | FileContent::Video(_)
                | FileContent::Failed(_) => None,
            }
        } else {
            Some(self.changes_view.read(cx).editor().clone())
        }
    }

    pub(super) fn sync_toolbar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown_editor = self.shown_editor(cx);
        let shown_editor_id = shown_editor.as_ref().map(|editor| editor.entity_id());
        if shown_editor_id == self.toolbar.shown_editor {
            return;
        }
        self.toolbar.shown_editor = shown_editor_id;
        let search_bar = self.toolbar.search_bar.clone();
        search_bar.update(cx, |search_bar, cx| match &shown_editor {
            Some(editor) => {
                search_bar.set_active_pane_item(Some(editor), window, cx);
            }
            None => {
                search_bar.set_active_pane_item(None, window, cx);
            }
        });
    }

    pub(super) fn render_search_row(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.toolbar.is_searching(cx) {
            return None;
        }
        Some(
            div()
                .debug_selector(|| "inspector-search-row".into())
                .flex_none()
                .w_full()
                .min_w_0()
                .px(SIDEBAR_INSET)
                .pb(SIDEBAR_INSET)
                .child(self.toolbar.search_bar.clone())
                .into_any_element(),
        )
    }

    pub(super) fn with_search_actions(&self, panel: Div, cx: &mut Context<Self>) -> Div {
        let mut registrar = DivRegistrar::new(search_bar_of, cx);
        BufferSearchBar::register(&mut registrar);
        registrar.into_div().child(panel)
    }

    fn go_to_change(
        &mut self,
        editor: &Entity<SplittableEditor>,
        direction: Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rhs_editor = editor.read(cx).rhs_editor().clone();
        rhs_editor.update(cx, |rhs_editor, cx| {
            let snapshot = rhs_editor.snapshot(window, cx);
            let position = rhs_editor
                .selections
                .newest::<Point>(&snapshot.display_snapshot)
                .head();
            if let Some(buffer_id) = hunk_buffer_in_direction(&snapshot, position, direction) {
                rhs_editor.unfold_buffer(buffer_id, cx);
            }
            let snapshot = rhs_editor.snapshot(window, cx);
            let position = rhs_editor
                .selections
                .newest::<Point>(&snapshot.display_snapshot)
                .head();
            rhs_editor.go_to_hunk_before_or_after_position(
                &snapshot, position, direction, true, window, cx,
            );
        });
    }

    pub(super) fn change_controls(
        &self,
        editor: &Entity<SplittableEditor>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rhs_editor = editor.read(cx).rhs_editor().clone();
        let focus_handle = rhs_editor.focus_handle(cx);
        h_flex()
            .flex_none()
            .gap(px(2.))
            .child(named(
                "inspector-previous-change",
                IconButton::new("inspector-previous-change", IconName::ArrowUp)
                    .shape(IconButtonShape::Square)
                    .icon_size(IconSize::Small)
                    .icon_color(Color::Muted)
                    .tooltip(Tooltip::for_action_title_in(
                        "Previous Change",
                        &GoToPreviousHunk,
                        &focus_handle,
                    ))
                    .on_click(cx.listener({
                        let editor = editor.clone();
                        move |this, _, window, cx| {
                            this.go_to_change(&editor, Direction::Prev, window, cx);
                        }
                    })),
            ))
            .child(named(
                "inspector-next-change",
                IconButton::new("inspector-next-change", IconName::ArrowDown)
                    .shape(IconButtonShape::Square)
                    .icon_size(IconSize::Small)
                    .icon_color(Color::Muted)
                    .tooltip(Tooltip::for_action_title_in(
                        "Next Change",
                        &GoToHunk,
                        &focus_handle,
                    ))
                    .on_click(cx.listener({
                        let editor = editor.clone();
                        move |this, _, window, cx| {
                            this.go_to_change(&editor, Direction::Next, window, cx);
                        }
                    })),
            ))
            .into_any_element()
    }

    pub(super) fn diff_style_controls(
        &self,
        editor: &Entity<SplittableEditor>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rhs_editor = editor.read(cx).rhs_editor().clone();
        let shows_headers = rhs_editor
            .read(cx)
            .buffer()
            .read(cx)
            .snapshot(cx)
            .show_headers();
        let toggle_all = shows_headers.then(|| {
            let folded = rhs_editor.read(cx).has_any_buffer_folded(cx);
            let (icon, title) = if folded {
                (IconName::ChevronUpDown, "Expand All")
            } else {
                (IconName::ChevronDownUp, "Collapse All")
            };
            let editor = editor.clone();
            named(
                "inspector-toggle-all-changes",
                IconButton::new("inspector-toggle-all-changes", icon)
                    .shape(IconButtonShape::Square)
                    .icon_size(IconSize::Small)
                    .icon_color(Color::Muted)
                    .tooltip(Tooltip::text(title))
                    .on_click(cx.listener(move |_, _, window, cx| {
                        let rhs_editor = editor.read(cx).rhs_editor().clone();
                        rhs_editor.update(cx, |rhs_editor, cx| {
                            if rhs_editor.has_any_buffer_folded(cx) {
                                rhs_editor.unfold_all(&UnfoldAll, window, cx);
                            } else {
                                rhs_editor.fold_all(&FoldAll, window, cx);
                            }
                        });
                        cx.notify();
                    })),
            )
        });
        h_flex()
            .flex_none()
            .gap(px(2.))
            .when_some(toggle_all, |this, button| this.child(button))
            .child(DiffStyleControls::new(editor.clone()))
            .into_any_element()
    }
}

fn hunk_buffer_in_direction(
    snapshot: &editor::EditorSnapshot,
    position: Point,
    direction: Direction,
) -> Option<BufferId> {
    let buffer_snapshot = snapshot.buffer_snapshot();
    match direction {
        Direction::Next => buffer_snapshot
            .diff_hunks_in_range(position..buffer_snapshot.max_point())
            .find(|hunk| hunk.row_range.start.0 > position.row)
            .or_else(|| {
                buffer_snapshot
                    .diff_hunks_in_range(Point::zero()..position)
                    .find(|hunk| hunk.row_range.end.0 < position.row)
            })
            .map(|hunk| hunk.buffer_id),
        Direction::Prev => buffer_snapshot
            .diff_hunks()
            .filter(|hunk| hunk.row_range.end.0 < position.row)
            .last()
            .or_else(|| buffer_snapshot.diff_hunks().last())
            .map(|hunk| hunk.buffer_id),
    }
}
