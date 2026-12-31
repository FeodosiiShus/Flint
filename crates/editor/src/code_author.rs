use std::ops::{Range, RangeInclusive};

use ::git::status::{FileStatus, StatusCode, TrackedStatus};
use buffer_diff::BufferDiffSnapshot;
use collections::HashMap;
use gpui::{Entity, Focusable as _, WeakEntity, svg};
use language::{BufferId, BufferSnapshot};
use multi_buffer::{MultiBuffer, MultiBufferSnapshot, RowInfo};
use project::Project;
use text::Point;
use ui::prelude::*;

use crate::{
    Editor, GitBlame,
    code_lens::{CodeVisionLine, CodeVisionStyle},
};

const CODE_AUTHOR_ICON_GAP: Pixels = px(4.);
const CODE_AUTHOR_GROUP: &str = "code-vision-author";
const NEW_CODE_TEXT: &str = "new *";

#[derive(Clone, Debug)]
pub(crate) struct CodeAuthorsCache {
    pub(crate) blame_epoch: usize,
    pub(crate) rows: RangeInclusive<u32>,
    pub(crate) authors: Option<CodeAuthors>,
    pub(crate) label: Option<CachedCodeAuthorLabel>,
}

#[derive(Clone, Debug)]
pub(crate) struct CachedCodeAuthorLabel {
    pub(crate) modified: bool,
    pub(crate) label: CodeAuthorLabel,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct CodeAuthors {
    pub(crate) main_author: Option<SharedString>,
    pub(crate) other_authors: usize,
    pub(crate) has_uncommitted_rows: bool,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct DeclarationRow<'a> {
    pub(crate) blank: bool,
    pub(crate) author: Option<&'a str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CodeAuthorLabel {
    pub(crate) text: SharedString,
    pub(crate) show_icon: bool,
}

pub(crate) struct CodeAuthorContext {
    blame: Entity<GitBlame>,
    project: Entity<Project>,
    multi_buffer: Entity<MultiBuffer>,
    blame_epoch: usize,
}

impl CodeAuthorContext {
    pub(crate) fn new(
        blame: Entity<GitBlame>,
        project: Entity<Project>,
        multi_buffer: Entity<MultiBuffer>,
        blame_epoch: usize,
    ) -> Self {
        Self {
            blame,
            project,
            multi_buffer,
            blame_epoch,
        }
    }

    pub(crate) fn label(
        &self,
        line: &mut CodeVisionLine,
        buffer: &BufferSnapshot,
        multi_buffer_snapshot: &MultiBufferSnapshot,
        cx: &mut App,
    ) -> Option<CodeAuthorLabel> {
        let rows = declaration_rows(buffer, line.declaration.as_ref()?);
        let cache_is_current = line
            .authors
            .as_ref()
            .is_some_and(|cache| cache.blame_epoch == self.blame_epoch && cache.rows == rows);
        if !cache_is_current {
            line.authors = Some(CodeAuthorsCache {
                blame_epoch: self.blame_epoch,
                rows: rows.clone(),
                authors: self.authors(buffer, rows.clone(), cx),
                label: None,
            });
        }
        let cache = line.authors.as_mut()?;
        let authors = cache.authors.as_ref()?;
        let modified = authors.main_author.is_some()
            && self.is_modified(buffer, multi_buffer_snapshot, &rows, authors, cx);
        if cache
            .label
            .as_ref()
            .is_none_or(|cached| cached.modified != modified)
        {
            cache.label = Some(CachedCodeAuthorLabel {
                modified,
                label: code_author_label(authors, modified),
            });
        }
        cache.label.as_ref().map(|cached| cached.label.clone())
    }

    fn authors(
        &self,
        buffer: &BufferSnapshot,
        rows: RangeInclusive<u32>,
        cx: &mut App,
    ) -> Option<CodeAuthors> {
        let buffer_id = buffer.remote_id();
        let project = self.project.read(cx);
        let ignored = buffer.file().is_some_and(|file| {
            project
                .worktree_for_id(file.worktree_id(cx), cx)
                .is_some_and(|worktree| worktree.read(cx).is_path_ignored(file.path()))
        });
        if ignored {
            return None;
        }
        let git_store = project.git_store().read(cx);
        git_store.repository_and_path_for_buffer_id(buffer_id, cx)?;
        match git_store.status_for_buffer_id(buffer_id, cx) {
            Some(FileStatus::Untracked | FileStatus::Ignored) => return None,
            Some(FileStatus::Tracked(TrackedStatus {
                index_status: StatusCode::Added,
                ..
            })) => return Some(CodeAuthors::default()),
            _ => {}
        }
        if !self.blame.read(cx).has_generated_entries() {
            return None;
        }

        let row_infos = rows
            .clone()
            .map(|row| RowInfo {
                buffer_id: Some(buffer_id),
                buffer_row: Some(row),
                ..RowInfo::default()
            })
            .collect::<Vec<_>>();
        let row_authors = self.blame.update(cx, |blame, cx| {
            blame
                .blame_for_rows(&row_infos, cx)
                .map(|entry| entry.map(|(_, entry)| entry.author.unwrap_or_default()))
                .collect::<Vec<_>>()
        });
        Some(code_authors(rows.zip(&row_authors).map(|(row, author)| {
            DeclarationRow {
                blank: buffer.is_line_blank(row),
                author: author.as_deref(),
            }
        })))
    }

    fn is_modified(
        &self,
        buffer: &BufferSnapshot,
        multi_buffer_snapshot: &MultiBufferSnapshot,
        rows: &RangeInclusive<u32>,
        authors: &CodeAuthors,
        cx: &App,
    ) -> bool {
        match self.uncommitted_diff(buffer.remote_id(), multi_buffer_snapshot, cx) {
            Some(diff) => has_uncommitted_changes(diff, buffer, rows),
            None => authors.has_uncommitted_rows,
        }
    }

    fn uncommitted_diff<'snapshot>(
        &self,
        buffer_id: BufferId,
        multi_buffer_snapshot: &'snapshot MultiBufferSnapshot,
        cx: &App,
    ) -> Option<&'snapshot BufferDiffSnapshot> {
        let displayed_diff = self.multi_buffer.read(cx).diff_for(buffer_id)?;
        let uncommitted_diff = self
            .project
            .read(cx)
            .git_store()
            .read(cx)
            .get_uncommitted_diff(buffer_id, cx)?;
        if displayed_diff != uncommitted_diff {
            return None;
        }
        multi_buffer_snapshot.diff_for_buffer_id(buffer_id)
    }
}

fn declaration_rows(
    buffer: &BufferSnapshot,
    declaration: &Range<text::Anchor>,
) -> RangeInclusive<u32> {
    let start_row = buffer.summary_for_anchor::<Point>(&declaration.start).row;
    let end_row = buffer.summary_for_anchor::<Point>(&declaration.end).row;
    start_row..=end_row.max(start_row)
}

pub(crate) fn code_authors<'a>(rows: impl IntoIterator<Item = DeclarationRow<'a>>) -> CodeAuthors {
    let mut rows_by_author = HashMap::<&str, usize>::default();
    let mut has_uncommitted_rows = false;
    for row in rows {
        if row.blank {
            continue;
        }
        match row.author {
            None => has_uncommitted_rows = true,
            Some("") => {}
            Some(author) => *rows_by_author.entry(author).or_default() += 1,
        }
    }
    let main_author = rows_by_author
        .iter()
        .max_by(|(author, author_rows), (other_author, other_author_rows)| {
            author_rows
                .cmp(other_author_rows)
                .then_with(|| other_author.cmp(author))
        })
        .map(|(author, _)| SharedString::from(author.to_string()));
    CodeAuthors {
        main_author,
        other_authors: rows_by_author.len().saturating_sub(1),
        has_uncommitted_rows,
    }
}

pub(crate) fn code_author_label(authors: &CodeAuthors, modified: bool) -> CodeAuthorLabel {
    let Some(main_author) = authors.main_author.as_ref() else {
        return CodeAuthorLabel {
            text: SharedString::new_static(NEW_CODE_TEXT),
            show_icon: false,
        };
    };
    let text = match (authors.other_authors, modified) {
        (0, false) => main_author.clone(),
        (0, true) => format!("{main_author} *").into(),
        (other_authors, false) => format!("{main_author} +{other_authors}").into(),
        (other_authors, true) => format!("{main_author} +{other_authors} *").into(),
    };
    CodeAuthorLabel {
        text,
        show_icon: true,
    }
}

fn has_uncommitted_changes(
    diff: &BufferDiffSnapshot,
    buffer: &BufferSnapshot,
    rows: &RangeInclusive<u32>,
) -> bool {
    let start = buffer.anchor_before(Point::new(*rows.start(), 0));
    let end = buffer.anchor_after(Point::new(*rows.end(), buffer.line_len(*rows.end())));
    diff.raw_hunks_intersecting_range(start..end, buffer)
        .any(|hunk| hunk_changes_rows(&hunk.range, rows))
}

pub(crate) fn hunk_changes_rows(hunk: &Range<Point>, rows: &RangeInclusive<u32>) -> bool {
    if hunk.start == hunk.end {
        return *rows.start() < hunk.start.row && hunk.start.row <= *rows.end();
    }
    let end_row = if hunk.end.column == 0 {
        hunk.end.row
    } else {
        hunk.end.row.saturating_add(1)
    };
    hunk.start.row <= *rows.end() && *rows.start() < end_row
}

pub(crate) fn render_code_author(
    author: &CodeAuthorLabel,
    display_row: crate::DisplayRow,
    style: &CodeVisionStyle,
    editor: &WeakEntity<Editor>,
) -> impl IntoElement {
    let hover_color = style.hover_color;
    let editor = editor.clone();
    h_flex()
        .id("code-author")
        .debug_selector(move || format!("code_vision_author_{}", display_row.0))
        .group(CODE_AUTHOR_GROUP)
        .gap(CODE_AUTHOR_ICON_GAP)
        .cursor_pointer()
        .hover(move |hovered| hovered.text_color(hover_color).underline())
        .on_click(move |_, window, cx| {
            let Some(editor) = editor.upgrade() else {
                return;
            };
            let focus_handle = editor.read(cx).focus_handle(cx);
            window.defer(cx, move |window, cx| {
                focus_handle.dispatch_action(&::git::Blame, window, cx);
            });
        })
        .when(author.show_icon, |entry| {
            entry.child(
                svg()
                    .path(IconName::VcsAuthor.path())
                    .flex_none()
                    .size(style.font_size)
                    .text_color(style.text_color)
                    .group_hover(CODE_AUTHOR_GROUP, move |icon| icon.text_color(hover_color)),
            )
        })
        .child(author.text.clone())
}
