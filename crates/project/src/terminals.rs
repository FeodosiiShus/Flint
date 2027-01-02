use anyhow::Result;
use collections::HashMap;
use gpui::{App, AppContext as _, Context, Entity, Task, WeakEntity};

use fs::Fs;
use futures::{FutureExt, future::Shared};
use language::LanguageName;
use settings::{Settings, SettingsLocation};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use task::{Shell, ShellBuilder, ShellKind};
use terminal::{
    CopyTemplate, Terminal, TerminalBuilder, TerminalBuilderParams, TerminalMode,
    terminal_settings::TerminalSettings,
};
use util::{ResultExt as _, command::new_std_command, maybe, rel_path::RelPath};

use crate::{Event, Project, ProjectPath};

pub struct Terminals {
    pub(crate) local_handles: Vec<WeakEntity<terminal::Terminal>>,
}

/// A shell that is started in a missing folder doesn't fail, it runs in the folder of Flint itself.
async fn closest_existing_directory(fs: Arc<dyn Fs>, directory: PathBuf) -> PathBuf {
    if fs.is_dir(&directory).await {
        return directory;
    }
    for ancestor in directory.ancestors().skip(1) {
        let is_root = ancestor.parent().is_none();
        if !is_root && fs.is_dir(ancestor).await {
            return ancestor.to_path_buf();
        }
    }
    paths::home_dir().clone()
}

fn terminal_settings_location(
    project: &Project,
    path: Option<&Arc<Path>>,
    cx: &mut Context<Project>,
) -> Option<SettingsLocation<'static>> {
    let path = path?;
    let (worktree, _) = project.find_worktree(path, cx)?;
    Some(SettingsLocation {
        worktree_id: worktree.read(cx).id(),
        path: RelPath::empty(),
    })
}

fn remove_local_terminal_handle(
    project: &mut Project,
    id: gpui::EntityId,
    cx: &mut Context<Project>,
) {
    let handles = &mut project.terminals.local_handles;

    if let Some(index) = handles
        .iter()
        .position(|terminal| terminal.entity_id() == id)
    {
        handles.remove(index);
        cx.notify();
    }
}

impl Project {
    pub fn active_entry_directory(&self, cx: &App) -> Option<PathBuf> {
        let entry_id = self.active_entry()?;
        let worktree = self.worktree_for_entry(entry_id, cx)?;
        let worktree = worktree.read(cx);
        let entry = worktree.entry_for_id(entry_id)?;

        let absolute_path = worktree.absolutize(entry.path.as_ref());
        if entry.is_dir() {
            Some(absolute_path)
        } else {
            absolute_path.parent().map(|p| p.to_path_buf())
        }
    }

    pub fn active_project_directory(&self, cx: &App) -> Option<Arc<Path>> {
        self.active_entry()
            .and_then(|entry_id| self.worktree_for_entry(entry_id, cx))
            .into_iter()
            .chain(self.worktrees(cx))
            .find_map(|tree| tree.read(cx).root_dir())
    }

    pub fn first_project_directory(&self, cx: &App) -> Option<PathBuf> {
        let worktree = self.worktrees(cx).next()?;
        let worktree = worktree.read(cx);
        if worktree.root_entry()?.is_dir() {
            Some(worktree.abs_path().to_path_buf())
        } else {
            None
        }
    }

    pub fn create_local_terminal(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Task<Result<Entity<Terminal>>> {
        let working_directory = self.active_project_directory(cx).map(|p| p.to_path_buf());
        self.create_terminal_shell(working_directory, cx)
    }

    pub fn create_terminal_shell(
        &mut self,
        cwd: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Task<Result<Entity<Terminal>>> {
        let Some(cwd) = cwd else {
            return self.create_terminal_shell_in(None, cx);
        };
        let existing_directory = self.closest_existing_directory(cwd, cx);
        cx.spawn(async move |project, cx| {
            let cwd = existing_directory.await;
            project
                .update(cx, |project, cx| {
                    project.create_terminal_shell_in(Some(cwd), cx)
                })?
                .await
        })
    }

    /// Tells the user when the terminal opens in another folder than the requested one.
    fn closest_existing_directory(
        &self,
        directory: PathBuf,
        cx: &mut Context<Self>,
    ) -> Task<PathBuf> {
        let fs = self.fs.clone();
        cx.spawn(async move |project, cx| {
            let existing_directory = cx
                .background_spawn(closest_existing_directory(fs, directory.clone()))
                .await;
            if existing_directory != directory {
                let opened_in = existing_directory.display();
                let message = if directory.as_os_str().is_empty() {
                    format!(
                        "The folder of the terminal no longer exists. It opened in {opened_in}."
                    )
                } else {
                    format!(
                        "The folder {} no longer exists. The terminal opened in {opened_in}.",
                        directory.display()
                    )
                };
                project
                    .update(cx, |_, cx| {
                        cx.emit(Event::Toast {
                            notification_id: format!("terminal-folder-{directory:?}").into(),
                            message,
                            link: None,
                        })
                    })
                    .log_err();
            }
            existing_directory
        })
    }

    fn create_terminal_shell_in(
        &mut self,
        cwd: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Task<Result<Entity<Terminal>>> {
        let path = cwd.map(|p| Arc::from(&*p));

        let settings_location = terminal_settings_location(self, path.as_ref(), cx);
        let settings = TerminalSettings::get(settings_location, cx).clone();
        let detect_venv = settings.detect_venv.as_option().is_some();

        // Scope the toolchain lookup to the worktree the terminal is opened in,
        // not the active editor's worktree or other visible worktrees.
        let project_path_contexts: Vec<ProjectPath> = path
            .as_ref()
            .and_then(|p| self.find_worktree(p, cx))
            .map(|(worktree, relative_path)| ProjectPath {
                worktree_id: worktree.read(cx).id(),
                path: relative_path,
            })
            .into_iter()
            .collect();
        let toolchains = project_path_contexts
            .into_iter()
            .filter(|_| detect_venv)
            .map(|p| self.active_toolchain(p, LanguageName::new_static("Python"), cx))
            .collect::<Vec<_>>();
        let shell_program = settings.shell.program();

        let path_style = self.path_style(cx);

        // Prepare a task for resolving the environment
        let env_task = self.resolve_directory_environment(path.clone(), cx);

        let lang_registry = self.languages.clone();
        cx.spawn(async move |project, cx| {
            let shell_kind = ShellKind::new(&shell_program, path_style.is_windows());
            let mut env = env_task.await.unwrap_or_default();
            env.extend(settings.env);

            let activation_script = maybe!(async {
                for toolchain in toolchains {
                    let Some(toolchain) = toolchain.await else {
                        continue;
                    };
                    let language = lang_registry
                        .language_for_name(&toolchain.language_name.0)
                        .await
                        .ok();
                    let lister = language?.toolchain_lister()?;
                    let future =
                        cx.update(|cx| lister.activation_script(&toolchain, shell_kind, cx));
                    return Some(future.await);
                }
                None
            })
            .await
            .unwrap_or_default();

            let builder = project
                .update(cx, move |_, cx| {
                    anyhow::Ok(TerminalBuilder::new(
                        TerminalBuilderParams {
                            working_directory: path.map(|path| path.to_path_buf()),
                            mode: TerminalMode::interactive(),
                            template: CopyTemplate {
                                shell: settings.shell,
                                env,
                                cursor_shape: settings.cursor_shape,
                                alternate_scroll: settings.alternate_scroll,
                                max_scroll_history_lines: settings.max_scroll_history_lines,
                                path_hyperlink_regexes: settings.path_hyperlink_regexes,
                                path_hyperlink_timeout: Duration::from_millis(
                                    settings.path_hyperlink_timeout_ms,
                                ),
                                window_id: cx.entity_id().as_u64(),
                            },
                            is_remote_terminal: false,
                            activation_script,
                            path_style,
                        },
                        cx,
                    ))
                })??
                .await?;
            project.update(cx, move |this, cx| {
                let terminal_handle = cx.new(|cx| builder.subscribe(cx));

                this.terminals
                    .local_handles
                    .push(terminal_handle.downgrade());

                let id = terminal_handle.entity_id();
                cx.observe_release(&terminal_handle, move |project, _terminal, cx| {
                    remove_local_terminal_handle(project, id, cx);
                })
                .detach();

                terminal_handle
            })
        })
    }

    pub fn clone_terminal(
        &mut self,
        terminal: &Entity<Terminal>,
        cx: &mut Context<'_, Project>,
        cwd: Option<PathBuf>,
    ) -> Task<Result<Entity<Terminal>>> {
        let terminal = terminal.clone();
        let existing_directory = terminal
            .read(cx)
            .working_directory()
            .or(cwd)
            .map(|cwd| self.closest_existing_directory(cwd, cx));
        cx.spawn(async move |project, cx| {
            let cwd = match existing_directory {
                Some(existing_directory) => Some(existing_directory.await),
                None => None,
            };
            let builder = terminal.read_with(cx, |terminal, cx| terminal.clone_builder(cx, cwd));
            let terminal = builder.await?;
            project.update(cx, |project, cx| {
                let terminal_handle = cx.new(|cx| terminal.subscribe(cx));

                project
                    .terminals
                    .local_handles
                    .push(terminal_handle.downgrade());

                let id = terminal_handle.entity_id();
                cx.observe_release(&terminal_handle, move |project, _terminal, cx| {
                    remove_local_terminal_handle(project, id, cx);
                })
                .detach();

                terminal_handle
            })
        })
    }

    pub fn terminal_settings<'a>(
        &'a self,
        path: &'a Option<PathBuf>,
        cx: &'a App,
    ) -> &'a TerminalSettings {
        let mut settings_location = None;
        if let Some(path) = path.as_ref()
            && let Some((worktree, _)) = self.find_worktree(path, cx)
        {
            settings_location = Some(SettingsLocation {
                worktree_id: worktree.read(cx).id(),
                path: RelPath::empty(),
            });
        }
        TerminalSettings::get(settings_location, cx)
    }

    pub fn exec_in_shell(
        &self,
        command: String,
        cx: &mut Context<Self>,
    ) -> Task<Result<smol::process::Command>> {
        let path = self.first_project_directory(cx);
        let settings = self.terminal_settings(&path, cx).clone();
        let shell = Shell::System;
        let is_windows = self.path_style(cx).is_windows();
        let builder = ShellBuilder::new(&shell, is_windows).non_interactive();
        let (command, args) = builder.build(Some(command), &Vec::new());

        let env_task =
            self.resolve_directory_environment(path.as_ref().map(|p| Arc::from(&**p)), cx);

        cx.spawn(async move |_, _| {
            let mut env = env_task.await.unwrap_or_default();
            env.extend(settings.env);

            let mut command = new_std_command(command);
            command.args(args);
            command.envs(env);
            if let Some(path) = path {
                command.current_dir(path);
            }
            util::set_pre_exec_to_start_new_session(&mut command);
            Ok(smol::process::Command::from(command))
        })
    }

    pub fn local_terminal_handles(&self) -> &Vec<WeakEntity<terminal::Terminal>> {
        &self.terminals.local_handles
    }

    fn resolve_directory_environment(
        &self,
        path: Option<Arc<Path>>,
        cx: &mut App,
    ) -> Shared<Task<Option<HashMap<String, String>>>> {
        if let Some(path) = path {
            self.environment.update(cx, |project_env, cx| {
                project_env.local_directory_environment(path, cx)
            })
        } else {
            Task::ready(None).shared()
        }
    }
}
