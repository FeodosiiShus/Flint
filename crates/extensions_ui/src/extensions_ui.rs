#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]
mod components;
mod project_extensions;

use std::{any::TypeId, ops::Range, sync::Arc};

use cloud_api_types::ExtensionProvides;
use command_palette_hooks::CommandPaletteFilter;
use extension_host::{ExtensionIndexEntry, ExtensionManifest, ExtensionStore};
use fuzzy::{StringMatch, StringMatchCandidate, match_strings};
use git::{GitHostingProviderRegistry, parse_git_remote_url};
use gpui::{
    App, Context, DismissEvent, Entity, EventEmitter, Focusable, InteractiveElement, KeyContext,
    ParentElement, Render, Styled, Task, UniformListScrollHandle, Window, actions, point,
    uniform_list,
};

use picker::{Picker, PickerDelegate};
use project::DirectoryLister;

use schemars::JsonSchema;
use serde::Deserialize;
use strum::IntoEnumIterator as _;
use ui::{
    EmptyState, ListItem, ScrollableHandle, SideTab, ToggleButtonGroup, ToggleButtonGroupSize,
    ToggleButtonSimple, WithScrollbar, prelude::*,
};
use ui_input::{ErasedEditorEvent, InputField};
use util::ResultExt;
use workspace::{
    Workspace,
    item::{Item, ItemEvent},
    workspace_error::{ErrorAction, ErrorSeverity, WorkspaceError},
};
use zed_actions::ExtensionCategoryFilter;

use crate::components::{ExtensionCard, extension_provides_label};

const SEARCH_MIN_WIDTH: Pixels = px(200.);

actions!(
    zed,
    [
        /// Installs an extension from a local directory for development.
        InstallDevExtension,
    ]
);

/// Rebuilds an installed dev extension.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, JsonSchema, gpui::Action)]
#[action(namespace = zed)]
#[serde(deny_unknown_fields)]
pub struct RebuildDevExtension {
    /// The ID of the dev extension to rebuild.
    ///
    /// Default: opens a picker if multiple dev extensions are installed.
    #[serde(default)]
    pub extension_id: Option<String>,
}

#[derive(Default)]
struct DevExtensionNotInstalledError {
    extension_id: Option<SharedString>,
}

impl WorkspaceError for DevExtensionNotInstalledError {
    fn primary_message(&self) -> SharedString {
        match &self.extension_id {
            Some(extension_id) => {
                format!("Dev extension '{extension_id}' is not installed.").into()
            }
            None => SharedString::new_static("No dev extensions are installed."),
        }
    }

    fn primary_action(&self) -> ErrorAction {
        ErrorAction::new("Install Dev Extension", InstallDevExtension)
    }

    fn severity(&self) -> ErrorSeverity {
        ErrorSeverity::Warning
    }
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

#[expect(clippy::too_many_lines, reason = "Has to be split")]
pub fn init(cx: &mut App) {
    project_extensions::init(cx);
    let store = ExtensionStore::global(cx);
    update_rebuild_dev_extension_visibility(&store, cx);
    cx.observe(&store, |store, cx| {
        update_rebuild_dev_extension_visibility(&store, cx);
    })
    .detach();

    cx.observe_new(move |workspace: &mut Workspace, window, _cx| {
        if window.is_none() {
            return;
        }
        workspace
            .register_action(
                move |workspace, action: &zed_actions::Extensions, window, cx| {
                    let provides_filter = action.category_filter.map(|category| match category {
                        ExtensionCategoryFilter::Themes => ExtensionProvides::Themes,
                        ExtensionCategoryFilter::IconThemes => ExtensionProvides::IconThemes,
                        ExtensionCategoryFilter::Languages => ExtensionProvides::Languages,
                        ExtensionCategoryFilter::Grammars => ExtensionProvides::Grammars,
                        ExtensionCategoryFilter::LanguageServers => {
                            ExtensionProvides::LanguageServers
                        }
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
                            if provides_filter.is_some() {
                                extensions_page.change_provides_filter(provides_filter, cx);
                            }
                            if let Some(id) = action.id.as_ref() {
                                extensions_page.focus_extension(id, window, cx);
                            }
                        });

                        workspace.activate_item(&existing, true, true, window, cx);
                    } else {
                        let extensions_page =
                            ExtensionsPage::new(provides_filter, action.id.as_deref(), window, cx);
                        workspace.add_item_to_active_pane(
                            Box::new(extensions_page),
                            None,
                            true,
                            window,
                            cx,
                        )
                    }
                },
            )
            .register_action(move |workspace, _: &InstallDevExtension, window, cx| {
                let store = ExtensionStore::global(cx);
                let prompt = workspace.prompt_for_open_path(
                    gpui::PathPromptOptions {
                        files: false,
                        directories: true,
                        multiple: false,
                        prompt: None,
                    },
                    DirectoryLister::Local(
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
                                        workspace.show_error(
                                            workspace::workspace_error::PortalError::new(
                                                err.to_string(),
                                            ),
                                            cx,
                                        );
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
            })
            .register_action(move |workspace, action: &RebuildDevExtension, window, cx| {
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
                        let extension_id = dev_extensions[0].id.clone();
                        ExtensionStore::global(cx).update(cx, |store, cx| {
                            store.rebuild_dev_extension(extension_id, cx);
                        });
                    }
                    _ => {
                        workspace.toggle_modal(window, cx, |window, cx| {
                            let delegate = DevExtensionRebuildPickerDelegate::new(dev_extensions);
                            Picker::uniform_list(delegate, window, cx).head_height(px(36.))
                        });
                    }
                }
            });
    })
    .detach();
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Clone, Copy)]
enum ExtensionFilter {
    All,
    Installed,
}

#[derive(Clone, Copy)]
enum DisplayedExtension {
    Installed(usize),
}

pub struct ExtensionsPage {
    extension_store: Entity<ExtensionStore>,
    provider_registry: Arc<GitHostingProviderRegistry>,
    list: UniformListScrollHandle,
    filter: ExtensionFilter,
    installed_search_results: Vec<ExtensionIndexEntry>,
    displayed_extensions: Vec<DisplayedExtension>,
    query_input: Entity<InputField>,
    provides_filter: Option<ExtensionProvides>,
    _subscriptions: [gpui::Subscription; 3],
    local_search_task: Option<Task<()>>,
}

impl ExtensionsPage {
    pub fn new(
        provides_filter: Option<ExtensionProvides>,
        focus_extension_id: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Entity<Self> {
        cx.new(|cx| {
            let extension_store = ExtensionStore::global(cx);
            let subscriptions = [
                cx.observe(&extension_store, |_: &mut Self, _, cx| cx.notify()),
                cx.subscribe(&extension_store, |this, _, event, cx| {
                    if let extension_host::Event::ExtensionsUpdated = event {
                        this.update_local_search_results(cx)
                    }
                }),
            ];

            let query_input = cx.new(|cx| {
                let input = InputField::new(window, cx, "Search extensions…").search();
                if let Some(id) = focus_extension_id {
                    input.set_text(&format!("id:{id}"), window, cx);
                }
                input
            });
            let query_subscription = {
                let editor = query_input.read(cx).editor().clone();
                let this = cx.weak_entity();
                editor.subscribe(
                    Box::new(move |event, _window, cx| {
                        if let ErasedEditorEvent::BufferEdited = event {
                            this.update(cx, |this, cx| this.refresh_search(cx)).ok();
                        }
                    }),
                    window,
                    cx,
                )
            };

            let scroll_handle = UniformListScrollHandle::new();
            let provider_registry = GitHostingProviderRegistry::default_global(cx);
            let [observe_subscription, extensions_subscription] = subscriptions;

            let mut this = Self {
                extension_store,
                provider_registry,
                list: scroll_handle,
                filter: ExtensionFilter::All,
                installed_search_results: Vec::new(),
                displayed_extensions: Vec::new(),
                provides_filter,
                local_search_task: None,
                _subscriptions: [
                    observe_subscription,
                    extensions_subscription,
                    query_subscription,
                ],
                query_input,
            };
            this.update_local_search_results(cx);
            this
        })
    }

    fn get_repository_icon(&self, repository_url: &str) -> IconName {
        parse_git_remote_url(Arc::clone(&self.provider_registry), repository_url)
            .map(|(provider, _)| ui::git_hosting_provider_icon(provider.name().as_str()))
            .unwrap_or(IconName::Link)
    }

    /// Runs the search against the locally installed extensions.
    fn update_local_search_results(&mut self, cx: &mut Context<Self>) {
        let search = self.search_query(cx);
        let mut installed_extensions = self
            .extension_store
            .read(cx)
            .installed_extensions()
            .values()
            .cloned()
            .collect::<Vec<_>>();

        self.local_search_task = Some(cx.spawn(async move |this, cx| {
            let results = match search.as_deref() {
                None => {
                    installed_extensions
                        .sort_by_cached_key(|extension| extension.manifest.name.to_lowercase());
                    installed_extensions
                }
                Some(search) => {
                    if let Some(extension_id) = search.strip_prefix("id:") {
                        installed_extensions
                            .into_iter()
                            .filter(|extension| extension.manifest.id.as_ref() == extension_id)
                            .collect()
                    } else {
                        let match_candidates = installed_extensions
                            .iter()
                            .enumerate()
                            .map(|(index, extension)| {
                                StringMatchCandidate::new(index, &extension.manifest.name)
                            })
                            .collect::<Vec<_>>();
                        let matches = match_strings(
                            &match_candidates,
                            search,
                            false,
                            true,
                            match_candidates.len(),
                            &Default::default(),
                            cx.background_executor().clone(),
                        )
                        .await;
                        matches
                            .into_iter()
                            .filter_map(|matched| {
                                installed_extensions.get(matched.candidate_id).cloned()
                            })
                            .collect()
                    }
                }
            };

            this.update(cx, |this, cx| {
                this.installed_search_results = results;
                this.rebuild_displayed_extensions(cx);
            })
            .ok();
        }));
    }

    fn rebuild_displayed_extensions(&mut self, cx: &mut Context<Self>) {
        let provides_filter = self.provides_filter;
        let installed_only = self.filter == ExtensionFilter::Installed;
        self.displayed_extensions = self
            .installed_search_results
            .iter()
            .enumerate()
            .filter(|(_, extension)| {
                (!installed_only || !extension.dev)
                    && provides_filter
                        .is_none_or(|provides| extension.manifest.provides().contains(&provides))
            })
            .map(|(index, _)| DisplayedExtension::Installed(index))
            .collect();
        cx.notify();
    }

    fn scroll_to_top(&mut self, cx: &mut Context<Self>) {
        self.list.set_offset(point(px(0.), px(0.)));
        cx.notify();
    }

    fn render_extensions(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let extension_store = self.extension_store.read(cx);
        range
            .filter_map(|index| {
                let row = *self.displayed_extensions.get(index)?;
                self.render_extension(row, extension_store)
                    .map(|card| div().pb(px(8.)).child(card))
            })
            .collect()
    }

    fn render_extension(
        &self,
        row: DisplayedExtension,
        extension_store: &ExtensionStore,
    ) -> Option<ExtensionCard> {
        let DisplayedExtension::Installed(index) = row;
        let extension = self.installed_search_results.get(index)?;
        let manifest = extension.manifest.clone();
        let repository_icon = manifest
            .repository
            .as_deref()
            .map(|url| self.get_repository_icon(url));
        let card = if extension.dev {
            ExtensionCard::for_dev(manifest, extension_store)
        } else {
            ExtensionCard::for_installed(manifest, extension_store)
        };
        Some(match repository_icon {
            Some(icon) => card.repository_icon(icon),
            None => card,
        })
    }

    fn render_search(&self) -> Div {
        let mut key_context = KeyContext::new_with_defaults();
        key_context.add("BufferSearchBar");

        h_flex()
            .key_context(key_context)
            .debug_selector(|| "extensions-search".into())
            .flex_1()
            .min_w(SEARCH_MIN_WIDTH)
            .child(self.query_input.clone())
    }

    fn refresh_search(&mut self, cx: &mut Context<Self>) {
        self.update_local_search_results(cx);
        self.scroll_to_top(cx);
    }

    pub fn focus_extension(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.query_input.update(cx, |input, cx| {
            input.set_text(&format!("id:{id}"), window, cx);
        });
        self.refresh_search(cx);
    }

    pub fn change_provides_filter(
        &mut self,
        provides_filter: Option<ExtensionProvides>,
        cx: &mut Context<Self>,
    ) {
        self.provides_filter = provides_filter;
        self.refresh_search(cx);
    }

    pub fn search_query(&self, cx: &mut App) -> Option<String> {
        let search = self.query_input.read(cx).text(cx);
        if search.trim().is_empty() {
            None
        } else {
            Some(search)
        }
    }

    fn render_list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let count = self.displayed_extensions.len();
        if count == 0 {
            v_flex()
                .size_full()
                .child(self.render_empty_state(cx))
                .into_any_element()
        } else {
            let scroll_handle = &self.list;
            v_flex()
                .size_full()
                .child(
                    uniform_list("entries", count, cx.processor(Self::render_extensions))
                        .flex_grow_1()
                        .track_scroll(scroll_handle),
                )
                .vertical_scrollbar_for(scroll_handle, window, cx)
                .into_any_element()
        }
    }

    fn render_empty_state(&self, cx: &mut Context<Self>) -> EmptyState {
        let has_search = self.search_query(cx).is_some();
        let message = match self.filter {
            ExtensionFilter::All => {
                if has_search {
                    "No extensions that match your search."
                } else {
                    "No extensions."
                }
            }
            ExtensionFilter::Installed => {
                if has_search {
                    "No installed extensions that match your search."
                } else {
                    "No installed extensions."
                }
            }
        };

        EmptyState::new(IconName::Blocks, message)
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

        let extension_id = self.entries[mat.candidate_id].id.clone();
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

impl Render for ExtensionsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let editor_background = cx.theme().colors().editor_background;
        v_flex()
            .size_full()
            .bg(editor_background)
            .child(ui::background_image_layer(
                ui::BackgroundImageTarget::EditorAndTools,
                ui::BackgroundImageArea::Window,
                editor_background,
                true,
                gpui::Corners::default(),
            ))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(
                        h_flex()
                            .min_h(px(40.))
                            .flex_none()
                            .flex_wrap()
                            .items_center()
                            .px(px(16.))
                            .gap(px(8.))
                            .child(
                                div()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_size(HeadlineSize::Large.pixels(cx))
                                    .line_height(HeadlineSize::Large.line_height())
                                    .text_color(ui::strong_text(cx))
                                    .flex_none()
                                    .child("Extensions"),
                            )
                            .child(div().flex_1())
                            .child(
                                Button::new("install-dev-extension", "Install Dev Extension")
                                    .style(ButtonStyle::Secondary)
                                    .size(ButtonSize::Medium)
                                    .on_click(|_event, window, cx| {
                                        window.dispatch_action(Box::new(InstallDevExtension), cx)
                                    }),
                            ),
                    )
                    .child(
                        h_flex()
                            .flex_none()
                            .flex_wrap()
                            .items_center()
                            .px(px(16.))
                            .py(px(6.))
                            .gap(px(8.))
                            .child(self.render_search())
                            .child(
                                h_flex()
                                    .flex_none()
                                    .debug_selector(|| "extensions-kind-filter".into())
                                    .child(
                                        ToggleButtonGroup::single_row(
                                            "filter-buttons",
                                            [
                                                ToggleButtonSimple::new(
                                                    "All",
                                                    cx.listener(|this, _event, _, cx| {
                                                        this.filter = ExtensionFilter::All;
                                                        this.rebuild_displayed_extensions(cx);
                                                        this.scroll_to_top(cx);
                                                    }),
                                                ),
                                                ToggleButtonSimple::new(
                                                    "Installed",
                                                    cx.listener(|this, _event, _, cx| {
                                                        this.filter = ExtensionFilter::Installed;
                                                        this.rebuild_displayed_extensions(cx);
                                                        this.scroll_to_top(cx);
                                                    }),
                                                ),
                                            ],
                                        )
                                        .size(ToggleButtonGroupSize::Medium)
                                        .label_size(LabelSize::Default)
                                        .auto_width()
                                        .selected_index(
                                            match self.filter {
                                                ExtensionFilter::All => 0,
                                                ExtensionFilter::Installed => 1,
                                            },
                                        ),
                                    ),
                            ),
                    )
                    .child(
                        h_flex()
                            .id("filter-row")
                            .h(px(40.))
                            .flex_none()
                            .items_center()
                            .px(px(16.))
                            .gap(px(14.))
                            .overflow_x_scroll()
                            .child(
                                SideTab::new("filter-all-categories", "All")
                                    .toggle_state(self.provides_filter.is_none())
                                    .on_click(cx.listener(|this, _event, _, cx| {
                                        this.change_provides_filter(None, cx);
                                    })),
                            )
                            .children(
                                ExtensionProvides::iter()
                                    .filter(|provides| match provides {
                                        ExtensionProvides::AgentServers
                                        | ExtensionProvides::ContextServers
                                        | ExtensionProvides::Grammars // grammars do not add anything of value to users currently
                                        | ExtensionProvides::IndexedDocsProviders
                                        | ExtensionProvides::SlashCommands => false,
                                        _ => true,
                                    })
                                    .map(|provides| {
                                        let label = extension_provides_label(provides);
                                        let tab_id = SharedString::from(format!(
                                            "filter-category-{}",
                                            label
                                        ));

                                        SideTab::new(tab_id, label)
                                            .toggle_state(self.provides_filter == Some(provides))
                                            .on_click(cx.listener(move |this, _event, _, cx| {
                                                this.change_provides_filter(Some(provides), cx);
                                            }))
                                    }),
                            ),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .px(px(16.))
                            .gap(px(8.))
                            .overflow_y_hidden()
                            .child(self.render_list(window, cx)),
                    ),
            )
    }
}

impl EventEmitter<ItemEvent> for ExtensionsPage {}

impl Focusable for ExtensionsPage {
    fn focus_handle(&self, cx: &App) -> gpui::FocusHandle {
        self.query_input.read(cx).focus_handle(cx)
    }
}

impl Item for ExtensionsPage {
    type Event = ItemEvent;

    fn tab_content_text(&self, _detail: usize, _cx: &App) -> SharedString {
        "Extensions".into()
    }

    fn show_toolbar(&self) -> bool {
        false
    }

    fn to_item_events(event: &Self::Event, f: &mut dyn FnMut(workspace::item::ItemEvent)) {
        f(*event)
    }
}
