use std::{any::TypeId, sync::Arc};

use cloud_api_types::ExtensionProvides;
use command_palette_hooks::CommandPaletteFilter;
use extension_host::{ExtensionManifest, ExtensionStore};
use fuzzy::{StringMatch, StringMatchCandidate, match_strings};
use gpui::{App, Context, DismissEvent, Entity, Task, Window};
use picker::{Picker, PickerDelegate};
use ui::{ListItem, prelude::*};
use util::ResultExt;
use workspace::Workspace;
use zed_actions::ExtensionCategoryFilter;

use crate::{
    DevExtensionNotInstalledError, ExtensionsPage, InstallDevExtension, RebuildDevExtension,
    project_extensions,
};

pub(super) fn init(cx: &mut App) {
    project_extensions::init(cx);
    let store = ExtensionStore::global(cx);
    update_rebuild_dev_extension_visibility(&store, cx);
    cx.observe(&store, |store, cx| {
        update_rebuild_dev_extension_visibility(&store, cx);
    })
    .detach();
    cx.observe_new(register_workspace_actions).detach();
}

fn update_rebuild_dev_extension_visibility(store: &Entity<ExtensionStore>, cx: &mut App) {
    let has_dev_extensions = store.read(cx).dev_extensions().next().is_some();
    CommandPaletteFilter::update_global(cx, |filter, _cx| {
        if has_dev_extensions {
            filter.show_action_types(&[TypeId::of::<RebuildDevExtension>()]);
        } else {
            filter.hide_action_types(&[TypeId::of::<RebuildDevExtension>()]);
        }
    });
}

fn register_workspace_actions(
    workspace: &mut Workspace,
    window: Option<&mut Window>,
    _cx: &mut Context<Workspace>,
) {
    if window.is_none() {
        return;
    }
    workspace
        .register_action(open_extensions_page)
        .register_action(install_dev_extension)
        .register_action(rebuild_dev_extension);
}

fn open_extensions_page(
    workspace: &mut Workspace,
    action: &zed_actions::Extensions,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let provides_filter = action.category_filter.map(|category| match category {
        ExtensionCategoryFilter::Themes => ExtensionProvides::Themes,
        ExtensionCategoryFilter::IconThemes => ExtensionProvides::IconThemes,
        ExtensionCategoryFilter::Languages => ExtensionProvides::Languages,
        ExtensionCategoryFilter::Grammars => ExtensionProvides::Grammars,
        ExtensionCategoryFilter::LanguageServers => ExtensionProvides::LanguageServers,
        ExtensionCategoryFilter::Snippets => ExtensionProvides::Snippets,
        ExtensionCategoryFilter::DebugAdapters => ExtensionProvides::DebugAdapters,
    });

    let existing = workspace
        .active_pane()
        .read(cx)
        .items()
        .find_map(|item| item.downcast::<ExtensionsPage>());

    if let Some(existing) = existing {
        existing.update(cx, |extensions_page, cx| {
            update_existing_extensions_page(
                extensions_page,
                provides_filter,
                action.id.as_deref(),
                window,
                cx,
            );
        });

        workspace.activate_item(&existing, true, true, window, cx);
    } else {
        let extensions_page =
            ExtensionsPage::new(provides_filter, action.id.as_deref(), window, cx);
        workspace.add_item_to_active_pane(Box::new(extensions_page), None, true, window, cx)
    }
}

fn update_existing_extensions_page(
    extensions_page: &mut ExtensionsPage,
    provides_filter: Option<ExtensionProvides>,
    focus_extension_id: Option<&str>,
    window: &mut Window,
    cx: &mut Context<ExtensionsPage>,
) {
    if provides_filter.is_some() {
        extensions_page.change_provides_filter(provides_filter, cx);
    }
    if let Some(id) = focus_extension_id {
        extensions_page.focus_extension(id, window, cx);
    }
}

fn install_dev_extension(
    workspace: &mut Workspace,
    _: &InstallDevExtension,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let store = ExtensionStore::global(cx);
    let prompt = workspace.prompt_for_open_path(
        gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        },
        project::DirectoryLister::Local(
            workspace.project().clone(),
            workspace.app_state().fs.clone(),
        ),
        window,
        cx,
    );

    let workspace_handle = cx.entity().downgrade();
    window
        .spawn(cx, async move |cx| {
            let extension_path = match prompt.await.map_err(anyhow::Error::from) {
                Ok(Some(mut paths)) => paths.pop()?,
                Ok(None) => return None,
                Err(err) => {
                    workspace_handle
                        .update(cx, |workspace, cx| {
                            workspace
                                .show_error(workspace_error::PortalError::new(err.to_string()), cx);
                        })
                        .ok();
                    return None;
                }
            };

            let install_task = store.update(cx, |store, cx| {
                store.install_dev_extension(extension_path, cx)
            });

            match install_task.await {
                Ok(_) => {}
                Err(err) => {
                    log::error!("Failed to install dev extension: {:?}", err);
                    workspace_handle
                        .update(cx, |workspace, cx| {
                            // NOTE: using `anyhow::context` here ends up not printing
                            // the error
                            workspace.show_error(
                                format!("Failed to install dev extension: {}", err),
                                cx,
                            );
                        })
                        .ok();
                }
            }

            Some(())
        })
        .detach();
}

fn rebuild_dev_extension(
    workspace: &mut Workspace,
    action: &RebuildDevExtension,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    if let Some(target_id) = action.extension_id.as_deref() {
        let extension_id = ExtensionStore::global(cx)
            .read(cx)
            .dev_extensions()
            .find_map(|m| {
                if m.id.as_ref() == target_id {
                    Some(m.id.clone())
                } else {
                    None
                }
            });
        if let Some(extension_id) = extension_id {
            ExtensionStore::global(cx).update(cx, |store, cx| {
                store.rebuild_dev_extension(extension_id, cx);
            });
        } else {
            workspace.show_error(
                DevExtensionNotInstalledError {
                    extension_id: Some(SharedString::from(target_id.to_owned())),
                },
                cx,
            );
        }
        return;
    }

    let dev_extensions = ExtensionStore::global(cx)
        .read(cx)
        .dev_extensions()
        .cloned()
        .collect::<Vec<_>>();

    match dev_extensions.len() {
        0 => {
            workspace.show_error(DevExtensionNotInstalledError::default(), cx);
        }
        1 => {
            if let Some(extension) = dev_extensions.first() {
                let extension_id = extension.id.clone();
                ExtensionStore::global(cx).update(cx, |store, cx| {
                    store.rebuild_dev_extension(extension_id, cx);
                });
            }
        }
        _ => {
            workspace.toggle_modal(window, cx, |window, cx| {
                let delegate = DevExtensionRebuildPickerDelegate::new(dev_extensions);
                Picker::uniform_list(delegate, window, cx).head_height(px(36.))
            });
        }
    }
}

struct DevExtensionRebuildPickerDelegate {
    entries: Vec<Arc<ExtensionManifest>>,
    matches: Vec<StringMatch>,
    selected_index: usize,
}

impl DevExtensionRebuildPickerDelegate {
    fn new(manifests: Vec<Arc<ExtensionManifest>>) -> Self {
        let matches = manifests
            .iter()
            .enumerate()
            .map(|(ix, manifest)| StringMatch {
                candidate_id: ix,
                score: 0.0,
                positions: Vec::new(),
                string: manifest.name.clone(),
            })
            .collect();

        Self {
            entries: manifests,
            matches,
            selected_index: 0,
        }
    }
}

impl PickerDelegate for DevExtensionRebuildPickerDelegate {
    type ListItem = ListItem;

    fn name() -> &'static str {
        "dev-extension-rebuild"
    }

    fn match_count(&self) -> usize {
        self.matches.len()
    }

    fn selected_index(&self) -> usize {
        self.selected_index
    }

    fn set_selected_index(
        &mut self,
        ix: usize,
        _window: &mut Window,
        _cx: &mut Context<Picker<Self>>,
    ) {
        self.selected_index = ix;
    }

    fn selected_index_changed(
        &self,
        _ix: usize,
        _window: &mut Window,
        _cx: &mut Context<Picker<Self>>,
    ) -> Option<Box<dyn Fn(&mut Window, &mut App) + 'static>> {
        None
    }

    fn update_matches(
        &mut self,
        query: String,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Task<()> {
        let background = cx.background_executor().clone();
        let candidates = self
            .entries
            .iter()
            .enumerate()
            .map(|(ix, manifest)| StringMatchCandidate::new(ix, manifest.name.as_ref()))
            .collect::<Vec<_>>();

        cx.spawn_in(window, async move |this, cx| {
            let matches = if query.is_empty() {
                candidates
                    .into_iter()
                    .enumerate()
                    .map(|(index, candidate)| StringMatch {
                        candidate_id: index,
                        string: candidate.string,
                        positions: Vec::new(),
                        score: 0.0,
                    })
                    .collect()
            } else {
                match_strings(
                    &candidates,
                    &query,
                    false,
                    true,
                    100,
                    &Default::default(),
                    background,
                )
                .await
            };

            this.update(cx, |this, _cx| {
                this.delegate.matches = matches;
                this.delegate.selected_index = this
                    .delegate
                    .selected_index
                    .min(this.delegate.matches.len().saturating_sub(1));
            })
            .log_err();
        })
    }

    fn confirm(&mut self, _secondary: bool, _window: &mut Window, cx: &mut Context<Picker<Self>>) {
        let Some(mat) = self.matches.get(self.selected_index) else {
            return;
        };

        let Some(entry) = self.entries.get(mat.candidate_id) else {
            return;
        };
        let extension_id = entry.id.clone();
        ExtensionStore::global(cx).update(cx, |store, cx| {
            store.rebuild_dev_extension(extension_id, cx);
        });

        cx.emit(DismissEvent);
    }

    fn dismissed(&mut self, _window: &mut Window, _cx: &mut Context<Picker<Self>>) {}

    fn placeholder_text(&self, _window: &mut Window, _cx: &mut App) -> Arc<str> {
        Arc::from("Rebuild dev extension…")
    }

    fn render_match(
        &self,
        ix: usize,
        selected: bool,
        _window: &mut Window,
        _cx: &mut Context<Picker<Self>>,
    ) -> Option<Self::ListItem> {
        let mat = self.matches.get(ix)?;
        let entry = self.entries.get(mat.candidate_id)?;

        let item = ListItem::new(("dev-extension-list-item", mat.candidate_id))
            .popup_row_style(ui::PopupRowStyle::Picker)
            .inset(true)
            .toggle_state(selected)
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .gap(px(8.))
                    .child(Label::new(entry.name.clone()))
                    .child(
                        Label::new(format!("{} • v{}", entry.id, entry.version))
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    ),
            );

        Some(item)
    }

    fn no_matches_text(&self, _window: &mut Window, _cx: &mut App) -> Option<SharedString> {
        Some("No dev extensions found".into())
    }
}
