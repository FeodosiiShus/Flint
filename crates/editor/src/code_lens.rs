use std::{iter, ops::Range, sync::Arc, time::Duration};

use collections::HashMap;
use futures::{FutureExt as _, StreamExt as _, future::join_all, stream::FuturesUnordered};
use gpui::{Entity, Focusable as _, Font, Hsla, MouseButton, Task, TaskExt, WeakEntity};
use itertools::Itertools;
use language::{BufferId, BufferSnapshot, ClientCommand, Node, point_from_lsp};
use multi_buffer::{Anchor, MultiBufferRow, MultiBufferSnapshot, ToPoint as _};
use project::{
    CodeAction, LspAction,
    lsp_store::code_lens::{CodeLensActionId, CodeLensActions},
};
use serde::Deserialize;
use settings::Settings as _;
use text::{Bias, ToOffset as _};
use theme_settings::ThemeSettings;
use ui::prelude::*;

use crate::{
    DisplayPoint, DisplayRow, Editor, LSP_REQUEST_DEBOUNCE_TIMEOUT,
    actions::ToggleCodeLens,
    code_author::{CodeAuthorContext, CodeAuthorLabel, CodeAuthorsCache, render_code_author},
    display_map::{DisplaySnapshot, ToDisplayPoint as _},
    hover_links::{HoverLink, ShowUsagesOfLocations, UsageLocations, UsageLocationsKind},
};

pub(crate) const CODE_VISION_GAP: Pixels = px(20.);
/// Resolving a usages lens is a find-all-references in the server, so after edits the lenses
/// are resolved again only once typing pauses for IntelliJ's default autoreparse delay.
pub(crate) const CODE_LENS_RESOLVE_DEBOUNCE: Duration = Duration::from_millis(300);
/// Resolved lenses are collected for this long before they are applied, so a
/// server answering one lens at a time does not re-apply every lens of the
/// file for each answer.
const CODE_LENS_APPLY_COLLECT_WINDOW: Duration = Duration::from_millis(50);
const IMPLEMENTATIONS_TITLE_MARKER: &[u8] = b"implementation";
const REFERENCES_TITLE_MARKER: &[u8] = b"reference";
const MEMBER_DECLARATIONS_WITHOUT_CODE_VISION: [&str; 4] = [
    "property_signature",
    "public_field_definition",
    "field_definition",
    "enum_assignment",
];
const ENUM_BODY_KIND: &str = "enum_body";
const DECLARATIONS_WITH_CODE_AUTHOR: &[&str] = &[
    "class_declaration",
    "abstract_class_declaration",
    "class",
    "interface_declaration",
    "type_alias_declaration",
    "enum_declaration",
    "function_declaration",
    "generator_function_declaration",
    "method_definition",
    "method_signature",
    "abstract_method_signature",
    "variable_declarator",
    "lexical_declaration",
    "function_item",
    "function_signature_item",
    "struct_item",
    "enum_item",
    "trait_item",
    "impl_item",
    "type_item",
    "const_item",
    "static_item",
    "mod_item",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CodeVisionKind {
    Usages(usize),
    Implementations(usize),
    Other,
}

impl CodeVisionKind {
    fn for_title(title: &str) -> Self {
        let Some(count) = leading_count(title) else {
            return Self::Other;
        };
        if title_mentions(title, IMPLEMENTATIONS_TITLE_MARKER) {
            Self::Implementations(count)
        } else if title_mentions(title, REFERENCES_TITLE_MARKER) {
            Self::Usages(count)
        } else {
            Self::Other
        }
    }

    fn text(self, title: &str) -> Option<SharedString> {
        match self {
            Self::Usages(0) => Some(SharedString::new_static("no usages")),
            Self::Usages(1) => Some(SharedString::new_static("1 usage")),
            Self::Usages(count) => Some(format!("{count} usages").into()),
            Self::Implementations(0) => None,
            Self::Implementations(1) => Some(SharedString::new_static("1 implementation")),
            Self::Implementations(count) => Some(format!("{count} implementations").into()),
            Self::Other => Some(SharedString::from(title)),
        }
    }

    fn row_order(self) -> u8 {
        match self {
            Self::Usages(_) => 0,
            Self::Implementations(_) => 1,
            Self::Other => 2,
        }
    }
}

#[derive(Clone, Debug)]
struct CodeVisionEntry {
    text: SharedString,
    kind: CodeVisionKind,
    action: CodeAction,
}

#[derive(Clone, Debug)]
pub(crate) struct CodeVisionLine {
    position: Anchor,
    entries: Arc<[CodeVisionEntry]>,
    pub(crate) declaration: Option<Range<text::Anchor>>,
    pub(crate) authors: Option<CodeAuthorsCache>,
}

pub(crate) struct VisibleCodeVisionLine {
    entries: Arc<[CodeVisionEntry]>,
    author: Option<CodeAuthorLabel>,
}

#[cfg(test)]
impl VisibleCodeVisionLine {
    pub(crate) fn labels(&self) -> Vec<String> {
        self.entries
            .iter()
            .map(|entry| entry.text.to_string())
            .collect()
    }
}

pub(crate) struct CodeVisionStyle {
    pub(crate) font: Font,
    pub(crate) font_size: Pixels,
    pub(crate) line_height: Pixels,
    pub(crate) text_color: Hsla,
    pub(crate) hover_color: Hsla,
}

impl CodeVisionStyle {
    pub(crate) fn new(line_height: Pixels, cx: &App) -> Self {
        let colors = cx.theme().colors();
        Self {
            font: ThemeSettings::get_global(cx).ui_font.clone(),
            font_size: TextSize::Small.pixels(cx),
            line_height,
            text_color: colors.text_placeholder,
            hover_color: colors.text,
        }
    }
}

pub(super) struct CodeLensState {
    lines: HashMap<BufferId, Vec<CodeVisionLine>>,
    actions: HashMap<BufferId, CodeLensActions>,
    resolve_task: Task<()>,
    resolved_versions: HashMap<BufferId, clock::Global>,
    blame_epoch: usize,
}

impl Default for CodeLensState {
    fn default() -> Self {
        Self {
            lines: HashMap::default(),
            actions: HashMap::default(),
            resolve_task: Task::ready(()),
            resolved_versions: HashMap::default(),
            blame_epoch: 0,
        }
    }
}

pub(super) fn try_handle_client_command(
    action: &CodeAction,
    editor: &mut Editor,
    workspace: &gpui::Entity<workspace::Workspace>,
    window: &mut Window,
    cx: &mut Context<Editor>,
) -> bool {
    try_handle_client_command_at(action, None, editor, workspace, window, cx)
}

fn try_handle_client_command_at(
    action: &CodeAction,
    click_position: Option<gpui::Point<Pixels>>,
    editor: &mut Editor,
    workspace: &gpui::Entity<workspace::Workspace>,
    window: &mut Window,
    cx: &mut Context<Editor>,
) -> bool {
    let Some(command) = action.lsp_action.command() else {
        return false;
    };

    let arguments = command.arguments.as_deref().unwrap_or_default();
    let project = workspace.read(cx).project().clone();
    let client_command = project
        .read(cx)
        .lsp_store()
        .read(cx)
        .language_server_adapter_for_id(action.server_id)
        .and_then(|adapter| adapter.adapter.client_command(&command.command, arguments))
        .or_else(|| match command.command.as_str() {
            "editor.action.showReferences"
            | "editor.action.goToLocations"
            | "editor.action.peekLocations" => Some(ClientCommand::ShowLocations),
            _ => None,
        });

    match client_command {
        Some(ClientCommand::ShowLocations) => try_show_references(
            &command.title,
            arguments,
            action,
            click_position,
            editor,
            window,
            cx,
        ),
        None => false,
    }
}

fn try_show_references(
    title: &str,
    arguments: &[serde_json::Value],
    action: &CodeAction,
    click_position: Option<gpui::Point<Pixels>>,
    editor: &mut Editor,
    window: &mut Window,
    cx: &mut Context<Editor>,
) -> bool {
    let Some(locations) = arguments
        .get(2)
        .and_then(|locations| serde_json::from_value::<Vec<lsp::Location>>(locations.clone()).ok())
    else {
        return false;
    };

    let usage_locations = UsageLocations {
        editor: cx.weak_entity(),
        kind: usage_locations_kind(title),
        symbol_position: lens_symbol_position(arguments, action, editor, cx),
        server_id: action.server_id,
        locations,
        popup_position: click_position
            .or_else(|| editor.popup_origin_below_cursor(window, cx))
            .unwrap_or_else(|| window.mouse_position()),
    };
    let Some(locations) = deliver_to_show_usages(usage_locations, editor, window, cx) else {
        return true;
    };
    if locations.is_empty() {
        return false;
    }

    let server_id = action.server_id;
    let nav_entry = editor.navigation_entry(editor.selections.newest_anchor().head(), cx);
    let links = locations
        .into_iter()
        .map(|location| HoverLink::LspLocation(location, server_id))
        .collect();
    editor
        .navigate_to_hover_links(None, links, nav_entry, false, window, cx)
        .detach_and_log_err(cx);

    true
}

fn deliver_to_show_usages(
    usage_locations: UsageLocations,
    editor: &Editor,
    window: &mut Window,
    cx: &mut Context<Editor>,
) -> Option<Vec<lsp::Location>> {
    let show_usages = ShowUsagesOfLocations(Arc::new(usage_locations));
    let focus_handle = editor.focus_handle(cx);
    if window.is_action_available_in(&show_usages, &focus_handle) {
        window.defer(cx, move |window, cx| {
            focus_handle.dispatch_action(&show_usages, window, cx);
        });
        return None;
    }
    Some(match Arc::try_unwrap(show_usages.0) {
        Ok(usage_locations) => usage_locations.locations,
        Err(usage_locations) => usage_locations.locations.clone(),
    })
}

fn usage_locations_kind(title: &str) -> UsageLocationsKind {
    if title_mentions(title, IMPLEMENTATIONS_TITLE_MARKER) {
        UsageLocationsKind::Implementations
    } else {
        UsageLocationsKind::References
    }
}

fn title_mentions(title: &str, marker: &[u8]) -> bool {
    title
        .as_bytes()
        .windows(marker.len())
        .any(|candidate| candidate.eq_ignore_ascii_case(marker))
}

fn leading_count(title: &str) -> Option<usize> {
    let title = title.trim_start();
    let digits_end = title
        .find(|character: char| !character.is_ascii_digit())
        .unwrap_or(title.len());
    title.get(..digits_end)?.parse().ok()
}

fn lens_symbol_position(
    arguments: &[serde_json::Value],
    action: &CodeAction,
    editor: &Editor,
    cx: &App,
) -> Anchor {
    let multi_buffer = editor.buffer().read(cx);
    let snapshot = multi_buffer.snapshot(cx);
    arguments
        .get(1)
        .and_then(|argument| lsp::Position::deserialize(argument).ok())
        .and_then(|position| {
            let buffer_snapshot = multi_buffer
                .buffer(action.range.start.buffer_id)?
                .read(cx)
                .snapshot();
            let point = buffer_snapshot.clip_point_utf16(point_from_lsp(position), Bias::Left);
            snapshot.anchor_in_excerpt(buffer_snapshot.anchor_before(point))
        })
        .or_else(|| snapshot.anchor_in_excerpt(action.range.start))
        .unwrap_or_else(|| editor.selections.newest_anchor().head())
}

fn lens_title(action: &CodeAction) -> Option<&str> {
    match &action.lsp_action {
        LspAction::CodeLens(lens) => lens
            .command
            .as_ref()
            .map(|command| command.title.as_str())
            .filter(|title| !title.is_empty()),
        LspAction::Action(_) | LspAction::Command(_) => None,
    }
}

fn is_pending(action: &CodeAction) -> bool {
    lens_title(action).is_none() && !action.resolved
}

fn code_vision_entry(action: &CodeAction) -> Option<CodeVisionEntry> {
    let title = lens_title(action)?;
    let kind = CodeVisionKind::for_title(title);
    Some(CodeVisionEntry {
        text: kind.text(title)?,
        kind,
        action: action.clone(),
    })
}

fn is_declaration_lens(action: &CodeAction) -> bool {
    match lens_title(action) {
        Some(title) => matches!(
            CodeVisionKind::for_title(title),
            CodeVisionKind::Usages(_) | CodeVisionKind::Implementations(_)
        ),
        None => !action.resolved,
    }
}

#[cfg(test)]
thread_local! {
    /// How many times a lens's syntax node has been looked up.
    pub(crate) static LENS_SYNTAX_LOOKUPS: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
    /// How many times all lenses of a buffer have been (re-)applied.
    pub(crate) static LENS_APPLIES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn lens_syntax_node<'a>(buffer: &'a BufferSnapshot, action: &CodeAction) -> Option<Node<'a>> {
    #[cfg(test)]
    LENS_SYNTAX_LOOKUPS.with(|lookups| lookups.set(lookups.get() + 1));
    let offset = action.range.start.to_offset(buffer);
    buffer
        .syntax_layer_at(offset)
        .and_then(|layer| layer.node().named_descendant_for_byte_range(offset, offset))
}

/// The syntax node at a lens's offset, looked up once per distinct offset and
/// reused for the member filter and the declaration range of that lens.
fn syntax_node_for_offset<'a>(
    buffer: &'a BufferSnapshot,
    action: &CodeAction,
    nodes: &mut HashMap<usize, Option<Node<'a>>>,
) -> Option<Node<'a>> {
    let offset = action.range.start.to_offset(buffer);
    *nodes
        .entry(offset)
        .or_insert_with(|| lens_syntax_node(buffer, action))
}

fn is_member_without_code_vision(node: Node<'_>) -> bool {
    let declares_member_without_code_vision =
        |kind: &str| MEMBER_DECLARATIONS_WITHOUT_CODE_VISION.contains(&kind);
    declares_member_without_code_vision(node.kind())
        || node.parent().is_some_and(|parent| {
            parent.kind() == ENUM_BODY_KIND || declares_member_without_code_vision(parent.kind())
        })
}

fn declaration_range(
    buffer: &BufferSnapshot,
    action: &CodeAction,
    node: Option<Node<'_>>,
) -> Range<text::Anchor> {
    node.and_then(|node| {
        iter::successors(Some(node), |node| node.parent())
            .find(|node| DECLARATIONS_WITH_CODE_AUTHOR.contains(&node.kind()))
    })
    .map(|declaration| {
        let start = buffer.clip_offset(declaration.start_byte(), Bias::Left);
        let end = buffer.clip_offset(declaration.end_byte(), Bias::Left);
        buffer.anchor_after(start)..buffer.anchor_before(end)
    })
    .unwrap_or_else(|| action.range.clone())
}

fn lens_rows<'a>(
    actions: &'a CodeLensActions,
    snapshot: &MultiBufferSnapshot,
) -> Vec<(MultiBufferRow, Anchor, Vec<&'a CodeAction>)> {
    actions
        .iter()
        .sorted_by_key(|(id, _)| **id)
        .filter(|(_, action)| matches!(action.lsp_action, LspAction::CodeLens(_)))
        .filter_map(|(_, action)| Some((snapshot.anchor_in_excerpt(action.range.start)?, action)))
        .into_group_map_by(|(position, _)| MultiBufferRow(position.to_point(snapshot).row))
        .into_iter()
        .sorted_by_key(|(row, _)| *row)
        .filter_map(|(row, row_lenses)| {
            let position = row_lenses.first()?.0;
            let row_actions = row_lenses.into_iter().map(|(_, action)| action).collect();
            Some((row, position, row_actions))
        })
        .collect()
}

pub(crate) fn render_code_vision_line(
    line: &VisibleCodeVisionLine,
    display_row: DisplayRow,
    style: &CodeVisionStyle,
    editor: &WeakEntity<Editor>,
) -> AnyElement {
    let hover_color = style.hover_color;
    h_flex()
        .id(("code-vision", display_row.0))
        .block_mouse_except_scroll()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .h(style.line_height)
        .line_height(style.line_height)
        .gap(px(16.))
        .font(style.font.clone())
        .text_size(style.font_size)
        .text_color(style.text_color)
        .children(line.entries.iter().enumerate().map(|(index, entry)| {
            let entries = line.entries.clone();
            let editor = editor.clone();
            div()
                .id(index)
                .cursor_pointer()
                .hover(move |hovered| hovered.text_color(hover_color).underline())
                .on_click(move |event, window, cx| {
                    let (Some(entry), Some(editor)) = (entries.get(index), editor.upgrade()) else {
                        return;
                    };
                    editor.update(cx, |editor, cx| {
                        editor.activate_code_vision_entry(entry, event.position(), window, cx);
                    });
                })
                .child(entry.text.clone())
        }))
        .children(
            line.author
                .as_ref()
                .map(|author| render_code_author(author, display_row, style, editor)),
        )
        .into_any_element()
}

impl Editor {
    pub(super) fn refresh_code_lenses(
        &mut self,
        for_buffer: Option<BufferId>,
        _window: &Window,
        cx: &mut Context<Self>,
    ) {
        if !self.lsp_data_enabled() || self.code_lens.is_none() {
            return;
        }
        let Some(project) = self.project.clone() else {
            return;
        };

        let buffers_to_query = self
            .visible_buffers(cx)
            .into_iter()
            .filter(|buffer| self.is_lsp_relevant(buffer.read(cx).file(), cx))
            .chain(for_buffer.and_then(|buffer_id| self.buffer.read(cx).buffer(buffer_id)))
            .filter(|editor_buffer| {
                let editor_buffer_id = editor_buffer.read(cx).remote_id();
                for_buffer.is_none_or(|buffer_id| buffer_id == editor_buffer_id)
                    && self.registered_buffers.contains_key(&editor_buffer_id)
            })
            .unique_by(|buffer| buffer.read(cx).remote_id())
            .collect::<Vec<_>>();

        if buffers_to_query.is_empty() {
            return;
        }

        if let Some(code_lens) = self.code_lens.as_mut() {
            let has_stale_resolves = buffers_to_query.iter().any(|buffer| {
                let buffer = buffer.read(cx);
                code_lens
                    .resolved_versions
                    .get(&buffer.remote_id())
                    .is_some_and(|resolved_version| {
                        buffer.version().changed_since(resolved_version)
                    })
            });
            if has_stale_resolves {
                code_lens.resolve_task = Task::ready(());
            }
        }

        let project = project.downgrade();
        self.refresh_code_lens_task = cx.spawn(async move |editor, cx| {
            cx.background_executor()
                .timer(LSP_REQUEST_DEBOUNCE_TIMEOUT)
                .await;

            let Some(tasks_per_buffer) = project
                .update(cx, |project, cx| {
                    project.lsp_store().update(cx, |lsp_store, cx| {
                        buffers_to_query
                            .into_iter()
                            .map(|buffer| {
                                let buffer_id = buffer.read(cx).remote_id();
                                let task = lsp_store.code_lens_actions(&buffer, cx);
                                async move { (buffer_id, task.await) }
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .ok()
            else {
                return;
            };

            let code_lens_per_buffer = join_all(tasks_per_buffer).await;
            if code_lens_per_buffer.is_empty() {
                return;
            }

            editor
                .update(cx, |editor, cx| {
                    let snapshot = editor.buffer().read(cx).snapshot(cx);
                    for (buffer_id, result) in code_lens_per_buffer {
                        let actions = match result {
                            Ok(Some(actions)) => actions,
                            Ok(None) => continue,
                            Err(e) => {
                                log::error!(
                                    "Failed to fetch code lenses for buffer {buffer_id:?}: {e:#}"
                                );
                                continue;
                            }
                        };
                        editor.apply_lens_actions_for_buffer(buffer_id, actions, &snapshot, cx);
                    }
                    editor.resolve_visible_code_lenses(cx);
                })
                .ok();
            editor
                .update_in(cx, |editor, window, cx| {
                    if editor.has_code_vision_declarations() {
                        editor.ensure_git_blame_for_code_vision(window, cx);
                    }
                })
                .ok();
        });
    }

    fn apply_lens_actions_for_buffer(
        &mut self,
        buffer_id: BufferId,
        mut actions: CodeLensActions,
        snapshot: &MultiBufferSnapshot,
        cx: &mut Context<Self>,
    ) {
        #[cfg(test)]
        LENS_APPLIES.with(|applies| applies.set(applies.get() + 1));
        // One syntax lookup per row, shared by the member filter and the
        // declaration range: a file can hold tens of thousands of lenses, and
        // syntax_layer_at over its layers is the expensive part.
        let buffer_snapshot = snapshot.buffer_for_id(buffer_id);
        let mut syntax_nodes: HashMap<usize, Option<Node<'_>>> = HashMap::default();
        if let Some(buffer_snapshot) = buffer_snapshot {
            actions.retain(|_, action| {
                let node = syntax_node_for_offset(buffer_snapshot, action, &mut syntax_nodes);
                !node.is_some_and(|node| is_member_without_code_vision(node))
            });
        }

        let code_lens = self.code_lens.get_or_insert_with(CodeLensState::default);
        let mut previous_lines_by_row = code_lens
            .lines
            .remove(&buffer_id)
            .unwrap_or_default()
            .into_iter()
            .map(|line| (MultiBufferRow(line.position.to_point(snapshot).row), line))
            .collect::<HashMap<_, _>>();

        let mut lines = Vec::new();
        for (row, position, row_actions) in lens_rows(&actions, snapshot) {
            let mut previous_line = previous_lines_by_row.remove(&row);
            if row_actions.iter().all(|action| is_pending(action))
                && let Some(previous_line) = previous_line.take()
            {
                lines.push(previous_line);
                continue;
            }
            let declaration = row_actions
                .iter()
                .find(|action| is_declaration_lens(action))
                .zip(buffer_snapshot)
                .map(|(action, buffer)| {
                    let node = syntax_node_for_offset(buffer, action, &mut syntax_nodes);
                    declaration_range(buffer, action, node)
                });
            let mut entries = row_actions
                .into_iter()
                .filter_map(code_vision_entry)
                .collect::<Vec<_>>();
            if entries.is_empty() && declaration.is_none() {
                continue;
            }
            entries.sort_by_key(|entry| entry.kind.row_order());
            lines.push(CodeVisionLine {
                position,
                entries: entries.into(),
                declaration,
                authors: previous_line.and_then(|line| line.authors),
            });
        }

        if lines.is_empty() {
            code_lens.lines.remove(&buffer_id);
        } else {
            code_lens.lines.insert(buffer_id, lines);
        }
        if actions.is_empty() {
            code_lens.actions.remove(&buffer_id);
        } else {
            code_lens.actions.insert(buffer_id, actions);
        }
        cx.notify();
    }

    pub(crate) fn code_vision_lines_in_rows(
        &mut self,
        display_snapshot: &DisplaySnapshot,
        rows: Range<DisplayRow>,
        cx: &mut Context<Self>,
    ) -> Vec<(DisplayRow, VisibleCodeVisionLine)> {
        let blame = self.blame.clone();
        let project = self.project.clone();
        let multi_buffer = self.buffer.clone();
        let Some(code_lens) = self.code_lens.as_mut() else {
            return Vec::new();
        };
        if rows.is_empty() || code_lens.lines.is_empty() {
            return Vec::new();
        }

        let buffer_snapshot = display_snapshot.buffer_snapshot();
        let last_display_row = rows.end.min(display_snapshot.max_point().row());
        let first_buffer_row = DisplayPoint::new(rows.start, 0)
            .to_point(display_snapshot)
            .row;
        let last_buffer_row = DisplayPoint::new(last_display_row, 0)
            .to_point(display_snapshot)
            .row;

        let mut lines_by_display_row = HashMap::default();
        for (buffer_id, lines) in &code_lens.lines {
            let first_candidate = lines.partition_point(|line| {
                line.position.to_point(buffer_snapshot).row < first_buffer_row
            });
            for (index, line) in lines.iter().enumerate().skip(first_candidate) {
                let point = line.position.to_point(buffer_snapshot);
                if point.row > last_buffer_row {
                    break;
                }
                let hidden_by_fold = point
                    .to_display_point(display_snapshot)
                    .to_point(display_snapshot)
                    != point;
                if hidden_by_fold {
                    continue;
                }
                let display_row = display_snapshot.next_line_boundary(point).1.row();
                if rows.contains(&display_row) {
                    lines_by_display_row
                        .entry(display_row)
                        .or_insert((*buffer_id, index));
                }
            }
        }

        let author_context = blame.zip(project).map(|(blame, project)| {
            CodeAuthorContext::new(blame, project, multi_buffer, code_lens.blame_epoch)
        });
        lines_by_display_row
            .into_iter()
            .filter_map(|(display_row, (buffer_id, index))| {
                let line = code_lens.lines.get_mut(&buffer_id)?.get_mut(index)?;
                let author = author_context
                    .as_ref()
                    .zip(buffer_snapshot.buffer_for_id(buffer_id))
                    .and_then(|(author_context, buffer)| {
                        author_context.label(line, buffer, buffer_snapshot, cx)
                    });
                if line.entries.is_empty() && author.is_none() {
                    return None;
                }
                Some((
                    display_row,
                    VisibleCodeVisionLine {
                        entries: line.entries.clone(),
                        author,
                    },
                ))
            })
            .collect()
    }

    fn has_code_vision_declarations(&self) -> bool {
        self.code_lens.as_ref().is_some_and(|code_lens| {
            code_lens
                .lines
                .values()
                .flatten()
                .any(|line| line.declaration.is_some())
        })
    }

    pub(super) fn invalidate_code_vision_authors(&mut self) {
        if let Some(code_lens) = self.code_lens.as_mut() {
            code_lens.blame_epoch = code_lens.blame_epoch.wrapping_add(1);
        }
    }

    fn activate_code_vision_entry(
        &mut self,
        entry: &CodeVisionEntry,
        click_position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if entry.kind == CodeVisionKind::Usages(0) {
            let no_usages = UsageLocations {
                editor: cx.weak_entity(),
                kind: UsageLocationsKind::References,
                symbol_position: lens_symbol_position(&[], &entry.action, self, cx),
                server_id: entry.action.server_id,
                locations: Vec::new(),
                popup_position: click_position,
            };
            deliver_to_show_usages(no_usages, self, window, cx);
            return;
        }

        let Some(workspace) = self.workspace() else {
            return;
        };
        if try_handle_client_command_at(
            &entry.action,
            Some(click_position),
            self,
            &workspace,
            window,
            cx,
        ) {
            return;
        }

        let Some(buffer) = self
            .buffer()
            .read(cx)
            .buffer(entry.action.range.start.buffer_id)
        else {
            return;
        };
        let project = workspace.read(cx).project().clone();
        let action = entry.action.clone();
        project
            .update(cx, |project, cx| {
                project.apply_code_action(buffer, action, true, cx)
            })
            .detach_and_log_err(cx);
    }

    pub fn supports_code_lens(&self, cx: &ui::App) -> bool {
        let Some(project) = self.project.as_ref() else {
            return false;
        };
        let lsp_store = project.read(cx).lsp_store().read(cx);
        lsp_store
            .lsp_server_capabilities
            .values()
            .any(|caps| caps.code_lens_provider.is_some())
    }

    pub fn code_lens_enabled(&self) -> bool {
        self.code_lens.is_some()
    }

    pub fn toggle_code_lens_action(
        &mut self,
        _: &ToggleCodeLens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let currently_enabled = self.code_lens.is_some();
        self.toggle_code_lens(!currently_enabled, window, cx);
    }

    pub(super) fn toggle_code_lens(
        &mut self,
        enabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if enabled {
            self.code_lens.get_or_insert_with(CodeLensState::default);
            self.refresh_code_lenses(None, window, cx);
        } else {
            self.clear_code_lenses(cx);
        }
    }

    pub(crate) fn resolve_visible_code_lenses(&mut self, cx: &mut Context<Self>) {
        if !self.lsp_data_enabled() || self.code_lens.is_none() {
            return;
        }
        let Some(project) = self.project.clone() else {
            return;
        };

        let (lenses_to_resolve, edited_since_last_resolve) = self.visible_lenses_to_resolve(cx);
        if lenses_to_resolve.is_empty() {
            return;
        }

        let lsp_store = project.read(cx).lsp_store().downgrade();
        let code_lens = self.code_lens.get_or_insert_with(CodeLensState::default);
        code_lens.resolve_task = cx.spawn(async move |editor, cx| {
            if edited_since_last_resolve {
                cx.background_executor()
                    .timer(CODE_LENS_RESOLVE_DEBOUNCE)
                    .await;
            }
            let Ok(pending_resolves) = editor.update(cx, |editor, cx| {
                let mut pending_resolves = Vec::with_capacity(lenses_to_resolve.len());
                for (buffer, server_id, lens_id) in lenses_to_resolve {
                    let buffer_id = buffer.read(cx).remote_id();
                    let requested_version = buffer.read(cx).version();
                    let Ok(resolve_task) = lsp_store.update(cx, |lsp_store, cx| {
                        lsp_store.resolve_code_lens(&buffer, server_id, lens_id, cx)
                    }) else {
                        continue;
                    };
                    if let Some(code_lens) = editor.code_lens.as_mut() {
                        code_lens
                            .resolved_versions
                            .insert(buffer_id, requested_version.clone());
                    }
                    pending_resolves.push((buffer_id, requested_version, resolve_task));
                }
                pending_resolves
            }) else {
                return;
            };
            let mut resolves_in_progress = pending_resolves
                .into_iter()
                .map(|(buffer_id, requested_version, task)| async move {
                    (buffer_id, requested_version, task.await)
                })
                .collect::<FuturesUnordered<_>>();
            // Collect answers for a short window before applying them:
            // applying after every single result re-does the syntax lookups
            // for all lenses of the buffer, which files with tens of
            // thousands of lenses cannot afford on the foreground thread,
            // and a server answering one lens at a time would otherwise
            // cause one such pass per answer.
            let mut batch: Vec<(BufferId, CodeLensActionId, clock::Global, CodeAction)> =
                Vec::new();
            let mut collect_window = cx
                .background_executor()
                .timer(CODE_LENS_APPLY_COLLECT_WINDOW)
                .fuse();
            let mut finished = false;
            while !finished {
                futures::select_biased! {
                    () = collect_window => {
                        if !batch.is_empty() {
                            let drained = std::mem::take(&mut batch);
                            editor
                                .update(cx, |editor, cx| {
                                    editor.apply_resolved_code_lenses(drained, cx)
                                })
                                .ok();
                        }
                        collect_window = cx
                            .background_executor()
                            .timer(CODE_LENS_APPLY_COLLECT_WINDOW)
                            .fuse();
                    }
                    result = resolves_in_progress.next().fuse() => {
                        match result {
                            Some((buffer_id, requested_version, resolve_result)) => {
                                if let Some((resolved_id, resolved)) = resolve_result {
                                    batch.push((
                                        buffer_id,
                                        resolved_id,
                                        requested_version,
                                        resolved,
                                    ));
                                }
                                // Drain everything that has finished in the
                                // meantime (the await above woke us for at
                                // least one), so answers that arrived
                                // together are applied once, not per lens.
                                while let Some(Some((
                                    buffer_id,
                                    requested_version,
                                    Some((resolved_id, resolved)),
                                ))) = resolves_in_progress.next().now_or_never()
                                {
                                    batch.push((
                                        buffer_id,
                                        resolved_id,
                                        requested_version,
                                        resolved,
                                    ));
                                }
                            }
                            None => {
                                finished = true;
                            }
                        }
                    }
                }
            }
            if !batch.is_empty() {
                let drained = std::mem::take(&mut batch);
                editor
                    .update(cx, |editor, cx| {
                        editor.apply_resolved_code_lenses(drained, cx)
                    })
                    .ok();
            }
        });
    }

    fn visible_lenses_to_resolve(
        &mut self,
        cx: &mut Context<Self>,
    ) -> (
        Vec<(
            Entity<language::Buffer>,
            language::LanguageServerId,
            CodeLensActionId,
        )>,
        bool,
    ) {
        let mut lenses_to_resolve = Vec::new();
        let mut edited_since_last_resolve = false;
        for (buffer_snapshot, visible_range, _) in self.visible_buffer_ranges(cx) {
            let buffer_id = buffer_snapshot.remote_id();
            let Some(buffer) = self.buffer.read(cx).buffer(buffer_id) else {
                continue;
            };
            let Some(code_lens) = self.code_lens.as_ref() else {
                continue;
            };
            let Some(actions) = code_lens.actions.get(&buffer_id) else {
                continue;
            };
            let mut buffer_has_lenses_to_resolve = false;
            for (lens_id, action) in actions {
                if action.resolved {
                    continue;
                }
                if let project::LspAction::CodeLens(lens) = &action.lsp_action {
                    if lens.command.is_some() {
                        continue;
                    }
                }
                let action_offset = action.range.start.to_offset(&buffer_snapshot);
                if action_offset < visible_range.start.0 || action_offset > visible_range.end.0 {
                    continue;
                }
                lenses_to_resolve.push((buffer.clone(), action.server_id, *lens_id));
                buffer_has_lenses_to_resolve = true;
            }
            if buffer_has_lenses_to_resolve
                && code_lens
                    .resolved_versions
                    .get(&buffer_id)
                    .is_some_and(|resolved_version| {
                        buffer_snapshot.version().changed_since(resolved_version)
                    })
            {
                edited_since_last_resolve = true;
            }
        }
        (lenses_to_resolve, edited_since_last_resolve)
    }

    fn apply_resolved_code_lenses(
        &mut self,
        resolved: Vec<(BufferId, CodeLensActionId, clock::Global, CodeAction)>,
        cx: &mut Context<Self>,
    ) {
        if self.code_lens.is_none() {
            return;
        }
        let snapshot = self.buffer().read(cx).snapshot(cx);
        let mut touched: Vec<BufferId> = Vec::new();
        for (buffer_id, resolved_id, requested_version, resolved_action) in resolved {
            let Some(buffer) = self.buffer().read(cx).buffer(buffer_id) else {
                continue;
            };
            if buffer.read(cx).version().changed_since(&requested_version) {
                continue;
            }
            let written = if let Some(actions) = self
                .code_lens
                .as_mut()
                .and_then(|state| state.actions.get_mut(&buffer_id))
                && let Some(slot) = actions.get_mut(&resolved_id)
            {
                *slot = resolved_action;
                true
            } else {
                false
            };
            if written && !touched.contains(&buffer_id) {
                touched.push(buffer_id);
            }
        }
        for buffer_id in touched {
            let Some(actions) = self
                .code_lens
                .as_ref()
                .and_then(|state| state.actions.get(&buffer_id))
                .cloned()
            else {
                continue;
            };
            self.apply_lens_actions_for_buffer(buffer_id, actions, &snapshot, cx);
        }
    }

    pub(super) fn clear_code_lenses(&mut self, cx: &mut Context<Self>) {
        if self.code_lens.take().is_some() {
            cx.notify();
        }
        self.refresh_code_lens_task = Task::ready(());
    }

    pub(super) fn remove_code_lenses_for_buffers(
        &mut self,
        buffer_ids: &[BufferId],
        cx: &mut Context<Self>,
    ) {
        let Some(code_lens) = self.code_lens.as_mut() else {
            return;
        };
        for buffer_id in buffer_ids {
            code_lens.lines.remove(buffer_id);
            code_lens.actions.remove(buffer_id);
            code_lens.resolved_versions.remove(buffer_id);
        }
        cx.notify();
    }
}

#[cfg(test)]
#[path = "code_lens_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "code_lens_visible_tests.rs"]
mod visible_tests;

#[cfg(test)]
#[path = "code_lens_resolve_tests.rs"]
mod resolve_tests;

#[cfg(test)]
#[path = "code_author_tests.rs"]
mod author_tests;
