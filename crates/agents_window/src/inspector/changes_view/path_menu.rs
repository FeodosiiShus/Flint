use super::*;

pub(in crate::inspector) fn extend_inspector_path_menu(
    menu: ContextMenu,
    path: &Path,
    inspector: &WeakEntity<Inspector>,
    include_copy_path: bool,
    row: Option<u32>,
    cx: &mut App,
) -> ContextMenu {
    let Some(inspector_entity) = inspector.upgrade() else {
        return menu;
    };
    let (deleted, directory, fs) = inspector_entity.read_with(cx, |inspector, _| {
        (
            inspector.file_tree.deleted_files.contains(path),
            inspector.directory.clone(),
            inspector.fs.clone(),
        )
    });
    let actions = path_menu_actions(inspector.clone(), fs, row);
    extend_path_menu(
        menu,
        path,
        false,
        deleted,
        &directory,
        actions,
        include_copy_path,
    )
}

fn path_menu_actions(
    inspector: WeakEntity<Inspector>,
    fs: Arc<dyn Fs>,
    row: Option<u32>,
) -> PathMenuActions {
    let open_inspector = inspector.clone();
    let open: PathMenuAction = Rc::new(move |path, window, cx| {
        open_inspector
            .update(cx, |this, cx| this.open_file(path, window, cx))
            .ok();
    });
    let open_in_flint: PathMenuAction = Rc::new(move |path, _window, cx| {
        inspector
            .update(cx, |_, cx| cx.emit(InspectorEvent::OpenInFlint(path, row)))
            .ok();
    });
    let reveal: Rc<dyn Fn(PathBuf, bool, &mut Window, &mut App)> =
        Rc::new(move |path, is_directory, window, cx| {
            let missing = if is_directory {
                open_in_editor::FOLDER_IS_MISSING
            } else {
                open_in_editor::FILE_IS_MISSING
            };
            reveal_in_file_manager(fs.clone(), path, missing, window, cx);
        });
    PathMenuActions {
        open,
        open_in_flint,
        reveal,
    }
}
