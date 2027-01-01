use std::ops::Range;

use gpui::{
    AnyElement, AnyView, App, Context, DismissEvent, DragMoveEvent, Empty, MouseButton,
    MouseUpEvent, Pixels, Render, SharedString, Window, deferred, px,
};
use ui::{
    CloseButton, CloseButtonSize, ContextMenu, ContextMenuEntry, HighlightedLabel, IconButton,
    IconName, IconPosition, IndentGuideColors, ListItem, PopoverMenu, ResizeHandle, Tooltip,
    tab_row_button,
};

use crate::sidebar::search_field;
use crate::thread_view::{named, relative_path};

use super::super::file_name;
use super::super::messages::{tree_loading, tree_message};

use super::interactions::{
    RowAppearance, RowEnd, RowFinish, RowFlags, WrapRow, attach_row_end, bind_tree_actions,
    collapse_all, row_click_handler, row_end_slot, wrap_tree_row,
};
use super::*;

const TREE_COUNTS_MIN_WIDTH: f32 = 240.;
const TREE_HEADER_MIN_WIDTH: f32 = 128.;

#[derive(Clone)]
struct DraggedTreeEdge;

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
        let __edit = self.name_edit().cloned();
        let rows = self.file_tree.tree_rows(&self.changes, __edit.as_ref());
        let header = self.render_tree_header(width, window, cx);
        let show_counts = width >= px(TREE_COUNTS_MIN_WIDTH);
        let show_indent_guides = self.file_tree.settings.show_indent_guides();
        let rows_for_indent = rows.clone();
        let rows_for_list = rows;
        let panel = div()
            .id("inspector-tree-panel")
            .debug_selector(|| "inspector-tree-panel".into())
            .relative()
            .flex_none()
            .h_full()
            .w(width)
            .key_context(
                self.file_tree
                    .key_context(window, cx, self.name_edit().is_some()),
            )
            .track_focus(&self.file_tree.focus_handle)
            .on_drag_move(cx.listener(
                |this, event: &DragMoveEvent<DraggedTreeEdge>, window, cx| {
                    this.drag_tree_edge(event, window, cx);
                },
            ));
        let panel = bind_tree_actions(panel, cx);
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
                                .track_scroll(&self.file_tree.display.scroll_handle())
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
        if let Some(path) = self.active_file.clone()
            && self.file_tree.filter.has_query()
            && !self
                .file_tree
                .filter
                .results
                .iter()
                .any(|result| result.path == path)
        {
            self.file_tree.filter.editor.update(cx, |editor, cx| {
                editor.set_text("", window, cx);
            });
            self.file_tree.set_filter(
                String::new(),
                self.file_tree
                    .search_context_for(self.fs.clone(), self.directory.clone()),
                cx,
            );
        }
        let Some(path) = self.active_file.clone() else {
            return;
        };
        for directory in self
            .file_tree
            .reveal_in_tree(&self.directory.clone(), &path)
        {
            self.file_tree.listings.load(self.fs.clone(), directory, cx);
        }
        let __edit = self.name_edit().cloned();
        let reveal_rows = self.file_tree.tree_rows(&self.changes, __edit.as_ref());
        self.file_tree.display.finish_pending_reveal(&reveal_rows);
        let __edit = self.name_edit().cloned();
        let rows = self.file_tree.tree_rows(&self.changes, __edit.as_ref());
        self.file_tree.selection.select_only(&path);
        self.file_tree.display.scroll_to_path(&rows, &path);
        cx.notify();
    }

    fn tree_header_menu(&self, window: &mut Window, cx: &mut Context<Self>) -> Entity<ContextMenu> {
        let changed_only = self.file_tree.settings.is_changed_only();
        let has_opened = self.active_file.is_some();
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
                                this.select_opened_file_from_header(window, cx)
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

    fn render_tree_header(
        &self,
        width: Pixels,
        window: &Window,
        cx: &mut Context<Self>,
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
                this.file_tree.hide_tree(&this.focus_handle, window, cx)
            }));
        let filter = search_field(&self.file_tree.filter.editor, Some(clear), window, cx).w_full();
        let changed_only = self.file_tree.settings.is_changed_only();
        let has_opened = self.active_file.is_some();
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
                                    this.file_tree.set_tree_width(None, cx);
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
        let width = super::tree_width::clamped_tree_width(
            event.bounds.right() - event.event.position.x,
            panel_width,
        );
        self.file_tree.set_tree_width(Some(width), cx);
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
                if self.loading.placeholder_visible() {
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
        let title = relative_path(path, &self.directory);
        let status = if *ignored {
            "Ignored"
        } else if *changed {
            "Changed"
        } else {
            "Folder"
        };
        let counts = self.file_tree.change_stats.folder_totals(path);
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
        let title = relative_path(path, &self.directory);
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
        let note_count = self.changes_view.read(cx).note_count_for_path(path);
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
        let title = relative_path(path, &self.directory);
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
        let note_count = self.changes_view.read(cx).note_count_for_path(path);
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
            content,
            move |_, cx| Tooltip::with_meta(title.clone(), None, meta.clone(), cx),
            cx,
        )
    }

    fn row_appearance(&self, path: &Path, flags: RowFlags) -> RowAppearance {
        RowAppearance {
            focused: self.file_tree.selection.is_focused(path),
            marked: self.file_tree.selection.is_marked(path),
            active: flags.active && self.active_file.as_deref() == Some(path),
            ignored: flags.ignored,
            deleted: flags.deleted,
        }
    }

    fn finish_row(
        &self,
        finish: RowFinish<'_>,
        content: ListItem,
        tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let RowFinish {
            path,
            appearance,
            is_directory,
        } = finish;
        let drag_paths = self.drag_paths(path, appearance.marked);
        let inspector = cx.weak_entity();
        let menu_path = path.to_path_buf();
        let show_tooltip = self
            .open_tree_menu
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
                content.tooltip(tooltip)
            }
        })
        .maybe_menu(move |window, cx| {
            inspector
                .update(cx, |this, cx| {
                    let menu = this.tree_row_menu(&menu_path, is_directory, window, cx);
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

    fn drag_paths(&self, path: &Path, is_marked: bool) -> Vec<PathBuf> {
        if is_marked {
            self.file_tree.selection.selected_present(&|path: &Path| {
                self.file_tree.deleted.still_present(self.fs.as_ref(), path)
            })
        } else {
            vec![path.to_path_buf()]
        }
    }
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
