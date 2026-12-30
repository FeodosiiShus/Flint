//! Where a link in an answer leads: web pages go to the browser, files to Flint's editor.

use crate::thread::FileKind;
use std::{
    cell::RefCell,
    collections::HashMap,
    path::{Path, PathBuf},
};

use editor::Editor;
use gpui::{
    AnyElement, App, ClipboardItem, Context, DismissEvent, Entity, Focusable as _, Pixels, Point,
    SharedString, Subscription, TaskExt as _, WeakEntity, Window, anchored, deferred,
};
use ui::{ContextMenu, prelude::*};
use url::Url;
use util::{ResultExt as _, paths::PathWithPosition};
use workspace::{AppState, OpenResult, system_open};

pub(crate) mod preview;

use preview::Preview;

use super::timeline::Timeline;
use crate::open_in_editor;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum LinkTarget {
    Web(String),
    File(PathWithPosition),
}

/// Follows a link the agent wrote, whose relative paths start in the session's folder.
pub(crate) fn open(link: &str, directory: &Path, window: &mut Window, cx: &mut App) {
    match link_target(link, directory) {
        Some(LinkTarget::Web(url)) => workspace::system_open::open_link(&url, window, cx),
        Some(LinkTarget::File(file)) => open_file(file, Some(directory.to_path_buf()), window, cx),
        None => log::warn!("the link {link:?} leads nowhere"),
    }
}

/// Follows a link the user clicked in the transcript. A web page is asked about first.
pub(super) fn follow(
    link: &str,
    directory: &Path,
    timeline: &WeakEntity<Timeline>,
    window: &mut Window,
    cx: &mut App,
) {
    match link_target(link, directory) {
        Some(LinkTarget::Web(url)) if is_web_page(&url) => {
            timeline
                .update(cx, |timeline, cx| timeline.ask_about_link(url, window, cx))
                .log_err();
        }
        Some(_) | None => open(link, directory, window, cx),
    }
}

pub(crate) fn is_web_page(link: &str) -> bool {
    link.split_once(':').is_some_and(|(scheme, _)| {
        ["http", "https", "mailto", "tel"]
            .iter()
            .any(|web| scheme.eq_ignore_ascii_case(web))
    })
}

pub(super) fn heading_slug(link: &str) -> Option<SharedString> {
    let slug = link.trim().strip_prefix('#')?;
    if slug.is_empty() {
        return None;
    }
    Some(SharedString::from(slug.to_string()))
}

/// What a menu offers for a link: a web page opens in the browser or is copied.
pub(super) fn link_entries(menu: ContextMenu, link: SharedString) -> ContextMenu {
    let link = SharedString::from(workspace::system_open::shown_address(&link));
    let url = link.clone();
    menu.when(is_web_page(&link), |menu| {
        menu.entry("Open in Browser", None, move |_, cx| cx.open_url(&url))
    })
    .entry("Copy Link", None, move |_, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(link.to_string()))
    })
}

/// The menu a click on a web link opens beside the pointer.
pub(crate) struct LinkMenu {
    menu: Entity<ContextMenu>,
    position: Point<Pixels>,
    _dismissed: Subscription,
}

impl LinkMenu {
    pub(crate) fn render(&self) -> AnyElement {
        deferred(
            anchored()
                .position(self.position)
                .snap_to_window_with_margin(px(8.))
                .child(div().occlude().child(self.menu.clone())),
        )
        .with_priority(1)
        .into_any_element()
    }
}

impl LinkMenu {
    /// The menu for `url` at the pointer. It takes the keyboard, and `close` takes it away from
    /// its view once it is done with.
    pub(crate) fn new<T: 'static>(
        url: String,
        preview: Option<Entity<Preview>>,
        close: fn(&mut T),
        window: &mut Window,
        cx: &mut Context<T>,
    ) -> Self {
        let previous_focus = window.focused(cx);
        let menu = menu_with_preview(url.into(), preview.clone(), window, cx);
        menu.update(cx, |menu, cx| {
            menu.select_first(&menu::SelectFirst, window, cx)
        });
        let dismissed = cx.subscribe_in(
            &menu,
            window,
            move |this, menu, _: &DismissEvent, window, cx| {
                if menu.focus_handle(cx).contains_focused(window, cx)
                    && let Some(previous_focus) = &previous_focus
                {
                    window.focus(previous_focus, cx);
                }
                if let Some(preview) = &preview {
                    preview.update(cx, |preview, cx| preview.forget(cx));
                }
                close(this);
                cx.notify();
            },
        );
        window.focus(&menu.focus_handle(cx), cx);
        Self {
            menu,
            position: window.mouse_position(),
            _dismissed: dismissed,
        }
    }
}

/// The entries of a link, under what it leads to where that is known or being fetched.
fn menu_with_preview(
    url: SharedString,
    preview: Option<Entity<Preview>>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<ContextMenu> {
    let Some(preview) = preview else {
        return ContextMenu::build(window, cx, |menu, _, _| link_entries(menu, url));
    };
    let shown = preview.clone();
    let menu = ContextMenu::build_persistent(window, cx, move |menu, _, cx| {
        let shown = shown.clone();
        let menu = menu.when(!shown.read(cx).is_missing(), |menu| {
            menu.fixed_width(px(250.).into())
                .custom_row(move |_, cx| shown.read(cx).render())
                .separator()
        });
        link_entries(menu, url.clone())
    });
    menu.update(cx, |_, cx| {
        cx.observe_in(&preview, window, |menu, _, window, cx| {
            menu.rebuild(window, cx);
            menu.select_first(&menu::SelectFirst, window, cx);
        })
        .detach();
    });
    menu
}

impl Timeline {
    pub(super) fn ask_about_link(
        &mut self,
        url: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let close = |timeline: &mut Self| timeline.link_menu = None;
        let preview = Preview::start(&url, cx);
        self.link_menu = Some(LinkMenu::new(url, preview, close, window, cx));
        cx.notify();
    }
}

pub(crate) fn link_target(link: &str, directory: &Path) -> Option<LinkTarget> {
    let link = link.trim();
    if link.is_empty() || link.starts_with('#') {
        return None;
    }
    let scheme = workspace::system_open::scheme_of(link);
    let is_file_url = scheme.as_deref() == Some("file");
    if scheme.is_some() && !is_file_url {
        return Some(LinkTarget::Web(link.to_string()));
    }
    let (link, fragment) = link.split_once('#').unwrap_or((link, ""));
    // `main.rs:12` would read as a URL with the scheme `main.rs`, so the line comes off first.
    let with_position = PathWithPosition::parse_str(without_last_line(link));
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

/// `main.rs:12-20` as `main.rs:12`: the editor opens a file at one line.
fn without_last_line(link: &str) -> &str {
    let is_number =
        |text: &str| !text.is_empty() && text.bytes().all(|character| character.is_ascii_digit());
    match link.rsplit_once('-') {
        Some((start, last_line))
            if is_number(last_line)
                && start
                    .rsplit_once(':')
                    .is_some_and(|(_, line)| is_number(line)) =>
        {
            start
        }
        _ => link,
    }
}

/// The file that code in an answer may name, such as `src/main.rs` or `main.rs:12`. A single word
/// is more often a command or a name in the code.
fn named_file(code: &str, directory: &Path) -> Option<PathBuf> {
    match link_target(code, directory)? {
        LinkTarget::File(file) => Some(file.path),
        LinkTarget::Web(_) => None,
    }
}

/// Which code in the answers of a session names a file that exists.
#[derive(Default)]
pub(super) struct NamedFiles {
    /// `false` also while a file is looked up.
    known: RefCell<HashMap<(PathBuf, String), bool>>,
}

impl NamedFiles {
    /// The link of `code`, if it names a file. The first time it is only looked up.
    pub(super) fn link(
        this: &Entity<Self>,
        code: &str,
        directory: &Path,
        cx: &App,
    ) -> Option<SharedString> {
        let key = (directory.to_path_buf(), code.to_string());
        let known = this.read(cx).known.borrow().get(&key).copied();
        if let Some(exists) = known {
            return exists.then(|| code.to_string().into());
        }
        this.read(cx).known.borrow_mut().insert(key.clone(), false);
        let path = named_file(code, directory)?;
        let fs = AppState::try_global(cx)?.fs.clone();
        let this = this.downgrade();
        cx.spawn(async move |cx| {
            let metadata = fs.metadata(&path).await;
            if matches!(metadata, Ok(Some(metadata)) if !metadata.is_dir) {
                this.update(cx, |this, cx| {
                    this.known.get_mut().insert(key, true);
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
        None
    }

    /// Has the files that were missing looked up again, as the agent may have written them.
    pub(super) fn forget_missing(&mut self) {
        self.known.get_mut().retain(|_, exists| *exists);
    }
}

/// The line of a `#L12` or `#L12-L20` fragment, as code hosts write them.
fn line_of_fragment(fragment: &str) -> Option<u32> {
    let digits = fragment.strip_prefix(['L', 'l'])?;
    let end = digits
        .find(|character: char| !character.is_ascii_digit())
        .unwrap_or(digits.len());
    digits.get(..end)?.parse().ok()
}

/// Documents, archives and sounds, which the editor can't show. Installers and disk images are
/// not among them, so that a click on what an agent sent never starts one.
const SYSTEM_APP_EXTENSIONS: &[&str] = &[
    "7z", "doc", "docx", "epub", "gz", "key", "numbers", "pages", "pdf", "ppt", "pptx", "tar",
    "tgz", "xls", "xlsx", "zip",
];

fn opens_in_system_app(path: &Path) -> bool {
    FileKind::of(path) == FileKind::Audio
        || path.extension().is_some_and(|extension| {
            let extension = extension.to_string_lossy().to_lowercase();
            SYSTEM_APP_EXTENSIONS.contains(&extension.as_str())
        })
}

/// Opens a file the user clicked in the editor window, at the line it names.
pub(super) fn open_file(
    file: PathWithPosition,
    project: Option<PathBuf>,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(app_state) = AppState::try_global(cx) else {
        log::error!("no app state to open {}", file.path.display());
        return;
    };
    window
        .spawn(cx, async move |cx| {
            let is_on_disk = open_in_editor::is_on_disk(
                app_state.fs.as_ref(),
                &file.path,
                open_in_editor::FILE_IS_MISSING,
                cx,
            );
            if !is_on_disk.await {
                return anyhow::Ok(());
            }
            if opens_in_system_app(&file.path) {
                // A link can carry the name of a document and lead to something else.
                let real = app_state.fs.canonicalize(&file.path).await?;
                cx.update(|_, cx| {
                    if opens_in_system_app(&real) {
                        system_open::open_with_system(&real, cx);
                    } else {
                        cx.reveal_path(&real);
                    }
                })?;
                return Ok(());
            }
            let opened = cx
                .update(|_, cx| {
                    open_in_editor::open_paths_in(
                        vec![file.path.clone()],
                        project.as_deref(),
                        true,
                        cx,
                    )
                })?
                .await?;
            let Some(row) = file.row else {
                return Ok(());
            };
            let OpenResult {
                window: editor_window,
                workspace,
                opened_items,
            } = opened;
            let item = cx.update(|_, cx| {
                open_in_editor::opened_item_for_path(opened_items, &workspace, &file.path, cx)
            })??;
            let point = language::Point::new(
                row.saturating_sub(1),
                file.column.unwrap_or(1).saturating_sub(1),
            );
            editor_window.update(cx, |_, window, cx| {
                if let Some(editor) = item.downcast::<Editor>() {
                    editor.update(cx, |editor, cx| {
                        editor.go_to_singleton_buffer_point(point, window, cx)
                    });
                }
            })
        })
        .detach_and_log_err(cx);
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
            target("main.rs:12-20"),
            file("/code/app/main.rs", Some(12), None)
        );
        assert_eq!(
            target("src/main.rs:12-20"),
            file("/code/app/src/main.rs", Some(12), None)
        );
        assert_eq!(
            target("file:///etc/hosts:3-4"),
            file("/etc/hosts", Some(3), None)
        );
        assert_eq!(
            target("2026-12-25.md"),
            file("/code/app/2026-12-25.md", None, None)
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
