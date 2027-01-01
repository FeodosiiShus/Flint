use super::*;

impl Inspector {
    fn expand_button(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (icon, label) = match self.layout {
            PanelLayout::Beside => (IconName::Maximize, "Expand Panel"),
            PanelLayout::Expanded => (IconName::Minimize, "Restore Panel"),
            PanelLayout::Covering => return None,
        };
        Some(named(
            "inspector-expand",
            tab_row_button(
                IconButton::new("inspector-expand", icon)
                    .icon_size(IconSize::Small)
                    .aria_label(label)
                    .tooltip(Tooltip::text(label))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(InspectorEvent::ToggleExpanded))),
                cx,
            ),
        ))
    }

    fn cut_tabs_fade(&self, window: &Window, cx: &Context<Self>) -> Option<ui::GradientFade> {
        let remaining_scroll = self.tabs_scroll.max_offset().x + self.tabs_scroll.offset().x;
        let shows_fade = remaining_scroll > px(0.)
            && !ui::has_background_image(ui::BackgroundImageTarget::EditorAndTools, window, cx);
        shows_fade.then(|| {
            let background = cx.theme().colors().editor_background;
            ui::GradientFade::new(background, background, background)
                .width(px(24.))
                .right(px(0.))
                .gradient_stop(0.75)
        })
    }

    fn changes_close_button(icon_scale: f32, cx: &mut Context<Self>) -> Div {
        named(
            "inspector-close-changes",
            CloseButton::new("inspector-close-changes", CloseButtonSize::Inline)
                .scale(icon_scale)
                .aria_label("Close tab")
                .tooltip(Tooltip::text("Close Tab"))
                .on_click(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.close_changes(window, cx);
                })),
        )
    }

    pub(super) fn render_tab_strip(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let icon_scale = ui::chrome_icon_scale(ui::ChromeRegion::TabBar, cx).unwrap_or(1.);
        let shows_changes = self.active_file.is_none();
        let changes_color = ui::pill_tab_label_color(shows_changes, cx);
        let changes_close = Self::changes_close_button(icon_scale, cx);
        let changes_slot = if shows_changes {
            TabCloseSlot::new(icon_scale)
        } else {
            TabCloseSlot::over_name(icon_scale)
        };
        let changes_count =
            (!self.changes.is_empty()).then(|| SharedString::from(self.changes.len().to_string()));
        let changes_tab = PillTab::new("inspector-changes-tab")
            .debug_selector(|| "inspector-changes-tab".into())
            .toggle_state(shows_changes)
            .close_slot(changes_slot.content(Some(changes_close)))
            .on_click(cx.listener(|this, _, window, cx| {
                if this.active_file.is_some() {
                    this.keep_focus_of_shown(window, cx);
                }
                this.show_changes(cx);
            }))
            .child(
                Icon::new(IconName::FileDiff)
                    .size(IconSize::Medium)
                    .color(changes_color),
            )
            .name(move |_, _| {
                h_flex()
                    .min_w_0()
                    .gap(px(8.))
                    .child(
                        Label::new("Changes")
                            .size(LabelSize::Default)
                            .color(changes_color)
                            .truncate(),
                    )
                    .when_some(changes_count.clone(), |this, count| {
                        this.child(
                            Label::new(count)
                                .size(LabelSize::Small)
                                .color(Color::Placeholder),
                        )
                    })
                    .into_any_element()
            });

        let change_colors: Vec<Option<Color>> = self
            .tabs
            .iter()
            .map(|tab| self.file_tree.status_of(tab.path()))
            .collect();
        let file_tabs = file_tabs(
            FileTabsArgs {
                tabs: &self.tabs,
                active_file: self.active_file.as_deref(),
                icon_scale,
                change_colors: &change_colors,
            },
            cx,
        );

        h_flex()
            .flex_none()
            .w_full()
            .min_w_0()
            .h(TAB_ROW_HEIGHT)
            .px(SIDEBAR_INSET)
            .items_center()
            .gap(ui::PILL_TAB_GAP)
            .child(
                div()
                    .relative()
                    .flex_initial()
                    .min_w_0()
                    .h_full()
                    .child(
                        h_flex()
                            .id("inspector-tabs")
                            .w_full()
                            .h_full()
                            .min_w_0()
                            .items_center()
                            .gap(ui::PILL_TAB_GAP)
                            .overflow_x_scroll()
                            .track_scroll(&self.tabs_scroll)
                            .when(!self.changes_tab_closed, |this| this.child(changes_tab))
                            .children(file_tabs),
                    )
                    .children(self.cut_tabs_fade(window, cx)),
            )
            .child(
                div()
                    .flex_none()
                    .debug_selector(|| "inspector-find-file".into())
                    .child(tab_row_button(
                        IconButton::new("inspector-find-file", IconName::Plus)
                            .icon_size(IconSize::Small)
                            .tooltip(Tooltip::text("Find a File"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.file_tree.display.request(cx);
                                this.file_tree
                                    .filter
                                    .editor
                                    .focus_handle(cx)
                                    .focus(window, cx);
                            })),
                        cx,
                    )),
            )
            .child(div().flex_1().min_w_0())
            .when(self.layout != PanelLayout::Beside, |this| {
                this.child(named(
                    "inspector-close",
                    CloseButton::new("inspector-close", CloseButtonSize::Header)
                        .aria_label("Close Panel")
                        .tooltip(Tooltip::for_action_title("Close Panel", &ToggleReview))
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(InspectorEvent::Close))),
                ))
            })
            .when_some(self.expand_button(cx), |this, button| this.child(button))
            .into_any_element()
    }
}

struct FileTabsArgs<'a> {
    tabs: &'a [FileTab],
    active_file: Option<&'a Path>,
    icon_scale: f32,
    change_colors: &'a [Option<Color>],
}

fn file_tabs(args: FileTabsArgs<'_>, cx: &mut Context<Inspector>) -> Vec<PillTab> {
    let FileTabsArgs {
        tabs,
        active_file,
        icon_scale,
        change_colors,
    } = args;
    tabs.iter()
        .enumerate()
        .map(|(index, tab)| {
            let is_active = active_file == Some(tab.path());
            let color = ui::pill_tab_label_color(is_active, cx);
            let name = SharedString::from(
                tab.path()
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| tab.path().to_string_lossy().into_owned()),
            );
            let is_deleted = tab.is_deleted();
            let change_color = change_colors.get(index).copied().flatten();
            let open_path = tab.path().to_path_buf();
            let close_path = tab.path().to_path_buf();
            let close_slot = if is_active {
                TabCloseSlot::new(icon_scale)
            } else {
                TabCloseSlot::over_name(icon_scale)
            };
            PillTab::new(("inspector-file-tab", index))
                .debug_selector(move || format!("inspector-file-tab-{index}"))
                .toggle_state(is_active)
                .close_slot(
                    close_slot.content(Some(named(
                        format!("inspector-close-tab-{index}"),
                        CloseButton::new(("inspector-close-tab", index), CloseButtonSize::Inline)
                            .scale(icon_scale)
                            .aria_label("Close tab")
                            .tooltip(Tooltip::text("Close Tab"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.close_file(&close_path, window, cx);
                            })),
                    ))),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_file(open_path.clone(), window, cx)
                }))
                .child(file_icon(tab.path(), cx))
                .name(move |_, _| {
                    Label::new(name.clone())
                        .size(LabelSize::Default)
                        .color(change_color.unwrap_or(color))
                        .truncate()
                        .when(is_deleted, |this| this.strikethrough())
                        .into_any_element()
                })
        })
        .collect()
}
