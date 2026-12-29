use file_icons::FileIcons;
use gpui::{AnyElement, Context, Modifiers, Window};
use picker::Picker;
use settings::Settings as _;
use ui::{Disclosure, ListItem, Tooltip, prelude::*, text_for_keystroke};
use workspace::item::ItemSettings;

use super::super::{Fold, Unfold};
use super::{Delegate, Entry, render_matched_line};

impl Delegate {
    pub(super) fn render_match_impl(
        &self,
        ix: usize,
        selected: bool,
        checkbox: Option<AnyElement>,
        _: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Option<AnyElement> {
        match self.entries.get(ix)? {
            Entry::Separator => Some(div().into_any_element()),
            Entry::Header { path, match_count } => {
                let path_style = self.project(cx).read(cx).path_style(cx);
                let file_name = path
                    .path
                    .file_name()
                    .map(|name| name.to_string())
                    .unwrap_or_default();
                let directory = path
                    .path
                    .parent()
                    .map(|parent| parent.display(path_style))
                    .map(SharedString::new)
                    .unwrap_or_default();
                let file_icon = ItemSettings::get_global(cx)
                    .file_icons
                    .then(|| FileIcons::get_icon(path.path.as_std_path(), cx))
                    .flatten()
                    .map(|icon| {
                        Icon::from_path(icon)
                            .color(Color::Muted)
                            .size(IconSize::Medium)
                    });
                let is_collapsed = self.collapsed_paths.contains(path);
                let match_count = *match_count;
                let toggle_path = path.clone();
                let tooltip_focus_handle = self.focus_handle.clone();
                let disclosure = Disclosure::new(("text-finder-fold", ix), !is_collapsed)
                    .tooltip(move |_window, cx| {
                        let (label, action): (_, &dyn gpui::Action) = if is_collapsed {
                            ("Unfold", &Unfold)
                        } else {
                            ("Fold", &Fold)
                        };
                        Tooltip::with_meta_in(
                            label,
                            Some(action),
                            format!(
                                "{} to toggle all",
                                text_for_keystroke(&Modifiers::alt(), "click", cx)
                            ),
                            &tooltip_focus_handle,
                            cx,
                        )
                    })
                    .on_click(
                        cx.listener(move |picker, event: &gpui::ClickEvent, _window, cx| {
                            if event.modifiers().alt {
                                picker.delegate.toggle_all_collapsed(cx);
                            } else {
                                picker.delegate.toggle_group_collapsed(&toggle_path);
                                cx.notify();
                            }
                        }),
                    );

                Some(inset_row(
                    ListItem::new(ix)
                        .rounded()
                        .horizontal_padding(px(8.), px(8.))
                        .selectable(is_collapsed)
                        .toggle_state(selected)
                        .start_slot(
                            h_flex()
                                .flex_none()
                                .items_center()
                                .gap(px(4.))
                                .child(
                                    div()
                                        .flex_none()
                                        .w(px(16.))
                                        .child(div().w(px(22.)).ml(px(-3.)).child(disclosure)),
                                )
                                .children(file_icon),
                        )
                        .child(Label::new(file_name))
                        .when(!directory.is_empty(), |this| {
                            this.child(
                                Label::new(directory)
                                    .size(LabelSize::Small)
                                    .color(Color::Placeholder)
                                    .truncate_start(),
                            )
                        })
                        .end_slot(
                            Label::new(match_count.to_string())
                                .size(LabelSize::Small)
                                .color(Color::Placeholder),
                        ),
                ))
            }
            Entry::Match(match_index) => {
                let search_match = self.matches.get(*match_index)?;
                let line_number_width =
                    px(32.).max(px((self.max_line_number.max(1).ilog10() + 1) as f32 * 7.));
                Some(inset_row(
                    ListItem::new(ix)
                        .rounded()
                        .horizontal_padding(px(8.), px(8.))
                        .toggle_state(selected)
                        .when_some(checkbox, |this, checkbox| this.start_slot(checkbox))
                        .child(
                            h_flex()
                                .w_full()
                                .min_w_0()
                                .gap(px(12.))
                                .text_ui(cx)
                                .child(
                                    h_flex()
                                        .w(line_number_width)
                                        .flex_none()
                                        .justify_end()
                                        .child(
                                            Label::new(
                                                search_match.current_line_number(cx).to_string(),
                                            )
                                            .color(Color::Placeholder),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .child(render_matched_line(search_match, cx)),
                                ),
                        ),
                ))
            }
        }
    }
}

fn inset_row(row: impl IntoElement) -> AnyElement {
    div().w_full().px(px(5.)).child(row).into_any_element()
}
