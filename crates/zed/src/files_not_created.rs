use collections::HashMap;
use gpui::{AppContext as _, QuitMode, TaskExt as _};
use std::{io, path::Path};
use util::ResultExt as _;

use super::{build_application, fail_to_open_window};

pub(super) fn files_not_created_on_launch(errors: HashMap<io::ErrorKind, Vec<&Path>>) {
    let message = "Flint failed to launch";
    let error_details = errors
        .into_iter()
        .filter(|(_, paths)| !paths.is_empty())
        .map(|(kind, paths)| creation_error_detail(kind, &paths))
        .collect::<Vec<_>>()
        .join("\n\n");

    eprintln!("{message}: {error_details}");
    build_application()
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx| {
            if let Ok(window) = cx.open_window(gpui::WindowOptions::default(), |_, cx| {
                cx.new(|_| gpui::Empty)
            }) {
                window
                    .update(cx, |_, window, cx| {
                        let response = window.prompt(
                            gpui::PromptLevel::Critical,
                            message,
                            Some(&error_details),
                            &["Exit"],
                            cx,
                        );

                        cx.spawn_in(window, async move |_, cx| {
                            response.await?;
                            cx.update(|_, cx| cx.quit())
                        })
                        .detach_and_log_err(cx);
                    })
                    .log_err();
            } else {
                fail_to_open_window(anyhow::anyhow!("{message}: {error_details}"), cx)
            }
        })
}

fn creation_error_detail(kind: io::ErrorKind, paths: &[&Path]) -> String {
    let noun = if paths.len() == 1 {
        "directory"
    } else {
        "directories"
    };
    let shown = match paths {
        [path] => format!("{path:?}"),
        _ => format!("{paths:?}"),
    };
    let hint = permission_hint(kind);
    format!("{kind} when creating {noun} {shown}{hint}")
}

fn permission_hint(kind: io::ErrorKind) -> &'static str {
    if cfg!(unix) && kind == io::ErrorKind::PermissionDenied {
        "\n\nConsider using chown and chmod tools for altering the directories permissions if your user has corresponding rights.\
        \nFor example:\n\nsudo chown $(whoami):staff ~/.config\nchmod +uwrx ~/.config"
    } else {
        ""
    }
}
