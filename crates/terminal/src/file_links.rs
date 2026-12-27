/// The path of a `file:` link, however it is written. The system must not get such a link.
pub(crate) fn path_of(link: &str) -> Option<&str> {
    let (scheme, rest) = link.split_once(':')?;
    scheme
        .eq_ignore_ascii_case("file")
        .then(|| rest.strip_prefix("//").unwrap_or(rest))
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use gpui::{
        AppContext as _, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, TestAppContext,
        point, px,
    };
    use util::paths::PathStyle;

    use crate::{
        Event, MaybeNavigationTarget, MouseInputMode, TerminalBuilder,
        terminal_settings::{AlternateScroll, CursorShape},
    };

    #[gpui::test]
    async fn a_file_link_in_any_case_is_a_path(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings_store = settings::SettingsStore::test(cx);
            cx.set_global(settings_store);
        });
        cx.executor().allow_parking();
        let window = cx.add_empty_window();
        let builder = window.update(|window, cx| {
            TerminalBuilder::new_display_only(
                CursorShape::default(),
                AlternateScroll::On,
                None,
                window.window_handle().window_id().as_u64(),
                cx.background_executor(),
                PathStyle::local(),
            )
        });
        let terminal = window.new(|cx| builder.subscribe(cx));
        let opened = Rc::new(RefCell::new(None));
        window
            .update(|_, cx| {
                let opened = opened.clone();
                cx.subscribe(&terminal, move |_, event, _| {
                    if let Event::Open(target) = event {
                        *opened.borrow_mut() = Some(target.clone());
                    }
                })
            })
            .detach();

        terminal.update(window, |terminal, cx| {
            terminal.write_output(
                b"\x1b]8;;FILE:///tmp/tool\x1b\\a long enough link\x1b]8;;\x1b\\\r\n",
                cx,
            );
        });
        terminal.update_in(window, |terminal, window, cx| terminal.sync(window, cx));
        terminal.update_in(window, |terminal, window, cx| {
            let position = point(px(40.0), px(10.0));
            let down = MouseDownEvent {
                button: MouseButton::Left,
                position,
                modifiers: Modifiers::secondary_key(),
                click_count: 1,
                first_mouse: true,
            };
            let up = MouseUpEvent {
                button: MouseButton::Left,
                position,
                modifiers: Modifiers::secondary_key(),
                click_count: 1,
            };
            terminal.mouse_down(&down, MouseInputMode::ReportToTerminal, cx);
            terminal.mouse_up(&up, cx);
            terminal.sync(window, cx);
        });
        window.run_until_parked();

        let opened = opened.borrow();
        assert!(
            matches!(
                &*opened,
                Some(MaybeNavigationTarget::PathLike(target)) if target.maybe_path == "/tmp/tool"
            ),
            "{opened:?}"
        );
    }
}
