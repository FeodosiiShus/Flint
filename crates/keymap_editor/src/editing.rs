use super::*;

impl KeymapEditor {
    pub(crate) fn key_context(&self) -> KeyContext {
        let mut dispatch_context = KeyContext::new_with_defaults();
        dispatch_context.add("KeymapEditor");
        dispatch_context.add("menu");

        dispatch_context
    }

    pub(crate) fn scroll_to_item(&self, index: usize, strategy: ScrollStrategy, cx: &mut App) {
        let index = usize::min(index, self.matches.len().saturating_sub(1));
        self.table_interaction_state.update(cx, |this, _cx| {
            this.scroll_handle.scroll_to_item(index, strategy);
        });
    }

    pub(crate) fn focus_search(
        &mut self,
        _: &search::FocusSearch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self
            .filter_editor
            .focus_handle(cx)
            .contains_focused(window, cx)
        {
            window.focus(&self.filter_editor.focus_handle(cx), cx);
        } else {
            self.filter_editor.update(cx, |editor, cx| {
                editor.select_all(&Default::default(), window, cx);
            });
        }
        self.selected_index.take();
    }

    fn selected_keybind_index(&self) -> Option<usize> {
        self.selected_index
            .and_then(|match_index| self.matches.get(match_index))
            .map(|r#match| r#match.candidate_id)
    }

    fn selected_keybind_and_index(&self) -> Option<(&ProcessedBinding, usize)> {
        self.selected_keybind_index()
            .map(|keybind_index| (&self.keybindings[keybind_index], keybind_index))
    }

    fn selected_binding(&self) -> Option<&ProcessedBinding> {
        self.selected_keybind_index()
            .and_then(|keybind_index| self.keybindings.get(keybind_index))
    }

    pub(crate) fn select_index(
        &mut self,
        index: usize,
        scroll: Option<ScrollStrategy>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected_index != Some(index) {
            self.selected_index = Some(index);
            if let Some(scroll_strategy) = scroll {
                self.scroll_to_item(index, scroll_strategy, cx);
            }
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    pub(crate) fn create_context_menu(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.context_menu = self.selected_binding().map(|selected_binding| {
            let selected_binding_has_no_context = selected_binding
                .context()
                .and_then(KeybindContextString::local)
                .is_none();

            let selected_binding_is_unmapped = selected_binding.is_unbound();
            let selected_binding_is_suppressed = selected_binding.is_unbound_by_unbind();
            let selected_binding_is_non_interactable =
                selected_binding_is_unmapped || selected_binding_is_suppressed;

            let context_menu = ContextMenu::build(window, cx, |menu, _window, _cx| {
                menu.context(self.focus_handle.clone())
                    .when(selected_binding_is_unmapped, |this| {
                        this.action("Create", Box::new(CreateBinding))
                    })
                    .action_disabled_when(
                        selected_binding_is_non_interactable,
                        "Edit",
                        Box::new(EditBinding),
                    )
                    .action_disabled_when(
                        selected_binding_is_non_interactable,
                        "Delete",
                        Box::new(DeleteBinding),
                    )
                    .separator()
                    .action("Copy Action", Box::new(CopyAction))
                    .action_disabled_when(
                        selected_binding_has_no_context,
                        "Copy Context",
                        Box::new(CopyContext),
                    )
                    .separator()
                    .action_disabled_when(
                        selected_binding_has_no_context,
                        "Show Matching Keybindings",
                        Box::new(ShowMatchingKeybinds),
                    )
            });

            let context_menu_handle = context_menu.focus_handle(cx);
            window.defer(cx, move |window, cx| window.focus(&context_menu_handle, cx));
            let subscription = cx.subscribe_in(
                &context_menu,
                window,
                |this, _, _: &DismissEvent, window, cx| {
                    this.dismiss_context_menu(window, cx);
                },
            );
            (context_menu, position, subscription)
        });

        cx.notify();
    }

    fn dismiss_context_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.context_menu.take();
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    pub(crate) fn context_menu_deployed(&self) -> bool {
        self.context_menu.is_some()
    }

    pub(crate) fn create_row_button(
        &self,
        index: usize,
        conflict: Option<ConflictOrigin>,
        is_unbound_by_unbind: bool,
        cx: &mut Context<Self>,
    ) -> IconButton {
        if is_unbound_by_unbind {
            base_button_style(index, IconName::Warning)
                .icon_color(Color::Warning)
                .disabled(true)
                .tooltip(Tooltip::text("This action is unbound"))
        } else if self.filter_state != FilterState::Conflicts
            && let Some(conflict) = conflict
        {
            if conflict.is_user_keybind_conflict() {
                base_button_style(index, IconName::Warning)
                    .icon_color(Color::Warning)
                    .tooltip(|_window, cx| {
                        Tooltip::with_meta(
                            "View conflicts",
                            Some(&ToggleConflictFilter),
                            concat!("Use ", ui::alt_key_name!(), "+click to show all conflicts"),
                            cx,
                        )
                    })
                    .on_click(cx.listener(move |this, click: &ClickEvent, window, cx| {
                        if click.modifiers().alt {
                            this.set_filter_state(FilterState::Conflicts, cx);
                        } else {
                            this.select_index(index, None, window, cx);
                            this.open_edit_keybinding_modal(false, window, cx);
                            cx.stop_propagation();
                        }
                    }))
            } else if self.search_mode.exact_match() {
                base_button_style(index, IconName::Info)
                    .tooltip(|_window, cx| {
                        Tooltip::with_meta(
                            "Edit this binding",
                            Some(&ShowMatchingKeybinds),
                            "This binding is overridden by other bindings.",
                            cx,
                        )
                    })
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.select_index(index, None, window, cx);
                        this.open_edit_keybinding_modal(false, window, cx);
                        cx.stop_propagation();
                    }))
            } else {
                base_button_style(index, IconName::Info)
                    .tooltip(|_window, cx| {
                        Tooltip::with_meta(
                            "Show matching keybinds",
                            Some(&ShowMatchingKeybinds),
                            concat!(
                                "This binding is overridden by other bindings.\nUse ",
                                ui::alt_key_name!(),
                                "+click to edit this binding"
                            ),
                            cx,
                        )
                    })
                    .on_click(cx.listener(move |this, click: &ClickEvent, window, cx| {
                        if click.modifiers().alt {
                            this.select_index(index, None, window, cx);
                            this.open_edit_keybinding_modal(false, window, cx);
                            cx.stop_propagation();
                        } else {
                            this.show_matching_keystrokes(&Default::default(), window, cx);
                        }
                    }))
            }
        } else {
            base_button_style(index, IconName::Pencil)
                .visible_on_hover(if self.selected_index == Some(index) {
                    "".into()
                } else if self.show_hover_menus {
                    row_group_id(index)
                } else {
                    "never-show".into()
                })
                .when(
                    self.show_hover_menus && !self.context_menu_deployed(),
                    |this| this.tooltip(Tooltip::for_action_title("Edit Keybinding", &EditBinding)),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.select_index(index, None, window, cx);
                    this.open_edit_keybinding_modal(false, window, cx);
                    cx.stop_propagation();
                }))
        }
    }

    pub(crate) fn render_no_matches_hint(&self, _window: &mut Window, _cx: &App) -> AnyElement {
        let hint = match (self.filter_state, &self.search_mode) {
            (FilterState::Conflicts, _) => {
                if self.keybinding_conflict_state.any_user_binding_conflicts() {
                    "No conflicting keybinds found that match the provided query"
                } else {
                    "No conflicting keybinds found"
                }
            }
            (FilterState::All, SearchMode::KeyStroke { .. }) => {
                "No keybinds found matching the entered keystrokes"
            }
            (FilterState::All, SearchMode::Normal) => "No matches found for the provided query",
        };

        Label::new(hint).color(Color::Muted).into_any_element()
    }

    pub(crate) fn select_next(
        &mut self,
        _: &menu::SelectNext,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_hover_menus = false;
        if let Some(selected) = self.selected_index {
            let selected = selected + 1;
            if selected >= self.matches.len() {
                self.select_last(&Default::default(), window, cx);
            } else {
                self.select_index(selected, Some(ScrollStrategy::Center), window, cx);
            }
        } else {
            self.select_first(&Default::default(), window, cx);
        }
    }

    pub(crate) fn select_previous(
        &mut self,
        _: &menu::SelectPrevious,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_hover_menus = false;
        if let Some(selected) = self.selected_index {
            if selected == 0 {
                return;
            }

            let selected = selected - 1;

            if selected >= self.matches.len() {
                self.select_last(&Default::default(), window, cx);
            } else {
                self.select_index(selected, Some(ScrollStrategy::Center), window, cx);
            }
        } else {
            self.select_last(&Default::default(), window, cx);
        }
    }

    pub(crate) fn select_first(
        &mut self,
        _: &menu::SelectFirst,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_hover_menus = false;
        if self.matches.get(0).is_some() {
            self.select_index(0, Some(ScrollStrategy::Center), window, cx);
        }
    }

    pub(crate) fn select_last(
        &mut self,
        _: &menu::SelectLast,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_hover_menus = false;
        if self.matches.last().is_some() {
            let index = self.matches.len() - 1;
            self.select_index(index, Some(ScrollStrategy::Center), window, cx);
        }
    }

    pub(crate) fn open_edit_keybinding_modal(
        &mut self,
        create: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_hover_menus = false;
        let Some((keybind, keybind_index)) = self.selected_keybind_and_index() else {
            return;
        };
        if !create && keybind.is_unbound_by_unbind() {
            return;
        }
        let keybind = keybind.clone();
        let keymap_editor = cx.entity();

        let temp_dir = self.action_args_temp_dir.as_ref().map(|dir| dir.path());

        self.workspace
            .update(cx, |workspace, cx| {
                let fs = workspace.app_state().fs.clone();
                let workspace_weak = cx.weak_entity();
                workspace.toggle_modal(window, cx, |window, cx| {
                    let modal = KeybindingEditorModal::new(
                        create,
                        keybind,
                        keybind_index,
                        keymap_editor,
                        temp_dir,
                        workspace_weak,
                        fs,
                        window,
                        cx,
                    );
                    window.focus(&modal.focus_handle(cx), cx);
                    modal
                });
            })
            .log_err();
    }

    pub(crate) fn edit_binding(
        &mut self,
        _: &EditBinding,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_edit_keybinding_modal(false, window, cx);
    }

    pub(crate) fn create_binding(
        &mut self,
        _: &CreateBinding,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_edit_keybinding_modal(true, window, cx);
    }

    pub(crate) fn open_create_keybinding_modal(
        &mut self,
        _: &OpenCreateKeybindingModal,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let keymap_editor = cx.entity();

        let action_information = ActionInformation::new(
            gpui::NoAction.name(),
            None,
            &HashSet::default(),
            cx.action_documentation(),
            &self.humanized_action_names,
        );

        let dummy_binding = ProcessedBinding::Unmapped(action_information);
        let dummy_index = self.keybindings.len();

        let temp_dir = self.action_args_temp_dir.as_ref().map(|dir| dir.path());

        self.workspace
            .update(cx, |workspace, cx| {
                let fs = workspace.app_state().fs.clone();
                let workspace_weak = cx.weak_entity();
                workspace.toggle_modal(window, cx, |window, cx| {
                    let modal = KeybindingEditorModal::new(
                        true,
                        dummy_binding,
                        dummy_index,
                        keymap_editor,
                        temp_dir,
                        workspace_weak,
                        fs,
                        window,
                        cx,
                    );

                    window.focus(&modal.focus_handle(cx), cx);
                    modal
                });
            })
            .log_err();
    }

    pub(crate) fn delete_binding(
        &mut self,
        _: &DeleteBinding,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(to_remove) = self.selected_binding().cloned() else {
            return;
        };
        if to_remove.is_unbound_by_unbind() {
            return;
        }

        let std::result::Result::Ok(fs) = self
            .workspace
            .read_with(cx, |workspace, _| workspace.app_state().fs.clone())
        else {
            return;
        };
        self.previous_edit = Some(PreviousEdit::ScrollBarOffset(
            self.table_interaction_state.read(cx).scroll_offset(),
        ));
        let keyboard_mapper = cx.keyboard_mapper().clone();
        let deprecated_aliases = cx.deprecated_actions_to_preferred_actions().clone();
        cx.spawn(async move |_, _| {
            remove_keybinding(
                to_remove,
                &fs,
                keyboard_mapper.as_ref(),
                &deprecated_aliases,
            )
            .await
        })
        .detach_and_notify_err(self.workspace.clone(), window, cx);
    }

    pub(crate) fn copy_context_to_clipboard(
        &mut self,
        _: &CopyContext,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let context = self
            .selected_binding()
            .and_then(|binding| binding.context())
            .and_then(KeybindContextString::local_str)
            .map(|context| context.to_string());
        let Some(context) = context else {
            return;
        };

        cx.write_to_clipboard(gpui::ClipboardItem::new_string(context));
    }

    pub(crate) fn copy_action_to_clipboard(
        &mut self,
        _: &CopyAction,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let action = self
            .selected_binding()
            .map(|binding| binding.action().name.to_string());
        let Some(action) = action else {
            return;
        };

        cx.write_to_clipboard(gpui::ClipboardItem::new_string(action));
    }

    pub(crate) fn toggle_conflict_filter(
        &mut self,
        _: &ToggleConflictFilter,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_filter_state(self.filter_state.invert(), cx);
    }

    pub(crate) fn toggle_no_action_bindings(
        &mut self,
        _: &ToggleNoActionBindings,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_no_action_bindings = !self.show_no_action_bindings;
        self.on_query_changed(cx);
    }

    fn toggle_user_bindings_filter(&mut self, cx: &mut Context<Self>) {
        self.source_filters.user = !self.source_filters.user;
        self.on_query_changed(cx);
    }

    fn toggle_zed_defaults_filter(&mut self, cx: &mut Context<Self>) {
        self.source_filters.zed_defaults = !self.source_filters.zed_defaults;
        self.on_query_changed(cx);
    }

    fn set_filter_state(&mut self, filter_state: FilterState, cx: &mut Context<Self>) {
        if self.filter_state != filter_state {
            self.filter_state = filter_state;
            self.on_query_changed(cx);
        }
    }

    pub(crate) fn toggle_keystroke_search(
        &mut self,
        _: &ToggleKeystrokeSearch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.search_mode = self.search_mode.invert();
        self.on_query_changed(cx);

        match self.search_mode {
            SearchMode::KeyStroke { .. } => {
                self.keystroke_editor.update(cx, |editor, cx| {
                    editor.start_recording(&StartRecording, window, cx);
                });
            }
            SearchMode::Normal => {
                self.keystroke_editor.update(cx, |editor, cx| {
                    editor.stop_recording(&StopRecording, window, cx);
                    editor.clear_keystrokes(&ClearKeystrokes, window, cx);
                });
                window.focus(&self.filter_editor.focus_handle(cx), cx);
            }
        }
    }

    pub(crate) fn toggle_exact_keystroke_matching(
        &mut self,
        _: &ToggleExactKeystrokeMatching,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let SearchMode::KeyStroke { exact_match } = &mut self.search_mode else {
            return;
        };

        *exact_match = !(*exact_match);
        self.on_query_changed(cx);
    }

    pub(crate) fn show_matching_keystrokes(
        &mut self,
        _: &ShowMatchingKeybinds,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(selected_binding) = self.selected_binding() else {
            return;
        };

        let keystrokes = selected_binding
            .keystrokes()
            .map(Vec::from)
            .unwrap_or_default();

        self.filter_state = FilterState::All;
        self.search_mode = SearchMode::KeyStroke { exact_match: true };

        self.keystroke_editor.update(cx, |editor, cx| {
            editor.set_keystrokes(keystrokes, cx);
        });
    }

    pub(crate) fn has_binding_for(&self, action_name: &str) -> bool {
        self.keybindings
            .iter()
            .filter(|kb| kb.keystrokes().is_some())
            .any(|kb| kb.action().name == action_name)
    }

    pub(crate) fn render_filter_dropdown(
        &self,
        focus_handle: &FocusHandle,
        cx: &mut Context<KeymapEditor>,
    ) -> impl IntoElement {
        let focus_handle = focus_handle.clone();
        let keymap_editor = cx.entity();
        return PopoverMenu::new("keymap-editor-filter-menu")
            .menu(move |window, cx| {
                Some(ContextMenu::build_persistent(window, cx, {
                    let focus_handle = focus_handle.clone();
                    let keymap_editor = keymap_editor.clone();
                    move |mut menu, _window, cx| {
                        let (filter_state, source_filters, show_no_action_bindings) = keymap_editor
                            .read_with(cx, |editor, _| {
                                (
                                    editor.filter_state,
                                    editor.source_filters,
                                    editor.show_no_action_bindings,
                                )
                            });

                        menu = menu
                            .context(focus_handle.clone())
                            .header("Filters")
                            .map(add_filter(
                                "Conflicts",
                                matches!(filter_state, FilterState::Conflicts),
                                Some(ToggleConflictFilter.boxed_clone()),
                                &focus_handle,
                                &keymap_editor,
                                None,
                            ))
                            .map(add_filter(
                                "No Action",
                                show_no_action_bindings,
                                Some(ToggleNoActionBindings.boxed_clone()),
                                &focus_handle,
                                &keymap_editor,
                                None,
                            ))
                            .separator()
                            .header("Categories")
                            .map(add_filter(
                                "User",
                                source_filters.user,
                                None,
                                &focus_handle,
                                &keymap_editor,
                                Some(|editor, cx| {
                                    editor.toggle_user_bindings_filter(cx);
                                }),
                            ))
                            .map(add_filter(
                                "Default",
                                source_filters.zed_defaults,
                                None,
                                &focus_handle,
                                &keymap_editor,
                                Some(|editor, cx| {
                                    editor.toggle_zed_defaults_filter(cx);
                                }),
                            ));
                        menu
                    }
                }))
            })
            .anchor(gpui::Anchor::TopRight)
            .offset(gpui::Point {
                x: px(0.0),
                y: px(2.0),
            })
            .trigger_with_tooltip(
                IconButton::new("KeymapEditorFilterMenuButton", IconName::Filter)
                    .icon_size(IconSize::Small)
                    .when(
                        self.keybinding_conflict_state.any_user_binding_conflicts(),
                        |this| this.indicator(Indicator::dot().color(Color::Warning)),
                    ),
                Tooltip::text("Filters"),
            );

        fn add_filter(
            name: &'static str,
            toggled: bool,
            action: Option<Box<dyn Action>>,
            focus_handle: &FocusHandle,
            keymap_editor: &Entity<KeymapEditor>,
            cb: Option<fn(&mut KeymapEditor, &mut Context<KeymapEditor>)>,
        ) -> impl FnOnce(ContextMenu) -> ContextMenu {
            let focus_handle = focus_handle.clone();
            let keymap_editor = keymap_editor.clone();
            return move |menu: ContextMenu| {
                menu.toggleable_entry(
                    name,
                    toggled,
                    IconPosition::Start,
                    action.as_ref().map(|a| a.boxed_clone()),
                    move |window, cx| {
                        window.focus(&focus_handle, cx);
                        if let Some(action) = &action {
                            window.dispatch_action(action.boxed_clone(), cx);
                        } else if let Some(cb) = cb {
                            keymap_editor.update(cx, cb);
                        }
                    },
                )
            };
        }
    }
}
