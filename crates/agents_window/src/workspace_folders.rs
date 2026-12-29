use std::path::PathBuf;

use gpui::App;
use workspace::MultiWorkspace;

use crate::folders_of;

pub(crate) fn folders_of_multi_workspace(
    multi_workspace: &MultiWorkspace,
    cx: &App,
) -> Vec<PathBuf> {
    let active = multi_workspace.workspace();
    let mut folders = folders_of(active.read(cx), cx);
    for workspace in multi_workspace.workspaces() {
        for folder in folders_of(workspace.read(cx), cx) {
            if !folders.contains(&folder) {
                folders.push(folder);
            }
        }
    }
    folders
}
