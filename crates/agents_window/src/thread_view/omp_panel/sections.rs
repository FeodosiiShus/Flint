use super::*;
use crate::thread::omp::extension::TreeEntryKind;

impl ComposerArea {
    pub(super) fn render_tree(&self, cx: &Context<Self>) -> AnyElement {
        let thread = self.thread.read(cx);
        if !thread.has_flint_extension() {
            return Label::new(
                "The session tree needs Flint's omp extension, which omp did not load.",
            )
            .size(LabelSize::Small)
            .color(Color::Muted)
            .into_any_element();
        }
        let extension = &thread.omp.extension;
        let fills = ui::window_fills(cx);
        let mut rows: Vec<AnyElement> = Vec::new();
        if let Some(error) = extension.tree_error.clone() {
            rows.push(
                div()
                    .debug_selector(|| "omp-tree-error".into())
                    .w_full()
                    .h(px(24.))
                    .px(px(8.))
                    .child(
                        Label::new(error)
                            .size(LabelSize::Small)
                            .color(Color::Custom(ui::danger_color(cx))),
                    )
                    .into_any_element(),
            );
        }
        // A tree that is read again stays where it is until there is another one.
        if extension.tree.is_none() && self.harness_panel_loading.placeholder_visible() {
            rows.push(
                h_flex()
                    .w_full()
                    .h(px(24.))
                    .px(px(8.))
                    .gap(px(8.))
                    .child(
                        Spinner::new("omp-tree-spinner")
                            .size(IconSize::Small)
                            .color(Color::Muted),
                    )
                    .child(
                        Label::new("Reading omp's session tree…")
                            .size(LabelSize::Small)
                            .color(Color::Placeholder),
                    )
                    .into_any_element(),
            );
        }
        if let Some(tree) = &extension.tree {
            if tree.entries.is_empty() {
                rows.push(
                    div()
                        .h(px(24.))
                        .px(px(8.))
                        .child(
                            Label::new("The session tree is empty.")
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        )
                        .into_any_element(),
                );
            }
            for (index, entry) in tree.entries.iter().enumerate() {
                let id = entry.id.clone();
                let weak_thread = self.thread.downgrade();
                let label = entry
                    .label
                    .clone()
                    .filter(|label| !label.trim().is_empty())
                    .or_else(|| (!entry.text.trim().is_empty()).then(|| entry.text.clone()))
                    .unwrap_or_else(|| {
                        match entry.kind {
                            TreeEntryKind::User => "User message",
                            TreeEntryKind::Assistant => "Assistant message",
                            TreeEntryKind::BranchSummary => "Branch summary",
                            TreeEntryKind::Compaction => "Compaction",
                        }
                        .into()
                    });
                let (icon, icon_color) = match entry.kind {
                    TreeEntryKind::User => (IconName::UserGroup, Color::Muted),
                    TreeEntryKind::Assistant => (IconName::Sparkle, Color::Muted),
                    TreeEntryKind::BranchSummary => (IconName::GitBranch, Color::Muted),
                    TreeEntryKind::Compaction => (IconName::Compact, Color::Muted),
                };
                let is_current = tree.leaf_id.as_ref() == Some(&entry.id);
                rows.push(
                    h_flex()
                        .id(("omp-tree-entry", index))
                        .debug_selector(move || format!("omp-tree-entry-{index}"))
                        .w_full()
                        .min_w_0()
                        .h(px(24.))
                        .gap(px(8.))
                        .items_center()
                        .pl(px(8. + entry.depth.min(16) as f32 * 16.))
                        .pr(px(8.))
                        .rounded(GLASS_RADIUS_SMALL)
                        .cursor_pointer()
                        .hover(move |style| style.bg(fills.hover))
                        .when(is_current, |row| row.bg(fills.open))
                        .child(Icon::new(icon).size(IconSize::Medium).color(icon_color))
                        .child(
                            Label::new(label)
                                .flex_1()
                                .size(LabelSize::Small)
                                .color(if entry.on_path {
                                    Color::Custom(ui::strong_text(cx))
                                } else {
                                    Color::Muted
                                })
                                .truncate(),
                        )
                        .when(is_current, |row| {
                            row.child(
                                Label::new("current")
                                    .size(LabelSize::Small)
                                    .color(Color::Accent),
                            )
                        })
                        .on_click(move |_, _, cx| {
                            weak_thread
                                .update(cx, |thread, cx| {
                                    thread.navigate_omp_tree(id.clone(), false, cx)
                                })
                                .ok();
                        })
                        .into_any_element(),
                );
            }
        } else if !extension.tree_loading {
            rows.push(
                Label::new("No session tree yet.")
                    .size(LabelSize::Small)
                    .color(Color::Muted)
                    .into_any_element(),
            );
        }
        v_flex()
            .w_full()
            .gap(px(2.))
            .children(rows)
            .into_any_element()
    }
}
