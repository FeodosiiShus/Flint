use super::*;
use crate::thread::ChangesState;

impl Inspector {
    /// The diff of a change, worked out again only once its lines are others.
    fn prepared_diff(
        &mut self,
        path: &Path,
        lines: &Arc<[DiffLine]>,
        file: &Arc<FileDiff>,
        place: Option<SourcePlace>,
    ) -> Rc<PreparedDiff> {
        if let Some(prepared) = self
            .prepared_diffs
            .get(path)
            .filter(|prepared| prepared.is_of(lines) && prepared.shares_file(file))
        {
            return prepared.clone();
        }
        let prepared = PreparedDiff::whole_with_file(lines.clone(), Some(file.clone()), place);
        self.prepared_diffs
            .insert(path.to_path_buf(), prepared.clone());
        prepared
    }

    /// The header of a change, drawn once it is known whether the file's menu is open.
    fn change_header(
        &self,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Option<impl FnOnce(bool) -> AnyElement + 'static + use<>> {
        let change = self.changes.get(index)?;
        let collapsed = self.collapsed_changes.contains(&change.diff.path);
        let toggle_path = change.diff.path.clone();
        let open_path = change.diff.path.clone();
        let item = ListItem::new(("inspector-change", index))
            .rounded()
            .horizontal_padding(px(8.), px(8.))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.collapsed_changes.remove(&toggle_path) {
                    this.collapsed_changes.insert(toggle_path.clone());
                }
                this.changes_list.remeasure_items(index..index + 1);
                cx.notify();
            }))
            .child(
                Icon::new(if collapsed {
                    IconName::ChevronRight
                } else {
                    IconName::ChevronDown
                })
                .size(IconSize::Medium)
                .color(Color::Muted),
            )
            .child(file_icon(&change.diff.path, cx));
        let name = div()
            .id(("inspector-change-name", index))
            .debug_selector(move || format!("inspector-change-name-{index}"))
            .min_w_0()
            .cursor_pointer()
            .hover(|style| style.underline())
            .child(
                Label::new(if change.renamed_from.is_some() {
                    change_name(
                        &change.diff.path,
                        change.renamed_from.as_deref(),
                        &self.directory,
                    )
                } else {
                    file_name(&change.diff.path)
                })
                .size(LabelSize::Default)
                .truncate(),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.open_file(open_path.clone(), window, cx);
            }));
        let folder = change.diff.path.parent().and_then(|parent| {
            let folder = relative_path(parent, &self.directory);
            (!folder.is_empty()).then_some(folder)
        });
        let counts = change
            .counts()
            .lines()
            .map(|(added, removed)| line_counts(added, removed));
        let status = self.change_status(&change.diff.path).map(|status| {
            named(
                format!("inspector-change-status-{index}-{}", status_letter(status)),
                Label::new(status_letter(status))
                    .size(LabelSize::Default)
                    .color(status),
            )
        });
        Some(move |menu_open: bool| {
            // A tooltip would lie on the menu.
            let name = name.when(!menu_open, |this| {
                this.tooltip(Tooltip::element(|_, _| {
                    div()
                        .debug_selector(|| "open-file-tooltip".into())
                        .child(Label::new("Open File"))
                        .into_any_element()
                }))
            });
            item.child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(8.))
                    .child(name)
                    .when_some(folder, |this, folder| {
                        // Gives way first: beside a long name it would be two dots.
                        this.child(
                            div()
                                .debug_selector(move || format!("inspector-change-folder-{index}"))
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
                    }),
            )
            .children(counts)
            .children(status)
            .into_any_element()
        })
    }

    fn render_change(
        &mut self,
        index: usize,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some((path, lines, file, place)) = self.changes.get(index).map(|change| {
            (
                change.diff.path.clone(),
                change.lines.clone(),
                change.diff.clone(),
                change.place,
            )
        }) else {
            return gpui::Empty.into_any_element();
        };
        let prepared = (!self.collapsed_changes.contains(&path))
            .then(|| self.prepared_diff(&path, &lines, &file, place));
        let diff_scroll = self.diff_scrolls.get(&path).cloned().unwrap_or_default();
        let card_selector = format!("inspector-change-card-{index}");
        let header_selector = format!("inspector-change-{index}");
        let diff_selector = format!("inspector-change-diff-{index}");
        let header = self.change_header(index, cx);
        let diff_view = prepared.map(|prepared| {
            let diff_text = prepared.clone();
            div()
                .debug_selector(move || diff_selector)
                .w_full()
                .min_w_0()
                .child(
                    ui::flat_card(ui::GLASS_RADIUS_MEDIUM, cx)
                        .w_full()
                        .min_w_0()
                        .overflow_hidden()
                        .child(copyable(
                            format!("inspector-diff-{index}"),
                            render_diff(
                                format!("inspector-diff-{index}"),
                                &prepared,
                                Some(&diff_scroll),
                            ),
                            move |_| diff_text.text(),
                            cx,
                        )),
                )
        });
        let group = move |menu_open: bool| {
            v_flex()
                .w_full()
                .min_w_0()
                .gap(px(4.))
                .when_some(header, |this, header| {
                    this.child(
                        div()
                            .debug_selector(move || header_selector)
                            .w_full()
                            .min_w_0()
                            .child(header(menu_open)),
                    )
                })
                .children(diff_view)
        };
        // The gap belongs to the row, so that rows only depend on themselves.
        div()
            .debug_selector(move || card_selector)
            .w_full()
            .min_w_0()
            .px(px(8.))
            .when(index == 0, |this| this.pt(px(8.)))
            .pb(px(8.))
            .child(Self::with_menu_id("menu", &path, false, group, cx))
            .into_any_element()
    }

    fn render_sticky_change(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let scroll_top = self.changes_list.logical_scroll_top();
        let index = scroll_top.item_ix;
        let top_padding = if index == 0 { px(8.) } else { px(0.) };
        if index >= self.changes.len() || scroll_top.offset_in_item <= top_padding {
            return None;
        }
        let path = self.changes[index].diff.path.clone();
        let header = self.change_header(index, cx)?;
        Some(
            div()
                .debug_selector(|| "inspector-sticky-change".into())
                .absolute()
                .top_0()
                .left_0()
                .w_full()
                .px(px(8.))
                .bg(cx.theme().colors().editor_background)
                .keep_glass_fill()
                // The row under it has the same menu, which would answer the click as well.
                .block_mouse_except_scroll()
                .child(Self::with_menu_id("sticky-menu", &path, false, header, cx))
                .into_any_element(),
        )
    }

    fn empty_changes(&self, cx: &App) -> Option<EmptyState> {
        let (title, detail) = match self.thread.read(cx).changes_state() {
            ChangesState::Reading => return None,
            ChangesState::NoRepository => (
                "No Git repository",
                SharedString::new_static("Changes are shown for folders in a Git repository."),
            ),
            ChangesState::Failed(error) => ("Git could not read the changes", error.clone()),
            ChangesState::Read => (
                "No uncommitted changes",
                SharedString::new_static("Changed files show here until they are committed."),
            ),
        };
        Some(EmptyState::new(IconName::FileDiff, title).detail(detail))
    }

    pub(super) fn render_changes(&self, cx: &mut Context<Self>) -> AnyElement {
        let counts = self.total_line_counts();
        let directory = self.directory.clone();
        let header = h_flex()
            .debug_selector(|| "inspector-changes-header".into())
            .w_full()
            .min_w_0()
            .flex_none()
            .h(LIST_ROW_HEIGHT)
            .px(px(8.))
            .items_center()
            .gap(px(8.))
            .child(
                Label::new(files_changed_label(self.changes.len()))
                    .size(LabelSize::Default)
                    .color(Color::Muted),
            )
            .children(counts.map(|(added, removed)| line_counts(added, removed)))
            .child(div().flex_1())
            .child(named(
                "inspector-worktree-changes",
                Button::new("inspector-worktree-changes", "Uncommitted Changes")
                    .style(ButtonStyle::Ghost)
                    .color(Color::Muted)
                    .on_click(move |_, window, cx| {
                        open_in_editor::show_uncommitted_changes(directory.clone(), window, cx);
                    }),
            ));

        let changes = if self.changes.is_empty() {
            div()
                .debug_selector(|| "inspector-changes-empty".into())
                .size_full()
                .children(self.empty_changes(cx))
                .into_any_element()
        } else {
            list(
                self.changes_list.clone(),
                cx.processor(|this, index, window, cx| this.render_change(index, window, cx)),
            )
            .size_full()
            .into_any_element()
        };

        v_flex()
            .w_full()
            .min_w_0()
            .min_h_0()
            .size_full()
            .overflow_hidden()
            .child(div().w_full().flex_none().px(px(8.)).child(header))
            .child(
                div()
                    .id("inspector-changes")
                    .debug_selector(|| "inspector-changes".into())
                    .relative()
                    .w_full()
                    .min_w_0()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(changes)
                    .children(self.render_sticky_change(cx)),
            )
            .into_any_element()
    }
}
