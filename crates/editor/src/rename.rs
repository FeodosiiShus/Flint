use super::*;

#[cfg(test)]
mod invalid_name_tests;

impl Editor {
    pub fn rename(
        &mut self,
        _: &Rename,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Task<Result<()>>> {
        use language::ToOffset as _;

        if self.read_only(cx) {
            return None;
        }
        let provider = self.semantics_provider.clone()?;
        let selection = *self.selections.newest_anchor();
        let cursor = self.rename_target_anchor(&selection, cx);
        let (cursor_buffer, cursor_buffer_position) =
            self.buffer.read(cx).text_anchor_for_position(cursor, cx)?;
        let (head_buffer, head_buffer_position) = self
            .buffer
            .read(cx)
            .text_anchor_for_position(selection.head(), cx)?;
        let (tail_buffer, cursor_buffer_position_end) = self
            .buffer
            .read(cx)
            .text_anchor_for_position(selection.tail(), cx)?;
        if tail_buffer != cursor_buffer || head_buffer != cursor_buffer {
            return None;
        }

        let snapshot = cursor_buffer.read(cx).snapshot();
        let cursor_buffer_offset = cursor_buffer_position.to_offset(&snapshot);
        let head_buffer_offset = head_buffer_position.to_offset(&snapshot);
        let cursor_buffer_offset_end = cursor_buffer_position_end.to_offset(&snapshot);
        let prepare_rename = provider.range_for_rename(&cursor_buffer, cursor_buffer_position, cx);
        drop(snapshot);

        Some(cx.spawn_in(window, async move |this, cx| {
            let rename_target = prepare_rename.await?;
            if let Some(target) = rename_target {
                this.update_in(cx, |this, window, cx| {
                    this.open_rename_field(
                        target,
                        cursor_buffer.clone(),
                        cursor,
                        cursor_buffer_offset,
                        head_buffer_offset,
                        cursor_buffer_offset_end,
                        window,
                        cx,
                    )
                })?;
            }
            Ok(())
        }))
    }

    fn open_rename_field(
        &mut self,
        target: RenameTarget,
        cursor_buffer: Entity<language::Buffer>,
        cursor: Anchor,
        cursor_buffer_offset: usize,
        head_buffer_offset: usize,
        cursor_buffer_offset_end: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let RenameTarget {
            range: rename_range,
            language_server_id,
        } = target;
        let snapshot = cursor_buffer.read(cx).snapshot();
        let rename_buffer_range = rename_range.to_offset(&snapshot);
        let cursor_offset_in_rename_range =
            cursor_buffer_offset.saturating_sub(rename_buffer_range.start);
        let head_offset_in_rename_range =
            head_buffer_offset.saturating_sub(rename_buffer_range.start);
        let tail_offset_in_rename_range =
            cursor_buffer_offset_end.saturating_sub(rename_buffer_range.start);

        self.take_rename(false, window, cx);
        let buffer = self.buffer.read(cx).read(cx);
        let cursor_offset = cursor.to_offset(&buffer);
        let rename_start = cursor_offset.saturating_sub_usize(cursor_offset_in_rename_range);
        let rename_end = rename_start + rename_buffer_range.len();
        let range = buffer.anchor_before(rename_start)..buffer.anchor_after(rename_end);
        let old_name: Arc<str> = buffer
            .chunks(
                rename_start..rename_end,
                LanguageAwareStyling {
                    tree_sitter: true,
                    diagnostics: true,
                },
            )
            .map(|chunk| chunk.text)
            .collect::<String>()
            .into();

        drop(buffer);

        // Position the selection in the rename editor so that it matches the current selection.
        self.show_local_selections = false;
        let rename_editor = cx.new(|cx| {
            Self::rename_field_editor(
                &old_name,
                head_offset_in_rename_range,
                tail_offset_in_rename_range,
                window,
                cx,
            )
        });
        cx.subscribe(&rename_editor, |editor, _, event: &EditorEvent, cx| {
            if event == &EditorEvent::Focused {
                cx.emit(EditorEvent::FocusedIn)
            }
            if event == &EditorEvent::BufferEdited {
                editor.set_rename_invalid_name(false, cx);
            }
        })
        .detach();

        let write_highlights =
            self.clear_background_highlights(HighlightKey::DocumentHighlightWrite, cx);
        let read_highlights =
            self.clear_background_highlights(HighlightKey::DocumentHighlightRead, cx);
        let mut ranges = write_highlights
            .iter()
            .flat_map(|(_, ranges)| ranges.iter())
            .chain(read_highlights.iter().flat_map(|(_, ranges)| ranges.iter()))
            .cloned()
            .collect::<Vec<_>>();
        {
            let snapshot = self.buffer.read(cx).read(cx);
            ranges.sort_by_key(|range| range.start.to_offset(&snapshot));
        }

        self.highlight_background(
            HighlightKey::Rename,
            &ranges,
            |_, theme| theme.colors().text_accent.opacity(0.14),
            cx,
        );
        let rename_focus_handle = rename_editor.focus_handle(cx);
        window.focus(&rename_focus_handle, cx);
        let Some(block_id) = self.insert_rename_field(range.start, rename_editor.clone(), cx)
        else {
            return;
        };
        self.pending_rename = Some(RenameState {
            range,
            old_name,
            editor: rename_editor,
            language_server_id,
            block_id,
            invalid_name: false,
            highlight_ranges: ranges,
        });
    }

    fn insert_rename_field(
        &mut self,
        below: Anchor,
        rename_editor: Entity<Editor>,
        cx: &mut Context<Self>,
    ) -> Option<CustomBlockId> {
        self.insert_blocks(
            [BlockProperties {
                style: BlockStyle::Flex,
                placement: BlockPlacement::Below(below),
                height: Some(1),
                render: render_rename_block(rename_editor, false),
                priority: 0,
            }],
            Some(Autoscroll::fit()),
            cx,
        )
        .pop()
    }

    fn rename_field_editor(
        old_name: &Arc<str>,
        head_offset_in_rename_range: usize,
        tail_offset_in_rename_range: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Editor {
        let mut editor = Editor::single_line(window, cx);
        editor.buffer.update(cx, |buffer, cx| {
            buffer.edit(
                [(MultiBufferOffset(0)..MultiBufferOffset(0), old_name.clone())],
                None,
                cx,
            )
        });
        let head_offset_in_rename_range = MultiBufferOffset(head_offset_in_rename_range);
        let tail_offset_in_rename_range = MultiBufferOffset(tail_offset_in_rename_range);
        let rename_selection_range =
            match head_offset_in_rename_range.cmp(&tail_offset_in_rename_range) {
                Ordering::Equal => {
                    editor.select_all(&SelectAll, window, cx);
                    return editor;
                }
                Ordering::Less => head_offset_in_rename_range..tail_offset_in_rename_range,
                Ordering::Greater => tail_offset_in_rename_range..head_offset_in_rename_range,
            };
        if rename_selection_range.end.0 > old_name.len() {
            editor.select_all(&SelectAll, window, cx);
        } else {
            editor.change_selections(Default::default(), window, cx, |s| {
                s.select_ranges([rename_selection_range]);
            });
        }
        editor
    }

    pub fn confirm_rename(
        &mut self,
        _: &ConfirmRename,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Task<Result<()>>> {
        if self.read_only(cx) {
            return None;
        }
        let pending = self.pending_rename.as_ref()?;
        let pending_block_id = pending.block_id;
        let new_name = pending.editor.read(cx).text(cx);
        if new_name.trim().is_empty() {
            self.take_rename(false, window, cx);
            return Some(Task::ready(Ok(())));
        }

        let Some((buffer, start, end)) = self.rename_range_in_one_buffer(cx) else {
            self.take_rename(false, window, cx);
            return Some(Task::ready(Ok(())));
        };
        let snapshot = buffer.read(cx).snapshot();
        let original_range = start.to_offset(&snapshot)..end.to_offset(&snapshot);
        let version = snapshot.version().clone();

        let buffer_for_validation = buffer;
        let new_name_for_validation = new_name.clone();
        Some(cx.spawn_in(window, async move |editor, cx| {
            let reparsed = match reparsed_buffer(
                &buffer_for_validation,
                &version,
                original_range.clone(),
                new_name_for_validation.clone(),
                cx,
            ) {
                Some(task) => task.await,
                None => {
                    let retried = editor
                        .update_in(cx, |editor, window, cx| {
                            editor.retry_confirm_rename(window, cx)
                        })
                        .log_err()
                        .flatten();
                    return match retried {
                        Some(task) => task.await,
                        // The user cancelled while the buffer changed under
                        // the reparse; a cancel is not an error.
                        None => Ok(()),
                    };
                }
            };
            let valid = is_valid_rename_name(
                &snapshot,
                original_range,
                &new_name_for_validation,
                reparsed.snapshot(),
            );
            let confirmed: anyhow::Result<Option<Task<anyhow::Result<()>>>> =
                editor.update_in(cx, |editor, window, cx| {
                    editor.finish_validated_rename(
                        valid,
                        pending_block_id,
                        &new_name_for_validation,
                        window,
                        cx,
                    )
                })?;
            match confirmed? {
                Some(task) => task.await,
                None => Ok(()),
            }
        }))
    }

    fn finish_validated_rename(
        &mut self,
        valid: bool,
        pending_block_id: CustomBlockId,
        new_name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<Option<Task<anyhow::Result<()>>>> {
        let still_pending = self.pending_rename.as_ref().is_some_and(|pending| {
            pending.block_id == pending_block_id && pending.editor.read(cx).text(cx) == new_name
        });
        if !still_pending {
            return Ok(None);
        }
        if !valid {
            self.set_rename_invalid_name(true, cx);
            return Ok(None);
        }
        // `still_pending` above guarantees the field is open; treat a
        // vanished field as a cancel, which is not an error. The field is
        // closed by `take_rename`; kept aside so a refusal — or a request
        // that could not be started — reopens it with the typed text.
        let refused_rename = self.pending_rename.clone();
        let Some(rename) = self.take_rename(false, window, cx) else {
            return Ok(None);
        };
        match self.perform_confirmed_rename(rename, new_name.to_owned(), window, cx) {
            Some(task) => Ok(Some(task)),
            None => {
                if let Some(refused_rename) = refused_rename {
                    self.restore_refused_rename(refused_rename, window, cx);
                }
                Ok(None)
            }
        }
    }

    /// The buffer and the range of the name, or `None` if the range is no longer in one buffer.
    fn rename_range_in_one_buffer(
        &self,
        cx: &App,
    ) -> Option<(Entity<language::Buffer>, text::Anchor, text::Anchor)> {
        let range = &self.pending_rename.as_ref()?.range;
        let buffer = self.buffer.read(cx);
        let (start_buffer, start) = buffer.text_anchor_for_position(range.start, cx)?;
        let (end_buffer, end) = buffer.text_anchor_for_position(range.end, cx)?;
        (start_buffer == end_buffer).then_some((start_buffer, start, end))
    }

    fn retry_confirm_rename(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Task<Result<()>>> {
        self.confirm_rename(&ConfirmRename, window, cx)
    }

    fn perform_confirmed_rename(
        &mut self,
        rename: RenameState,
        new_name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Task<Result<()>>> {
        if let Some(previous_block) = self.rename_pending_block.take() {
            self.remove_blocks(HashSet::from_iter([previous_block]), None, cx);
        }
        let pending_line_end = {
            let snapshot = self.buffer.read(cx).read(cx);
            let point = rename.range.start.to_point(&snapshot);
            let line_len = snapshot.line_len(MultiBufferRow(point.row));
            snapshot.anchor_after(snapshot.point_to_offset(Point::new(point.row, line_len)))
        };
        let workspace = self.workspace()?.downgrade();
        let (buffer, start) = self
            .buffer
            .read(cx)
            .text_anchor_for_position(rename.range.start, cx)?;
        let (end_buffer, _) = self
            .buffer
            .read(cx)
            .text_anchor_for_position(rename.range.end, cx)?;
        if buffer != end_buffer {
            return None;
        }

        // Kept aside so a server refusal can reopen the field with the
        // typed text instead of losing it.
        let refused_rename = rename.clone();
        let old_name = rename.old_name;

        let rename = self.semantics_provider.as_ref()?.perform_rename(
            &buffer,
            start,
            new_name.clone(),
            rename.language_server_id,
            cx,
        )?;

        let pending_block_id = self
            .insert_blocks(
                [BlockProperties {
                    style: BlockStyle::Fixed,
                    placement: BlockPlacement::Near(pending_line_end),
                    height: Some(1),
                    render: Arc::new(|_| {
                        h_flex()
                            .h(px(22.))
                            .pl(px(4.))
                            .gap(px(6.))
                            .items_center()
                            .child(
                                ActivityIndicator::new(ActivityIndicatorKind::Running)
                                    .size(IconSize::Small),
                            )
                            .child(
                                div().line_height(px(18.)).child(
                                    Label::new("Renaming…")
                                        .size(LabelSize::Small)
                                        .color(Color::Placeholder),
                                ),
                            )
                            .into_any_element()
                    }),
                    priority: 0,
                }],
                None,
                cx,
            )
            .pop()?;
        self.rename_pending_block = Some(pending_block_id);

        Some(cx.spawn_in(window, async move |editor, cx| {
            let result: anyhow::Result<()> = async {
                let project_transaction = rename.await?;
                Self::open_project_transaction(
                    &editor,
                    workspace,
                    project_transaction,
                    format!("Rename: {} → {}", old_name, new_name),
                    cx,
                )
                .await?;

                editor.update(cx, |editor, cx| {
                    editor.refresh_document_highlights(cx);
                })?;
                Ok(())
            }
            .await;
            let refused_rename = Some(refused_rename).filter(|_| result.is_err());
            editor
                .update_in(cx, |editor, window, cx| {
                    editor.finish_pending_rename(pending_block_id, cx);
                    if let Some(refused_rename) = refused_rename {
                        editor.restore_refused_rename(refused_rename, window, cx);
                    }
                })
                .warn_on_err();
            result
        }))
    }

    /// Reopen the rename field with the name the user typed after the
    /// language server refused it, so the text isn't lost and the user can
    /// fix the name or press Escape.
    fn restore_refused_rename(
        &mut self,
        mut rename: RenameState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pending_rename.is_some() {
            return;
        }
        self.show_local_selections = false;
        self.highlight_background(
            HighlightKey::Rename,
            &rename.highlight_ranges,
            |_, theme| theme.colors().text_accent.opacity(0.14),
            cx,
        );
        let Some(block_id) =
            self.insert_rename_field(rename.range.start, rename.editor.clone(), cx)
        else {
            return;
        };
        rename.block_id = block_id;
        let focus_handle = rename.editor.focus_handle(cx);
        self.pending_rename = Some(rename);
        window.focus(&focus_handle, cx);
    }

    pub(crate) fn take_rename(
        &mut self,
        moving_cursor: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<RenameState> {
        let rename = self.pending_rename.take()?;
        if rename.editor.focus_handle(cx).is_focused(window) {
            window.focus(&self.focus_handle, cx);
        }

        self.remove_blocks(
            [rename.block_id].into_iter().collect(),
            Some(Autoscroll::fit()),
            cx,
        );
        self.clear_highlights(HighlightKey::Rename, cx);
        self.clear_background_highlights(HighlightKey::Rename, cx);
        self.show_local_selections = true;

        if moving_cursor {
            let cursor_in_rename_editor = rename.editor.update(cx, |editor, cx| {
                editor
                    .selections
                    .newest::<MultiBufferOffset>(&editor.display_snapshot(cx))
                    .head()
            });

            // Update the selection to match the position of the selection inside
            // the rename editor.
            let snapshot = self.buffer.read(cx).read(cx);
            let rename_range = rename.range.to_offset(&snapshot);
            let cursor_in_editor = snapshot
                .clip_offset(rename_range.start + cursor_in_rename_editor, Bias::Left)
                .min(rename_range.end);
            drop(snapshot);

            self.change_selections(SelectionEffects::no_scroll(), window, cx, |s| {
                s.select_ranges(vec![cursor_in_editor..cursor_in_editor])
            });
        } else {
            self.refresh_document_highlights(cx);
        }

        Some(rename)
    }

    pub fn pending_rename(&self) -> Option<&RenameState> {
        self.pending_rename.as_ref()
    }

    fn set_rename_invalid_name(&mut self, invalid: bool, cx: &mut Context<Self>) {
        let Some(state) = self.pending_rename.as_mut() else {
            return;
        };
        if state.invalid_name == invalid {
            return;
        }
        state.invalid_name = invalid;
        let block_id = state.block_id;
        let rename_editor = state.editor.clone();
        self.replace_blocks(
            HashMap::from_iter([(block_id, render_rename_block(rename_editor, invalid))]),
            None,
            cx,
        );
        self.resize_blocks(
            HashMap::from_iter([(block_id, if invalid { 2 } else { 1 })]),
            Some(Autoscroll::fit()),
            cx,
        );
    }
}

/// The buffer reparsed with `new_name` in place of `range`, or `None` when
/// the buffer changed since `version` and the check has to be retried.
fn reparsed_buffer(
    buffer: &Entity<language::Buffer>,
    version: &clock::Global,
    range: Range<usize>,
    new_name: String,
    cx: &mut AsyncWindowContext,
) -> Option<Task<language::EditedBufferSnapshot>> {
    buffer.update(cx, |buffer, cx| {
        if buffer.version().changed_since(version) {
            return None;
        }
        Some(buffer.snapshot_with_edits([(range, new_name)], cx))
    })
}

fn render_rename_block(rename_editor: Entity<Editor>, invalid_name: bool) -> RenderBlock {
    Arc::new(move |cx: &mut BlockContext| {
        let focused = rename_editor
            .read(cx.app)
            .focus_handle(cx.app)
            .contains_focused(cx.window, cx.app);
        let mut text_style = cx.editor_style.text.clone();
        text_style.color = ui::strong_text(cx.app);
        // One letter of room for the cursor after the name.
        let name_width = rename_name_width(&rename_editor, &text_style, cx);
        v_flex()
            .block_mouse_except_scroll()
            .pl(cx.anchor_x)
            .child(
                div()
                    .debug_selector(|| "rename-field".into())
                    .relative()
                    .ml(px(-6.))
                    .h(cx.line_height)
                    .px(px(6.))
                    .w((name_width + px(12.))
                        .min(cx.text_width - cx.anchor_x + px(6.))
                        .max(px(40.)))
                    .rounded(GLASS_RADIUS_XSMALL)
                    .bg(cx.theme().colors().elevated_surface_background)
                    .when(focused, |this| {
                        this.shadow(vec![keyboard_focus_ring(
                            cx.theme().colors().border_focused,
                        )])
                    })
                    .child(EditorElement::new(
                        &rename_editor,
                        EditorStyle {
                            background: cx.theme().system().transparent,
                            local_player: cx.editor_style.local_player,
                            text: text_style,
                            scrollbar_width: cx.editor_style.scrollbar_width,
                            syntax: cx.editor_style.syntax.clone(),
                            status: cx.editor_style.status.clone(),
                            inlay_hints_style: HighlightStyle {
                                font_weight: Some(FontWeight::BOLD),
                                ..make_inlay_hints_style(cx.app)
                            },
                            ..EditorStyle::default()
                        },
                    )),
            )
            .when(invalid_name, |this| {
                this.child(
                    div()
                        .debug_selector(|| "rename-invalid-name".into())
                        .pl(px(6.))
                        .h(cx.line_height)
                        .child(
                            Label::new("not a valid name")
                                .size(LabelSize::Small)
                                .color(Color::Error),
                        ),
                )
            })
            .into_any_element()
    })
}

/// Whether `new_name` parses as the same kind of name as the text it
/// replaces. The text with the replacement is reparsed; the name is valid
/// when a single named, error-free leaf node of the same kind as the
/// original covers exactly the new name. Anything that cannot be checked —
/// no grammar, no syntax node, a node that was already an error — is
/// accepted, so a legitimate name is never refused.
fn is_valid_rename_name(
    original: &BufferSnapshot,
    original_range: Range<usize>,
    new_name: &str,
    reparsed: &BufferSnapshot,
) -> bool {
    if new_name.trim() != new_name {
        return false;
    }
    let Some(original_node) = node_covering(original, original_range.clone()) else {
        return true;
    };
    let original_kind = original_node.kind();
    if original_node.is_error()
        || original_kind == "ERROR"
        || original_node.byte_range() != original_range
        || !original_node.is_named()
        || original_node.child_count() != 0
        || has_error_ancestor(original_node)
    {
        return true;
    }
    let new_range = original_range.start..original_range.start + new_name.len();
    let Some(node) = node_covering(reparsed, new_range.clone()) else {
        return false;
    };
    // `has_error` on a leaf only says the leaf itself is an error; an ERROR
    // ancestor means the replacement was only kept by error recovery.
    node.byte_range() == new_range
        && node.kind() == original_kind
        && node.is_named()
        && !node.is_error()
        && !node.has_error()
        && node.child_count() == 0
        && !has_error_ancestor(node)
}

fn has_error_ancestor<'a>(mut node: language::Node<'a>) -> bool {
    while let Some(parent) = node.parent() {
        if parent.is_error() || parent.kind() == "ERROR" {
            return true;
        }
        node = parent;
    }
    false
}

fn node_covering<'a>(
    snapshot: &'a BufferSnapshot,
    range: Range<usize>,
) -> Option<language::Node<'a>> {
    let layer = snapshot.smallest_syntax_layer_containing(range.clone())?;
    layer
        .node()
        .descendant_for_byte_range(range.start, range.end)
}

/// The width of the name in the rename field, with room for the cursor after it.
fn rename_name_width(
    rename_editor: &Entity<Editor>,
    text_style: &TextStyle,
    cx: &mut BlockContext,
) -> Pixels {
    let letters = rename_editor.read(cx.app).text(cx.app).chars().count() + 1;
    let text_system = cx.window.text_system();
    let font_id = text_system.resolve_font(&text_style.font());
    let font_size = text_style.font_size.to_pixels(cx.window.rem_size());
    let advance = text_system
        .em_advance(font_id, font_size)
        .unwrap_or(cx.em_width);
    advance * letters as f32
}
