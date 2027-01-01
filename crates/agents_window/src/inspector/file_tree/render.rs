use crate::inspector::file_actions::ActionParts;
use std::ops::Range;

use gpui::{
    AnyElement, App, Context, DismissEvent, DragMoveEvent, Empty, MouseButton, MouseUpEvent,
    Pixels, Render, SharedString, Window, deferred, px,
};
use ui::{
    CloseButton, CloseButtonSize, ContextMenu, ContextMenuEntry, HighlightedLabel, IconButton,
    IconName, IconPosition, IndentGuideColors, ListItem, PopoverMenu, ResizeHandle, Tooltip,
    tab_row_button,
};

use crate::sidebar::search_field;
use crate::thread_view::named;

use super::interactions::{
    RowAppearance, RowEnd, RowFinish, RowFlags, WrapRow, attach_row_end, collapse_all,
    row_click_handler, row_end_slot, wrap_tree_row,
};
use super::*;

const TREE_COUNTS_MIN_WIDTH: f32 = 240.;
const TREE_HEADER_MIN_WIDTH: f32 = 128.;

/// What the panel hands the tree for drawing: the change set, the files and
/// the panel's own state. Everything else the rows read stays in the tree.
pub(in crate::inspector) struct TreePaint {
    pub(in crate::inspector) changes: Rc<[ChangedFile]>,
    pub(in crate::inspector) directory: PathBuf,
    pub(in crate::inspector) fs: Arc<dyn Fs>,
    pub(in crate::inspector) active_file: Option<PathBuf>,
    pub(in crate::inspector) open_menu: Option<WeakEntity<ContextMenu>>,
    pub(in crate::inspector) changes_view: Entity<ChangesView>,
    pub(in crate::inspector) placeholder_visible: bool,
    pub(in crate::inspector) sizing: TreeSizing,
    pub(in crate::inspector) editing: TreeEditing,
}

/// The width the tree draws with.
pub(in crate::inspector) struct TreeSizing {
    pub(in crate::inspector) width: Pixels,
}

/// The in-progress rename, when there is one.
#[derive(Clone)]
pub(in crate::inspector) struct TreeEditing {
    pub(in crate::inspector) name_edit:
        Option<crate::inspector::file_actions::name_field::NameEdit>,
    pub(in crate::inspector) name_editor: Entity<Editor>,
    pub(in crate::inspector) validation:
        crate::inspector::file_actions::name_field::ValidationState,
}

#[derive(Clone)]
struct DraggedTreeEdge;

impl Render for DraggedTreeEdge {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

impl FileTree {
    pub(in crate::inspector) fn render(
        &mut self,
        paint: &TreePaint,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) -> AnyElement {
        let rows = self.tree_rows(&paint.changes, paint.editing.name_edit.as_ref());
        let show_counts = paint.sizing.width >= px(TREE_COUNTS_MIN_WIDTH);
        let header = self.render_header(paint, window, cx);
        let panel = div()
            .id("inspector-tree-panel")
            .debug_selector(|| "inspector-tree-panel".into())
            .relative()
            .flex_none()
            .h_full()
            .w(paint.sizing.width)
            .key_context(self.key_context(window, cx, paint.editing.name_edit.is_some()))
            .track_focus(&self.focus_handle)
            .on_drag_move(cx.listener(
                |this, event: &DragMoveEvent<DraggedTreeEdge>, window, cx| {
                    let width = super::size::clamped_tree_width(
                        event.bounds.right() - event.event.position.x,
                        this.width(window),
                    );
                    crate::inspector::file_tree::set_tree_width(Some(width), cx);
                },
            ));
        let panel = super::interactions::bind_tree_actions(panel, cx);
        let rows_for_list = rows.clone();
        let list = uniform_list("inspector-tree-rows", rows_for_list.len(), {
            let paint = paint.clone_shallow();
            cx.processor(move |this, range: Range<usize>, _, cx| {
                rows_for_list
                    .get(range)
                    .unwrap_or_default()
                    .iter()
                    .map(|row| {
                        RowPainter {
                            tree: &this.file_tree,
                            paint: &paint,
                        }
                        .render_row(row, show_counts, cx)
                    })
                    .collect::<Vec<_>>()
            })
        })
        .track_scroll(&self.display.scroll_handle())
        .size_full()
        .pt(px(8.))
        .pb(px(8.));
        let list = if self.settings.show_indent_guides() {
            let rows_for_indent = rows;
            list.with_decoration(
                ui::indent_guides(ui::TREE_INDENT, IndentGuideColors::panel(cx))
                    .with_left_offset(ui::LIST_ITEM_INDENT_GUIDE_LEFT_OFFSET - px(2.))
                    .with_compute_indents_fn(cx.entity(), move |_, range: Range<usize>, _, _| {
                        range
                            .map(|index| rows_for_indent.get(index).map_or(0, TreeRow::depth))
                            .collect()
                    }),
            )
        } else {
            list
        };
        let panel = panel
            .child(
                v_flex()
                    .w_full()
                    .h_full()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .child(header)
                    .child(
                        div()
                            .debug_selector(|| "inspector-tree".into())
                            .w_full()
                            .min_w_0()
                            .flex_1()
                            .min_h_0()
                            .child(list.into_any_element()),
                    ),
            )
            .child(self.render_resize_handle(cx));
        let tree = div()
            .flex_none()
            .h_full()
            .w(paint.sizing.width)
            .child(panel);
        with_file_actions(tree, cx).into_any_element()
    }

    fn render_header(
        &self,
        paint: &TreePaint,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) -> AnyElement {
        let clear = CloseButton::new("inspector-clear-filter", CloseButtonSize::Inline)
            .aria_label("Clear search")
            .tooltip(Tooltip::text("Clear Search"))
            .on_click(cx.listener(|this, _, window, cx| {
                this.file_tree
                    .filter
                    .clear(&mut this.file_tree.selection, window, cx)
            }));
        let hide = CloseButton::new("inspector-hide-tree", CloseButtonSize::Inline)
            .aria_label("Hide Files")
            .tooltip(Tooltip::text("Hide Files"))
            .on_click(cx.listener(|this, _, window, cx| {
                let focus = this.focus_handle.clone();
                this.file_tree.hide_tree(&focus, window, cx)
            }));
        let filter = search_field(&self.filter.editor, Some(clear), window, cx).w_full();
        let changed_only = self.settings.is_changed_only();
        let has_opened = paint.active_file.is_some();
        let narrow = paint.sizing.width < px(TREE_HEADER_MIN_WIDTH);
        let mut buttons = h_flex()
            .flex_none()
            .w_full()
            .min_w_0()
            .h(LIST_ROW_HEIGHT)
            .items_center()
            .gap(px(2.))
            .child(
                div().flex_1().min_w_0().pl(px(4.)).child(
                    Label::new("Files")
                        .size(LabelSize::Default)
                        .color(Color::Muted)
                        .truncate(),
                ),
            );
        if narrow {
            let paint = paint.clone_shallow();
            let inspector = cx.weak_entity();
            buttons = buttons.child(
                div()
                    .flex_none()
                    .debug_selector(|| "inspector-tree-more".into())
                    .child(
                        PopoverMenu::new("inspector-tree-more-menu")
                            .menu(move |window, cx| {
                                inspector
                                    .update(cx, |this, cx| {
                                        tree_header_menu(&mut this.file_tree, &paint, window, cx)
                                    })
                                    .log_err()
                            })
                            .trigger_with_tooltip(
                                tab_row_button(
                                    IconButton::new("inspector-tree-more", IconName::Ellipsis)
                                        .icon_size(IconSize::Small)
                                        .icon_color(Color::Muted)
                                        .aria_label("More"),
                                    cx,
                                ),
                                Tooltip::text("More"),
                            )
                            .anchor(gpui::Anchor::TopRight),
                    ),
            );
        } else {
            buttons = buttons
                .child(tree_header_button(
                    "inspector-changed-only",
                    IconButton::new("inspector-changed-only", IconName::Diff)
                        .icon_size(IconSize::Small)
                        .icon_color(Color::Muted)
                        .toggle_state(changed_only)
                        .tooltip(Tooltip::text("Changed Files Only"))
                        .on_click(
                            cx.listener(|this, _, _, cx| this.file_tree.toggle_changed_only(cx)),
                        ),
                    cx,
                ))
                .child(tree_header_button(
                    "inspector-select-opened-file",
                    IconButton::new("inspector-select-opened-file", IconName::Locate)
                        .icon_size(IconSize::Small)
                        .icon_color(Color::Muted)
                        .disabled(!has_opened)
                        .tooltip(Tooltip::text("Select Opened File"))
                        .on_click({
                            let paint = paint.clone_shallow();
                            cx.listener(move |this, _, window, cx| {
                                this.file_tree.select_opened_file(&paint, window, cx)
                            })
                        }),
                    cx,
                ))
                .child(tree_header_button(
                    "inspector-collapse-all-folders",
                    IconButton::new("inspector-collapse-all-folders", IconName::CollapseAll)
                        .icon_size(IconSize::Small)
                        .icon_color(Color::Muted)
                        .tooltip(Tooltip::text("Collapse All"))
                        .on_click(cx.listener(|this, _, _window, cx| collapse_all(this, cx))),
                    cx,
                ));
        }
        buttons = buttons.child(
            div()
                .flex_none()
                .debug_selector(|| "inspector-hide-tree".into())
                .child(hide),
        );
        v_flex()
            .flex_none()
            .w_full()
            .min_w_0()
            .px(px(8.))
            .child(buttons)
            .child(
                div()
                    .debug_selector(|| "inspector-filter".into())
                    .w_full()
                    .min_w_0()
                    .child(filter),
            )
            .into_any_element()
    }

    fn render_resize_handle(&self, cx: &mut Context<Inspector>) -> AnyElement {
        deferred(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(-(ResizeHandle::GRAB_WIDTH / 2.))
                .child(
                    ResizeHandle::between_columns("inspector-tree-resize-handle")
                        .debug_selector(|| "inspector-tree-resize-handle".into())
                        .on_drag(DraggedTreeEdge, |dragged, _, _, cx| {
                            cx.stop_propagation();
                            cx.new(|_| dragged.clone())
                        })
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(|_this, event: &MouseUpEvent, _, cx| {
                                if event.click_count == 2 {
                                    crate::inspector::file_tree::set_tree_width(None, cx);
                                    cx.stop_propagation();
                                }
                            }),
                        ),
                ),
        )
        .into_any_element()
    }

    fn select_opened_file(
        &mut self,
        paint: &TreePaint,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        if let Some(path) = paint.active_file.clone()
            && self.filter.has_query()
            && !self.filter.results.iter().any(|result| result.path == path)
        {
            self.filter.editor.update(cx, |editor, cx| {
                editor.set_text("", window, cx);
            });
            self.set_filter(
                String::new(),
                self.search_context_for(paint.fs.clone(), paint.directory.clone()),
                cx,
            );
        }
        let Some(path) = paint.active_file.clone() else {
            return;
        };
        for directory in self.reveal_in_tree(&paint.directory.clone(), &path) {
            self.listings.load(paint.fs.clone(), directory, cx);
        }
        let reveal_rows = self.tree_rows(&paint.changes, paint.editing.name_edit.as_ref());
        self.display.finish_pending_reveal(&reveal_rows);
        let rows = self.tree_rows(&paint.changes, paint.editing.name_edit.as_ref());
        self.selection.select_only(&path);
        self.display.scroll_to_path(&rows, &path);
        cx.notify();
    }
}

struct RowTip {
    title: String,
    meta: String,
}

struct RowPainter<'a> {
    tree: &'a FileTree,
    paint: &'a TreePaint,
}

impl RowPainter<'_> {
    fn render_row(
        &self,
        row: &TreeRow,
        show_counts: bool,
        cx: &mut Context<Inspector>,
    ) -> AnyElement {
        let paint = self.paint;
        match row {
            TreeRow::NameEdit { .. } => div()
                .w_full()
                .min_w_0()
                .debug_selector(|| "inspector-tree-row".into())
                .child(self.render_name_edit(row.depth(), cx))
                .into_any_element(),
            TreeRow::Message { text, depth } => div()
                .w_full()
                .min_w_0()
                .debug_selector(|| "inspector-tree-message".into())
                .child(super::super::messages::tree_message(text.clone(), *depth))
                .into_any_element(),
            TreeRow::Loading { text, depth } => {
                if paint.placeholder_visible {
                    super::super::messages::tree_loading(*text, *depth).into_any_element()
                } else {
                    super::super::messages::tree_message("", *depth).into_any_element()
                }
            }
            TreeRow::Directory { .. } => self.render_folder(row, cx),
            TreeRow::File { .. } => self.render_file(row, show_counts, cx),
            TreeRow::Match { .. } => self.render_match(row, show_counts, cx),
        }
    }

    fn render_name_edit(&self, depth: usize, cx: &mut Context<Inspector>) -> AnyElement {
        let paint = self.paint;
        let Some(edit) = paint.editing.name_edit.as_ref() else {
            return gpui::Empty.into_any_element();
        };
        let filename = paint.editing.name_editor.read(cx).text(cx);
        let icon = if edit.is_directory {
            Icon::new(IconName::Folder)
        } else if filename.is_empty() {
            Icon::new(IconName::File)
        } else {
            super::super::file_icon(Path::new(&filename), cx)
        };
        let validation = match &paint.editing.validation {
            crate::inspector::file_actions::name_field::ValidationState::None => None,
            crate::inspector::file_actions::name_field::ValidationState::Error(message) => Some((
                message,
                Color::Custom(ui::danger_color(cx)),
                ui::danger_color(cx),
            )),
            crate::inspector::file_actions::name_field::ValidationState::Warning(message) => {
                Some((message, ui::waiting_color(cx), ui::amber()))
            }
        };
        let field = h_flex()
            .debug_selector(|| "inspector-name-editor".into())
            .w_full()
            .min_w_0()
            .h(ui::DENSE_ROW_HEIGHT)
            .items_center()
            .pl(super::super::messages::tree_indent(depth))
            .pr(px(8.))
            .gap(px(8.))
            .child(icon.size(IconSize::Medium))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .rounded(ui::GLASS_RADIUS_SMALL)
                    .bg(ui::raised_fill(cx))
                    .px(px(4.))
                    .child(crate::text_style::text_field(
                        &paint.editing.name_editor,
                        crate::text_style::AgentText::Body,
                        cx,
                    )),
            );
        let mut row = div().relative().w_full().min_w_0().flex_none().child(field);
        if let Some((message, color, border)) = validation {
            row = row.child(gpui::deferred(
                div()
                    .debug_selector(|| "inspector-name-error".into())
                    .occlude()
                    .absolute()
                    .top_full()
                    .mt(px(4.))
                    .left(super::super::messages::tree_indent(depth))
                    .right(px(8.))
                    .p(ui::POPOVER_CONTENT_PADDING)
                    .popup_surface(cx)
                    .border_color(border)
                    .child(
                        Label::new(message.clone())
                            .size(LabelSize::Small)
                            .color(color),
                    ),
            ));
        }
        row.into_any_element()
    }

    fn render_folder(&self, row: &TreeRow, cx: &mut Context<Inspector>) -> AnyElement {
        let paint = self.paint;
        let tree = self.tree;
        let TreeRow::Directory {
            path,
            depth,
            expanded,
            changed,
            changed_count,
            display_name,
            ignored,
        } = row
        else {
            unreachable!()
        };
        let appearance = self.row_appearance(
            path,
            RowFlags {
                active: false,
                ignored: *ignored,
                deleted: false,
            },
        );
        let title = relative_path(path, &paint.directory);
        let status = if *ignored {
            "Ignored"
        } else if *changed {
            "Changed"
        } else {
            "Folder"
        };
        let counts = tree.change_stats.folder_totals(path);
        let meta = tooltip_meta(status, (None, None), counts);
        let content = ListItem::dense(ElementId::Name(path.to_string_lossy().into_owned().into()))
            .toggle_state(appearance.focused || appearance.marked)
            .indent_level(*depth)
            .child(
                Icon::new(if *expanded {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                })
                .size(IconSize::Medium)
                .color(Color::Muted),
            )
            .child(named(
                tree_selector(path),
                folder_icon(path, *expanded, *ignored, cx),
            ))
            .child(
                Label::new(display_name.clone())
                    .flex_1()
                    .size(LabelSize::Default)
                    .color(if *ignored {
                        Color::Ignored
                    } else if *changed {
                        Color::Modified
                    } else {
                        Color::Default
                    })
                    .truncate(),
            )
            .when(*changed_count > 0, |item| {
                let selector = format!("inspector-tree-count-{}", file_name(path));
                item.end_slot(
                    h_flex()
                        .flex_none()
                        .debug_selector(move || selector)
                        .child(
                            Label::new(changed_count.to_string())
                                .size(LabelSize::Small)
                                .color(Color::Modified),
                        )
                        .into_any_element(),
                )
            })
            .on_click(row_click_handler(path, cx));
        self.finish_row(
            RowFinish {
                path,
                appearance,
                is_directory: true,
            },
            RowTip { title, meta },
            content,
            cx,
        )
    }

    fn render_file(
        &self,
        row: &TreeRow,
        show_counts: bool,
        cx: &mut Context<Inspector>,
    ) -> AnyElement {
        let paint = self.paint;
        let TreeRow::File {
            path,
            depth,
            status,
            ignored,
            deleted,
            added,
            removed,
        } = row
        else {
            unreachable!()
        };
        let appearance = self.row_appearance(
            path,
            RowFlags {
                active: true,
                ignored: *ignored,
                deleted: *deleted,
            },
        );
        let title = relative_path(path, &paint.directory);
        let text_color = if *ignored {
            Color::Ignored
        } else if let Some(color) = status {
            *color
        } else {
            Color::Default
        };
        let meta = tooltip_meta(
            status_word(*status, *ignored, *deleted),
            (*added, *removed),
            None,
        );
        let icon = super::super::file_icon(path, cx);
        let icon = if *ignored {
            icon.color(Color::Ignored)
        } else {
            icon
        };
        let content = ListItem::dense(ElementId::Name(path.to_string_lossy().into_owned().into()))
            .toggle_state(appearance.focused || appearance.marked || appearance.active)
            .indent_level(*depth)
            .child(div().flex_none().w(px(16.)).h(px(16.)))
            .child(named(tree_selector(path), icon))
            .child(
                Label::new(file_name(path))
                    .flex_1()
                    .size(LabelSize::Default)
                    .color(text_color)
                    .when(*deleted, |label| label.strikethrough())
                    .truncate(),
            );
        let note_count = paint.changes_view.read(cx).note_count_for_path(path);
        let content = attach_row_end(
            content,
            row_end_slot(
                RowEnd {
                    path,
                    show_counts,
                    status: *status,
                    counts: (*added, *removed),
                    note_count,
                    inspector: cx.weak_entity(),
                },
                cx,
            ),
        );
        let content = content.on_click(row_click_handler(path, cx));
        self.finish_row(
            RowFinish {
                path,
                appearance,
                is_directory: false,
            },
            RowTip { title, meta },
            content,
            cx,
        )
    }

    fn render_match(
        &self,
        row: &TreeRow,
        show_counts: bool,
        cx: &mut Context<Inspector>,
    ) -> AnyElement {
        let paint = self.paint;
        let TreeRow::Match {
            path,
            parent,
            status,
            ignored,
            name_highlights,
            parent_highlights,
            added,
            removed,
        } = row
        else {
            unreachable!()
        };
        let appearance = self.row_appearance(
            path,
            RowFlags {
                active: true,
                ignored: *ignored,
                deleted: false,
            },
        );
        let title = relative_path(path, &paint.directory);
        let meta = tooltip_meta(
            status_word(*status, *ignored, false),
            (*added, *removed),
            None,
        );
        let text_color = if *ignored {
            Color::Ignored
        } else if let Some(color) = status {
            *color
        } else {
            Color::Default
        };
        let icon = super::super::file_icon(path, cx);
        let icon = if *ignored {
            icon.color(Color::Ignored)
        } else {
            icon
        };
        let content = ListItem::dense(ElementId::Name(path.to_string_lossy().into_owned().into()))
            .toggle_state(appearance.focused || appearance.marked || appearance.active)
            .child(named(tree_selector(path), icon))
            .child(
                HighlightedLabel::new(file_name(path), name_highlights.clone())
                    .marked()
                    .size(LabelSize::Default)
                    .color(text_color),
            )
            .child(
                HighlightedLabel::new(parent.clone(), parent_highlights.clone())
                    .marked()
                    .size(LabelSize::Small)
                    .color(Color::Muted)
                    .truncate(),
            );
        let note_count = paint.changes_view.read(cx).note_count_for_path(path);
        let content = attach_row_end(
            content,
            row_end_slot(
                RowEnd {
                    path,
                    show_counts,
                    status: *status,
                    counts: (*added, *removed),
                    note_count,
                    inspector: cx.weak_entity(),
                },
                cx,
            ),
        );
        let content = content.on_click(row_click_handler(path, cx));
        self.finish_row(
            RowFinish {
                path,
                appearance,
                is_directory: false,
            },
            RowTip { title, meta },
            content,
            cx,
        )
    }

    fn row_appearance(&self, path: &Path, flags: RowFlags) -> RowAppearance {
        let paint = self.paint;
        RowAppearance {
            focused: self.tree.selection.is_focused(path),
            marked: self.tree.selection.is_marked(path),
            active: flags.active && paint.active_file.as_deref() == Some(path),
            ignored: flags.ignored,
            deleted: flags.deleted,
        }
    }

    fn finish_row(
        &self,
        finish: RowFinish<'_>,
        tip: RowTip,
        content: ListItem,
        cx: &mut Context<Inspector>,
    ) -> AnyElement {
        let RowTip { title, meta } = tip;
        let paint = self.paint;
        let tree = self.tree;
        let RowFinish {
            path,
            appearance,
            is_directory,
        } = finish;
        let drag_paths = if appearance.marked {
            tree.selection.selected_present(&|candidate: &Path| {
                tree.deleted.still_present(paint.fs.as_ref(), candidate)
            })
        } else {
            vec![path.to_path_buf()]
        };
        let inspector = cx.weak_entity();
        let menu_path = path.to_path_buf();
        let show_tooltip = paint
            .open_menu
            .as_ref()
            .is_none_or(|menu| !menu.is_upgradable());
        let content = right_click_menu::<ContextMenu>(SharedString::from(format!(
            "inspector-tree-row-menu-{}",
            path.display()
        )))
        .trigger(move |menu_open, _, _| {
            if menu_open || !show_tooltip {
                content
            } else {
                let title = title.clone();
                let meta = meta.clone();
                content
                    .tooltip(move |_, cx| Tooltip::with_meta(title.clone(), None, meta.clone(), cx))
            }
        })
        .maybe_menu(move |window, cx| {
            inspector
                .update(cx, |this, cx| {
                    let menu = crate::inspector::file_actions::follow_ups::tree_row_menu(
                        this,
                        &menu_path,
                        is_directory,
                        window,
                        cx,
                    );
                    this.open_tree_menu = Some(menu.downgrade());
                    let menu_id = menu.entity_id();
                    cx.subscribe(&menu, move |this, _, _: &DismissEvent, cx| {
                        if this
                            .open_tree_menu
                            .as_ref()
                            .is_some_and(|open| open.entity_id() == menu_id)
                        {
                            this.open_tree_menu = None;
                            cx.notify();
                        }
                    })
                    .detach();
                    cx.notify();
                    menu
                })
                .log_err()
        })
        .into_any_element();
        wrap_tree_row(
            content,
            WrapRow {
                path,
                appearance,
                drag_paths,
            },
        )
    }
}

impl TreePaint {
    fn clone_shallow(&self) -> TreePaint {
        TreePaint {
            changes: self.changes.clone(),
            directory: self.directory.clone(),
            fs: self.fs.clone(),
            active_file: self.active_file.clone(),
            open_menu: self.open_menu.clone(),
            changes_view: self.changes_view.clone(),
            placeholder_visible: self.placeholder_visible,
            sizing: TreeSizing {
                width: self.sizing.width,
            },
            editing: self.editing.clone(),
        }
    }
}

/// The background menu and the rename keys around the tree — the part of
/// drawing that still belongs to the panel's file actions.
fn with_file_actions(tree: Div, cx: &mut Context<Inspector>) -> Div {
    let inspector = cx.weak_entity();
    let background = right_click_menu("inspector-tree-background")
        .full_height()
        .trigger(|_, _, _| div().size_full())
        .maybe_menu(move |window, cx| {
            inspector
                .update(cx, |this, cx| {
                    crate::inspector::file_actions::follow_ups::tree_background_menu(
                        this, window, cx,
                    )
                })
                .ok()
        });
    div()
        .relative()
        .flex_none()
        .h_full()
        .min_h_0()
        .capture_action(cx.listener(|this, _: &menu::Confirm, window, cx| {
            if this.file_actions.is_editing() {
                crate::inspector::file_actions::follow_ups::confirm_name_edit(this, window, cx);
                cx.stop_propagation();
            }
        }))
        .capture_action(cx.listener(|this, _: &menu::Cancel, window, cx| {
            if this.file_actions.is_editing() {
                let mut parts = ActionParts {
                    tree: &mut this.file_tree,
                    fs: this.disk_sync.fs.clone(),
                    root: this.directory.clone(),
                    changes: this.changes.clone(),
                };
                this.file_actions.cancel_name_edit(&mut parts, window, cx);
                cx.stop_propagation();
            }
        }))
        .child(div().absolute().inset_0().child(background))
        .child(tree)
}

fn tree_header_menu(
    tree: &mut FileTree,
    paint: &TreePaint,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) -> Entity<ContextMenu> {
    let changed_only = tree.settings.is_changed_only();
    let has_opened = paint.active_file.is_some();
    let inspector = cx.weak_entity();
    let toggle = inspector.clone();
    let select = inspector.clone();
    let collapse = inspector;
    let paint = paint.clone_shallow();
    ContextMenu::build(window, cx, move |menu, _, _| {
        menu.toggleable_entry(
            "Changed Files Only",
            changed_only,
            IconPosition::Start,
            None,
            move |_, cx| {
                toggle
                    .update(cx, |this, cx| this.file_tree.toggle_changed_only(cx))
                    .log_err();
            },
        )
        .item(
            ContextMenuEntry::new("Select Opened File")
                .disabled(!has_opened)
                .handler(move |window, cx| {
                    select
                        .update(cx, |this, cx| {
                            this.file_tree.select_opened_file(&paint, window, cx)
                        })
                        .log_err();
                }),
        )
        .entry("Collapse All", None, move |_window, cx| {
            collapse
                .update(cx, |this, cx| collapse_all(this, cx))
                .log_err();
        })
    })
}

fn tree_header_button(name: &'static str, button: IconButton, cx: &App) -> gpui::Div {
    div()
        .flex_none()
        .debug_selector(move || name.into())
        .child(tab_row_button(button, cx))
}

fn folder_icon(path: &Path, expanded: bool, ignored: bool, cx: &App) -> Icon {
    let icon = file_icons::FileIcons::get_folder_icon(expanded, path, cx)
        .map(Icon::from_path)
        .unwrap_or_else(|| {
            Icon::new(if expanded {
                IconName::FolderOpen
            } else {
                IconName::Folder
            })
        })
        .size(IconSize::Medium);
    if ignored {
        icon.color(Color::Ignored)
    } else {
        icon
    }
}

fn tree_selector(path: &Path) -> String {
    format!("inspector-tree-{}", file_name(path))
}

fn status_word(status: Option<Color>, ignored: bool, deleted: bool) -> &'static str {
    if deleted {
        "Deleted"
    } else if ignored {
        "Ignored"
    } else {
        match status {
            Some(Color::Created) => "Added",
            Some(Color::Modified) => "Modified",
            Some(Color::Deleted) => "Deleted",
            _ => "Unchanged",
        }
    }
}

fn tooltip_meta(
    status: &'static str,
    counts: (Option<usize>, Option<usize>),
    folder_counts: Option<(usize, usize)>,
) -> String {
    let mut meta = status.to_string();
    let lines = match (counts.0, counts.1) {
        (Some(added), Some(removed)) => Some((added, removed)),
        _ => folder_counts,
    };
    if let Some((added, removed)) = lines {
        meta.push_str(&format!(" · +{added} −{removed}"));
    }
    meta
}
