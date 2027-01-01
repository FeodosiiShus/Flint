use std::ops::Range;

use gpui::{
    AnyElement, AnyView, App, Context, DismissEvent, DragMoveEvent, Empty, MouseButton,
    MouseUpEvent, Pixels, Render, SharedString, WeakEntity, Window, deferred, px,
};
use ui::{
    CloseButton, CloseButtonSize, ContextMenu, ContextMenuEntry, HighlightedLabel, IconButton,
    IconName, IconPosition, IndentGuideColors, ListItem, PopoverMenu, ResizeHandle, Tooltip,
    tab_row_button,
};

use crate::sidebar::search_field;
use crate::thread_view::{line_counts, named, relative_path};

use super::super::file_name;
use super::super::messages::{status_letter, tree_loading, tree_message};

use super::super::DraggedFiles;
use super::*;

const TREE_COUNTS_MIN_WIDTH: f32 = 240.;
const TREE_HEADER_MIN_WIDTH: f32 = 128.;

#[derive(Clone)]
struct DraggedTreeEdge;

#[derive(Clone, Copy, Default)]
/// How a row stands: shown as the open file, ignored, or gone.
struct RowFlags {
    active: bool,
    ignored: bool,
    deleted: bool,
}

struct RowPlacement<'a> {
    path: &'a Path,
    is_directory: bool,
    appearance: RowAppearance,
}

struct RowMenuPlace<'a> {
    path: &'a Path,
    is_directory: bool,
}

struct RowAppearance {
    focused: bool,
    marked: bool,
    active: bool,
    ignored: bool,
    deleted: bool,
}

impl Render for DraggedTreeEdge {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

impl Inspector {
    pub(crate) fn render_tree(
        &mut self,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows = self.tree_rows();
        let header = self.render_tree_header(width, window, cx);
        let show_counts = width >= px(TREE_COUNTS_MIN_WIDTH);
        let show_indent_guides = self.files.tree.show_indent_guides;
        let rows_for_indent = rows.clone();
        let rows_for_list = rows;
        let panel = div()
            .id("inspector-tree-panel")
            .debug_selector(|| "inspector-tree-panel".into())
            .relative()
            .flex_none()
            .h_full()
            .w(width)
            .key_context(self.tree_key_context(window, cx))
            .track_focus(&self.files.tree.focus_handle)
            .on_drag_move(cx.listener(
                |this, event: &DragMoveEvent<DraggedTreeEdge>, window, cx| {
                    this.drag_tree_edge(event, window, cx);
                },
            ))
            .on_action(cx.listener(Self::collapse_selected_action))
            .on_action(cx.listener(Self::expand_selected_action))
            .on_action(cx.listener(Self::collapse_all_action))
            .on_action(cx.listener(Self::confirm_tree_entry))
            .on_action(cx.listener(Self::open_tree_entry))
            .on_action(cx.listener(Self::select_next_action))
            .on_action(cx.listener(Self::select_previous_action))
            .on_action(cx.listener(Self::select_first_action))
            .on_action(cx.listener(Self::select_last_action))
            .on_action(cx.listener(Self::move_down_action))
            .on_action(cx.listener(Self::move_up_action))
            .on_action(cx.listener(Self::rename_tree_entries))
            .on_action(cx.listener(Self::trash_tree_entries))
            .on_action(cx.listener(Self::copy_tree_entries))
            .on_action(cx.listener(Self::copy_tree_path))
            .on_action(cx.listener(Self::copy_tree_relative_path))
            .on_action(cx.listener(Self::duplicate_tree_entries))
            .on_action(cx.listener(Self::cancel_search))
            .capture_action(cx.listener(Self::capture_move_left))
            .capture_action(cx.listener(Self::capture_move_right))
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
                            .child({
                                let list = uniform_list(
                                    "inspector-tree-rows",
                                    rows_for_list.len(),
                                    cx.processor(move |this, range: Range<usize>, _, cx| {
                                        rows_for_list
                                            .get(range)
                                            .unwrap_or_default()
                                            .iter()
                                            .map(|row| this.render_tree_row(row, show_counts, cx))
                                            .collect::<Vec<_>>()
                                    }),
                                )
                                .track_scroll(&self.files.tree.tree_scroll)
                                .size_full()
                                .pt(px(8.))
                                .pb(px(8.));
                                if show_indent_guides {
                                    list.with_decoration(
                                        ui::indent_guides(
                                            ui::TREE_INDENT,
                                            IndentGuideColors::panel(cx),
                                        )
                                        .with_left_offset(
                                            ui::LIST_ITEM_INDENT_GUIDE_LEFT_OFFSET - px(2.),
                                        )
                                        .with_compute_indents_fn(
                                            cx.entity(),
                                            move |_, range: Range<usize>, _, _| {
                                                range
                                                    .map(|index| {
                                                        rows_for_indent
                                                            .get(index)
                                                            .map_or(0, TreeRow::depth)
                                                    })
                                                    .collect()
                                            },
                                        ),
                                    )
                                } else {
                                    list
                                }
                                .into_any_element()
                            }),
                    ),
            )
            .child(self.render_tree_resize_handle(cx));
        let tree = div().flex_none().h_full().w(width).child(panel);
        self.with_file_actions(tree, cx).into_any_element()
    }

    fn select_opened_file_from_header(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.open_tabs.file().map(Path::to_path_buf)
            && !self.files.tree.filter_query.trim().is_empty()
            && !self
                .files
                .tree
                .filter_results
                .iter()
                .any(|result| result.path == path)
        {
            self.files.tree.filter_editor.update(cx, |editor, cx| {
                editor.set_text("", window, cx);
            });
            self.set_filter(String::new(), cx);
        }
        self.select_opened_file(cx);
    }

    fn tree_header_menu(&self, window: &mut Window, cx: &mut Context<Self>) -> Entity<ContextMenu> {
        let changed_only = self.files.tree.changed_only;
        let has_opened = self.open_tabs.file().is_some();
        let inspector = cx.weak_entity();
        let toggle = inspector.clone();
        let select = inspector.clone();
        let collapse = inspector;
        ContextMenu::build(window, cx, move |menu, _, _| {
            menu.toggleable_entry(
                "Changed Files Only",
                changed_only,
                IconPosition::Start,
                None,
                move |_, cx| {
                    toggle
                        .update(cx, |this, cx| this.toggle_changed_only(cx))
                        .log_err();
                },
            )
            .item(
                ContextMenuEntry::new("Select Opened File")
                    .disabled(!has_opened)
                    .handler(move |window, cx| {
                        select
                            .update(cx, |this, cx| {
                                this.select_opened_file_from_header(window, cx)
                            })
                            .log_err();
                    }),
            )
            .entry("Collapse All", None, move |window, cx| {
                collapse
                    .update(cx, |this, cx| this.collapse_all_folders(window, cx))
                    .log_err();
            })
        })
    }

    fn render_tree_header(
        &self,
        width: Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let clear = CloseButton::new("inspector-clear-filter", CloseButtonSize::Inline)
            .aria_label("Clear search")
            .tooltip(Tooltip::text("Clear Search"))
            .on_click(cx.listener(|this, _, window, cx| this.clear_filter(window, cx)));
        let hide = CloseButton::new("inspector-hide-tree", CloseButtonSize::Inline)
            .aria_label("Hide Files")
            .tooltip(Tooltip::text("Hide Files"))
            .on_click(cx.listener(|this, _, window, cx| this.forget_tree_request(window, cx)));
        let filter = search_field(&self.files.tree.filter_editor, Some(clear), window, cx).w_full();
        let changed_only = self.files.tree.changed_only;
        let has_opened = self.open_tabs.file().is_some();
        let narrow = width < px(TREE_HEADER_MIN_WIDTH);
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
            let inspector = cx.weak_entity();
            buttons = buttons.child(
                div()
                    .flex_none()
                    .debug_selector(|| "inspector-tree-more".into())
                    .child(
                        PopoverMenu::new("inspector-tree-more-menu")
                            .menu(move |window, cx| {
                                inspector
                                    .update(cx, |this, cx| this.tree_header_menu(window, cx))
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
            buttons =
                buttons
                    .child(tree_header_button(
                        "inspector-changed-only",
                        IconButton::new("inspector-changed-only", IconName::Diff)
                            .icon_size(IconSize::Small)
                            .icon_color(Color::Muted)
                            .toggle_state(changed_only)
                            .tooltip(Tooltip::text("Changed Files Only"))
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_changed_only(cx))),
                        cx,
                    ))
                    .child(tree_header_button(
                        "inspector-select-opened-file",
                        IconButton::new("inspector-select-opened-file", IconName::Locate)
                            .icon_size(IconSize::Small)
                            .icon_color(Color::Muted)
                            .disabled(!has_opened)
                            .tooltip(Tooltip::text("Select Opened File"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.select_opened_file_from_header(window, cx)
                            })),
                        cx,
                    ))
                    .child(tree_header_button(
                        "inspector-collapse-all-folders",
                        IconButton::new("inspector-collapse-all-folders", IconName::CollapseAll)
                            .icon_size(IconSize::Small)
                            .icon_color(Color::Muted)
                            .tooltip(Tooltip::text("Collapse All"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.collapse_all_folders(window, cx)
                            })),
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

    fn render_tree_resize_handle(&self, cx: &mut Context<Self>) -> AnyElement {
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
                            cx.listener(|this, event: &MouseUpEvent, _, cx| {
                                if event.click_count == 2 {
                                    this.set_tree_width(None, cx);
                                    cx.stop_propagation();
                                }
                            }),
                        ),
                ),
        )
        .into_any_element()
    }

    fn drag_tree_edge(
        &mut self,
        event: &DragMoveEvent<DraggedTreeEdge>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let panel_width = self.width(window);
        let width = super::size::clamped_tree_width(
            event.bounds.right() - event.event.position.x,
            panel_width,
        );
        self.set_tree_width(Some(width), cx);
    }

    fn render_tree_row(
        &self,
        row: &TreeRow,
        show_counts: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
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
                .child(tree_message(text.clone(), *depth))
                .into_any_element(),
            TreeRow::Loading { text, depth } => {
                if self.open_tabs.loading.placeholder_visible() {
                    tree_loading(*text, *depth).into_any_element()
                } else {
                    tree_message("", *depth).into_any_element()
                }
            }
            TreeRow::Directory { .. } => self.render_folder_row(row, cx),
            TreeRow::File { .. } => self.render_file_row(row, show_counts, cx),
            TreeRow::Match { .. } => self.render_match_row(row, show_counts, cx),
        }
    }

    fn render_folder_row(&self, row: &TreeRow, cx: &mut Context<Self>) -> AnyElement {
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
        let title = relative_path(path, &self.session.directory);
        let status = if *ignored {
            "Ignored"
        } else if *changed {
            "Changed"
        } else {
            "Folder"
        };
        let counts = self.folder_totals(path);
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
            .on_click(row_click_handler(path, true, cx));
        self.finish_row(
            RowPlacement {
                path,
                is_directory: true,
                appearance,
            },
            content,
            move |_, cx| Tooltip::with_meta(title.clone(), None, meta.clone(), cx),
            cx,
        )
    }

    fn render_file_row(
        &self,
        row: &TreeRow,
        show_counts: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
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
        let title = relative_path(path, &self.session.directory);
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
        let note_count = self.folder.view.read(cx).note_count_for_path(path);
        let content = attach_row_end(
            content,
            row_end_slot(
                path,
                show_counts,
                *status,
                (*added, *removed),
                note_count,
                cx.weak_entity(),
                cx,
            ),
        );
        let content = content.on_click(row_click_handler(path, false, cx));
        self.finish_row(
            RowPlacement {
                path,
                is_directory: false,
                appearance,
            },
            content,
            move |_, cx| Tooltip::with_meta(title.clone(), None, meta.clone(), cx),
            cx,
        )
    }

    fn render_match_row(
        &self,
        row: &TreeRow,
        show_counts: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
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
        let title = relative_path(path, &self.session.directory);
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
        let note_count = self.folder.view.read(cx).note_count_for_path(path);
        let content = attach_row_end(
            content,
            row_end_slot(
                path,
                show_counts,
                *status,
                (*added, *removed),
                note_count,
                cx.weak_entity(),
                cx,
            ),
        );
        let content = content.on_click(row_click_handler(path, false, cx));
        self.finish_row(
            RowPlacement {
                path,
                is_directory: false,
                appearance,
            },
            content,
            move |_, cx| Tooltip::with_meta(title.clone(), None, meta.clone(), cx),
            cx,
        )
    }

    fn row_appearance(&self, path: &Path, flags: RowFlags) -> RowAppearance {
        RowAppearance {
            focused: self.files.tree.selection.focused.as_deref() == Some(path),
            marked: self.files.tree.selection.marked.contains(path),
            active: flags.active && self.open_tabs.file() == Some(path),
            ignored: flags.ignored,
            deleted: flags.deleted,
        }
    }

    fn finish_row(
        &self,
        placement: RowPlacement<'_>,
        content: ListItem,
        tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let RowPlacement {
            path,
            is_directory,
            appearance,
        } = placement;
        let marked = appearance.marked;
        let content = self.row_with_menu(RowMenuPlace { path, is_directory }, content, tooltip, cx);
        wrap_tree_row(path, content, appearance, self.drag_paths(path, marked))
    }

    fn drag_paths(&self, path: &Path, is_marked: bool) -> Vec<PathBuf> {
        if is_marked {
            self.selected_paths()
        } else {
            vec![path.to_path_buf()]
        }
    }

    fn row_with_menu(
        &self,
        place: RowMenuPlace<'_>,
        content: ListItem,
        tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let RowMenuPlace { path, is_directory } = place;
        let inspector = cx.weak_entity();
        let menu_path = path.to_path_buf();
        let show_tooltip = self
            .files
            .open_menu
            .as_ref()
            .is_none_or(|menu| !menu.is_upgradable());
        right_click_menu::<ContextMenu>(SharedString::from(format!(
            "inspector-tree-row-menu-{}",
            path.display()
        )))
        .trigger(move |menu_open, _, _| {
            if menu_open || !show_tooltip {
                content
            } else {
                content.tooltip(tooltip)
            }
        })
        .maybe_menu(move |window, cx| {
            inspector
                .update(cx, |this, cx| {
                    let menu = this.tree_row_menu(&menu_path, is_directory, window, cx);
                    this.files.tree_menu(menu.downgrade());
                    let menu_id = menu.entity_id();
                    cx.subscribe(&menu, move |this, _, _: &DismissEvent, cx| {
                        if this
                            .files
                            .open_menu
                            .as_ref()
                            .is_some_and(|open| open.entity_id() == menu_id)
                        {
                            this.files.open_menu = None;
                            cx.notify();
                        }
                    })
                    .detach();
                    cx.notify();
                    menu
                })
                .log_err()
        })
        .into_any_element()
    }

    fn folder_totals(&self, directory: &Path) -> Option<(usize, usize)> {
        self.files
            .tree
            .change_stats
            .folders
            .get(directory)
            .and_then(|folder| folder.totals)
    }
}

fn wrap_tree_row(
    path: &Path,
    content: AnyElement,
    appearance: RowAppearance,
    drag_paths: Vec<PathBuf>,
) -> AnyElement {
    div()
        .w_full()
        .min_w_0()
        .debug_selector(|| "inspector-tree-row".into())
        .when(appearance.focused, |row| {
            row.debug_selector(|| "inspector-tree-selected".into())
        })
        .when(appearance.marked, |row| {
            row.debug_selector(|| "inspector-tree-marked".into())
        })
        .when(appearance.active, |row| {
            row.debug_selector(|| "inspector-tree-active".into())
        })
        .when(appearance.ignored, |row| {
            row.debug_selector(|| "inspector-tree-ignored".into())
        })
        .when(appearance.deleted, |row| {
            row.debug_selector(|| "inspector-tree-deleted".into())
        })
        .id(SharedString::from(format!(
            "inspector-tree-row-{}",
            path.display()
        )))
        .on_drag(DraggedFiles { paths: drag_paths }, |dragged, _, _, cx| {
            cx.stop_propagation();
            cx.new(|_| dragged.clone())
        })
        .child(content)
        .into_any_element()
}

fn attach_row_end(item: ListItem, end: Option<AnyElement>) -> ListItem {
    match end {
        Some(end) => item.end_slot(end),
        None => item,
    }
}

fn row_end_slot(
    path: &Path,
    show_counts: bool,
    status: Option<Color>,
    counts: (Option<usize>, Option<usize>),
    note_count: usize,
    inspector: WeakEntity<super::super::Inspector>,
    cx: &App,
) -> Option<AnyElement> {
    let counts = if show_counts {
        match counts {
            (Some(added), Some(removed)) => Some((added, removed)),
            _ => None,
        }
    } else {
        None
    };
    if counts.is_none() && status.is_none() && note_count == 0 {
        return None;
    }
    let mut end = h_flex().flex_none().items_center().gap(px(6.));
    if note_count > 0 {
        let selector = format!("inspector-tree-note-count-{}", file_name(path));
        end = end.child(super::super::note_count::note_count_badge(
            gpui::ElementId::Name(format!("inspector-tree-note-count-{}", file_name(path)).into()),
            selector,
            note_count,
            path.to_path_buf(),
            inspector,
            cx,
        ));
    }
    if let Some((added, removed)) = counts {
        let selector = format!("inspector-tree-counts-{}", file_name(path));
        end = end.child(
            div()
                .flex_none()
                .debug_selector(move || selector)
                .child(line_counts(added, removed)),
        );
    }
    if let Some(color) = status {
        let selector = format!("inspector-tree-status-{}", file_name(path));
        end = end.child(
            div().flex_none().debug_selector(move || selector).child(
                Label::new(status_letter(color))
                    .size(LabelSize::Default)
                    .color(color),
            ),
        );
    }
    Some(end.into_any_element())
}

fn row_click_handler(
    path: &Path,
    is_directory: bool,
    cx: &mut Context<Inspector>,
) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
    let path = path.to_path_buf();
    cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
        if event.is_right_click() {
            return;
        }
        this.click_tree_row(&path, is_directory, event, window, cx);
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
