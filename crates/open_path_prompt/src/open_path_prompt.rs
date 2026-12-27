#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files
)]
#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1188 lines")
)]
pub mod file_finder_settings;

#[cfg(test)]
mod open_path_prompt_tests;

#[cfg(test)]
mod open_path_prompt_extra_tests;

use file_finder_settings::FileFinderSettings;
use file_icons::FileIcons;
use futures::channel::oneshot;
use fuzzy::{CharBag, StringMatch, StringMatchCandidate};
use gpui::{FocusHandle, Focusable as _, HighlightStyle, StyledText, Task};
use picker::highlighted_match_with_paths::search_match_style;
use picker::{Picker, PickerDelegate};
use project::{DirectoryItem, DirectoryLister};
use settings::SettingsStore;
use settings::{ProjectPanelSortMode, Settings};
use std::{
    path::{self, Path, PathBuf},
    sync::{
        Arc,
        atomic::{self, AtomicBool},
    },
};
use ui::{AlertModal, Context, DialogWidth, LabelLike, ListItem, ModalFooter, Window};
use ui::{HighlightedLabel, ListItemSpacing, prelude::*};
use util::{
    ResultExt, maybe,
    paths::{PathStyle, compare_paths},
};
use workspace::Workspace;

pub struct OpenPathPrompt;

pub struct OpenPathDelegate {
    tx: Option<oneshot::Sender<Option<Vec<PathBuf>>>>,
    lister: DirectoryLister,
    selected_index: usize,
    directory_state: DirectoryState,
    string_matches: Vec<StringMatch>,
    cancel_flag: Arc<AtomicBool>,
    prompt_root: String,
    path_style: PathStyle,
    replace_focus_handle: FocusHandle,
    pending_replace: Option<PathBuf>,
    render_footer:
        Arc<dyn Fn(&mut Window, &mut Context<Picker<Self>>) -> Option<AnyElement> + 'static>,
    hidden_entries: bool,
    sort_mode: ProjectPanelSortMode,
}

impl OpenPathDelegate {
    pub fn new(
        tx: oneshot::Sender<Option<Vec<PathBuf>>>,
        lister: DirectoryLister,
        creating_path: bool,
        cx: &App,
    ) -> Self {
        let path_style = lister.path_style(cx);
        let sort_mode = cx
            .try_global::<SettingsStore>()
            .and_then(|store| store.merged_settings().project_panel.as_ref()?.sort_mode)
            .unwrap_or_default();
        Self {
            tx: Some(tx),
            lister,
            selected_index: 0,
            directory_state: DirectoryState::None {
                create: creating_path,
            },
            string_matches: Vec::new(),
            cancel_flag: Arc::new(AtomicBool::new(false)),
            prompt_root: match path_style {
                PathStyle::Unix => "/".to_string(),
                PathStyle::Windows => "C:\\".to_string(),
            },
            path_style,
            replace_focus_handle: cx.focus_handle(),
            pending_replace: None,
            render_footer: Arc::new(|_, _| None),
            hidden_entries: false,
            sort_mode,
        }
    }

    pub fn with_footer(
        mut self,
        footer: Arc<
            dyn Fn(&mut Window, &mut Context<Picker<Self>>) -> Option<AnyElement> + 'static,
        >,
    ) -> Self {
        self.render_footer = footer;
        self
    }

    pub fn show_hidden(mut self) -> Self {
        self.hidden_entries = true;
        self
    }
    fn get_entry(&self, selected_match_index: usize) -> Option<CandidateInfo> {
        match &self.directory_state {
            DirectoryState::List { entries, .. } => {
                let id = self.string_matches.get(selected_match_index)?.candidate_id;
                entries.iter().find(|entry| entry.path.id == id).cloned()
            }
            DirectoryState::Create {
                user_input,
                entries,
                ..
            } => {
                let mut i = selected_match_index;
                if let Some(user_input) = user_input
                    && (!user_input.exists || !user_input.is_dir)
                {
                    if i == 0 {
                        return Some(CandidateInfo {
                            path: user_input.file.clone(),
                            is_dir: false,
                        });
                    } else {
                        i -= 1;
                    }
                }
                let id = self.string_matches.get(i)?.candidate_id;
                entries.iter().find(|entry| entry.path.id == id).cloned()
            }
            DirectoryState::None { .. } => None,
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn collect_match_candidates(&self) -> Vec<String> {
        match &self.directory_state {
            DirectoryState::List { entries, .. } => self
                .string_matches
                .iter()
                .filter_map(|string_match| {
                    entries
                        .iter()
                        .find(|entry| entry.path.id == string_match.candidate_id)
                        .map(|candidate| candidate.path.string.clone())
                })
                .collect(),
            DirectoryState::Create {
                user_input,
                entries,
                ..
            } => user_input
                .iter()
                .filter(|user_input| !user_input.exists || !user_input.is_dir)
                .map(|user_input| user_input.file.string.clone())
                .chain(self.string_matches.iter().filter_map(|string_match| {
                    entries
                        .iter()
                        .find(|entry| entry.path.id == string_match.candidate_id)
                        .map(|candidate| candidate.path.string.clone())
                }))
                .collect(),
            DirectoryState::None { .. } => Vec::new(),
        }
    }

    /// Asks the disk about the path that would be created. Its name can be missing from the
    /// folder's listing and still belong to an item there, spelled with other capital letters.
    fn existing_item(&self, dir: &String, name: &str, cx: &App) -> Task<Option<fs::Metadata>> {
        let creates_path = matches!(
            self.directory_state,
            DirectoryState::Create { .. } | DirectoryState::None { create: true }
        );
        if !creates_path || name.is_empty() || !self.lister.is_local(cx) {
            return Task::ready(None);
        }
        let fs = match &self.lister {
            DirectoryLister::Project(project) => project.read(cx).fs().clone(),
            DirectoryLister::Local(_, fs) => fs.clone(),
        };
        let Some(path) = self
            .path_style
            .join_path_preserving_components(
                Path::new(self.lister.resolve_tilde(dir, cx).as_ref()),
                name,
            )
            .log_err()
        else {
            return Task::ready(None);
        };
        cx.background_spawn(async move { fs.metadata(&path).await.log_err().flatten() })
    }

    fn current_dir(&self) -> &'static str {
        match self.path_style {
            PathStyle::Unix => "./",
            PathStyle::Windows => ".\\",
        }
    }

    fn cancel_replace(&mut self, window: &mut Window, cx: &mut Context<Picker<Self>>) {
        if self.pending_replace.take().is_some() {
            let picker = cx.entity();
            window.defer(cx, move |window, cx| {
                let focus_handle = picker.read(cx).focus_handle(cx);
                window.focus(&focus_handle, cx);
            });
            cx.notify();
        }
    }

    fn confirm_replace(&mut self, _window: &mut Window, cx: &mut Context<Picker<Self>>) {
        if let Some(path) = self.pending_replace.take() {
            if let Some(tx) = self.tx.take() {
                tx.send(Some(vec![path])).ok();
            }
            cx.emit(gpui::DismissEvent);
        }
    }

    fn render_replace_confirmation(
        &self,
        path: &Path,
        cx: &mut Context<Picker<Self>>,
    ) -> AnyElement {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        let cancel_click = cx.listener(|picker, _: &gpui::ClickEvent, window, cx| {
            picker.delegate.cancel_replace(window, cx);
        });
        let replace_click = cx.listener(|picker, _: &gpui::ClickEvent, window, cx| {
            picker.delegate.confirm_replace(window, cx);
        });
        div()
            .id("open-path-replace-overlay")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .track_focus(&self.replace_focus_handle)
            .child(
                AlertModal::new("open-path-replace-dialog")
                    .width(DialogWidth::Small)
                    .icon(Icon::new(IconName::Warning).color(Color::Warning))
                    .title(format!(
                        "“{name}” already exists. Do you want to replace it?"
                    ))
                    .child(
                        Label::new(
                            "A file or folder with the same name already exists. Replacing it will overwrite its current contents.",
                        )
                        .color(Color::Muted),
                    )
                    .footer(
                        ModalFooter::new()
                            .end_button(
                                div()
                                    .debug_selector(|| "open-path-replace-cancel".into())
                                    .child(
                                        Button::new("open-path-replace-cancel", "Cancel")
                                            .size(ButtonSize::Medium)
                                            .style(ButtonStyle::Secondary)
                                            .on_click(cancel_click),
                                    ),
                            )
                            .end_button(
                                div()
                                    .debug_selector(|| "open-path-replace-confirm".into())
                                    .child(
                                        Button::new("open-path-replace-confirm", "Replace")
                                            .size(ButtonSize::Medium)
                                            .style(ButtonStyle::Danger)
                                            .on_click(replace_click),
                                    ),
                            ),
                    ),
            )
            .into_any_element()
    }
}

#[derive(Debug)]
enum DirectoryState {
    List {
        parent_path: String,
        entries: Vec<CandidateInfo>,
        error: Option<SharedString>,
    },
    Create {
        parent_path: String,
        user_input: Option<UserInput>,
        entries: Vec<CandidateInfo>,
    },
    None {
        create: bool,
    },
}

#[derive(Debug, Clone)]
struct UserInput {
    file: StringMatchCandidate,
    exists: bool,
    is_dir: bool,
}

#[derive(Debug, Clone)]
struct CandidateInfo {
    path: StringMatchCandidate,
    is_dir: bool,
}

impl OpenPathPrompt {
    pub fn register(
        workspace: &mut Workspace,
        _window: Option<&mut Window>,
        _: &mut Context<Workspace>,
    ) {
        workspace.set_prompt_for_open_path(Box::new(|workspace, lister, window, cx| {
            let (tx, rx) = futures::channel::oneshot::channel();
            Self::prompt_for_open_path(workspace, lister, false, None, tx, window, cx);
            rx
        }));
    }

    pub fn register_new_path(
        workspace: &mut Workspace,
        _window: Option<&mut Window>,
        _: &mut Context<Workspace>,
    ) {
        workspace.set_prompt_for_new_path(Box::new(
            |workspace, lister, suggested_name, window, cx| {
                let (tx, rx) = futures::channel::oneshot::channel();
                Self::prompt_for_new_path(workspace, lister, suggested_name, tx, window, cx);
                rx
            },
        ));
    }

    fn prompt_for_open_path(
        workspace: &mut Workspace,
        lister: DirectoryLister,
        creating_path: bool,
        suggested_name: Option<String>,
        tx: oneshot::Sender<Option<Vec<PathBuf>>>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        workspace.toggle_modal(window, cx, |window, cx| {
            let delegate =
                OpenPathDelegate::new(tx, lister.clone(), creating_path, cx).show_hidden();
            let picker = Picker::uniform_list(delegate, window, cx);
            let mut query = lister.default_query(cx);
            if let Some(suggested_name) = suggested_name {
                query.push_str(&suggested_name);
            }
            picker.set_query(&query, window, cx);
            picker
        });
    }

    fn prompt_for_new_path(
        workspace: &mut Workspace,
        lister: DirectoryLister,
        suggested_name: Option<String>,
        tx: oneshot::Sender<Option<Vec<PathBuf>>>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        Self::prompt_for_open_path(workspace, lister, true, suggested_name, tx, window, cx);
    }
}

impl PickerDelegate for OpenPathDelegate {
    type ListItem = ui::ListItem;

    fn name() -> &'static str {
        "open path prompt"
    }

    fn match_count(&self) -> usize {
        let user_input = if let DirectoryState::Create { user_input, .. } = &self.directory_state {
            user_input
                .as_ref()
                .filter(|input| !input.exists || !input.is_dir)
                .into_iter()
                .count()
        } else {
            0
        };
        self.string_matches.len() + user_input
    }

    fn selected_index(&self) -> usize {
        self.selected_index
    }

    fn set_selected_index(&mut self, ix: usize, _: &mut Window, cx: &mut Context<Picker<Self>>) {
        self.selected_index = ix;
        cx.notify();
    }

    #[expect(clippy::too_many_lines, reason = "Has to be split")]
    fn update_matches(
        &mut self,
        query: String,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Task<()> {
        let lister = &self.lister;
        let input_is_empty = query.is_empty();
        let (dir, suffix) = get_dir_and_suffix(query, self.path_style);

        let query = match &self.directory_state {
            DirectoryState::List { parent_path, .. } => {
                if parent_path == &dir {
                    None
                } else {
                    Some(lister.list_directory(dir.clone(), cx))
                }
            }
            DirectoryState::Create {
                parent_path,
                user_input,
                ..
            } => {
                if parent_path == &dir
                    && user_input.as_ref().map(|input| &input.file.string) == Some(&suffix)
                {
                    None
                } else {
                    Some(lister.list_directory(dir.clone(), cx))
                }
            }
            DirectoryState::None { .. } => Some(lister.list_directory(dir.clone(), cx)),
        };
        let existing_item = self.existing_item(&dir, &suffix, cx);
        self.cancel_flag.store(true, atomic::Ordering::Release);
        self.cancel_flag = Arc::new(AtomicBool::new(false));
        let cancel_flag = self.cancel_flag.clone();
        let hidden_entries = self.hidden_entries;
        let parent_path_is_root = self.prompt_root == dir;
        let current_dir = self.current_dir();
        let sort_mode = self.sort_mode;
        cx.spawn_in(window, async move |this, cx| {
            if let Some(query) = query {
                let paths = query.await;
                let existing_item = existing_item.await;
                if cancel_flag.load(atomic::Ordering::Acquire) {
                    return;
                }

                if this
                    .update(cx, |this, _| {
                        let new_state = match &this.delegate.directory_state {
                            DirectoryState::None { create: false }
                            | DirectoryState::List { .. } => match paths {
                                Ok(paths) => DirectoryState::List {
                                    entries: path_candidates(parent_path_is_root, paths, sort_mode),
                                    parent_path: dir.clone(),
                                    error: None,
                                },
                                Err(e) => DirectoryState::List {
                                    entries: Vec::new(),
                                    parent_path: dir.clone(),
                                    error: Some(SharedString::from(e.root_cause().to_string())),
                                },
                            },
                            DirectoryState::None { create: true }
                            | DirectoryState::Create { .. } => match paths {
                                Ok(paths) => {
                                    let mut entries =
                                        path_candidates(parent_path_is_root, paths, sort_mode);
                                    let mut exists = false;
                                    let mut is_dir = false;
                                    let mut new_id = None;
                                    entries.retain(|entry| {
                                        new_id = new_id.max(Some(entry.path.id));
                                        if entry.path.string != suffix {
                                            return true;
                                        }
                                        exists = true;
                                        is_dir = entry.is_dir;
                                        is_dir
                                    });

                                    if !exists && let Some(item) = existing_item {
                                        exists = true;
                                        is_dir = item.is_dir;
                                    }

                                    let new_id = new_id.map(|id| id + 1).unwrap_or(0);
                                    let user_input = if suffix.is_empty() {
                                        None
                                    } else {
                                        Some(UserInput {
                                            file: StringMatchCandidate::new(new_id, &suffix),
                                            exists,
                                            is_dir,
                                        })
                                    };
                                    DirectoryState::Create {
                                        entries,
                                        parent_path: dir.clone(),
                                        user_input,
                                    }
                                }
                                Err(_) => DirectoryState::Create {
                                    entries: Vec::new(),
                                    parent_path: dir.clone(),
                                    user_input: Some(UserInput {
                                        exists: existing_item.is_some(),
                                        is_dir: existing_item.is_some_and(|item| item.is_dir),
                                        file: StringMatchCandidate::new(0, &suffix),
                                    }),
                                },
                            },
                        };
                        this.delegate.directory_state = new_state;
                    })
                    .is_err()
                {
                    return;
                }
            }

            let Ok(mut new_entries) =
                this.update(cx, |this, _| match &this.delegate.directory_state {
                    DirectoryState::List {
                        entries,
                        error: None,
                        ..
                    }
                    | DirectoryState::Create { entries, .. } => entries.clone(),
                    DirectoryState::List { error: Some(_), .. } | DirectoryState::None { .. } => {
                        Vec::new()
                    }
                })
            else {
                return;
            };

            if !hidden_entries {
                new_entries.retain(|entry| !entry.path.string.starts_with('.'));
            }

            let max_id = new_entries
                .iter()
                .map(|entry| entry.path.id)
                .max()
                .unwrap_or(0);

            if suffix.is_empty() {
                let should_prepend_with_current_dir = this
                    .read_with(cx, |picker, _| {
                        !input_is_empty
                            && match &picker.delegate.directory_state {
                                DirectoryState::List { error, .. } => error.is_none(),
                                DirectoryState::Create { .. } => false,
                                DirectoryState::None { .. } => false,
                            }
                    })
                    .unwrap_or(false);

                let current_dir_in_new_entries = new_entries
                    .iter()
                    .any(|entry| &entry.path.string == current_dir);

                if should_prepend_with_current_dir && !current_dir_in_new_entries {
                    new_entries.insert(
                        0,
                        CandidateInfo {
                            path: StringMatchCandidate {
                                id: max_id + 1,
                                string: current_dir.to_string(),
                                char_bag: CharBag::from(current_dir),
                            },
                            is_dir: true,
                        },
                    );
                }

                this.update(cx, |this, cx| {
                    this.delegate.selected_index = 0;
                    this.delegate.string_matches = new_entries
                        .iter()
                        .map(|m| StringMatch {
                            candidate_id: m.path.id,
                            score: 0.0,
                            positions: Vec::new(),
                            string: m.path.string.clone(),
                        })
                        .collect();
                    this.delegate.directory_state = match &this.delegate.directory_state {
                        DirectoryState::None { create: false } => DirectoryState::List {
                            parent_path: dir.clone(),
                            entries: new_entries,
                            error: None,
                        },
                        DirectoryState::List { error, .. } => DirectoryState::List {
                            parent_path: dir.clone(),
                            entries: new_entries,
                            error: error.clone(),
                        },
                        DirectoryState::None { create: true } | DirectoryState::Create { .. } => {
                            DirectoryState::Create {
                                parent_path: dir.clone(),
                                user_input: None,
                                entries: new_entries,
                            }
                        }
                    };
                    cx.notify();
                })
                .ok();
                return;
            }

            let Ok(is_create_state) =
                this.update(cx, |this, _| match &this.delegate.directory_state {
                    DirectoryState::Create { .. } => true,
                    DirectoryState::List { .. } => false,
                    DirectoryState::None { create } => *create,
                })
            else {
                return;
            };

            let candidates = new_entries
                .iter()
                .filter_map(|entry| {
                    if is_create_state && !entry.is_dir && Some(&suffix) == Some(&entry.path.string)
                    {
                        None
                    } else if !suffix.is_empty() && entry.path.string == current_dir {
                        None
                    } else {
                        Some(&entry.path)
                    }
                })
                .collect::<Vec<_>>();

            let matches = fuzzy::match_strings(
                candidates.as_slice(),
                &suffix,
                false,
                true,
                100,
                &cancel_flag,
                cx.background_executor().clone(),
            )
            .await;
            if cancel_flag.load(atomic::Ordering::Acquire) {
                return;
            }

            this.update(cx, |this, cx| {
                this.delegate.selected_index = 0;
                this.delegate.string_matches = matches.clone();
                this.delegate.string_matches.sort_by_key(|m| {
                    (
                        new_entries
                            .iter()
                            .find(|entry| entry.path.id == m.candidate_id)
                            .map(|entry| &entry.path)
                            .map(|candidate| !candidate.string.starts_with(&suffix)),
                        m.candidate_id,
                    )
                });
                this.delegate.directory_state = match &this.delegate.directory_state {
                    DirectoryState::None { create: false } => DirectoryState::List {
                        entries: new_entries,
                        parent_path: dir.clone(),
                        error: None,
                    },
                    DirectoryState::List { error, .. } => DirectoryState::List {
                        entries: new_entries,
                        parent_path: dir.clone(),
                        error: error.clone(),
                    },
                    DirectoryState::None { create: true } => DirectoryState::Create {
                        entries: new_entries,
                        parent_path: dir.clone(),
                        user_input: Some(UserInput {
                            file: StringMatchCandidate::new(0, &suffix),
                            exists: false,
                            is_dir: false,
                        }),
                    },
                    DirectoryState::Create { user_input, .. } => {
                        let (new_id, exists, is_dir) = user_input
                            .as_ref()
                            .map(|input| (input.file.id, input.exists, input.is_dir))
                            .unwrap_or_else(|| (0, false, false));
                        DirectoryState::Create {
                            entries: new_entries,
                            parent_path: dir.clone(),
                            user_input: Some(UserInput {
                                file: StringMatchCandidate::new(new_id, &suffix),
                                exists,
                                is_dir,
                            }),
                        }
                    }
                };

                cx.notify();
            })
            .ok();
        })
    }
    fn select_child(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Picker<Self>>,
    ) -> Option<String> {
        let candidate = self.get_entry(self.selected_index)?;
        if candidate.path.string.is_empty() || !candidate.is_dir {
            return None;
        }
        let path_style = self.path_style;
        match &self.directory_state {
            DirectoryState::List { parent_path, .. }
            | DirectoryState::Create { parent_path, .. } => Some(format!(
                "{}{}{}",
                parent_path,
                candidate.path.string,
                path_style.primary_separator()
            )),
            DirectoryState::None { .. } => None,
        }
    }

    fn select_parent(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Picker<Self>>,
    ) -> Option<String> {
        let parent_path = match &self.directory_state {
            DirectoryState::List { parent_path, .. }
            | DirectoryState::Create { parent_path, .. } => parent_path,
            DirectoryState::None { .. } => return None,
        };
        if parent_path == &self.prompt_root {
            return None;
        }
        let trimmed = parent_path.trim_end_matches(['/', '\\']);
        let (dir, _) = get_dir_and_suffix(trimmed.to_string(), self.path_style);
        Some(dir)
    }
    fn confirm_completion(
        &mut self,
        query: String,
        _window: &mut Window,
        _: &mut Context<Picker<Self>>,
    ) -> Option<String> {
        let candidate = self.get_entry(self.selected_index)?;
        if candidate.path.string.is_empty() || candidate.path.string == self.current_dir() {
            return None;
        }

        let path_style = self.path_style;
        Some(
            maybe!({
                match &self.directory_state {
                    DirectoryState::Create { parent_path, .. } => Some(format!(
                        "{}{}{}",
                        parent_path,
                        candidate.path.string,
                        if candidate.is_dir {
                            path_style.primary_separator()
                        } else {
                            ""
                        }
                    )),
                    DirectoryState::List { parent_path, .. } => Some(format!(
                        "{}{}{}",
                        parent_path,
                        candidate.path.string,
                        if candidate.is_dir {
                            path_style.primary_separator()
                        } else {
                            ""
                        }
                    )),
                    DirectoryState::None { .. } => return None,
                }
            })
            .unwrap_or(query),
        )
    }

    fn confirm_update_query(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Option<String> {
        match &self.directory_state {
            // A folder can't be the new file, so it is opened to choose a name in it.
            DirectoryState::Create { .. } => self.select_child(window, cx),
            DirectoryState::List { .. } | DirectoryState::None { .. } => None,
        }
    }

    fn has_another_open_menu(&self, _window: &Window, _cx: &App) -> bool {
        self.pending_replace.is_some()
    }

    fn confirm(&mut self, _: bool, window: &mut Window, cx: &mut Context<Picker<Self>>) {
        if self.pending_replace.is_some() {
            return;
        }
        let Some(candidate) = self.get_entry(self.selected_index) else {
            return;
        };

        match &self.directory_state {
            DirectoryState::None { .. } => return,
            DirectoryState::List { parent_path, .. } => {
                let confirmed_path =
                    if parent_path == &self.prompt_root && candidate.path.string.is_empty() {
                        PathBuf::from(&self.prompt_root)
                    } else {
                        let Some(confirmed_path) = self
                            .path_style
                            .join_path_preserving_components(
                                Path::new(self.lister.resolve_tilde(parent_path, cx).as_ref()),
                                &candidate.path.string,
                            )
                            .log_err()
                        else {
                            return;
                        };
                        confirmed_path
                    };
                if let Some(tx) = self.tx.take() {
                    tx.send(Some(vec![confirmed_path])).ok();
                }
            }
            DirectoryState::Create {
                parent_path,
                user_input,
                ..
            } => {
                let name = &candidate.path.string;
                if candidate.is_dir || name.is_empty() {
                    return;
                }
                // Every row but the typed name is a file that was found in the folder.
                let exists = user_input
                    .as_ref()
                    .filter(|user_input| user_input.file.string == *name)
                    .is_none_or(|user_input| user_input.exists);
                let Some(prompted_path) = self
                    .path_style
                    .join_path_preserving_components(
                        Path::new(self.lister.resolve_tilde(parent_path, cx).as_ref()),
                        name,
                    )
                    .log_err()
                else {
                    return;
                };
                if exists {
                    self.pending_replace = Some(prompted_path);
                    window.focus(&self.replace_focus_handle, cx);
                    cx.notify();
                    return;
                } else if let Some(tx) = self.tx.take() {
                    tx.send(Some(vec![prompted_path])).ok();
                }
            }
        }

        cx.emit(gpui::DismissEvent);
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Picker<Self>>) -> bool {
        if self.pending_replace.is_some() {
            self.cancel_replace(window, cx);
            false
        } else {
            true
        }
    }

    fn dismissed(&mut self, _: &mut Window, cx: &mut Context<Picker<Self>>) {
        self.cancel_flag.store(true, atomic::Ordering::Release);
        if let Some(tx) = self.tx.take() {
            tx.send(None).ok();
        }
        cx.emit(gpui::DismissEvent)
    }

    fn render_match(
        &self,
        ix: usize,
        selected: bool,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Option<Self::ListItem> {
        let settings = FileFinderSettings::get_global(cx);
        let candidate = self.get_entry(ix)?;
        let string_match = match &self.directory_state {
            DirectoryState::List { .. } => self.string_matches.get(ix),
            DirectoryState::Create { user_input, .. } => {
                if let Some(user_input) = user_input {
                    if !user_input.exists || !user_input.is_dir {
                        if ix == 0 {
                            None
                        } else {
                            self.string_matches.get(ix - 1)
                        }
                    } else {
                        self.string_matches.get(ix)
                    }
                } else {
                    self.string_matches.get(ix)
                }
            }
            DirectoryState::None { .. } => None,
        };

        // Directory entries and string matches can briefly go out of sync during
        // async updates. When that happens, render the row without highlights.
        let mut match_positions = string_match
            .filter(|string_match| {
                string_match.candidate_id == candidate.path.id
                    && string_match.string == candidate.path.string
            })
            .map(|string_match| string_match.positions.clone())
            .unwrap_or_default();

        let is_current_dir_candidate = candidate.path.string == self.current_dir();

        let file_icon = maybe!({
            if !settings.file_icons {
                return None;
            }

            let path = path::Path::new(&candidate.path.string);
            let icon = if candidate.is_dir {
                if is_current_dir_candidate {
                    return Some(Icon::new(IconName::ReplyArrowRight).color(Color::Muted));
                } else {
                    FileIcons::get_folder_icon(false, path, cx)?
                }
            } else {
                FileIcons::get_icon(path, cx)?
            };
            Some(Icon::from_path(icon).color(Color::Muted))
        });

        match &self.directory_state {
            DirectoryState::List { parent_path, .. } => {
                let (label, indices) = if is_current_dir_candidate {
                    ("open this directory".to_string(), vec![])
                } else if *parent_path == self.prompt_root {
                    for position in &mut match_positions {
                        *position += self.prompt_root.len();
                    }
                    (
                        format!("{}{}", self.prompt_root, candidate.path.string),
                        match_positions,
                    )
                } else {
                    (candidate.path.string, match_positions)
                };
                let start_slot = match file_icon {
                    Some(icon) => icon.into_any_element(),
                    None => div().flex_none().size(px(16.)).into_any_element(),
                };
                Some(
                    ListItem::new(ix)
                        .spacing(ListItemSpacing::Sparse)
                        .start_slot(start_slot)
                        .inset(true)
                        .toggle_state(selected)
                        .child(
                            HighlightedLabel::new(label, indices)
                                .highlight_style(search_match_style(cx)),
                        ),
                )
            }
            DirectoryState::Create {
                parent_path,
                user_input,
                ..
            } => {
                let (label, delta) = if *parent_path == self.prompt_root {
                    for position in &mut match_positions {
                        *position += self.prompt_root.len();
                    }
                    (
                        format!("{}{}", self.prompt_root, candidate.path.string),
                        self.prompt_root.len(),
                    )
                } else {
                    (candidate.path.string.clone(), 0)
                };

                let label_with_highlights = match user_input {
                    Some(user_input) => {
                        let label_len = label.len();
                        if user_input.file.string == candidate.path.string {
                            if user_input.exists {
                                if user_input.is_dir {
                                    StyledText::new(label)
                                        .with_default_highlights(
                                            &window.text_style(),
                                            vec![(
                                                delta..label_len,
                                                HighlightStyle::color(Color::Conflict.color(cx)),
                                            )],
                                        )
                                        .into_any_element()
                                } else {
                                    h_flex()
                                        .min_w_0()
                                        .gap(px(6.))
                                        .child(StyledText::new(label).with_default_highlights(
                                            &window.text_style(),
                                            vec![(
                                                delta..label_len,
                                                HighlightStyle::color(Color::Conflict.color(cx)),
                                            )],
                                        ))
                                        .child(
                                            Label::new("(replace)")
                                                .size(LabelSize::Small)
                                                .color(Color::Placeholder),
                                        )
                                        .into_any_element()
                                }
                            } else {
                                h_flex()
                                    .min_w_0()
                                    .gap(px(6.))
                                    .child(StyledText::new(label).with_default_highlights(
                                        &window.text_style(),
                                        vec![(
                                            delta..label_len,
                                            HighlightStyle::color(Color::Created.color(cx)),
                                        )],
                                    ))
                                    .child(
                                        Label::new("(create)")
                                            .size(LabelSize::Small)
                                            .color(Color::Placeholder),
                                    )
                                    .into_any_element()
                            }
                        } else {
                            HighlightedLabel::new(label, match_positions)
                                .highlight_style(search_match_style(cx))
                                .into_any_element()
                        }
                    }
                    None => HighlightedLabel::new(label, match_positions)
                        .highlight_style(search_match_style(cx))
                        .into_any_element(),
                };

                let start_slot = match file_icon {
                    Some(icon) => icon.into_any_element(),
                    None => div().flex_none().size(px(16.)).into_any_element(),
                };
                Some(
                    ListItem::new(ix)
                        .spacing(ListItemSpacing::Sparse)
                        .start_slot(start_slot)
                        .inset(true)
                        .toggle_state(selected)
                        .child(LabelLike::new().child(label_with_highlights)),
                )
            }
            DirectoryState::None { .. } => None,
        }
    }

    fn render_footer(
        &self,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Option<AnyElement> {
        if let Some(path) = &self.pending_replace {
            return Some(self.render_replace_confirmation(path, cx));
        }
        (self.render_footer)(window, cx)
    }

    fn no_matches_text(&self, _window: &mut Window, _cx: &mut App) -> Option<SharedString> {
        Some(match &self.directory_state {
            DirectoryState::Create { .. } => SharedString::from("Type a path…"),
            DirectoryState::List {
                error: Some(error), ..
            } => error.clone(),
            DirectoryState::List { .. } | DirectoryState::None { .. } => {
                SharedString::new_static("No such file or directory")
            }
        })
    }

    fn placeholder_text(&self, _window: &mut Window, _cx: &mut App) -> Arc<str> {
        Arc::from(
            format!(
                "[directory{}]filename.ext",
                self.path_style.primary_separator()
            )
            .as_str(),
        )
    }

    fn separators_after_indices(&self) -> Vec<usize> {
        let Some(m) = self.string_matches.first() else {
            return Vec::new();
        };
        if m.string == self.current_dir() {
            vec![0]
        } else {
            Vec::new()
        }
    }
}

fn path_candidates(
    parent_path_is_root: bool,
    mut children: Vec<DirectoryItem>,
    sort_mode: ProjectPanelSortMode,
) -> Vec<CandidateInfo> {
    if parent_path_is_root {
        children.push(DirectoryItem {
            is_dir: true,
            path: PathBuf::default(),
        });
    }

    children.sort_by(|a, b| {
        let (a_is_file, b_is_file) = match sort_mode {
            ProjectPanelSortMode::DirectoriesFirst => (!a.is_dir, !b.is_dir),
            ProjectPanelSortMode::FilesFirst => (a.is_dir, b.is_dir),
            ProjectPanelSortMode::Mixed => (true, true),
        };
        compare_paths((&a.path, a_is_file), (&b.path, b_is_file))
    });
    children
        .iter()
        .enumerate()
        .map(|(ix, item)| CandidateInfo {
            path: StringMatchCandidate::new(ix, &item.path.to_string_lossy()),
            is_dir: item.is_dir,
        })
        .collect()
}

fn get_dir_and_suffix(query: String, path_style: PathStyle) -> (String, String) {
    match path_style {
        PathStyle::Unix => {
            let (mut dir, suffix) = if let Some(index) = query.rfind('/') {
                (query[..index].to_string(), query[index + 1..].to_string())
            } else {
                (query, String::new())
            };
            if !dir.ends_with('/') {
                dir.push('/');
            }
            (dir, suffix)
        }
        PathStyle::Windows => {
            let last_sep = query.rfind('\\').into_iter().chain(query.rfind('/')).max();
            let (mut dir, suffix) = if let Some(index) = last_sep {
                (
                    query[..index + 1].to_string(),
                    query[index + 1..].to_string(),
                )
            } else {
                (query, String::new())
            };
            if dir.len() < 3 {
                dir = "C:\\".to_string();
            }
            (dir, suffix)
        }
    }
}

#[cfg(test)]
mod tests {
    use util::paths::PathStyle;

    use super::get_dir_and_suffix;

    #[test]
    fn test_get_dir_and_suffix_with_windows_style() {
        let (dir, suffix) = get_dir_and_suffix("".into(), PathStyle::Windows);
        assert_eq!(dir, "C:\\");
        assert_eq!(suffix, "");

        let (dir, suffix) = get_dir_and_suffix("C:".into(), PathStyle::Windows);
        assert_eq!(dir, "C:\\");
        assert_eq!(suffix, "");

        let (dir, suffix) = get_dir_and_suffix("C:\\".into(), PathStyle::Windows);
        assert_eq!(dir, "C:\\");
        assert_eq!(suffix, "");

        let (dir, suffix) = get_dir_and_suffix("C:\\Use".into(), PathStyle::Windows);
        assert_eq!(dir, "C:\\");
        assert_eq!(suffix, "Use");

        let (dir, suffix) =
            get_dir_and_suffix("C:\\Users\\Junkui\\Docum".into(), PathStyle::Windows);
        assert_eq!(dir, "C:\\Users\\Junkui\\");
        assert_eq!(suffix, "Docum");

        let (dir, suffix) =
            get_dir_and_suffix("C:\\Users\\Junkui\\Documents".into(), PathStyle::Windows);
        assert_eq!(dir, "C:\\Users\\Junkui\\");
        assert_eq!(suffix, "Documents");

        let (dir, suffix) =
            get_dir_and_suffix("C:\\Users\\Junkui\\Documents\\".into(), PathStyle::Windows);
        assert_eq!(dir, "C:\\Users\\Junkui\\Documents\\");
        assert_eq!(suffix, "");

        let (dir, suffix) = get_dir_and_suffix("C:\\root\\.".into(), PathStyle::Windows);
        assert_eq!(dir, "C:\\root\\");
        assert_eq!(suffix, ".");

        let (dir, suffix) = get_dir_and_suffix("C:\\root\\..".into(), PathStyle::Windows);
        assert_eq!(dir, "C:\\root\\");
        assert_eq!(suffix, "..");

        let (dir, suffix) = get_dir_and_suffix("C:\\root\\.hidden".into(), PathStyle::Windows);
        assert_eq!(dir, "C:\\root\\");
        assert_eq!(suffix, ".hidden");

        let (dir, suffix) = get_dir_and_suffix("C:/root/".into(), PathStyle::Windows);
        assert_eq!(dir, "C:/root/");
        assert_eq!(suffix, "");

        let (dir, suffix) = get_dir_and_suffix("C:/root/Use".into(), PathStyle::Windows);
        assert_eq!(dir, "C:/root/");
        assert_eq!(suffix, "Use");

        let (dir, suffix) = get_dir_and_suffix("C:\\root/Use".into(), PathStyle::Windows);
        assert_eq!(dir, "C:\\root/");
        assert_eq!(suffix, "Use");

        let (dir, suffix) = get_dir_and_suffix("C:/root\\.hidden".into(), PathStyle::Windows);
        assert_eq!(dir, "C:/root\\");
        assert_eq!(suffix, ".hidden");
    }

    #[test]
    fn test_get_dir_and_suffix_with_posix_style() {
        let (dir, suffix) = get_dir_and_suffix("".into(), PathStyle::Unix);
        assert_eq!(dir, "/");
        assert_eq!(suffix, "");

        let (dir, suffix) = get_dir_and_suffix("/".into(), PathStyle::Unix);
        assert_eq!(dir, "/");
        assert_eq!(suffix, "");

        let (dir, suffix) = get_dir_and_suffix("/Use".into(), PathStyle::Unix);
        assert_eq!(dir, "/");
        assert_eq!(suffix, "Use");

        let (dir, suffix) = get_dir_and_suffix("/Users/Junkui/Docum".into(), PathStyle::Unix);
        assert_eq!(dir, "/Users/Junkui/");
        assert_eq!(suffix, "Docum");

        let (dir, suffix) = get_dir_and_suffix("/Users/Junkui/Documents".into(), PathStyle::Unix);
        assert_eq!(dir, "/Users/Junkui/");
        assert_eq!(suffix, "Documents");

        let (dir, suffix) = get_dir_and_suffix("/Users/Junkui/Documents/".into(), PathStyle::Unix);
        assert_eq!(dir, "/Users/Junkui/Documents/");
        assert_eq!(suffix, "");

        let (dir, suffix) = get_dir_and_suffix("/root/.".into(), PathStyle::Unix);
        assert_eq!(dir, "/root/");
        assert_eq!(suffix, ".");

        let (dir, suffix) = get_dir_and_suffix("/root/..".into(), PathStyle::Unix);
        assert_eq!(dir, "/root/");
        assert_eq!(suffix, "..");

        let (dir, suffix) = get_dir_and_suffix("/root/.hidden".into(), PathStyle::Unix);
        assert_eq!(dir, "/root/");
        assert_eq!(suffix, ".hidden");
    }
}
