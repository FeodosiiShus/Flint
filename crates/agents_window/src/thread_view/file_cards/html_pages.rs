//! Opens a page the agent wrote rendered: from its code block, or from the menu of its file.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context as _, Result, ensure};
use fs::Fs;
use gpui::{AnyElement, App, ElementId, PromptLevel, SharedString, Window};
use html_view::Page;
use markdown::MarkdownElement;
use ui::{ContextMenu, IconButton, Tooltip, prelude::*};
use util::ResultExt as _;
use workspace::{AppState, notifications::DetachAndPromptErr as _};

/// More than a page an agent writes, and little enough to hand to the web engine at once.
const LARGEST_FILE: u64 = 8 * 1024 * 1024;
const FAILED: &str = "Could not open the page";

/// Gives the code blocks of `element` that are pages a button that opens them.
pub(in crate::thread_view) fn with_page_buttons(element: MarkdownElement) -> MarkdownElement {
    element.code_block_button(button)
}

fn button(start: usize, block: &str, cx: &App) -> Option<AnyElement> {
    html_view::viewer(cx)?;
    let page = html_view::page_in_block(block)?;
    let button = IconButton::new(
        ElementId::NamedInteger("open-rendered-page".into(), start as u64),
        IconName::Eye,
    )
    .icon_size(IconSize::Small)
    .icon_color(Color::Muted)
    .tooltip(Tooltip::text("Open Rendered"))
    .on_click(move |_, window, cx| open(page.clone(), window, cx));
    Some(
        div()
            .debug_selector(|| "open-rendered-page".into())
            .child(button)
            .into_any_element(),
    )
}

fn open(page: Page, window: &mut Window, cx: &mut App) {
    let Some(viewer) = html_view::viewer(cx) else {
        return;
    };
    if let Err(error) = viewer.open(page, window, cx) {
        let answer = window.prompt(
            PromptLevel::Critical,
            FAILED,
            Some(&format!("{error:#}")),
            &["OK"],
            cx,
        );
        cx.spawn(async move |_| {
            answer.await.log_err();
        })
        .detach();
    }
}

/// Offers to open `path` rendered if it is an HTML file.
pub(super) fn add_menu_entry(menu: ContextMenu, path: &Path, is_missing: bool) -> ContextMenu {
    if !html_view::is_page_file(path) {
        return menu;
    }
    let path = path.to_path_buf();
    menu.item(
        ui::ContextMenuEntry::new("Open Rendered")
            .disabled(is_missing)
            .handler(move |window, cx| open_file(path.clone(), window, cx)),
    )
}

fn open_file(path: PathBuf, window: &mut Window, cx: &mut App) {
    let Some(app_state) = AppState::try_global(cx) else {
        return;
    };
    let fs = app_state.fs.clone();
    window
        .spawn(cx, async move |cx| {
            let page = cx
                .background_spawn(async move { read(path, fs).await })
                .await?;
            cx.update(|window, cx| open(page, window, cx))
        })
        .detach_and_prompt_err(FAILED, window, cx, |_, _, _| None);
}

async fn read(path: PathBuf, fs: Arc<dyn Fs>) -> Result<Page> {
    let metadata = fs
        .metadata(&path)
        .await?
        .context("This file does not exist.")?;
    ensure!(
        metadata.len <= LARGEST_FILE,
        "The file is too large to show."
    );
    let source = fs.load(&path).await?;
    let title = html_view::sandbox::title(&source)
        .map(str::to_string)
        .or_else(|| Some(path.file_name()?.to_string_lossy().into_owned()))
        .unwrap_or_default();
    Ok(Page {
        source: SharedString::from(source),
        title: title.into(),
    })
}
