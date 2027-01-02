use super::*;

pub(super) fn update_actions_slot(editor: &mut KeymapEditor, cx: &mut Context<KeymapEditor>) {
    match editor.search_mode {
        SearchMode::KeyStroke { exact_match } => {
            let button = IconButton::new("keystrokes-exact-match", IconName::CaseSensitive)
                .tooltip(move |_window, cx| {
                    Tooltip::for_action(
                        "Toggle Exact Match Mode",
                        &ToggleExactKeystrokeMatching,
                        cx,
                    )
                })
                .shape(IconButtonShape::Square)
                .icon_color(Color::Muted)
                .selected_icon_color(Color::Default)
                .toggle_state(exact_match)
                .on_click(cx.listener(|_, _, window, cx| {
                    window.dispatch_action(ToggleExactKeystrokeMatching.boxed_clone(), cx);
                }));

            editor.keystroke_editor.update(cx, |editor, _| {
                editor.actions_slot = Some(button.into_any_element());
            });
        }
        SearchMode::Normal => {
            editor.keystroke_editor.update(cx, |editor, _| {
                editor.actions_slot = None;
            });
        }
    }
}

pub(super) fn render_toolbar(
    editor: &KeymapEditor,
    focus_handle: &FocusHandle,
    search_mode: SearchMode,
    cx: &mut Context<KeymapEditor>,
) -> Div {
    let filter_editor = editor.filter_editor.clone();
    let keystroke_editor = editor.keystroke_editor.clone();
    v_flex()
        .px(px(16.))
        .py(px(6.))
        .gap(px(8.))
        .child(
            h_flex()
                .flex_wrap()
                .gap(px(8.))
                .child(
                    h_flex()
                        .key_context({
                            let mut context = KeyContext::new_with_defaults();
                            context.add("BufferSearchBar");
                            context
                        })
                        .debug_selector(|| "keymap-filter".into())
                        .flex_1()
                        .min_w(FILTER_MIN_WIDTH)
                        .child(filter_editor),
                )
                .child(
                    h_flex()
                        .gap(px(4.))
                        .flex_none()
                        .child(
                            ui::tab_row_button(
                                IconButton::new(
                                    "KeymapEditorKeystrokeSearchButton",
                                    IconName::Keyboard,
                                )
                                .toggle_state(matches!(search_mode, SearchMode::KeyStroke { .. })),
                                cx,
                            )
                            .tooltip({
                                let focus_handle = focus_handle.clone();
                                move |_window, cx| {
                                    Tooltip::for_action_in(
                                        "Search by Keystrokes",
                                        &ToggleKeystrokeSearch,
                                        &focus_handle,
                                        cx,
                                    )
                                }
                            })
                            .on_click(cx.listener(
                                |_, _, window, cx| {
                                    window.dispatch_action(ToggleKeystrokeSearch.boxed_clone(), cx);
                                },
                            )),
                        )
                        .child(editor.render_filter_dropdown(focus_handle, cx)),
                )
                .child(
                    Button::new("edit-in-json", "Edit in JSON")
                        .size(ButtonSize::Medium)
                        .style(ButtonStyle::Ghost)
                        .key_binding(
                            ui::KeyBinding::for_action_in(
                                &zed_actions::OpenKeymapFile,
                                focus_handle,
                                cx,
                            )
                            .map(|kb| kb.size(px(12.))),
                        )
                        .on_click(|_, window, cx| {
                            window.dispatch_action(zed_actions::OpenKeymapFile.boxed_clone(), cx);
                        }),
                )
                .child(
                    div().debug_selector(|| "keymap-create".into()).child(
                        Button::new("create", "Create Keybinding")
                            .size(ButtonSize::Medium)
                            .style(ButtonStyle::Secondary)
                            .key_binding(
                                ui::KeyBinding::for_action_in(
                                    &OpenCreateKeybindingModal,
                                    focus_handle,
                                    cx,
                                )
                                .map(|kb| kb.size(px(12.))),
                            )
                            .on_click(|_, window, cx| {
                                window.dispatch_action(OpenCreateKeybindingModal.boxed_clone(), cx);
                            }),
                    ),
                ),
        )
        .when(
            matches!(search_mode, SearchMode::KeyStroke { .. }),
            |this| this.child(keystroke_editor),
        )
}

pub(super) fn render_rows(
    editor: &KeymapEditor,
    range: Range<usize>,
    cx: &mut Context<KeymapEditor>,
) -> Vec<Vec<AnyElement>> {
    range
        .filter_map(|index| render_row_cells(editor, index, cx))
        .collect()
}

fn render_row_cells(
    editor: &KeymapEditor,
    index: usize,
    cx: &mut Context<KeymapEditor>,
) -> Option<Vec<AnyElement>> {
    let matched = editor.matches.get(index)?;
    let binding = editor.keybindings.get(matched.candidate_id)?;
    let conflict = editor.get_conflict(index);
    let is_unbound_by_unbind = binding.is_unbound_by_unbind();
    let is_overridden = conflict.is_some_and(|conflict| !conflict.is_user_keybind_conflict());
    let cells = RowCellContext {
        editor,
        index,
        binding,
        context_menu_deployed: editor.context_menu_deployed(),
        is_dimmed: is_overridden || is_unbound_by_unbind,
    };
    let icon = cells.icon(conflict, cx);
    let action = cells.action_cell(matched.positions.clone(), cx);
    let action_arguments = cells.arguments_cell(cx);
    let keystrokes = cells.keystrokes_cell(cx);
    let context = cells.context_cell(cx);
    let source = cells.source_cell();

    Some(vec![
        action,
        action_arguments,
        keystrokes,
        context,
        source,
        icon.into_any_element(),
    ])
}

struct RowCellContext<'a> {
    editor: &'a KeymapEditor,
    index: usize,
    binding: &'a ProcessedBinding,
    context_menu_deployed: bool,
    is_dimmed: bool,
}

impl RowCellContext<'_> {
    fn shows_hover_tooltip(&self) -> bool {
        !self.context_menu_deployed && !self.is_dimmed && self.editor.show_hover_menus
    }

    fn icon(&self, conflict: Option<ConflictOrigin>, cx: &mut Context<KeymapEditor>) -> IconButton {
        self.editor.create_row_button(
            self.index,
            conflict,
            self.binding.is_unbound_by_unbind(),
            cx,
        )
    }

    fn action_cell(
        &self,
        match_positions: Vec<usize>,
        cx: &mut Context<KeymapEditor>,
    ) -> AnyElement {
        let action_name = self.binding.action().name;
        div()
            .id(("keymap action", self.index))
            .child({
                if action_name != gpui::NoAction.name() {
                    HighlightedLabel::new(
                        self.binding.action().humanized_name.clone(),
                        match_positions,
                    )
                    .truncate()
                    .marked()
                    .into_any_element()
                } else {
                    const NULL: SharedString = SharedString::new_static("<null>");
                    muted_styled_text(NULL, cx).into_any_element()
                }
            })
            .when(self.shows_hover_tooltip(), |this| {
                this.tooltip({
                    let action_name = self.binding.action().name;
                    let action_docs = self.binding.action().documentation;
                    move |_, cx| {
                        let action_tooltip = Tooltip::new(action_name);
                        let action_tooltip = match action_docs {
                            Some(docs) => action_tooltip.meta(docs),
                            None => action_tooltip,
                        };
                        cx.new(|_| action_tooltip).into()
                    }
                })
            })
            .into_any_element()
    }

    fn keystrokes_cell(&self, cx: &mut Context<KeymapEditor>) -> AnyElement {
        keymap_text::keystrokes_cell(
            self.binding,
            self.index,
            !self.context_menu_deployed && self.editor.show_hover_menus,
            cx,
        )
    }

    fn arguments_cell(&self, cx: &mut Context<KeymapEditor>) -> AnyElement {
        match self.binding.action().arguments.clone() {
            Some(arguments) => {
                let tooltip_text = arguments.text.clone();
                div()
                    .id(("keymap action arguments", self.index))
                    .text_ui_sm(cx)
                    .font_buffer(cx)
                    .child(arguments)
                    .when(self.shows_hover_tooltip(), |this| {
                        this.tooltip(Tooltip::element(move |_, _| {
                            Label::new(tooltip_text.clone()).into_any_element()
                        }))
                    })
                    .into_any_element()
            }
            None => {
                if self.binding.action().has_schema {
                    div()
                        .text_ui_sm(cx)
                        .font_buffer(cx)
                        .child(muted_styled_text(NO_ACTION_ARGUMENTS_TEXT, cx))
                        .into_any_element()
                } else {
                    gpui::Empty.into_any_element()
                }
            }
        }
    }

    fn context_cell(&self, cx: &mut Context<KeymapEditor>) -> AnyElement {
        self.binding
            .context()
            .cloned()
            .map_or(gpui::Empty.into_any_element(), |context| {
                let is_local = context.local().is_some();
                div()
                    .id(("keymap context", self.index))
                    .text_ui_sm(cx)
                    .font_buffer(cx)
                    .child(context.clone())
                    .when(is_local && self.shows_hover_tooltip(), |this| {
                        this.tooltip(Tooltip::element({
                            move |_, _| context.clone().into_any_element()
                        }))
                    })
                    .into_any_element()
            })
    }

    fn source_cell(&self) -> AnyElement {
        Label::new(
            self.binding
                .keybind_source()
                .map(|source| source.name())
                .unwrap_or_default(),
        )
        .color(Color::Muted)
        .into_any_element()
    }
}

fn conflict_tooltip(
    editor: &KeymapEditor,
    conflict: Option<ConflictOrigin>,
    is_unbound_by_unbind: bool,
) -> Option<String> {
    let conflict = conflict.filter(|conflict| {
        !is_unbound_by_unbind
            && !editor.context_menu_deployed()
            && !conflict.is_user_keybind_conflict()
    })?;
    let context = editor
        .keybindings
        .get(conflict.index)
        .and_then(|binding| {
            match conflict.override_source {
                KeybindSource::User => Some("your keymap"),
                KeybindSource::Base => Some("your base keymap"),
                KeybindSource::Default | KeybindSource::Unknown => {
                    log::error!(
                        "Unexpected override from the {} keymap",
                        conflict.override_source.name()
                    );
                    None
                }
            }
            .map(|source| {
                format!(
                    "This keybinding is overridden by the '{}' binding from {}.",
                    binding.action().humanized_name,
                    source
                )
            })
        })
        .unwrap_or_else(|| "This binding is overridden.".to_string());
    Some(context)
}

pub(super) fn render_row_wrapper(
    editor: &KeymapEditor,
    row_index: usize,
    row: Stateful<Div>,
    window: &mut Window,
    cx: &mut Context<KeymapEditor>,
) -> AnyElement {
    let conflict = editor.get_conflict(row_index);
    let candidate_id = editor
        .matches
        .get(row_index)
        .map(|candidate| candidate.candidate_id);
    let is_unbound_by_unbind = candidate_id
        .and_then(|candidate_id| editor.keybindings.get(candidate_id))
        .is_some_and(ProcessedBinding::is_unbound_by_unbind);
    let is_selected = editor.selected_index == Some(row_index);
    let is_conflict = conflict.is_some_and(|conflict| conflict.is_user_keybind_conflict());
    let is_dimmed = is_unbound_by_unbind
        || conflict.is_some_and(|conflict| !conflict.is_user_keybind_conflict());
    let selected_fill = window_fills(cx).open;
    let hover_fill = window_fills(cx).hover;
    let conflict_fill = danger_color(cx).opacity(BANNER_FILL_OPACITY);
    let focus_ring =
        (is_selected && editor.focus_handle.is_focused(window) && window.last_input_was_keyboard())
            .then(|| keyboard_focus_ring(cx.theme().colors().border_focused));
    let row_id = row_group_id(row_index);
    let conflict_tooltip = conflict_tooltip(editor, conflict, is_unbound_by_unbind);

    div()
        .id(("keymap-row-wrapper", row_index))
        .when(is_conflict, |this| {
            this.bg(conflict_fill).rounded(SELECTED_ROW_RADIUS)
        })
        .child(
            row.id(row_id.clone())
                .when(!is_unbound_by_unbind, |row| {
                    row.on_any_mouse_down(cx.listener(
                        move |this, event: &gpui::MouseDownEvent, window, cx| {
                            handle_row_mouse_down(this, row_index, event, window, cx);
                        },
                    ))
                })
                .when(!is_unbound_by_unbind, |row| {
                    row.on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        handle_row_click(this, row_index, event, window, cx);
                    }))
                })
                .group(row_id)
                .when(is_dimmed, |row| {
                    const OVERRIDDEN_OPACITY: f32 = 0.5;
                    row.opacity(OVERRIDDEN_OPACITY)
                })
                .when_some(conflict_tooltip, |row, tooltip| {
                    row.tooltip(Tooltip::text(tooltip))
                })
                .when(is_unbound_by_unbind, |row| {
                    row.tooltip(Tooltip::text("This action is unbound"))
                })
                .h(ui::LIST_ROW_HEIGHT)
                .rounded(SELECTED_ROW_RADIUS)
                .when(is_selected, |row| row.bg(selected_fill))
                .when(!is_selected, |row| row.hover(|style| style.bg(hover_fill)))
                .when_some(focus_ring, |row, ring| row.shadow(vec![ring])),
        )
        .into_any_element()
}

fn handle_row_mouse_down(
    editor: &mut KeymapEditor,
    row_index: usize,
    event: &gpui::MouseDownEvent,
    window: &mut Window,
    cx: &mut Context<KeymapEditor>,
) {
    if event.button == MouseButton::Right {
        editor.select_index(row_index, None, window, cx);
        editor.create_context_menu(event.position, window, cx);
    }
}

fn handle_row_click(
    editor: &mut KeymapEditor,
    row_index: usize,
    event: &ClickEvent,
    window: &mut Window,
    cx: &mut Context<KeymapEditor>,
) {
    editor.select_index(row_index, None, window, cx);
    if event.click_count() == 2 {
        editor.open_edit_keybinding_modal(false, window, cx);
    }
}

pub(super) fn handle_scroll_wheel(
    editor: &mut KeymapEditor,
    event: &ScrollWheelEvent,
    _window: &mut Window,
    cx: &mut Context<KeymapEditor>,
) {
    // This ensures that the menu is not dismissed in cases where scroll events
    // with a delta of zero are emitted
    if !event.delta.pixel_delta(px(1.)).y.is_zero() {
        editor.context_menu.take();
        cx.notify();
    }
}
