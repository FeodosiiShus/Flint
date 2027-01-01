use super::*;

pub(crate) type PathMenuAction = Rc<dyn Fn(PathBuf, &mut Window, &mut App)>;

pub(crate) struct PathMenuActions {
    pub open: PathMenuAction,
    pub open_in_flint: PathMenuAction,
    pub reveal: Rc<dyn Fn(PathBuf, bool, &mut Window, &mut App)>,
}

pub(crate) fn extend_path_menu(
    mut menu: ContextMenu,
    path: &Path,
    is_directory: bool,
    deleted: bool,
    directory: &Path,
    actions: PathMenuActions,
    include_copy_path: bool,
) -> ContextMenu {
    let PathMenuActions {
        open,
        open_in_flint,
        reveal,
    } = actions;
    let full_path = path.to_string_lossy().into_owned();
    let relative_path = relative_path(path, directory);
    let path = path.to_path_buf();
    let entry = |label: &'static str, action: PathMenuAction| {
        let path = path.clone();
        ContextMenuEntry::new(label)
            .disabled(deleted)
            .handler(move |window, cx| action(path.clone(), window, cx))
    };
    if !is_directory {
        menu = menu
            .item(entry("Open", open))
            .item(entry("Open in Flint", open_in_flint))
            .separator();
    }
    let reveal_action: PathMenuAction = {
        let reveal = reveal.clone();
        Rc::new(move |path, window, cx| reveal(path, is_directory, window, cx))
    };
    menu = menu
        .item(entry(
            ui::utils::reveal_in_file_manager_label(false),
            reveal_action,
        ))
        .separator();
    if include_copy_path {
        menu = menu.entry("Copy Path", None, move |_, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(full_path.clone()))
        });
    }
    menu.entry("Copy Relative Path", None, move |_, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(relative_path.clone()))
    })
}

pub(crate) fn path_menu(
    path: &Path,
    is_directory: bool,
    deleted: bool,
    directory: &Path,
    window: &mut Window,
    cx: &mut App,
    actions: PathMenuActions,
) -> Entity<ContextMenu> {
    let path = path.to_path_buf();
    let directory = directory.to_path_buf();
    ContextMenu::build(window, cx, move |menu, _, _| {
        extend_path_menu(
            menu,
            &path,
            is_directory,
            deleted,
            &directory,
            actions,
            true,
        )
    })
}

pub(crate) fn reveal_in_file_manager(
    fs: Arc<dyn Fs>,
    path: PathBuf,
    missing: &'static str,
    window: &Window,
    cx: &mut App,
) {
    window
        .spawn(cx, async move |cx| {
            if open_in_editor::is_on_disk(fs.as_ref(), &path, missing, cx).await {
                cx.update(|_, cx| cx.reveal_path(&path)).ok();
            }
        })
        .detach();
}
