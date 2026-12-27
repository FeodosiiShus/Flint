use super::*;
use db::{query, sqlez::domain::Domain, sqlez_macros::sql};
use workspace::WorkspaceDb;

impl SerializableItem for KeymapEditor {
    fn serialized_item_kind() -> &'static str {
        "KeymapEditor"
    }

    fn cleanup(
        workspace_id: workspace::WorkspaceId,
        alive_items: Vec<workspace::ItemId>,
        _window: &mut Window,
        cx: &mut App,
    ) -> gpui::Task<gpui::Result<()>> {
        let db = KeybindingEditorDb::global(cx);
        workspace::delete_unloaded_items(alive_items, workspace_id, "keybinding_editors", &db, cx)
    }

    fn deserialize(
        _project: Entity<project::Project>,
        workspace: WeakEntity<Workspace>,
        workspace_id: workspace::WorkspaceId,
        item_id: workspace::ItemId,
        window: &mut Window,
        cx: &mut App,
    ) -> gpui::Task<gpui::Result<Entity<Self>>> {
        let db = KeybindingEditorDb::global(cx);
        window.spawn(cx, async move |cx| {
            if db.get_keybinding_editor(item_id, workspace_id)?.is_some() {
                cx.update(|window, cx| cx.new(|cx| KeymapEditor::new(workspace, window, cx)))
            } else {
                Err(anyhow!("No keybinding editor to deserialize"))
            }
        })
    }

    fn serialize(
        &mut self,
        workspace: &mut Workspace,
        item_id: workspace::ItemId,
        _closing: bool,
        cx: &mut ui::Context<Self>,
    ) -> Option<gpui::Task<gpui::Result<()>>> {
        let workspace_id = workspace.database_id()?;
        let db = KeybindingEditorDb::global(cx);
        Some(cx.background_spawn(
            async move { db.save_keybinding_editor(item_id, workspace_id).await },
        ))
    }

    fn should_serialize(&self, _event: &Self::Event) -> bool {
        false
    }
}

pub struct KeybindingEditorDb(db::sqlez::thread_safe_connection::ThreadSafeConnection);

impl Domain for KeybindingEditorDb {
    const NAME: &str = stringify!(KeybindingEditorDb);

    const MIGRATIONS: &[&str] = &[sql!(
            CREATE TABLE keybinding_editors (
                workspace_id INTEGER,
                item_id INTEGER UNIQUE,

                PRIMARY KEY(workspace_id, item_id),
                FOREIGN KEY(workspace_id) REFERENCES workspaces(workspace_id)
                ON DELETE CASCADE
            ) STRICT;
    )];
}

db::static_connection!(KeybindingEditorDb, [WorkspaceDb]);

impl KeybindingEditorDb {
    query! {
        pub async fn save_keybinding_editor(
            item_id: workspace::ItemId,
            workspace_id: workspace::WorkspaceId
        ) -> Result<()> {
            INSERT OR REPLACE INTO keybinding_editors(item_id, workspace_id)
            VALUES (?, ?)
        }
    }

    query! {
        pub fn get_keybinding_editor(
            item_id: workspace::ItemId,
            workspace_id: workspace::WorkspaceId
        ) -> Result<Option<workspace::ItemId>> {
            SELECT item_id
            FROM keybinding_editors
            WHERE item_id = ? AND workspace_id = ?
        }
    }
}
