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
            IconButton::new("inspector-expand", icon)
                .shape(IconButtonShape::Square)
                .icon_size(IconSize::Small)
                .icon_color(Color::Muted)
                .aria_label(label)
                .tooltip(Tooltip::text(label))
                .on_click(cx.listener(|_, _, _, cx| cx.emit(InspectorEvent::ToggleExpanded))),
        ))
    }

    pub(super) fn render_tab_strip(&self, cx: &mut Context<Self>) -> AnyElement {
        let changes_tab = tab_pill("inspector-changes-tab", self.active_file.is_none(), cx)
            .debug_selector(|| "inspector-changes-tab".into())
            .child(
                Icon::new(IconName::FileDiff)
                    .size(IconSize::XSmall)
                    .color(Color::Muted),
            )
            .child(Label::new("Changes").size(LabelSize::Default))
            .when(!self.changes.is_empty(), |this| {
                this.child(
                    Label::new(self.changes.len().to_string())
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
            })
            .child(named(
                "inspector-close-changes",
                CloseButton::new("inspector-close-changes", CloseButtonSize::Inline)
                    .aria_label("Close tab")
                    .tooltip(Tooltip::text("Close Tab"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.close_changes(cx);
                    })),
            ))
            .on_click(cx.listener(|this, _, _, cx| this.show_changes(cx)));

        let file_tabs = self.tabs.iter().enumerate().map(|(index, tab)| {
            let is_active = self.active_file.as_ref() == Some(&tab.path);
            let name = tab
                .path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| tab.path.to_string_lossy().into_owned());
            let open_path = tab.path.clone();
            let close_path = tab.path.clone();
            tab_pill(("inspector-file-tab", index), is_active, cx)
                .debug_selector(move || format!("inspector-file-tab-{index}"))
                .child(file_icon(&tab.path, cx))
                .child(
                    Label::new(name)
                        .size(LabelSize::Default)
                        .when(tab.is_deleted, |this| this.strikethrough())
                        .when_some(self.change_status(&tab.path), |this, color| {
                            this.color(color)
                        }),
                )
                .child(named(
                    format!("inspector-close-tab-{index}"),
                    CloseButton::new(("inspector-close-tab", index), CloseButtonSize::Inline)
                        .aria_label("Close tab")
                        .tooltip(Tooltip::text("Close Tab"))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.close_file(&close_path, window, cx);
                        })),
                ))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_file(open_path.clone(), window, cx)
                }))
        });

        h_flex()
            .flex_none()
            .w_full()
            .min_w_0()
            .px_2()
            .py_1p5()
            .gap_1()
            .border_b_1()
            .border_color(divider_color(cx))
            .child(
                h_flex()
                    .id("inspector-tabs")
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .overflow_x_scroll()
                    .when(!self.changes_tab_closed, |this| this.child(changes_tab))
                    .children(file_tabs)
                    .child(
                        div()
                            .flex_none()
                            .debug_selector(|| "inspector-find-file".into())
                            .child(
                                IconButton::new("inspector-find-file", IconName::Plus)
                                    .shape(IconButtonShape::Square)
                                    .icon_size(IconSize::Small)
                                    .icon_color(Color::Muted)
                                    .tooltip(Tooltip::text("Find a File"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.find_file(window, cx)
                                    })),
                            ),
                    ),
            )
            .when_some(self.expand_button(cx), |this, button| this.child(button))
            .when(self.layout != PanelLayout::Beside, |this| {
                this.child(named(
                    "inspector-close",
                    CloseButton::new("inspector-close", CloseButtonSize::Header)
                        .aria_label("Close Panel")
                        .tooltip(Tooltip::for_action_title("Close Panel", &ToggleReview))
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(InspectorEvent::Close))),
                ))
            })
            .into_any_element()
    }
}
