use super::changes_view::{PathMenuRequest, extend_inspector_path_menu};
use super::messages::message;
use super::*;
use editor::{
    Bias, Direction, HiddenDiffHunkRenderer, SelectionEffects, ToPoint as _, scroll::Autoscroll,
};
use gpui::WeakEntity;
use language::{Point, language_settings::SoftWrap};

struct DiffSyncWork {
    path: PathBuf,
    base: FileTabBase,
    revision: u64,
    editor_id: gpui::EntityId,
    editor_handle: gpui::WeakEntity<SplittableEditor>,
}

struct LoadedTabSync<'a> {
    index: usize,
    path: &'a Path,
    text_diff: &'a TextDiff,
    editor: &'a Entity<SplittableEditor>,
}

impl Inspector {
    pub(super) fn render_file(&self, tab: &FileTab, cx: &mut Context<Self>) -> AnyElement {
        let folder = tab
            .path
            .parent()
            .map(|parent| relative_path(parent, &self.session.directory))
            .filter(|folder| !folder.is_empty());
        let change = self
            .folder
            .changes
            .iter()
            .find(|change| change.diff.path.as_path() == tab.path.as_path());
        let editor = match &tab.content {
            FileContent::Loaded { editor, .. } => Some(editor),
            FileContent::Loading
            | FileContent::Image(_)
            | FileContent::Video(_)
            | FileContent::Failed(_) => None,
        };
        let actions = self.file_header_actions(tab, change.is_some(), editor, cx);
        let counts = change.and_then(|change| change.counts().lines());
        let title = h_flex()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .items_center()
            .gap(px(8.))
            .child(file_icon(&tab.path, cx))
            .child(
                div()
                    .debug_selector(|| "inspector-file-name".into())
                    .min_w_0()
                    .flex_shrink(1.)
                    .overflow_hidden()
                    .child(
                        Label::new(file_name(&tab.path))
                            .size(LabelSize::Default)
                            .truncate(),
                    ),
            )
            .when_some(folder, |this, folder| {
                this.child(
                    div()
                        .debug_selector(|| "inspector-file-folder".into())
                        .min_w_0()
                        .flex_shrink(1000.)
                        .overflow_hidden()
                        .child(
                            Label::new(folder)
                                .size(LabelSize::Small)
                                .color(Color::Placeholder)
                                .truncate(),
                        ),
                )
            })
            .child(div().flex_1().min_w_0())
            .children(counts.map(|(added, removed)| {
                div()
                    .min_w_0()
                    .flex_shrink(100.)
                    .overflow_hidden()
                    .child(line_counts(added, removed))
            }));
        let header = h_flex()
            .debug_selector(|| "inspector-file-header".into())
            .w_full()
            .min_w_0()
            .flex_none()
            .h(LIST_ROW_HEIGHT)
            .pl(px(16.))
            .pr(px(8.))
            .items_center()
            .gap(px(8.))
            .child(title)
            .child(actions);
        let body = match &tab.content {
            FileContent::Loading => div()
                .size_full()
                .when(self.open_tabs.loading.placeholder_visible(), |this| {
                    this.child(loading_message("Loading…"))
                })
                .into_any_element(),
            FileContent::Failed(error) => div()
                .size_full()
                .child(message(error.clone()))
                .into_any_element(),
            FileContent::Loaded { editor, .. } => {
                div().size_full().child(editor.clone()).into_any_element()
            }
            FileContent::Image(view) => div().size_full().child(view.clone()).into_any_element(),
            FileContent::Video(view) => div().size_full().child(view.clone()).into_any_element(),
        };
        v_flex()
            .w_full()
            .min_w_0()
            .min_h_0()
            .size_full()
            .overflow_hidden()
            .child(header)
            .child(
                div()
                    .debug_selector(|| "inspector-file-body".into())
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .overflow_hidden()
                    .child(body),
            )
            .into_any_element()
    }

    fn file_header_actions(
        &self,
        tab: &FileTab,
        is_changed: bool,
        editor: Option<&Entity<SplittableEditor>>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let copy_path = tab.path.clone();
        let flint_path = tab.path.clone();
        let mut actions = h_flex().flex_none().items_center().gap(px(2.));
        if is_changed && let Some(editor) = editor {
            actions = actions
                .child(div().flex_none().child(self.change_controls(editor, cx)))
                .child(
                    div()
                        .flex_none()
                        .child(self.diff_style_controls(editor, cx)),
                );
        }
        actions
            .child(
                h_flex()
                    .flex_none()
                    .gap(px(2.))
                    .child(named(
                        "inspector-copy-path",
                        IconButton::new("inspector-copy-path", IconName::Copy)
                            .shape(IconButtonShape::Square)
                            .icon_size(IconSize::Small)
                            .icon_color(Color::Muted)
                            .tooltip(Tooltip::text("Copy Path"))
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    copy_path.to_string_lossy().into_owned(),
                                ));
                            })),
                    ))
                    .child(named(
                        "inspector-open-in-flint",
                        IconButton::new("inspector-open-in-flint", IconName::ArrowUpRight)
                            .shape(IconButtonShape::Square)
                            .icon_size(IconSize::Small)
                            .icon_color(Color::Muted)
                            .tooltip(Tooltip::text("Open in Flint"))
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(InspectorEvent::OpenInFlint(flint_path.clone(), None));
                            })),
                    )),
            )
            .into_any_element()
    }

    pub(super) fn sync_file_diffs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for index in 0..self.open_tabs.tabs.len() {
            let Some(path) = self.open_tabs.tabs.get(index).map(|tab| tab.path.clone()) else {
                continue;
            };
            if self.sync_deleted_tab(index, &path, window, cx) {
                continue;
            }
            let loaded = match self.open_tabs.tabs.get(index) {
                Some(tab) => match &tab.content {
                    FileContent::Loaded { text_diff, editor } => {
                        Some((text_diff.clone(), editor.clone()))
                    }
                    _ => None,
                },
                None => None,
            };
            let Some((text_diff, editor)) = loaded else {
                continue;
            };
            self.sync_loaded_tab(
                LoadedTabSync {
                    index,
                    path: &path,
                    text_diff: &text_diff,
                    editor: &editor,
                },
                window,
                cx,
            );
        }
    }

    fn sync_deleted_tab(
        &mut self,
        index: usize,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(tab) = self.open_tabs.tabs.get(index) else {
            return true;
        };
        if !tab.is_deleted {
            return false;
        }
        let change = self
            .folder
            .changes
            .iter()
            .find(|change| change.diff.path.as_path() == path);
        let note = change.and_then(deleted_note);
        let has_change = change.is_some();
        if let Some(note) = note {
            self.fail_tab(index, path, SharedString::from(note), cx);
            return true;
        }
        if !has_change {
            self.fail_tab(
                index,
                path,
                SharedString::new_static("The file no longer exists."),
                cx,
            );
            return true;
        }
        if !matches!(
            &tab.content,
            FileContent::Loaded { .. } | FileContent::Loading
        ) {
            self.read_file_again(path, window, cx);
            return true;
        }
        false
    }

    fn fail_tab(
        &mut self,
        index: usize,
        path: &Path,
        failure: SharedString,
        cx: &mut Context<Self>,
    ) {
        let already_shown = self.open_tabs.tabs.get(index).is_some_and(
            |tab| matches!(&tab.content, FileContent::Failed(error) if error == &failure),
        );
        if !already_shown {
            self.set_content(path, FileContent::Failed(failure), cx);
        }
    }

    fn sync_loaded_tab(
        &mut self,
        sync: LoadedTabSync<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let LoadedTabSync {
            index,
            path,
            text_diff,
            editor,
        } = sync;
        let Some(tab) = self.open_tabs.tabs.get(index) else {
            return;
        };
        let base = desired_file_base(&self.folder.changes, path)
            .or_else(|| tab.synced_base.clone())
            .unwrap_or(FileTabBase::Text);
        let revision = tab.text_revision;
        if tab.synced_base.as_ref() == Some(&base) && tab.synced_text == revision {
            if tab.place.is_some() {
                self.apply_file_place(path, window, cx);
            }
            return;
        }
        let has_entry = self
            .folder
            .changes
            .iter()
            .any(|change| change.diff.path.as_path() == path);
        let buffer = text_diff.buffer.clone();
        let base_text = base_text(&base, &buffer, cx);
        let editor_id = editor.entity_id();
        let editor_handle = editor.downgrade();
        let editor = editor.clone();
        if has_entry {
            let multibuffer = editor.read(cx).rhs_editor().read(cx).buffer().clone();
            let buffer_id = buffer.read(cx).remote_id();
            let diff = text_diff.diff.clone();
            multibuffer.update(cx, |multibuffer, cx| {
                if multibuffer.diff_for(buffer_id).is_none() {
                    multibuffer.add_diff(diff, cx);
                }
            });
        }
        let work = DiffSyncWork {
            path: path.to_path_buf(),
            base,
            revision,
            editor_id,
            editor_handle,
        };
        let task = self.spawn_diff_sync(work, text_diff, base_text, window, cx);
        if let Some(tab) = self.open_tabs.tabs.get_mut(index) {
            tab._diff_sync = task;
        }
    }

    fn spawn_diff_sync(
        &mut self,
        work: DiffSyncWork,
        text_diff: &TextDiff,
        base_text: Option<Arc<str>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let DiffSyncWork {
            path,
            base,
            revision,
            editor_id,
            editor_handle,
        } = work;
        let set_base = text_diff.set_base_text(base_text, cx);
        cx.spawn_in(window, async move |this, cx| {
            set_base.await;
            this.update_in(cx, |this, window, cx| {
                let Some(index) = this.open_tabs.tabs.iter().position(|tab| tab.path == path)
                else {
                    return;
                };
                let Some(tab) = this.open_tabs.tabs.get(index) else {
                    return;
                };
                let same_editor = match &tab.content {
                    FileContent::Loaded { editor, .. } => editor.entity_id() == editor_id,
                    FileContent::Loading
                    | FileContent::Image(_)
                    | FileContent::Video(_)
                    | FileContent::Failed(_) => false,
                };
                if !same_editor {
                    return;
                }
                if let Some(tab) = this.open_tabs.tabs.get_mut(index) {
                    tab.synced_base = Some(base.clone());
                    tab.synced_text = revision;
                }
                if let Some(editor) = editor_handle.upgrade() {
                    editor.update(cx, |editor, cx| editor.update_split(window, cx));
                    let inspector = cx.weak_entity();
                    configure_file_editor_sides(&editor, &path, inspector, cx);
                }
                this.apply_file_place(&path, window, cx);
            })
            .log_err();
        })
    }

    pub(super) fn apply_file_place(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pending = self
            .folder
            .changes
            .iter()
            .find(|change| change.diff.path.as_path() == path)
            .is_some_and(|change| change.state == DiffState::Pending);
        let Some(tab) = self.open_tabs.tabs.iter_mut().find(|tab| tab.path == path) else {
            return;
        };
        let Some(place) = tab.place else {
            return;
        };
        if pending && matches!(place, FileTabPlace::FirstChange) {
            return;
        }
        let Some(place) = tab.place.take() else {
            return;
        };
        let FileContent::Loaded { editor, .. } = &tab.content else {
            tab.place = Some(place);
            return;
        };
        let editor = editor.clone();
        apply_place_to_editor(&editor, place, window, cx);
    }
}

pub(super) fn base_text(base: &FileTabBase, buffer: &Entity<Buffer>, cx: &App) -> Option<Arc<str>> {
    match base {
        FileTabBase::Text => Some(Arc::from(buffer.read(cx).text())),
        FileTabBase::Committed(diff) => diff.old_text.as_deref().map(Arc::from),
    }
}

pub(super) fn deleted_note(change: &ChangedFile) -> Option<String> {
    if let [DiffLine::Hunk(note)] = change.lines.as_ref()
        && !note.starts_with("@@")
    {
        return Some(note.clone());
    }
    if !change.lines.is_empty() {
        return None;
    }
    match change.state {
        DiffState::Pending => Some("Comparing…".to_string()),
        DiffState::TooLarge => Some("Too large to compare line by line".to_string()),
        DiffState::Ready => None,
    }
}

pub(super) fn desired_file_base(changes: &[ChangedFile], path: &Path) -> Option<FileTabBase> {
    let Some(change) = changes
        .iter()
        .find(|change| change.diff.path.as_path() == path)
    else {
        return Some(FileTabBase::Text);
    };
    let has_note = matches!(change.lines.as_ref(), [DiffLine::Hunk(_)]);
    match change.state {
        DiffState::Pending => None,
        DiffState::Ready if !has_note => Some(FileTabBase::Committed(change.diff.clone())),
        DiffState::Ready | DiffState::TooLarge => Some(FileTabBase::Text),
    }
}

fn apply_place_to_editor(
    editor: &Entity<SplittableEditor>,
    place: FileTabPlace,
    window: &mut Window,
    cx: &mut App,
) {
    let rhs_editor = editor.read(cx).rhs_editor().clone();
    match place {
        FileTabPlace::FirstChange => {
            rhs_editor.update(cx, |editor, cx| {
                let snapshot = editor.snapshot(window, cx);
                let position = editor
                    .selections
                    .newest::<Point>(&snapshot.display_snapshot)
                    .head();
                if position != Point::zero() || editor.scroll_position(cx).y != 0. {
                    return;
                }
                if snapshot.buffer_snapshot().diff_hunks().next().is_none() {
                    return;
                }
                editor.go_to_hunk_before_or_after_position(
                    &snapshot,
                    Point::zero(),
                    Direction::Next,
                    true,
                    window,
                    cx,
                );
            });
        }
        FileTabPlace::Row(row) => {
            let multibuffer = rhs_editor.read(cx).buffer().clone();
            let Some(buffer) = multibuffer.read(cx).as_singleton() else {
                return;
            };
            let buffer_point = buffer
                .read(cx)
                .snapshot()
                .clip_point(Point::new(row, 0), Bias::Left);
            let point = {
                let multibuffer = multibuffer.read(cx);
                let Some(anchor) = multibuffer.buffer_point_to_anchor(&buffer, buffer_point, cx)
                else {
                    return;
                };
                anchor.to_point(&multibuffer.snapshot(cx))
            };
            rhs_editor.update(cx, |editor, cx| {
                editor.change_selections(
                    SelectionEffects::scroll(Autoscroll::center()),
                    window,
                    cx,
                    |selections| {
                        selections.select_ranges([point..point]);
                    },
                );
            });
        }
    }
}

pub(super) fn configure_file_editor_sides(
    editor: &Entity<SplittableEditor>,
    path: &Path,
    inspector: WeakEntity<Inspector>,
    cx: &mut App,
) {
    let (rhs_editor, lhs_editor) = {
        let editor = editor.read(cx);
        (editor.rhs_editor().clone(), editor.lhs_editor().cloned())
    };
    configure_file_editor(&rhs_editor, path, inspector.clone(), cx);
    if let Some(lhs_editor) = lhs_editor {
        configure_file_editor(&lhs_editor, path, inspector, cx);
    }
}

pub(super) fn configure_file_editor(
    editor: &Entity<Editor>,
    path: &Path,
    inspector: WeakEntity<Inspector>,
    cx: &mut App,
) {
    let path = path.to_path_buf();
    editor.update(cx, |editor, cx| {
        editor.set_read_only(true);
        editor.set_input_enabled(false);
        editor.disable_inline_diagnostics();
        editor.disable_diagnostics(cx);
        editor.set_show_gutter(true, cx);
        editor.set_show_line_numbers(true, cx);
        editor.set_show_breakpoints(false, cx);
        editor.set_show_bookmarks(false, cx);
        editor.set_show_code_actions(false, cx);
        editor.set_show_wrap_guides(false, cx);
        editor.set_show_indent_guides(false, cx);
        editor.set_soft_wrap_mode(SoftWrap::EditorWidth, cx);
        editor.set_allow_git_diff_scrollbar_markers(true, cx);
        let menu_path = path.clone();
        let menu_inspector = inspector.clone();
        editor.set_custom_context_menu(move |editor, point, window, cx| {
            let snapshot = editor.display_snapshot(cx);
            let point = snapshot.display_point_to_point(point, Bias::Right);
            let line = snapshot
                .buffer_snapshot()
                .point_to_buffer_point(point)
                .map_or(1, |(_, buffer_point)| buffer_point.row + 1);
            let has_selection = editor.has_non_empty_selection(&snapshot);
            let focus = editor.focus_handle(cx);
            let path = menu_path.clone();
            let inspector = menu_inspector.clone();
            Some(ContextMenu::build(window, cx, move |menu, _, cx| {
                let menu = menu
                    .context(focus.clone())
                    .action_disabled_when(!has_selection, "Copy", Box::new(editor::actions::Copy))
                    .separator();
                extend_inspector_path_menu(
                    menu,
                    PathMenuRequest {
                        path: &path,
                        inspector: &inspector,
                        include_copy_path: true,
                        row: Some(line),
                    },
                    cx,
                )
            }))
        });
    });
}

pub(super) fn setup_file_editor(
    editor: &Entity<SplittableEditor>,
    path: &Path,
    inspector: WeakEntity<Inspector>,
    cx: &mut App,
) {
    let rhs_editor = editor.read(cx).rhs_editor().clone();
    configure_file_editor(&rhs_editor, path, inspector, cx);
    editor.update(cx, |editor, cx| {
        editor.set_diff_hunk_renderer(Some(Arc::new(HiddenDiffHunkRenderer)), cx);
    });
}
