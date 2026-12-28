use anyhow::{Context as _, Result};
use editor::Editor;
use fs::Fs;
use gpui::WeakEntity;
use migrator::{migrate_keymap, migrate_settings};
use settings::{KeymapFile, SettingsStore};
use util::ResultExt;
use workspace::notifications::NotifyResultExt;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{Entity, EventEmitter, Global, Task};
use ui::{Banner, prelude::*};
use workspace::item::ItemHandle;
use workspace::{ToolbarItemEvent, ToolbarItemLocation, ToolbarItemView, Workspace};

#[derive(Debug, Copy, Clone, PartialEq)]
pub enum MigrationType {
    Keymap,
    Settings,
}

pub struct MigrationBanner {
    workspace: WeakEntity<Workspace>,
    migration_type: Option<MigrationType>,
    should_migrate_task: Option<Task<()>>,
    text: Option<SharedString>,
    writing: bool,
}

pub enum MigrationEvent {
    ContentChanged {
        migration_type: MigrationType,
        migrating_in_memory: bool,
    },
}

pub struct MigrationNotification;

impl EventEmitter<MigrationEvent> for MigrationNotification {}

impl MigrationNotification {
    pub fn try_global(cx: &App) -> Option<Entity<Self>> {
        cx.try_global::<GlobalMigrationNotification>()
            .map(|notifier| notifier.0.clone())
    }

    pub fn set_global(notifier: Entity<Self>, cx: &mut App) {
        cx.set_global(GlobalMigrationNotification(notifier));
    }
}

struct GlobalMigrationNotification(Entity<MigrationNotification>);

impl Global for GlobalMigrationNotification {}

impl MigrationBanner {
    pub fn new(workspace: WeakEntity<Workspace>, cx: &mut Context<Self>) -> Self {
        if let Some(notifier) = MigrationNotification::try_global(cx) {
            cx.subscribe(
                &notifier,
                move |migrator_banner, _, event: &MigrationEvent, cx| {
                    migrator_banner.handle_notification(event, cx);
                },
            )
            .detach();
        }
        Self {
            workspace,
            migration_type: None,
            should_migrate_task: None,
            text: None,
            writing: false,
        }
    }

    fn handle_notification(&mut self, event: &MigrationEvent, cx: &mut Context<Self>) {
        match event {
            MigrationEvent::ContentChanged {
                migration_type,
                migrating_in_memory,
            } => {
                if *migrating_in_memory {
                    self.migration_type = Some(*migration_type);
                    self.show(cx);
                } else {
                    cx.emit(ToolbarItemEvent::ChangeLocation(
                        ToolbarItemLocation::Hidden,
                    ));
                    self.reset(cx);
                };
            }
        }
    }

    fn show(&mut self, cx: &mut Context<Self>) {
        let (file_type, backup_file_name) = match self.migration_type {
            Some(MigrationType::Keymap) => (
                "keymap",
                paths::keymap_backup_file()
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
            ),
            Some(MigrationType::Settings) => (
                "settings",
                paths::settings_backup_file()
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
            ),
            None => return,
        };

        let migration_text = format!(
            "Your {} file uses deprecated settings which can be \
            automatically updated. A backup will be saved to {}",
            file_type, backup_file_name
        );

        self.text = Some(migration_text.into());

        cx.emit(ToolbarItemEvent::ChangeLocation(
            ToolbarItemLocation::Secondary,
        ));
        cx.notify();
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        self.should_migrate_task.take();
        self.migration_type.take();
        self.text.take();
        self.writing = false;
        cx.notify();
    }
}

impl EventEmitter<ToolbarItemEvent> for MigrationBanner {}

impl ToolbarItemView for MigrationBanner {
    fn set_active_pane_item(
        &mut self,
        active_pane_item: Option<&dyn ItemHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> ToolbarItemLocation {
        self.reset(cx);

        let Some(target) = active_pane_item
            .and_then(|item| item.act_as::<Editor>(cx))
            .and_then(|editor| editor.update(cx, |editor, cx| editor.target_file_abs_path(cx)))
        else {
            return ToolbarItemLocation::Hidden;
        };

        let fs = <dyn Fs>::global(cx);
        let pending_migration = cx.background_spawn(pending_migration(target, fs));
        self.should_migrate_task = Some(cx.spawn_in(window, async move |this, cx| {
            if let Some(migration_type) = pending_migration.await {
                this.update(cx, |this, cx| {
                    this.migration_type = Some(migration_type);
                    this.show(cx);
                })
                .log_err();
            }
        }));

        ToolbarItemLocation::Hidden
    }
}

impl Render for MigrationBanner {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let migration_type = self.migration_type;
        let writing = self.writing;
        v_flex()
            .w_full()
            .px(px(8.))
            .py(px(4.))
            .child(
                Banner::new()
                    .severity(Severity::Warning)
                    // In a narrow pane the button goes under the text.
                    .wrap_content(true)
                    .when_some(self.text.clone(), |banner, text| {
                        banner.child(
                            div()
                                .debug_selector(|| "MIGRATION_TEXT".into())
                                .child(Label::new(text)),
                        )
                    })
                    .action_slot(
                        div().debug_selector(|| "BACKUP_AND_MIGRATE".into()).child(
                            Button::new("backup-and-migrate", "Backup and Update")
                                .style(ButtonStyle::Secondary)
                                .disabled(writing)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if this.writing {
                                        return;
                                    }
                                    let Some(migration_type) = migration_type else {
                                        return;
                                    };
                                    this.writing = true;
                                    cx.notify();
                                    let fs = <dyn Fs>::global(cx);
                                    let task = match migration_type {
                                        MigrationType::Keymap => {
                                            cx.background_spawn(write_keymap_migration(fs.clone()))
                                        }
                                        MigrationType::Settings => cx
                                            .background_spawn(write_settings_migration(fs.clone())),
                                    };
                                    let workspace = this.workspace.clone();
                                    cx.spawn_in(window, async move |this, mut cx| {
                                        let notified = task
                                            .await
                                            .notify_workspace_async_err(workspace, &mut cx);
                                        let updated = this
                                            .update_in(cx, |this, _, cx| {
                                                this.writing = false;
                                                cx.notify();
                                            })
                                            .ok();
                                        notified.or(updated)
                                    })
                                    .detach();
                                })),
                        ),
                    ),
            )
            .into_any_element()
    }
}

/// The migration to offer for the file at `target`, if it is an outdated settings or keymap file.
async fn pending_migration(target: PathBuf, fs: Arc<dyn Fs>) -> Option<MigrationType> {
    // Files are opened by their resolved path, so a linked config file arrives as the link's target.
    let is_target = async |config_file: &Path| {
        target == config_file
            || fs
                .canonicalize(config_file)
                .await
                .is_ok_and(|resolved| target == resolved)
    };
    let (migration_type, should_migrate) = if is_target(paths::keymap_file()).await {
        (
            MigrationType::Keymap,
            should_migrate_keymap(fs.clone()).await,
        )
    } else if is_target(paths::settings_file()).await {
        (
            MigrationType::Settings,
            should_migrate_settings(fs.clone()).await,
        )
    } else {
        return None;
    };
    matches!(should_migrate, Ok(true)).then_some(migration_type)
}

async fn should_migrate_keymap(fs: Arc<dyn Fs>) -> Result<bool> {
    let old_text = KeymapFile::load_keymap_file(&fs).await?;
    if let Ok(Some(_)) = migrate_keymap(&old_text) {
        return Ok(true);
    };
    Ok(false)
}

async fn should_migrate_settings(fs: Arc<dyn Fs>) -> Result<bool> {
    let old_text = SettingsStore::load_settings(&fs).await?;
    if let Ok(Some(_)) = migrate_settings(&old_text) {
        return Ok(true);
    };
    Ok(false)
}

async fn write_keymap_migration(fs: Arc<dyn Fs>) -> Result<()> {
    let old_text = KeymapFile::load_keymap_file(&fs).await?;
    let Ok(Some(new_text)) = migrate_keymap(&old_text) else {
        return Ok(());
    };
    let keymap_path = paths::keymap_file().as_path();
    if fs.is_file(keymap_path).await {
        fs.atomic_write(paths::keymap_backup_file().to_path_buf(), old_text)
            .await
            .with_context(|| "Failed to create settings backup in home directory".to_string())?;
        let resolved_path = fs
            .canonicalize(keymap_path)
            .await
            .with_context(|| format!("Failed to canonicalize keymap path {:?}", keymap_path))?;
        fs.atomic_write(resolved_path.clone(), new_text)
            .await
            .with_context(|| format!("Failed to write keymap to file {:?}", resolved_path))?;
    } else {
        fs.atomic_write(keymap_path.to_path_buf(), new_text)
            .await
            .with_context(|| format!("Failed to write keymap to file {:?}", keymap_path))?;
    }
    Ok(())
}

async fn write_settings_migration(fs: Arc<dyn Fs>) -> Result<()> {
    let old_text = SettingsStore::load_settings(&fs).await?;
    let Ok(Some(new_text)) = migrate_settings(&old_text) else {
        return Ok(());
    };
    let settings_path = paths::settings_file().as_path();
    if fs.is_file(settings_path).await {
        fs.atomic_write(paths::settings_backup_file().to_path_buf(), old_text)
            .await
            .with_context(|| "Failed to create settings backup in home directory".to_string())?;
        let resolved_path = fs
            .canonicalize(settings_path)
            .await
            .with_context(|| format!("Failed to canonicalize settings path {:?}", settings_path))?;
        fs.atomic_write(resolved_path.clone(), new_text)
            .await
            .with_context(|| format!("Failed to write settings to file {:?}", resolved_path))?;
    } else {
        fs.atomic_write(settings_path.to_path_buf(), new_text)
            .await
            .with_context(|| format!("Failed to write settings to file {:?}", settings_path))?;
    }
    Ok(())
}

#[cfg(test)]
mod migrate_tests;
