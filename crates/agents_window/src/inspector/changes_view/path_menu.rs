use super::*;

pub(in crate::inspector) struct InspectorPathMenu {
    pub(in crate::inspector) path: PathBuf,
    pub(in crate::inspector) inspector: WeakEntity<Inspector>,
    pub(in crate::inspector) include_copy_path: bool,
    pub(in crate::inspector) row: Option<u32>,
}

pub(in crate::inspector) fn extend_inspector_path_menu(
    menu: ContextMenu,
    request: InspectorPathMenu,
    cx: &mut App,
) -> ContextMenu {
    let InspectorPathMenu {
        path,
        inspector,
        include_copy_path,
        row,
    } = request;
    let path = path.as_path();
    let Some(inspector_entity) = inspector.upgrade() else {
        return menu;
    };
    let (deleted, directory, fs) = inspector_entity.read_with(cx, |inspector, _| {
        (
            inspector.file_tree.deleted.contains(path),
            inspector.directory.clone(),
            inspector.disk_sync.fs.clone(),
        )
    });
    let actions = path_menu_actions(inspector, fs, row);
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
