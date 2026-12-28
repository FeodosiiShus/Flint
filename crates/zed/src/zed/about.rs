use gpui::{
    App, AppContext as _, ClipboardItem, Context, FocusHandle, Focusable, Image, ImageFormat,
    SharedString, Size, TitlebarOptions, Window, WindowBounds, WindowKind, WindowOptions, img, px,
};
use release_channel::{AppCommitSha, AppVersion, ReleaseChannel};
use std::sync::Arc;
use ui::{Navigable, NavigableEntry, prelude::*};
use util::ResultExt as _;

#[expect(clippy::too_many_lines, reason = "Has to be split")]
pub(super) fn open_about_window(cx: &mut App) {
    fn about_window_icon(release_channel: ReleaseChannel) -> Arc<Image> {
        let bytes = match release_channel {
            ReleaseChannel::Dev => include_bytes!("../../resources/app-icon-dev.png").as_slice(),
            ReleaseChannel::Nightly => {
                include_bytes!("../../resources/app-icon-nightly.png").as_slice()
            }
            ReleaseChannel::Preview => {
                include_bytes!("../../resources/app-icon-preview.png").as_slice()
            }
            ReleaseChannel::Stable => include_bytes!("../../resources/app-icon.png").as_slice(),
        };

        Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()))
    }

    struct AboutWindow {
        focus_handle: FocusHandle,
        ok_entry: NavigableEntry,
        copy_entry: NavigableEntry,
        app_icon: Arc<Image>,
        message: SharedString,
        commit: Option<SharedString>,
        full_version: SharedString,
        traffic_light_y: Option<Pixels>,
    }

    impl AboutWindow {
        fn new(cx: &mut Context<Self>) -> Self {
            let release_channel = ReleaseChannel::global(cx);
            let release_channel_name = release_channel.display_name();
            let full_version: SharedString = AppVersion::global(cx).to_string().into();
            let version = env!("CARGO_PKG_VERSION");

            let debug = if cfg!(debug_assertions) {
                "(debug)"
            } else {
                ""
            };
            let message: SharedString = format!("{release_channel_name} {version} {debug}").into();
            let commit = AppCommitSha::try_global(cx)
                .map(|sha| sha.full())
                .filter(|commit| !commit.is_empty())
                .map(SharedString::from);

            Self {
                focus_handle: cx.focus_handle(),
                ok_entry: NavigableEntry::focusable(cx),
                copy_entry: NavigableEntry::focusable(cx),
                app_icon: about_window_icon(release_channel),
                message,
                commit,
                full_version,
                traffic_light_y: None,
            }
        }

        fn copy_details(&self, window: &mut Window, cx: &mut Context<Self>) {
            let content = match self.commit.as_ref() {
                Some(commit) => {
                    format!(
                        "{}\nCommit: {}\nVersion: {}",
                        self.message, commit, self.full_version
                    )
                }
                None => format!("{}\nVersion: {}", self.message, self.full_version),
            };
            cx.write_to_clipboard(ClipboardItem::new_string(content));
            window.remove_window();
        }
    }

    fn fact_row(name: &'static str, value: SharedString, cx: &App) -> impl IntoElement {
        h_flex()
            .flex_none()
            .w_full()
            .min_w_0()
            .gap(px(12.))
            .child(
                h_flex().w(px(56.)).flex_none().justify_end().child(
                    Label::new(name)
                        .size(LabelSize::Small)
                        .color(Color::Placeholder),
                ),
            )
            .child(
                div().min_w_0().child(
                    Label::new(value)
                        .size(LabelSize::Small)
                        .buffer_font(cx)
                        .truncate(),
                ),
            )
    }

    impl Render for AboutWindow {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let ui_font = theme_settings::setup_ui_font(window, cx);
            let background = cx.theme().colors().background;
            let text_color = cx.theme().colors().text;
            title_bar::platform_title_bar::center_traffic_lights(
                px(40.),
                &mut self.traffic_light_y,
                window,
            );

            Navigable::new(
                v_flex()
                    .id("about-window")
                    .track_focus(&self.focus_handle)
                    .on_action(cx.listener(|_, _: &menu::Cancel, window, _cx| {
                        window.remove_window();
                    }))
                    .min_w_0()
                    .size_full()
                    .overflow_hidden()
                    .bg(background)
                    .font(ui_font)
                    .text_color(text_color)
                    .child(
                        h_flex()
                            .flex_none()
                            .w_full()
                            .h(px(40.))
                            .items_center()
                            .justify_center()
                            .child(Label::new("About Flint").color(Color::Muted)),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .w_full()
                            .items_center()
                            .pt(px(8.))
                            .pb(px(24.))
                            .child(img(self.app_icon.clone()).size(px(64.)).flex_none())
                            .child(
                                h_flex().flex_none().pt(px(8.)).child(
                                    Label::new(self.message.clone())
                                        .size(LabelSize::Custom(gpui::rems(1.2)))
                                        .color(Color::Custom(ui::strong_text(cx)))
                                        .weight(gpui::FontWeight::SEMIBOLD),
                                ),
                            )
                            .child(
                                v_flex()
                                    .flex_none()
                                    .max_w_full()
                                    .px(px(12.))
                                    .pt(px(16.))
                                    .gap(px(4.))
                                    .child(fact_row("Version", self.full_version.clone(), cx))
                                    .when_some(self.commit.clone(), |this, commit| {
                                        this.child(fact_row("Commit", commit, cx))
                                    }),
                            ),
                    )
                    .child(
                        h_flex()
                            .flex_none()
                            .w_full()
                            .justify_end()
                            .gap(px(8.))
                            .px(px(12.))
                            .pb(px(12.))
                            .child(
                                div()
                                    .on_action(cx.listener(
                                        |this, _: &menu::Confirm, window, cx| {
                                            this.copy_details(window, cx);
                                        },
                                    ))
                                    .child(
                                        Button::new("copy", "Copy")
                                            .size(ButtonSize::Medium)
                                            .style(ButtonStyle::Secondary)
                                            .track_focus(&self.copy_entry.focus_handle)
                                            .tab_index(0_isize)
                                            .on_click(cx.listener(|this, _event, window, cx| {
                                                this.copy_details(window, cx);
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .on_action(cx.listener(|_, _: &menu::Confirm, window, _cx| {
                                        window.remove_window();
                                    }))
                                    .child(
                                        Button::new("ok", "OK")
                                            .size(ButtonSize::Medium)
                                            .style(ButtonStyle::Primary)
                                            .track_focus(&self.ok_entry.focus_handle)
                                            .tab_index(0_isize)
                                            .on_click(cx.listener(|_, _, window, _cx| {
                                                window.remove_window();
                                            })),
                                    ),
                            ),
                    )
                    .into_any_element(),
            )
            .entry(self.ok_entry.clone())
            .entry(self.copy_entry.clone())
        }
    }

    impl Focusable for AboutWindow {
        fn focus_handle(&self, _cx: &App) -> FocusHandle {
            self.ok_entry.focus_handle.clone()
        }
    }

    // Don't open about window twice
    if let Some(existing) = cx
        .windows()
        .into_iter()
        .find_map(|w| w.downcast::<AboutWindow>())
    {
        existing
            .update(cx, |about_window, window, cx| {
                window.activate_window();
                about_window.ok_entry.focus_handle.focus(window, cx);
            })
            .log_err();
        return;
    }

    let has_commit = AppCommitSha::try_global(cx)
        .map(|sha| sha.full())
        .is_some_and(|commit| !commit.is_empty());
    let window_size = Size {
        width: px(440.),
        height: if has_commit { px(266.) } else { px(244.) },
    };

    cx.open_window(
        WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("About Flint".into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            window_bounds: Some(WindowBounds::centered(window_size, cx)),
            is_resizable: false,
            is_minimizable: false,
            kind: WindowKind::Floating,
            app_id: Some(ReleaseChannel::global(cx).app_id().to_owned()),
            ..Default::default()
        },
        |window, cx| {
            let about_window = cx.new(AboutWindow::new);
            let focus_handle = about_window.read(cx).ok_entry.focus_handle.clone();
            window.activate_window();
            focus_handle.focus(window, cx);
            about_window
        },
    )
    .log_err();
}
