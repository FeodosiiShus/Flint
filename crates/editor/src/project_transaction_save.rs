use collections::HashSet;
use gpui::{App, AsyncWindowContext, Entity, EntityId, WeakEntity};
use language::Buffer;
use util::ResultExt as _;
use workspace::{Workspace, item::ItemHandle};

pub(crate) async fn save_hidden_buffers(
    buffers: Vec<Entity<Buffer>>,
    workspace: WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
) {
    let Some(workspace_entity) = workspace.upgrade() else {
        return;
    };
    let Ok((displayed, project)) = cx.update(|_, cx| {
        let workspace = workspace_entity.read(cx);
        (
            displayed_buffers(workspace, cx),
            workspace.project().clone(),
        )
    }) else {
        return;
    };

    let mut seen = HashSet::default();
    let mut to_save = Vec::new();
    for buffer in buffers {
        if !seen.insert(buffer.entity_id()) || displayed.contains(&buffer.entity_id()) {
            continue;
        }
        let saveable = buffer.read_with(cx, |buffer, _| {
            buffer.is_dirty() && !buffer.read_only() && buffer.file().is_some()
        });
        if saveable {
            to_save.push(buffer);
        }
    }

    let mut failures = Vec::new();
    for buffer in to_save {
        let file_name = buffer.read_with(cx, |buffer, _| {
            buffer
                .file()
                .and_then(|file| file.path().file_name())
                .unwrap_or_default()
                .to_string()
        });
        let save = project.update(cx, |project, cx| project.save_buffer(buffer, cx));
        if let Err(error) = save.await {
            log::error!("Failed to save {file_name}: {error:#}");
            failures.push((file_name, error));
        }
    }

    if failures.is_empty() {
        return;
    }
    let message = match failures.as_slice() {
        [(file_name, error)] => format!("Could not save {file_name}: {error:#}"),
        failures => {
            let details = failures
                .iter()
                .map(|(file_name, error)| format!("{file_name}: {error:#}"))
                .collect::<Vec<_>>()
                .join("\n");
            format!("Could not save {} files:\n{details}", failures.len())
        }
    };
    workspace
        .update(cx, |workspace, cx| workspace.show_error(message, cx))
        .log_err();
}

fn displayed_buffers(workspace: &Workspace, cx: &App) -> HashSet<EntityId> {
    let mut displayed = HashSet::default();
    let mut panes = workspace.panes().to_vec();
    for dock in workspace.all_docks() {
        if let Some(pane) = dock
            .read(cx)
            .active_panel()
            .and_then(|panel| panel.pane(cx))
        {
            panes.push(pane);
        }
    }
    for pane in panes {
        for item in pane.read(cx).items() {
            displayed.extend(ItemHandle::project_item_model_ids(&**item, cx));
        }
    }
    displayed
}
