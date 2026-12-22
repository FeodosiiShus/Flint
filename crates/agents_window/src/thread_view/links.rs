//! Where a link in an answer leads: web pages go to the browser, files to Flint's editor.

use std::path::{Path, PathBuf};

use anyhow::Context as _;
use editor::Editor;
use gpui::{App, PromptLevel, TaskExt as _, Window};
use language::Point;
use url::Url;
use util::paths::PathWithPosition;
use workspace::{AppState, OpenOptions};

#[derive(Debug, Clone, PartialEq)]
enum LinkTarget {
    Web(String),
    File(PathWithPosition),
}

/// Follows a link the agent wrote, whose relative paths start in the session's folder.
pub(super) fn open(link: &str, directory: &Path, window: &mut Window, cx: &mut App) {
    match link_target(link, directory) {
        Some(LinkTarget::Web(url)) => cx.open_url(&url),
        Some(LinkTarget::File(file)) => open_file(file, window, cx),
        None => log::warn!("the link {link:?} leads nowhere"),
    }
}

fn link_target(link: &str, directory: &Path) -> Option<LinkTarget> {
    let link = link.trim();
    if link.is_empty() || link.starts_with('#') {
        return None;
    }
    let is_file_url = link
        .get(..7)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("file://"));
    let is_web = !is_file_url
        && (link.contains("://") || link.starts_with("mailto:") || link.starts_with("tel:"));
    if is_web {
        return Some(LinkTarget::Web(link.to_string()));
    }
    let (link, fragment) = link.split_once('#').unwrap_or((link, ""));
    // `main.rs:12` would read as a URL with the scheme `main.rs`, so the line comes off first.
    let with_position = PathWithPosition::parse_str(link);
    let written_path = with_position.path.to_string_lossy();
    let path = if is_file_url {
        Url::parse(&written_path).ok()?.to_file_path().ok()?
    } else {
        // Joining as a URL undoes the escapes Markdown needs for spaces.
        Url::from_directory_path(directory)
            .ok()?
            .join(&written_path)
            .ok()?
            .to_file_path()
            .ok()?
    };
    let (row, column) = match with_position.row {
        Some(row) => (Some(row), with_position.column),
        None => (line_of_fragment(fragment), None),
    };
    Some(LinkTarget::File(PathWithPosition { path, row, column }))
}

/// The line of a `#L12` or `#L12-L20` fragment, as code hosts write them.
fn line_of_fragment(fragment: &str) -> Option<u32> {
    let digits = fragment.strip_prefix(['L', 'l'])?;
    let end = digits
        .find(|character: char| !character.is_ascii_digit())
        .unwrap_or(digits.len());
    digits.get(..end)?.parse().ok()
}

/// Opens a file the user clicked in the editor window, at the line it names.
pub(super) fn open_file(file: PathWithPosition, window: &mut Window, cx: &mut App) {
    let Some(app_state) = AppState::try_global(cx) else {
        log::error!("no app state to open {}", file.path.display());
        return;
    };
    window
        .spawn(cx, async move |cx| {
            let metadata = app_state.fs.metadata(&file.path).await;
            if !matches!(metadata, Ok(Some(_))) {
                let detail = file.path.to_string_lossy().into_owned();
                cx.prompt(
                    PromptLevel::Warning,
                    "This file does not exist.",
                    Some(&detail),
                    &["OK"],
                )
                .await
                .ok();
                return anyhow::Ok(());
            }
            let opened = cx
                .update(|_, cx| open_paths(vec![file.path.clone()], cx))?
                .await?;
            let Some(row) = file.row else {
                return Ok(());
            };
            let item = opened
                .opened_items
                .into_iter()
                .flatten()
                .next()
                .context("the file did not open")??;
            let point = Point::new(
                row.saturating_sub(1),
                file.column.unwrap_or(1).saturating_sub(1),
            );
            opened.window.update(cx, |_, window, cx| {
                if let Some(editor) = item.downcast::<Editor>() {
                    editor.update(cx, |editor, cx| {
                        editor.go_to_singleton_buffer_point(point, window, cx)
                    });
                }
            })
        })
        .detach_and_log_err(cx);
}

/// Opens files the user asked for in the editor window, which comes to the front.
pub(super) fn open_paths(
    paths: Vec<PathBuf>,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<workspace::OpenResult>> {
    let Some(app_state) = AppState::try_global(cx) else {
        return gpui::Task::ready(Err(anyhow::anyhow!("no app state to open files with")));
    };
    let opening = workspace::open_paths(&paths, app_state, OpenOptions::default(), cx);
    cx.spawn(async move |cx| {
        let opened = opening.await?;
        opened
            .window
            .update(cx, |_, window, _| window.activate_window())?;
        cx.update(|cx| cx.activate(true));
        Ok(opened)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, row: Option<u32>, column: Option<u32>) -> Option<LinkTarget> {
        Some(LinkTarget::File(PathWithPosition {
            path: PathBuf::from(path),
            row,
            column,
        }))
    }

    #[test]
    fn links_to_files_are_told_from_web_pages() {
        let target = |link: &str| link_target(link, Path::new("/code/app"));
        assert_eq!(
            target("src/main.rs"),
            file("/code/app/src/main.rs", None, None)
        );
        assert_eq!(
            target("src/main.rs:12"),
            file("/code/app/src/main.rs", Some(12), None)
        );
        assert_eq!(
            target("main.rs:12:3"),
            file("/code/app/main.rs", Some(12), Some(3))
        );
        assert_eq!(
            target("./src/main.rs#L7-L9"),
            file("/code/app/src/main.rs", Some(7), None)
        );
        assert_eq!(
            target("../lib/a%20b.rs"),
            file("/code/lib/a b.rs", None, None)
        );
        assert_eq!(target("/etc/hosts"), file("/etc/hosts", None, None));
        assert_eq!(target("file:///etc/hosts"), file("/etc/hosts", None, None));
        assert_eq!(
            target("https://example.com/a:1"),
            Some(LinkTarget::Web("https://example.com/a:1".into()))
        );
        assert_eq!(
            target("mailto:me@example.com"),
            Some(LinkTarget::Web("mailto:me@example.com".into()))
        );
        assert_eq!(target("#section"), None);
        assert_eq!(target(" "), None);
    }
}
