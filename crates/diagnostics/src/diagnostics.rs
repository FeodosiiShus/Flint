#![forbid(clippy::excessive_nesting, clippy::mod_module_files)]
#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1155 lines")
)]
mod project_diagnostics_panel;
mod toolbar_controls;

mod buffer_diagnostics;
mod buffer_diagnostics_render;
mod close_diagnosticless;
mod context_range;
mod diagnostic_header_counts;
mod diagnostic_renderer;

pub(crate) use context_range::context_range_for_entry;
#[cfg(test)]
pub(crate) use context_range::is_line_blank_or_indented_less;

#[cfg(test)]
mod diagnostics_tests;
#[cfg(test)]
mod hidden_tab_bar_tests;
#[cfg(test)]
mod narrow_header_tests;

#[cfg(test)]
mod diagnostics_fold_tests;

#[cfg(test)]
mod project_diagnostics_panel_tests;

#[cfg(test)]
mod context_range_tests;

#[cfg(test)]
mod deleted_file_tests;
#[cfg(test)]
mod diagnostics_narrow_tests;

use anyhow::Result;
use buffer_diagnostics::BufferDiagnosticsEditor;
use collections::{BTreeSet, HashMap};
use diagnostic_header_counts::DiagnosticHeaderCounts;
use diagnostic_renderer::DiagnosticBlock;
use editor::{
    Anchor, Editor, EditorEvent, ExcerptRange, MultiBuffer, PathKey,
    display_map::{BlockPlacement, BlockProperties, BlockStyle, CustomBlockId},
    multibuffer_context_lines,
};
use gpui::{
    AnyElement, App, Context, Entity, EventEmitter, FocusHandle, FocusOutEvent, Focusable, Global,
    InteractiveElement, IntoElement, ParentElement, Render, SharedString, Styled, Subscription,
    Task, WeakEntity, Window, actions, div,
};
use itertools::Itertools as _;
#[cfg(test)]
use language::Bias;
use language::{Buffer, BufferSnapshot, DiagnosticEntry, DiagnosticEntryRef, Point};
use project::{
    DiagnosticSummary, Project, ProjectPath,
    project_settings::{DiagnosticSeverity, ProjectSettings},
};
pub use project_diagnostics_panel::{ProjectDiagnosticsPanel, ProjectDiagnosticsPanelSettings};
use settings::Settings;
use std::{
    any::{Any, TypeId},
    cmp,
    ops::Range,
    sync::Arc,
    time::Duration,
};
use text::{BufferId, OffsetRangeExt};
use theme::ActiveTheme;
use toolbar_controls::render_controls;
use ui::{Icon, IconName, Label, danger_color, h_flex, prelude::*, waiting_color};
use util::ResultExt;
use workspace::{
    ItemNavHistory, Workspace,
    item::{Item, ItemEvent, ItemHandle, SaveOptions, TabContentParams},
    searchable::SearchableItemHandle,
};

actions!(
    diagnostics,
    [
        /// Opens the project diagnostics view.
        Deploy,
        /// Toggles the display of warning-level diagnostics.
        ToggleWarnings,
        /// Toggles automatic refresh of diagnostics.
        ToggleDiagnosticsRefresh
    ]
);

#[derive(Default)]
pub(crate) struct IncludeWarnings(bool);
impl Global for IncludeWarnings {}

impl IncludeWarnings {
    fn current(cx: &App) -> bool {
        match cx.try_global::<IncludeWarnings>() {
            Some(include_warnings) => include_warnings.0,
            None => ProjectSettings::get_global(cx).diagnostics.include_warnings,
        }
    }
}

pub fn init(cx: &mut App) {
    editor::set_diagnostic_renderer(diagnostic_renderer::DiagnosticRenderer {}, cx);
    project_diagnostics_panel::init(cx);
    cx.observe_new(BufferDiagnosticsEditor::register).detach();
}

pub(crate) struct ProjectDiagnosticsEditor {
    pub project: Entity<Project>,
    workspace: WeakEntity<Workspace>,
    focus_handle: FocusHandle,
    editor: Entity<Editor>,
    pub(crate) diagnostics: HashMap<BufferId, Vec<DiagnosticEntry<text::Anchor>>>,
    blocks: HashMap<BufferId, Vec<CustomBlockId>>,
    summary: DiagnosticSummary,
    multibuffer: Entity<MultiBuffer>,
    paths_to_update: BTreeSet<ProjectPath>,
    pub(crate) include_warnings: bool,
    pub(crate) update_excerpts_task: Option<Task<Result<()>>>,
    diagnostic_summary_update: Task<()>,
    _subscription: Subscription,
}

impl EventEmitter<EditorEvent> for ProjectDiagnosticsEditor {}
const DIAGNOSTICS_UPDATE_DEBOUNCE: Duration = Duration::from_millis(50);
const DIAGNOSTICS_SUMMARY_UPDATE_DEBOUNCE: Duration = Duration::from_millis(30);
impl Render for ProjectDiagnosticsEditor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let background = cx.theme().colors().editor_background;
        let warning_count = if self.include_warnings {
            self.summary.warning_count
        } else {
            0
        };

        let child =
            if warning_count + self.summary.error_count == 0 && self.editor.read(cx).is_empty(cx) {
                let label = if self.summary.warning_count == 0 {
                    SharedString::new_static("No problems in workspace")
                } else {
                    SharedString::new_static("No errors in workspace")
                };
                let icon = if self.summary.warning_count == 0 {
                    IconName::InspectionsOk
                } else {
                    IconName::Warning
                };
                let mut empty_state = ui::EmptyState::new(icon, label);
                if self.summary.warning_count > 0 {
                    let plural_suffix = if self.summary.warning_count > 1 {
                        "s"
                    } else {
                        ""
                    };
                    let label = format!(
                        "Show {} warning{}",
                        self.summary.warning_count, plural_suffix
                    );
                    empty_state = empty_state.action(
                        Button::new("diagnostics-show-warning-label", label)
                            .size(ButtonSize::Medium)
                            .style(ButtonStyle::Secondary)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_warnings(&Default::default(), window, cx);
                                cx.notify();
                            })),
                    );
                }
                v_flex()
                    .key_context("EmptyPane")
                    .size_full()
                    .bg(background)
                    .child(ui::background_image_layer(
                        ui::BackgroundImageTarget::EditorAndTools,
                        ui::BackgroundImageArea::Window,
                        background,
                        true,
                        gpui::Corners::default(),
                    ))
                    .child(empty_state)
            } else {
                div().size_full().child(self.editor.clone())
            };

        div()
            .key_context("Diagnostics")
            .track_focus(&self.focus_handle(cx))
            .size_full()
            .on_action(cx.listener(Self::toggle_warnings))
            .on_action(cx.listener(Self::toggle_diagnostics_refresh))
            .child(child)
    }
}
#[derive(PartialEq, Eq, Copy, Clone, Debug)]
enum RetainExcerpts {
    All,
    Dirty,
}
impl ProjectDiagnosticsEditor {
    fn new(
        include_warnings: bool,
        project_handle: Entity<Project>,
        workspace: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let project_event_subscription = cx.subscribe_in(
            &project_handle,
            window,
            |this, _project, event, window, cx| match event {
                project::Event::DiskBasedDiagnosticsStarted { .. } => {
                    cx.notify();
                }
                project::Event::DiskBasedDiagnosticsFinished { language_server_id } => {
                    log::debug!("disk based diagnostics finished for server {language_server_id}");
                    this.close_diagnosticless_buffers(
                        cx,
                        this.editor.focus_handle(cx).contains_focused(window, cx)
                            || this.focus_handle.contains_focused(window, cx),
                    );
                }
                project::Event::DiagnosticsUpdated {
                    language_server_id,
                    paths,
                } => {
                    this.paths_to_update.extend(paths.clone());
                    this.diagnostic_summary_update = cx.spawn(async move |this, cx| {
                        cx.background_executor()
                            .timer(DIAGNOSTICS_SUMMARY_UPDATE_DEBOUNCE)
                            .await;
                        this.update(cx, |this, cx| {
                            this.update_diagnostic_summary(cx);
                        })
                        .log_err();
                    });

                    log::debug!(
                        "diagnostics updated for server {language_server_id}, \
                        paths {paths:?}. updating excerpts"
                    );
                    this.update_stale_excerpts(window, cx);
                }
                _ => {}
            },
        );

        let focus_handle = cx.focus_handle();
        cx.on_focus_in(&focus_handle, window, Self::focus_in)
            .detach();
        cx.on_focus_out(&focus_handle, window, Self::focus_out)
            .detach();

        let excerpts = cx.new(|cx| MultiBuffer::new(project_handle.read(cx).capability()));
        let editor = cx.new(|cx| {
            let mut editor =
                Editor::for_multibuffer(excerpts.clone(), Some(project_handle.clone()), window, cx);
            editor.set_vertical_scroll_margin(5, cx);
            editor.disable_buffer_registration();
            editor.disable_inline_diagnostics();
            editor.set_max_diagnostics_severity(
                if include_warnings {
                    DiagnosticSeverity::Warning
                } else {
                    DiagnosticSeverity::Error
                },
                cx,
            );
            editor.set_all_diagnostics_active(cx);
            editor
        });
        let header_counts = DiagnosticHeaderCounts::new(cx.weak_entity());
        editor.update(cx, |editor, _| editor.register_addon(header_counts));
        cx.subscribe_in(
            &editor,
            window,
            |this, _editor, event: &EditorEvent, window, cx| {
                cx.emit(event.clone());
                match event {
                    EditorEvent::Focused => {
                        if this.multibuffer.read(cx).is_empty() {
                            window.focus(&this.focus_handle, cx);
                        }
                    }
                    EditorEvent::Blurred => this.close_diagnosticless_buffers(cx, false),
                    EditorEvent::Saved => this.close_diagnosticless_buffers(cx, true),
                    EditorEvent::SelectionsChanged { .. } => {
                        this.close_diagnosticless_buffers(cx, true)
                    }
                    _ => {}
                }
            },
        )
        .detach();
        cx.observe_global_in::<IncludeWarnings>(window, |this, window, cx| {
            let include_warnings = cx.global::<IncludeWarnings>().0;
            this.include_warnings = include_warnings;
            this.editor.update(cx, |editor, cx| {
                editor.set_max_diagnostics_severity(
                    if include_warnings {
                        DiagnosticSeverity::Warning
                    } else {
                        DiagnosticSeverity::Error
                    },
                    cx,
                )
            });
            this.refresh(window, cx);
        })
        .detach();

        let project = project_handle.read(cx);
        let mut this = Self {
            project: project_handle.clone(),
            summary: project.diagnostic_summary(false, cx),
            diagnostics: Default::default(),
            blocks: Default::default(),
            include_warnings,
            workspace,
            multibuffer: excerpts,
            focus_handle,
            editor,
            paths_to_update: Default::default(),
            update_excerpts_task: None,
            diagnostic_summary_update: Task::ready(()),
            _subscription: project_event_subscription,
        };
        this.refresh(window, cx);
        this
    }

    fn close_diagnosticless_buffers(&mut self, cx: &mut Context<Self>, retain_selections: bool) {
        close_diagnosticless::close_diagnosticless_buffers(
            &self.editor,
            &self.multibuffer,
            &self.blocks,
            retain_selections,
            cx,
        );
    }

    fn update_stale_excerpts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.update_excerpts_task.is_some() {
            return;
        }

        let project_handle = self.project.clone();
        self.update_excerpts_task = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(DIAGNOSTICS_UPDATE_DEBOUNCE)
                .await;
            loop {
                let Some(path) = this.update(cx, |this, cx| {
                    let Some(path) = this.paths_to_update.pop_first() else {
                        this.update_excerpts_task = None;
                        cx.emit(EditorEvent::TitleChanged);
                        cx.notify();
                        return None;
                    };
                    Some(path)
                })?
                else {
                    break;
                };

                // Prefer the buffer the panel already holds for this path;
                // a deleted file may no longer open, and its section must
                // still leave whether the panel was open or is reopened.
                let held_buffer = this.update(cx, |this, cx| {
                    this.multibuffer.read(cx).all_buffers_iter().find(|buffer| {
                        use project::ProjectItem as _;
                        buffer.read(cx).project_path(cx).as_ref() == Some(&path)
                    })
                })?;
                let buffer = match held_buffer {
                    Some(buffer) => Some(buffer),
                    None => project_handle
                        .update(cx, |project, cx| project.open_buffer(path.clone(), cx))
                        .await
                        .log_err(),
                };
                // With no buffer at all, a zero summary and a missing
                // worktree entry still mean the file is gone: drop any
                // held section for this path directly instead of skipping.
                let gone_without_buffer = buffer.is_none()
                    && this.update(cx, |this, cx| {
                        let summary = this.project.read(cx).diagnostic_summary_for_path(&path, cx);
                        summary.error_count == 0
                            && summary.warning_count == 0
                            && this.project.read(cx).entry_for_path(&path, cx).is_none()
                    })?;
                if gone_without_buffer {
                    this.update(cx, |this, cx| {
                        let buffer_ids: Vec<BufferId> = this
                            .multibuffer
                            .read(cx)
                            .all_buffers_iter()
                            .filter(|held| {
                                use project::ProjectItem as _;
                                held.read(cx).project_path(cx).as_ref() == Some(&path)
                            })
                            .map(|held| held.read(cx).remote_id())
                            .collect();
                        for buffer_id in buffer_ids {
                            this.diagnostics.remove(&buffer_id);
                            if let Some(block_ids) = this.blocks.remove(&buffer_id) {
                                this.editor.update(cx, |editor, cx| {
                                    editor.display_map.update(cx, |display_map, cx| {
                                        display_map
                                            .remove_blocks(block_ids.into_iter().collect(), cx)
                                    });
                                });
                            }
                            this.multibuffer.update(cx, |multibuffer, cx| {
                                multibuffer.remove_excerpts_for_buffer(buffer_id, cx);
                            });
                        }
                        cx.notify();
                    })?;
                    continue;
                }
                if let Some(buffer) = buffer {
                    // A path with no project diagnostics whose file is gone
                    // leaves the panel, unless it is open in a tab or dirty.
                    // A tab-open file keeps its section as before: its
                    // buffer diagnostics were not cleared (the file is
                    // removed from the summaries, but a buffer a tab still
                    // registers keeps its diagnostics), so keep the panel's
                    // recorded entries instead of re-reading the buffer.
                    let (gone, open_in_tab) = this.update(cx, |this, cx| {
                        let summary = this.project.read(cx).diagnostic_summary_for_path(&path, cx);
                        let open_in_tab = this.workspace.upgrade().is_some_and(|workspace| {
                            workspace
                                .read(cx)
                                .items_of_type::<Editor>(cx)
                                .any(|editor| {
                                    use project::ProjectItem as _;
                                    editor.read(cx).buffer().read(cx).all_buffers_iter().any(
                                        |held| {
                                            held.read(cx).project_path(cx).as_ref() == Some(&path)
                                        },
                                    )
                                })
                        });
                        let deleted = buffer
                            .read(cx)
                            .file()
                            .is_some_and(|file| file.disk_state().is_deleted());
                        let gone = summary.error_count == 0
                            && summary.warning_count == 0
                            && !open_in_tab
                            && !buffer.read(cx).is_dirty()
                            && deleted;
                        (gone, open_in_tab && deleted && summary.error_count == 0)
                    })?;
                    if open_in_tab {
                        continue;
                    }
                    if gone {
                        this.update(cx, |this, cx| {
                            let buffer_id = buffer.read(cx).remote_id();
                            this.diagnostics.remove(&buffer_id);
                            if let Some(block_ids) = this.blocks.remove(&buffer_id) {
                                this.editor.update(cx, |editor, cx| {
                                    editor.display_map.update(cx, |display_map, cx| {
                                        display_map
                                            .remove_blocks(block_ids.into_iter().collect(), cx)
                                    });
                                });
                            }
                            this.multibuffer.update(cx, |multibuffer, cx| {
                                multibuffer.remove_excerpts_for_buffer(buffer_id, cx);
                            });
                            cx.notify();
                        })?;
                        continue;
                    }
                    this.update_in(cx, |this, window, cx| {
                        let focused = this.editor.focus_handle(cx).contains_focused(window, cx)
                            || this.focus_handle.contains_focused(window, cx);
                        let retain_excerpts = if focused {
                            RetainExcerpts::All
                        } else {
                            RetainExcerpts::Dirty
                        };
                        this.update_excerpts(buffer, retain_excerpts, window, cx)
                    })?
                    .await?;
                }
            }
            Ok(())
        }));
        cx.emit(EditorEvent::TitleChanged);
    }

    pub(crate) fn toggle_warnings(
        &mut self,
        _: &ToggleWarnings,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.set_global(IncludeWarnings(!self.include_warnings));
    }

    fn toggle_diagnostics_refresh(
        &mut self,
        _: &ToggleDiagnosticsRefresh,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.update_excerpts_task.is_some() {
            self.update_excerpts_task = None;
            cx.emit(EditorEvent::TitleChanged);
        } else {
            self.refresh(window, cx);
        }
        cx.notify();
    }

    fn focus_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus_handle.is_focused(window) && !self.multibuffer.read(cx).is_empty() {
            self.editor.focus_handle(cx).focus(window, cx)
        }
    }

    fn focus_out(&mut self, _: FocusOutEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus_handle.is_focused(window) && !self.editor.focus_handle(cx).is_focused(window)
        {
            self.close_diagnosticless_buffers(cx, false);
        }
    }

    /// Clears all diagnostics in this view, and refetches them from the project.
    pub(crate) fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Queue every deleted buffer the panel still holds, not only those
        // with diagnostics recorded, so a section left behind by a refresh
        // race is dropped when the panel is reopened later.
        let stale_buffer_ids: Vec<BufferId> = self
            .multibuffer
            .read(cx)
            .all_buffers_iter()
            .map(|buffer| buffer.read(cx).remote_id())
            .collect();
        self.diagnostics.clear();
        self.editor.update(cx, |editor, cx| {
            cx.notify();
            for (_, block_ids) in self.blocks.drain() {
                editor.display_map.update(cx, |display_map, cx| {
                    display_map.remove_blocks(block_ids.into_iter().collect(), cx)
                });
            }
        });
        self.close_diagnosticless_buffers(cx, false);
        self.project.update(cx, |project, cx| {
            self.paths_to_update = project
                .diagnostic_summaries(false, cx)
                .map(|(project_path, _, _)| project_path)
                .collect::<BTreeSet<_>>();
            // A deleted file's section survives the block clearing above;
            // queue its path so update_stale_excerpts drops it.
            for buffer_id in stale_buffer_ids {
                let Some(buffer) = self.multibuffer.read(cx).buffer(buffer_id) else {
                    continue;
                };
                let Some(file) = buffer.read(cx).file().cloned() else {
                    continue;
                };
                if !file.disk_state().is_deleted() {
                    continue;
                }
                let Some(file) = project::File::from_dyn(Some(&file)) else {
                    continue;
                };
                self.paths_to_update.insert(ProjectPath {
                    worktree_id: file.worktree_id(cx),
                    path: file.path.clone(),
                });
            }
        });

        self.update_stale_excerpts(window, cx);
        cx.emit(EditorEvent::TitleChanged);
    }

    fn diagnostics_are_unchanged(
        &self,
        existing: &[DiagnosticEntry<text::Anchor>],
        new: &[DiagnosticEntryRef<'_, text::Anchor>],
        snapshot: &BufferSnapshot,
    ) -> bool {
        if existing.len() != new.len() {
            return false;
        }
        existing.iter().zip(new.iter()).all(|(existing, new)| {
            existing.diagnostic.severity == new.diagnostic.severity
                && existing.diagnostic.is_primary == new.diagnostic.is_primary
                && existing.range.to_offset(snapshot) == new.range.to_offset(snapshot)
                && existing
                    .diagnostic
                    .message
                    .rendered_eq(&new.diagnostic.message)
        })
    }

    #[expect(clippy::too_many_lines, reason = "Has to be split")]
    fn update_excerpts(
        &mut self,
        buffer: Entity<Buffer>,
        retain_excerpts: RetainExcerpts,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let was_empty = self.multibuffer.read(cx).is_empty();
        let buffer_snapshot = buffer.read(cx).snapshot();
        let buffer_id = buffer_snapshot.remote_id();

        let max_severity = if self.include_warnings {
            lsp::DiagnosticSeverity::WARNING
        } else {
            lsp::DiagnosticSeverity::ERROR
        };

        cx.spawn_in(window, async move |this, cx| {
            let diagnostics = buffer_snapshot
                .diagnostics_in_range::<_, text::Anchor>(
                    Point::zero()..buffer_snapshot.max_point(),
                    false,
                )
                .collect::<Vec<_>>();

            let unchanged = this.update(cx, |this, cx| {
                if this.diagnostics.get(&buffer_id).is_some_and(|existing| {
                    this.diagnostics_are_unchanged(existing, &diagnostics, &buffer_snapshot)
                }) {
                    return true;
                }
                this.diagnostics.insert(
                    buffer_id,
                    diagnostics
                        .iter()
                        .map(DiagnosticEntryRef::to_owned)
                        .collect(),
                );
                this.editor.update(cx, |_, cx| cx.notify());
                false
            })?;
            if unchanged {
                return Ok(());
            }

            let mut grouped: HashMap<usize, Vec<_>> = HashMap::default();
            for entry in diagnostics {
                grouped
                    .entry(entry.diagnostic.group_id)
                    .or_default()
                    .push(DiagnosticEntryRef {
                        range: entry.range.to_point(&buffer_snapshot),
                        diagnostic: entry.diagnostic,
                    })
            }
            let mut blocks: Vec<DiagnosticBlock> = Vec::new();

            let diagnostics_toolbar_editor = Arc::new(this.clone());
            for (_, group) in grouped {
                let group_severity = group.iter().map(|d| d.diagnostic.severity).min();
                if group_severity.is_none_or(|s| s > max_severity) {
                    continue;
                }
                let languages = this
                    .read_with(cx, |t, cx| t.project.read(cx).languages().clone())
                    .ok();
                let more = cx.update(|_, cx| {
                    crate::diagnostic_renderer::DiagnosticRenderer::diagnostic_blocks_for_group(
                        group,
                        buffer_snapshot.remote_id(),
                        Some(diagnostics_toolbar_editor.clone()),
                        languages,
                        cx,
                    )
                })?;

                blocks.extend(more);
            }

            let cmp_excerpts = |buffer_snapshot: &BufferSnapshot,
                                a: &ExcerptRange<text::Anchor>,
                                b: &ExcerptRange<text::Anchor>| {
                let context_start = || a.context.start.cmp(&b.context.start, buffer_snapshot);
                let context_end = || a.context.end.cmp(&b.context.end, buffer_snapshot);
                let primary_start = || a.primary.start.cmp(&b.primary.start, buffer_snapshot);
                let primary_end = || a.primary.end.cmp(&b.primary.end, buffer_snapshot);
                context_start()
                    .then_with(context_end)
                    .then_with(primary_start)
                    .then_with(primary_end)
                    .then(cmp::Ordering::Greater)
            };

            let mut excerpt_ranges: Vec<ExcerptRange<_>> = this.update(cx, |this, cx| {
                this.multibuffer.update(cx, |multi_buffer, cx| {
                    let is_dirty = multi_buffer
                        .buffer(buffer_id)
                        .is_none_or(|buffer| buffer.read(cx).is_dirty());
                    match retain_excerpts {
                        RetainExcerpts::Dirty if !is_dirty => Vec::new(),
                        RetainExcerpts::All | RetainExcerpts::Dirty => multi_buffer
                            .snapshot(cx)
                            .excerpts_for_buffer(buffer_id)
                            .sorted_by(|a, b| cmp_excerpts(&buffer_snapshot, a, b))
                            .collect(),
                    }
                })
            })?;

            let mut result_blocks = vec![None; excerpt_ranges.len()];
            let context_lines = cx.update(|_, cx| multibuffer_context_lines(cx))?;
            for b in blocks {
                let excerpt_range = context_range_for_entry(
                    b.initial_range.clone(),
                    context_lines,
                    buffer_snapshot.clone(),
                    cx,
                )
                .await;
                let initial_range = buffer_snapshot.anchor_after(b.initial_range.start)
                    ..buffer_snapshot.anchor_before(b.initial_range.end);
                let excerpt_range = ExcerptRange {
                    context: excerpt_range,
                    primary: initial_range,
                };
                let i = excerpt_ranges
                    .binary_search_by(|probe| cmp_excerpts(&buffer_snapshot, probe, &excerpt_range))
                    .unwrap_or_else(|i| i);
                excerpt_ranges.insert(i, excerpt_range);
                result_blocks.insert(i, Some(b));
            }

            this.update_in(cx, |this, window, cx| {
                if let Some(block_ids) = this.blocks.remove(&buffer_id) {
                    this.editor.update(cx, |editor, cx| {
                        editor.display_map.update(cx, |display_map, cx| {
                            display_map.remove_blocks(block_ids.into_iter().collect(), cx)
                        });
                    })
                }
                let buffer_snapshot = buffer.read(cx).snapshot();
                let excerpt_ranges: Vec<_> = excerpt_ranges
                    .into_iter()
                    .map(|range| ExcerptRange {
                        context: range.context.to_point(&buffer_snapshot),
                        primary: range.primary.to_point(&buffer_snapshot),
                    })
                    .collect();
                // TODO(cole): maybe should use the nonshrinking API?
                this.multibuffer.update(cx, |multi_buffer, cx| {
                    multi_buffer.set_excerpt_ranges_for_path(
                        PathKey::for_buffer(&buffer, cx),
                        buffer.clone(),
                        &buffer_snapshot,
                        excerpt_ranges.clone(),
                        cx,
                    )
                });
                let multibuffer_snapshot = this.multibuffer.read(cx).snapshot(cx);
                let anchor_ranges: Vec<Range<Anchor>> = excerpt_ranges
                    .into_iter()
                    .filter_map(|range| {
                        let text_range = buffer_snapshot.anchor_range_inside(range.primary);
                        let start = multibuffer_snapshot.anchor_in_buffer(text_range.start)?;
                        let end = multibuffer_snapshot.anchor_in_buffer(text_range.end)?;
                        Some(start..end)
                    })
                    .collect();
                #[cfg(test)]
                let cloned_blocks = result_blocks.clone();

                if was_empty && let Some(anchor_range) = anchor_ranges.first() {
                    let range_to_select = anchor_range.start..anchor_range.start;
                    this.editor.update(cx, |editor, cx| {
                        editor.change_selections(Default::default(), window, cx, |s| {
                            s.select_anchor_ranges([range_to_select]);
                        })
                    });
                    if this.focus_handle.is_focused(window) {
                        this.editor.read(cx).focus_handle(cx).focus(window, cx);
                    }
                }

                let editor_blocks = anchor_ranges.into_iter().zip_eq(result_blocks).filter_map(
                    |(anchor, block)| {
                        let block = block?;
                        let editor = this.editor.downgrade();
                        Some(BlockProperties {
                            placement: BlockPlacement::Below(anchor.start),
                            height: Some(1),
                            style: BlockStyle::Flex,
                            render: Arc::new(move |bcx| block.render_block(editor.clone(), bcx)),
                            priority: 1,
                        })
                    },
                );

                let block_ids = this.editor.update(cx, |editor, cx| {
                    editor.display_map.update(cx, |display_map, cx| {
                        display_map.insert_blocks(editor_blocks, cx)
                    })
                });

                #[cfg(test)]
                {
                    for (block_id, block) in
                        block_ids.iter().zip(cloned_blocks.into_iter().flatten())
                    {
                        let markdown = block.markdown;
                        editor::test::set_block_content_for_tests(
                            &this.editor,
                            *block_id,
                            cx,
                            move |cx| {
                                markdown::MarkdownElement::rendered_text(
                                    markdown.clone(),
                                    cx,
                                    editor::hover_popover::diagnostics_markdown_style,
                                )
                            },
                        );
                    }
                }

                this.blocks.insert(buffer_id, block_ids);
                cx.notify()
            })
        })
    }

    fn update_diagnostic_summary(&mut self, cx: &mut Context<Self>) {
        self.summary = self.project.read(cx).diagnostic_summary(false, cx);
        cx.emit(EditorEvent::TitleChanged);
        cx.notify();
    }
}

impl Focusable for ProjectDiagnosticsEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Item for ProjectDiagnosticsEditor {
    type Event = EditorEvent;

    fn to_item_events(event: &EditorEvent, f: &mut dyn FnMut(ItemEvent)) {
        Editor::to_item_events(event, f)
    }

    fn deactivated(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor
            .update(cx, |editor, cx| editor.deactivated(window, cx));
    }

    fn navigate(
        &mut self,
        data: Arc<dyn Any + Send>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.editor
            .update(cx, |editor, cx| editor.navigate(data, window, cx))
    }

    fn tab_tooltip_text(&self, _: &App) -> Option<SharedString> {
        Some("Project Diagnostics".into())
    }

    fn tab_content_text(&self, _detail: usize, _: &App) -> SharedString {
        "Diagnostics".into()
    }

    fn tab_content(&self, params: TabContentParams, _window: &Window, cx: &App) -> AnyElement {
        h_flex()
            .gap(px(4.))
            .when(
                self.summary.error_count == 0 && self.summary.warning_count == 0,
                |then| {
                    then.child(
                        h_flex()
                            .gap(px(6.))
                            .child(Icon::new(IconName::Check).color(Color::Created))
                            .child(Label::new("No problems").color(params.text_color())),
                    )
                },
            )
            .when(self.summary.error_count > 0, |then| {
                then.child(
                    h_flex()
                        .gap(px(4.))
                        .child(Icon::new(IconName::XCircle).color(Color::Custom(danger_color(cx))))
                        .child(
                            Label::new(self.summary.error_count.to_string())
                                .color(params.text_color()),
                        ),
                )
            })
            .when(self.summary.warning_count > 0, |then| {
                then.child(
                    h_flex()
                        .gap(px(4.))
                        .child(Icon::new(IconName::Warning).color(waiting_color(cx)))
                        .child(
                            Label::new(self.summary.warning_count.to_string())
                                .color(params.text_color()),
                        ),
                )
            })
            .into_any_element()
    }

    fn tab_bar_actions(&self, _window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let is_updating = self.update_excerpts_task.is_some()
            || self
                .project
                .read(cx)
                .language_servers_running_disk_based_diagnostics(cx)
                .next()
                .is_some();
        Some(render_controls(
            self.include_warnings,
            is_updating,
            cx,
            |this, _, cx| {
                this.update_excerpts_task = None;
                cx.emit(EditorEvent::TitleChanged);
                cx.notify();
            },
            |this, window, cx| this.refresh(window, cx),
            |this, window, cx| {
                this.toggle_warnings(&Default::default(), window, cx);
                cx.notify();
            },
        ))
    }

    fn for_each_project_item(
        &self,
        cx: &App,
        f: &mut dyn FnMut(gpui::EntityId, &dyn project::ProjectItem),
    ) {
        self.editor.for_each_project_item(cx, f)
    }

    fn active_project_path(&self, cx: &App) -> Option<ProjectPath> {
        self.editor.read(cx).active_project_path(cx)
    }

    fn set_nav_history(
        &mut self,
        nav_history: ItemNavHistory,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editor.update(cx, |editor, _| {
            editor.set_nav_history(Some(nav_history));
        });
    }

    fn can_split(&self) -> bool {
        true
    }

    fn clone_on_split(
        &self,
        _workspace_id: Option<workspace::WorkspaceId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Option<Entity<Self>>>
    where
        Self: Sized,
    {
        Task::ready(Some(cx.new(|cx| {
            ProjectDiagnosticsEditor::new(
                self.include_warnings,
                self.project.clone(),
                self.workspace.clone(),
                window,
                cx,
            )
        })))
    }

    fn is_dirty(&self, cx: &App) -> bool {
        self.multibuffer.read(cx).is_dirty(cx)
    }

    fn has_deleted_file(&self, cx: &App) -> bool {
        self.multibuffer.read(cx).has_deleted_file(cx)
    }

    fn has_conflict(&self, cx: &App) -> bool {
        self.multibuffer.read(cx).has_conflict(cx)
    }

    fn can_save(&self, _: &App) -> bool {
        true
    }

    fn save(
        &mut self,
        options: SaveOptions,
        project: Entity<Project>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        self.editor.save(options, project, window, cx)
    }

    fn save_as(
        &mut self,
        _: Entity<Project>,
        _: ProjectPath,
        _window: &mut Window,
        _: &mut Context<Self>,
    ) -> Task<Result<()>> {
        unreachable!()
    }

    fn reload(
        &mut self,
        project: Entity<Project>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        self.editor.reload(project, window, cx)
    }

    fn act_as_type<'a>(
        &'a self,
        type_id: TypeId,
        self_handle: &'a Entity<Self>,
        _: &'a App,
    ) -> Option<gpui::AnyEntity> {
        if type_id == TypeId::of::<Self>() {
            Some(self_handle.clone().into())
        } else if type_id == TypeId::of::<Editor>() {
            Some(self.editor.clone().into())
        } else {
            None
        }
    }

    fn as_searchable(&self, _: &Entity<Self>, _: &App) -> Option<Box<dyn SearchableItemHandle>> {
        Some(Box::new(self.editor.clone()))
    }

    fn added_to_workspace(
        &mut self,
        workspace: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editor.update(cx, |editor, cx| {
            editor.added_to_workspace(workspace, window, cx)
        });
    }
}
