use std::ops::Range;

use collections::HashSet;
use gpui::Context;
use picker::Picker;
use project::ProjectPath;

use super::super::SearchMatch;
use super::Delegate;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Entry {
    Header {
        path: ProjectPath,
        match_count: usize,
    },
    Match(usize),
    Separator,
}

pub(super) trait MatchMeta {
    fn path(&self) -> &ProjectPath;
    fn line_number(&self) -> u32;
}

impl MatchMeta for SearchMatch {
    fn path(&self) -> &ProjectPath {
        &self.path
    }

    fn line_number(&self) -> u32 {
        self.line_number
    }
}

fn match_identity(search_match: &SearchMatch) -> (ProjectPath, Range<usize>) {
    (search_match.path.clone(), search_match.range.clone())
}

fn is_selectable(entry: &Entry, collapsed_paths: &HashSet<ProjectPath>) -> bool {
    match entry {
        Entry::Match(_) => true,
        Entry::Header { path, .. } => collapsed_paths.contains(path),
        Entry::Separator => false,
    }
}

fn first_selectable_index(
    entries: &[Entry],
    collapsed_paths: &HashSet<ProjectPath>,
) -> Option<usize> {
    entries
        .iter()
        .position(|entry| matches!(entry, Entry::Match(_)))
        .or_else(|| {
            entries
                .iter()
                .position(|entry| is_selectable(entry, collapsed_paths))
        })
}

struct LayoutInput<'a, M>(
    &'a mut Vec<Entry>,
    &'a mut Option<usize>,
    &'a HashSet<ProjectPath>,
    &'a mut u32,
    &'a [M],
);

fn set_header_match_count(entries: &mut [Entry], index: usize, count: usize) {
    if let Some(Entry::Header { match_count, .. }) = entries.get_mut(index) {
        *match_count = count;
    }
}

fn rebuild_layout<M: MatchMeta>(layout: LayoutInput<'_, M>) {
    let LayoutInput(entries, tail_header_index, collapsed_paths, max_line_number, matches) = layout;
    entries.clear();
    *tail_header_index = None;
    *max_line_number = 0;
    let mut last_path: Option<&ProjectPath> = None;
    let mut current_header = None;
    let mut current_count = 0usize;
    for (match_index, search_match) in matches.iter().enumerate() {
        let path = search_match.path();
        *max_line_number = (*max_line_number).max(search_match.line_number());
        if last_path != Some(path) {
            if let Some(header_index) = current_header {
                set_header_match_count(entries, header_index, current_count);
            }
            if last_path.is_some() {
                entries.push(Entry::Separator);
            }
            current_header = Some(entries.len());
            entries.push(Entry::Header {
                path: path.clone(),
                match_count: 0,
            });
            last_path = Some(path);
            current_count = 0;
        }
        if !collapsed_paths.contains(path) {
            entries.push(Entry::Match(match_index));
        }
        current_count += 1;
    }
    if let Some(header_index) = current_header {
        set_header_match_count(entries, header_index, current_count);
    }
    *tail_header_index = current_header;
}

fn append_layout<M: MatchMeta>(
    entries: &mut Vec<Entry>,
    tail_header_index: &mut Option<usize>,
    collapsed_paths: &HashSet<ProjectPath>,
    selected_index: &mut usize,
    max_line_number: &mut u32,
    new_matches: &[M],
    first_match_index: usize,
) {
    for (match_index, search_match) in (first_match_index..).zip(new_matches) {
        let path = search_match.path();
        *max_line_number = (*max_line_number).max(search_match.line_number());
        let continued = if let Some(header_index) = *tail_header_index {
            match entries.get_mut(header_index) {
                Some(Entry::Header {
                    path: header_path,
                    match_count,
                }) if header_path == path => {
                    *match_count += 1;
                    true
                }
                _ => false,
            }
        } else {
            false
        };
        if !continued {
            if !entries.is_empty() {
                entries.push(Entry::Separator);
            }
            entries.push(Entry::Header {
                path: path.clone(),
                match_count: 1,
            });
            *tail_header_index = Some(entries.len() - 1);
        }
        if !collapsed_paths.contains(path) {
            entries.push(Entry::Match(match_index));
        }
    }
    if !entries
        .get(*selected_index)
        .is_some_and(|entry| is_selectable(entry, collapsed_paths))
        && let Some(index) = first_selectable_index(entries, collapsed_paths)
    {
        *selected_index = index;
    }
}

impl Delegate {
    pub(crate) fn reset_results(&mut self) {
        self.matches.clear();
        self.entries.clear();
        self.tail_header_index = None;
        self.max_line_number = 0;
        self.collapsed_paths.clear();
        self.selected_index = 0;
        self.pinned_dirty = !self.selected_matches.is_empty();
    }

    pub(crate) fn append_matches(
        &mut self,
        mut new_matches: Vec<SearchMatch>,
        prepend_selected: bool,
    ) {
        if prepend_selected && !self.selected_matches.is_empty() {
            if self.pinned_dirty
                || self.matches.len() < self.selected_matches.len()
                || self.pinned_index.len() != self.selected_matches.len()
            {
                let previously_selected_match = self.selected_match_identity();
                self.matches.extend(new_matches);
                self.prepend_selected_matches();
                self.rebuild_entries_with_selection(previously_selected_match);
                return;
            }
            let pinned_index = &self.pinned_index;
            new_matches
                .retain(|search_match| !pinned_index.contains(&match_identity(search_match)));
        }
        if new_matches.is_empty() {
            return;
        }
        let first_match_index = self.matches.len();
        append_layout(
            &mut self.entries,
            &mut self.tail_header_index,
            &self.collapsed_paths,
            &mut self.selected_index,
            &mut self.max_line_number,
            &new_matches,
            first_match_index,
        );
        self.matches.extend(new_matches);
    }

    fn selected_match_identity(&self) -> Option<(ProjectPath, Range<usize>)> {
        match self.entries.get(self.selected_index) {
            Some(Entry::Match(match_index)) => self
                .matches
                .get(*match_index)
                .map(|search_match| (search_match.path.clone(), search_match.range.clone())),
            _ => None,
        }
    }

    pub(crate) fn rebuild_entries(&mut self) {
        let previously_selected_match = self.selected_match_identity();
        self.rebuild_entries_with_selection(previously_selected_match);
    }

    pub(crate) fn rebuild_entries_with_selection(
        &mut self,
        previously_selected_match: Option<(ProjectPath, Range<usize>)>,
    ) {
        let selected_header = match self.entries.get(self.selected_index) {
            Some(Entry::Header { path, .. }) if self.collapsed_paths.contains(path) => {
                Some(path.clone())
            }
            _ => None,
        };
        rebuild_layout(LayoutInput(
            &mut self.entries,
            &mut self.tail_header_index,
            &self.collapsed_paths,
            &mut self.max_line_number,
            &self.matches,
        ));

        self.selected_index = previously_selected_match
            .and_then(|(path, range)| {
                let match_index = self.matches.iter().position(|search_match| {
                    search_match.path == path && search_match.range == range
                })?;
                self.entries
                    .iter()
                    .position(|entry| matches!(entry, Entry::Match(other) if *other == match_index))
            })
            .or_else(|| {
                let path = selected_header?;
                self.collapsed_paths.contains(&path).then(|| {
                    self.entries.iter().position(|entry| {
                        matches!(entry, Entry::Header { path: header_path, .. } if *header_path == path)
                    })
                }).flatten()
            })
            .or_else(|| first_selectable_index(&self.entries, &self.collapsed_paths))
            .unwrap_or(0);
    }

    pub(crate) fn toggle_group_collapsed(&mut self, path: &ProjectPath) {
        if !self.collapsed_paths.remove(path) {
            self.collapsed_paths.insert(path.clone());
        }
        self.rebuild_entries();
    }

    pub(crate) fn set_selected_group_collapsed(
        &mut self,
        collapsed: bool,
        cx: &mut Context<Picker<Self>>,
    ) {
        let path = match self.entries.get(self.selected_index) {
            Some(Entry::Match(match_index)) => self
                .matches
                .get(*match_index)
                .map(|search_match| search_match.path.clone()),
            Some(Entry::Header { path, .. }) => Some(path.clone()),
            Some(Entry::Separator) | None => None,
        };
        let Some(path) = path else {
            return;
        };
        if collapsed == self.collapsed_paths.contains(&path) {
            return;
        }

        self.toggle_group_collapsed(&path);

        if let Some(index) = self.entries.iter().position(|entry| match entry {
            Entry::Header {
                path: header_path, ..
            } => collapsed && *header_path == path,
            Entry::Match(match_index) => {
                !collapsed
                    && self
                        .matches
                        .get(*match_index)
                        .is_some_and(|search_match| search_match.path == path)
            }
            Entry::Separator => false,
        }) {
            self.selected_index = index;
        }
        cx.notify();
    }

    pub(crate) fn toggle_all_collapsed(&mut self, cx: &mut Context<Picker<Self>>) {
        if self.collapsed_paths.is_empty() {
            self.collapsed_paths = self
                .matches
                .iter()
                .map(|search_match| search_match.path.clone())
                .collect();
        } else {
            self.collapsed_paths.clear();
        }
        self.rebuild_entries();
        cx.notify();
    }

    pub(crate) fn prepend_selected_matches(&mut self) {
        self.pinned_index.clear();
        if self.selected_matches.is_empty() {
            self.pinned_dirty = false;
            return;
        }
        for selected in &self.selected_matches {
            self.pinned_index.insert(match_identity(&selected.0));
        }
        let pinned_index = &self.pinned_index;
        self.matches
            .retain(|search_match| !pinned_index.contains(&match_identity(search_match)));
        let mut matches: Vec<SearchMatch> = self
            .selected_matches
            .iter()
            .map(|selected| selected.0.clone())
            .collect();
        matches.append(&mut self.matches);
        self.matches = matches;
        self.pinned_dirty = false;
    }
}

#[cfg(test)]
mod layout_tests {
    use std::sync::Arc;

    use project::WorktreeId;
    use util::rel_path::RelPath;

    use super::*;

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct TestMatch {
        path: ProjectPath,
        line_number: u32,
    }

    impl MatchMeta for TestMatch {
        fn path(&self) -> &ProjectPath {
            &self.path
        }

        fn line_number(&self) -> u32 {
            self.line_number
        }
    }

    fn path(name: &str) -> ProjectPath {
        ProjectPath {
            worktree_id: WorktreeId::from_usize(1),
            path: Arc::from(RelPath::from_unix_str(name).unwrap()),
        }
    }

    fn matched(path: ProjectPath, line_number: u32) -> TestMatch {
        TestMatch { path, line_number }
    }

    struct Layout {
        entries: Vec<Entry>,
        tail_header_index: Option<usize>,
        collapsed_paths: HashSet<ProjectPath>,
        selected_index: usize,
        max_line_number: u32,
    }

    impl Layout {
        fn new(collapsed_paths: HashSet<ProjectPath>) -> Self {
            Self {
                entries: Vec::new(),
                tail_header_index: None,
                collapsed_paths,
                selected_index: 0,
                max_line_number: 0,
            }
        }

        fn append(&mut self, all: &mut Vec<TestMatch>, batch: Vec<TestMatch>) {
            let first_match_index = all.len();
            all.extend(batch.iter().cloned());
            append_layout(
                &mut self.entries,
                &mut self.tail_header_index,
                &self.collapsed_paths,
                &mut self.selected_index,
                &mut self.max_line_number,
                &batch,
                first_match_index,
            );
        }

        fn rebuild(&mut self, matches: &[TestMatch]) {
            let previously_selected_match = match self.entries.get(self.selected_index) {
                Some(Entry::Match(match_index)) => matches.get(*match_index).cloned(),
                _ => None,
            };
            rebuild_layout(LayoutInput(
                &mut self.entries,
                &mut self.tail_header_index,
                &self.collapsed_paths,
                &mut self.max_line_number,
                matches,
            ));
            self.selected_index = previously_selected_match
                .and_then(|selected| {
                    let match_index = matches
                        .iter()
                        .position(|candidate| *candidate == selected)?;
                    self.entries.iter().position(
                        |entry| matches!(entry, Entry::Match(other) if *other == match_index),
                    )
                })
                .or_else(|| first_selectable_index(&self.entries, &self.collapsed_paths))
                .unwrap_or(0);
        }
    }

    #[test]
    fn split_group_updates_tail_header_and_max_line_without_new_group() {
        let a = path("a.rs");
        let b = path("b.rs");
        let mut layout = Layout::new(HashSet::default());
        let mut all = Vec::new();

        layout.append(
            &mut all,
            vec![matched(a.clone(), 10), matched(a.clone(), 20)],
        );
        assert_eq!(
            layout.entries,
            vec![
                Entry::Header {
                    path: a.clone(),
                    match_count: 2,
                },
                Entry::Match(0),
                Entry::Match(1),
            ]
        );
        assert_eq!(layout.selected_index, 1);

        layout.append(
            &mut all,
            vec![matched(a.clone(), 30), matched(b.clone(), 7)],
        );
        layout.append(&mut all, vec![matched(b.clone(), 9)]);

        assert_eq!(
            layout.entries,
            vec![
                Entry::Header {
                    path: a,
                    match_count: 3,
                },
                Entry::Match(0),
                Entry::Match(1),
                Entry::Match(2),
                Entry::Separator,
                Entry::Header {
                    path: b,
                    match_count: 2,
                },
                Entry::Match(3),
                Entry::Match(4),
            ]
        );
        assert_eq!(layout.tail_header_index, Some(5));
        assert_eq!(layout.max_line_number, 30);
        assert_eq!(layout.selected_index, 1);
    }

    #[test]
    fn collapsed_tail_group_keeps_header_count_and_selection() {
        let a = path("a.rs");
        let b = path("b.rs");
        let mut collapsed = HashSet::default();
        collapsed.insert(a.clone());
        let mut layout = Layout::new(collapsed);
        let mut all = Vec::new();

        layout.append(&mut all, vec![matched(a.clone(), 10)]);
        assert_eq!(
            layout.entries,
            vec![Entry::Header {
                path: a.clone(),
                match_count: 1,
            }]
        );
        assert_eq!(layout.selected_index, 0);

        layout.append(
            &mut all,
            vec![matched(a.clone(), 20), matched(b.clone(), 3)],
        );
        layout.append(&mut all, vec![matched(b.clone(), 4)]);

        assert_eq!(
            layout.entries,
            vec![
                Entry::Header {
                    path: a,
                    match_count: 2,
                },
                Entry::Separator,
                Entry::Header {
                    path: b,
                    match_count: 2,
                },
                Entry::Match(2),
                Entry::Match(3),
            ]
        );
        assert_eq!(layout.tail_header_index, Some(2));
        assert_eq!(layout.max_line_number, 20);
        assert_eq!(layout.selected_index, 0);
    }

    #[test]
    fn batched_append_matches_whole_rebuild() {
        let a = path("a.rs");
        let b = path("b.rs");
        let c = path("c.rs");
        let d = path("d.rs");
        let matches = vec![
            matched(a.clone(), 1),
            matched(a.clone(), 7),
            matched(b.clone(), 3),
            matched(b.clone(), 2),
            matched(b.clone(), 9),
            matched(c, 4),
            matched(a, 8),
            matched(d.clone(), 1),
            matched(d, 5),
        ];
        let collapsed: HashSet<ProjectPath> = [b].into_iter().collect();

        let mut batched = Layout::new(collapsed.clone());
        let mut all = Vec::new();
        let batches = [
            vec![matches[0].clone(), matches[1].clone()],
            vec![matches[2].clone()],
            Vec::new(),
            vec![matches[3].clone(), matches[4].clone(), matches[5].clone()],
            vec![matches[6].clone(), matches[7].clone()],
            vec![matches[8].clone()],
        ];
        for batch in batches {
            batched.append(&mut all, batch);
        }

        let mut whole = Layout::new(collapsed);
        whole.rebuild(&matches);

        assert_eq!(all, matches);
        assert_eq!(batched.entries, whole.entries);
        assert_eq!(batched.tail_header_index, whole.tail_header_index);
        assert_eq!(batched.max_line_number, whole.max_line_number);
        assert_eq!(batched.selected_index, whole.selected_index);
    }

    #[test]
    fn selected_match_row_stays_stable_when_rows_append() {
        let a = path("a.rs");
        let b = path("b.rs");
        let mut layout = Layout::new(HashSet::default());
        let mut all = Vec::new();

        layout.append(&mut all, vec![matched(a.clone(), 1), matched(a, 2)]);
        layout.selected_index = 2;
        let selected_entry = match &layout.entries[layout.selected_index] {
            Entry::Match(index) => *index,
            other => panic!("expected selected match, got {other:?}"),
        };

        layout.append(&mut all, vec![matched(b.clone(), 3), matched(b, 4)]);

        assert_eq!(layout.selected_index, 2);
        assert_eq!(
            layout.entries[layout.selected_index],
            Entry::Match(selected_entry)
        );
    }
}

#[cfg(test)]
mod delegate_tests {
    use std::sync::Arc;

    use gpui::{AppContext as _, Entity, TestAppContext, WindowHandle};
    use language::Buffer;
    use picker::{Picker, PickerDelegate};
    use project::{ProjectPath, WorktreeId};
    use util::rel_path::RelPath;
    use workspace::MultiWorkspace;

    use super::super::Delegate;
    use super::super::tests::{init_test, project_with_file};
    use super::Entry;
    use crate::text_finder::SearchMatch;

    async fn delegate_picker(
        cx: &mut TestAppContext,
    ) -> (WindowHandle<MultiWorkspace>, Entity<Picker<Delegate>>) {
        init_test(cx);
        let project = project_with_file(cx, "return 1;\nreturn 2;\n".into()).await;
        let window =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window
            .read_with(cx, |mw, _| mw.workspace().clone())
            .unwrap();
        let delegate = window
            .update(cx, |_mw, window, cx| {
                workspace.update(cx, |workspace, cx| Delegate::new(workspace, window, cx))
            })
            .unwrap()
            .await;
        let picker = window
            .update(cx, |_mw, window, cx| {
                cx.new(|cx| Picker::list(delegate, window, cx))
            })
            .unwrap();
        (window, picker)
    }

    fn path(name: &str) -> ProjectPath {
        ProjectPath {
            worktree_id: WorktreeId::from_usize(1),
            path: Arc::from(RelPath::from_unix_str(name).unwrap()),
        }
    }

    fn assert_same_match(actual: &SearchMatch, expected: &SearchMatch) {
        assert_eq!(actual.path, expected.path);
        assert_eq!(actual.range, expected.range);
        assert_eq!(actual.line_number, expected.line_number);
    }

    fn search_match(
        cx: &mut TestAppContext,
        buffer: &Entity<Buffer>,
        path: &ProjectPath,
        offset: usize,
        line_number: u32,
    ) -> SearchMatch {
        let (anchor_range, range) = buffer.read_with(cx, |buffer, _| {
            let end = offset + 1;
            (
                buffer.anchor_before(offset)..buffer.anchor_after(end),
                offset..end,
            )
        });
        SearchMatch {
            path: path.clone(),
            buffer: buffer.clone(),
            anchor_range,
            range,
            match_start_byte_column: 0,
            line_number,
        }
    }

    #[gpui::test]
    async fn pinned_matches_keep_order_dedup_and_handoff_prefix(cx: &mut TestAppContext) {
        let (window, picker) = delegate_picker(cx).await;
        let buffer = cx.new(|cx| Buffer::local("x".repeat(64), cx));
        let a = path("a.rs");
        let b = path("b.rs");
        let m0 = search_match(cx, &buffer, &a, 0, 1);
        let m1 = search_match(cx, &buffer, &a, 2, 2);
        let m2 = search_match(cx, &buffer, &b, 4, 3);
        let m3 = search_match(cx, &buffer, &b, 6, 4);
        let m4 = search_match(cx, &buffer, &b, 8, 9);

        picker.update(cx, |picker, _| {
            picker
                .delegate
                .append_matches(vec![m0.clone(), m1.clone(), m2.clone()], true);
        });

        window
            .update(cx, |_, window, cx| {
                picker.update(cx, |picker, cx| {
                    picker.delegate.toggle_item_selected(2, window, cx);
                    picker.delegate.toggle_item_selected(1, window, cx);
                });
            })
            .unwrap();
        picker.read_with(cx, |picker, _| {
            assert_eq!(picker.delegate.selected_matches.len(), 2);
        });

        picker.update(cx, |picker, _| {
            picker
                .delegate
                .append_matches(vec![m0.clone(), m3.clone()], true);
        });

        picker.read_with(cx, |picker, _| {
            let delegate = &picker.delegate;
            assert_eq!(delegate.matches.len(), 4);
            assert_same_match(&delegate.matches[0], &m1);
            assert_same_match(&delegate.matches[1], &m0);
            assert_same_match(&delegate.matches[2], &m2);
            assert_same_match(&delegate.matches[3], &m3);
            assert_eq!(
                delegate.entries,
                vec![
                    Entry::Header {
                        path: a.clone(),
                        match_count: 2,
                    },
                    Entry::Match(0),
                    Entry::Match(1),
                    Entry::Separator,
                    Entry::Header {
                        path: b.clone(),
                        match_count: 2,
                    },
                    Entry::Match(2),
                    Entry::Match(3),
                ]
            );
            assert_eq!(delegate.selected_index, 2);
            assert_eq!(delegate.max_line_number, 4);
        });

        picker.update(cx, |picker, _| {
            picker
                .delegate
                .append_matches(vec![m0.clone(), m4.clone()], true);
        });

        picker.read_with(cx, |picker, _| {
            let delegate = &picker.delegate;
            assert_same_match(&delegate.matches[0], &m1);
            assert_same_match(&delegate.matches[1], &m0);
            assert_same_match(&delegate.matches[4], &m4);
            assert_eq!(delegate.entries.last(), Some(&Entry::Match(4)));
            assert_eq!(
                delegate.entries.get(4),
                Some(&Entry::Header {
                    path: b.clone(),
                    match_count: 3,
                })
            );
            assert_eq!(delegate.selected_index, 2);
            assert_eq!(delegate.max_line_number, 9);
        });
    }

    #[gpui::test]
    async fn folding_selected_group_prefers_visible_matches_and_keeps_folded_header(
        cx: &mut TestAppContext,
    ) {
        let (_window, picker) = delegate_picker(cx).await;
        let buffer = cx.new(|cx| Buffer::local("x".repeat(64), cx));
        let a = path("a.rs");
        let b = path("b.rs");
        let c = path("c.rs");
        let d = path("d.rs");
        let m0 = search_match(cx, &buffer, &a, 0, 1);
        let m1 = search_match(cx, &buffer, &b, 2, 2);
        let m2 = search_match(cx, &buffer, &c, 4, 3);
        let m3 = search_match(cx, &buffer, &d, 6, 4);

        picker.update(cx, |picker, _| {
            picker.delegate.append_matches(vec![m0, m1, m2, m3], true);
        });
        picker.update(cx, |picker, _| {
            picker.delegate.toggle_group_collapsed(&a);
        });
        picker.read_with(cx, |picker, _| {
            assert_eq!(picker.delegate.selected_index, 3);
            assert_eq!(picker.delegate.entries[3], Entry::Match(1));
        });

        picker.update(cx, |picker, _| {
            picker.delegate.toggle_group_collapsed(&b);
        });
        picker.read_with(cx, |picker, _| {
            assert_eq!(picker.delegate.selected_index, 5);
            assert_eq!(picker.delegate.entries[5], Entry::Match(2));
        });

        picker.update(cx, |picker, _| {
            picker.delegate.selected_index = 0;
            picker.delegate.toggle_group_collapsed(&c);
        });
        picker.read_with(cx, |picker, _| {
            assert_eq!(picker.delegate.selected_index, 0);
            assert_eq!(
                picker.delegate.entries[0],
                Entry::Header {
                    path: a,
                    match_count: 1,
                }
            );
        });
    }

    #[gpui::test]
    async fn imported_chunks_reset_batches_and_collapsed_state(cx: &mut TestAppContext) {
        let (window, picker) = delegate_picker(cx).await;
        let buffer = cx.new(|cx| Buffer::local("x".repeat(64), cx));
        let a = path("a.rs");
        let b = path("b.rs");
        let m0 = search_match(cx, &buffer, &a, 0, 1);
        let m1 = search_match(cx, &buffer, &a, 2, 5);
        let m2 = search_match(cx, &buffer, &b, 4, 2);
        let m3 = search_match(cx, &buffer, &b, 6, 12);

        picker.update(cx, |picker, _| {
            picker.delegate.append_matches(vec![m0.clone()], false);
            picker.delegate.append_matches(vec![m1.clone()], false);
        });
        picker.update(cx, |picker, _| {
            picker.delegate.toggle_group_collapsed(&a);
            picker.delegate.append_matches(vec![m2.clone()], false);
        });
        picker.read_with(cx, |picker, _| {
            assert_eq!(
                picker.delegate.entries,
                vec![
                    Entry::Header {
                        path: a.clone(),
                        match_count: 2,
                    },
                    Entry::Separator,
                    Entry::Header {
                        path: b.clone(),
                        match_count: 1,
                    },
                    Entry::Match(2),
                ]
            );
        });

        window
            .update(cx, |_, window, cx| {
                picker.update(cx, |picker, cx| {
                    picker.delegate.toggle_item_selected(3, window, cx);
                });
            })
            .unwrap();

        picker.update(cx, |picker, _| {
            picker.delegate.reset_results();
            picker
                .delegate
                .append_matches(vec![m3.clone(), m2.clone()], true);
        });

        picker.read_with(cx, |picker, _| {
            let delegate = &picker.delegate;
            assert_eq!(delegate.matches.len(), 2);
            assert_same_match(&delegate.matches[0], &m2);
            assert_same_match(&delegate.matches[1], &m3);
            assert_eq!(delegate.collapsed_paths.len(), 0);
            assert_eq!(
                delegate.entries,
                vec![
                    Entry::Header {
                        path: b.clone(),
                        match_count: 2,
                    },
                    Entry::Match(0),
                    Entry::Match(1),
                ]
            );
            assert_eq!(delegate.selected_index, 1);
            assert_eq!(delegate.max_line_number, 12);
        });
    }
}
