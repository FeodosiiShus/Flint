use gpui::*;
use ui::prelude::*;

use crate::git_panel::GitPanel;

const MAX_VISIBLE_FILES: usize = 4;

struct CommitContents {
    files: Vec<SharedString>,
    file_count: usize,
    untracked_excluded: usize,
    staged_only: bool,
}

impl GitPanel {
    fn commit_contents(&self, staged_only: bool, cx: &App) -> CommitContents {
        let use_staged_only = staged_only || self.has_staged_changes();
        let Some(repository_entity) = self.active_repository.as_ref() else {
            return CommitContents {
                files: Vec::new(),
                file_count: 0,
                untracked_excluded: 0,
                staged_only: use_staged_only,
            };
        };
        let repository = repository_entity.read(cx);
        let mut files = Vec::new();
        let mut file_count = 0usize;
        let mut untracked_excluded = 0usize;
        for entry in &self.status_entries {
            let stage_status = Self::stage_status_for_entry(entry, repository);
            let conflicted = entry.status.is_conflicted()
                || repository.had_conflict_on_last_merge_head_change(&entry.repo_path);
            let included = if use_staged_only {
                stage_status.has_staged()
            } else {
                !entry.status.is_created() && !conflicted
            };
            if included {
                file_count += 1;
                if files.len() < MAX_VISIBLE_FILES {
                    files.push(SharedString::from(entry.repo_path.as_unix_str()));
                }
            } else if !conflicted && entry.status.is_created() {
                untracked_excluded += 1;
            }
        }
        if !use_staged_only {
            for (_, repo_path) in self.edited_files_in_repository(repository_entity, cx) {
                let is_new_file = self.status_entries.iter().any(|status_entry| {
                    status_entry.repo_path == repo_path && status_entry.status.is_created()
                });
                if is_new_file {
                    continue;
                }
                let already_included = self.status_entries.iter().any(|entry| {
                    entry.repo_path == repo_path
                        && !entry.status.is_created()
                        && !(entry.status.is_conflicted()
                            || repository.had_conflict_on_last_merge_head_change(&entry.repo_path))
                });
                if already_included {
                    continue;
                }
                file_count += 1;
                if files.len() < MAX_VISIBLE_FILES {
                    files.push(SharedString::from(repo_path.as_unix_str()));
                }
            }
        }
        CommitContents {
            files,
            file_count,
            untracked_excluded,
            staged_only: use_staged_only,
        }
    }
}

pub(super) fn render(
    git_panel: &Entity<GitPanel>,
    staged_only: bool,
    cx: &App,
) -> Option<AnyElement> {
    let contents = git_panel.read(cx).commit_contents(staged_only, cx);
    if contents.file_count == 0 && contents.untracked_excluded == 0 {
        return None;
    }
    let header = match contents.file_count {
        1 => "1 file to commit".to_string(),
        count => format!("{count} files to commit"),
    };
    let caption = if contents.staged_only {
        "Only staged changes will be committed"
    } else {
        "All tracked changes will be committed"
    };
    let mut section = v_flex()
        .min_w_0()
        .gap(px(4.))
        .child(
            Label::new(header)
                .size(LabelSize::Small)
                .weight(FontWeight::SEMIBOLD),
        )
        .child(
            Label::new(caption)
                .size(LabelSize::Small)
                .color(Color::Muted),
        );
    for path in &contents.files {
        section = section.child(Label::new(path.clone()).size(LabelSize::Small).truncate());
    }
    if contents.file_count > MAX_VISIBLE_FILES {
        let more = format!("+{} more", contents.file_count - MAX_VISIBLE_FILES);
        section = section.child(Label::new(more).size(LabelSize::Small).color(Color::Muted));
    }
    if contents.untracked_excluded > 0 {
        let note = match contents.untracked_excluded {
            1 => "1 untracked file not included".to_string(),
            count => format!("{count} untracked files not included"),
        };
        section = section.child(Label::new(note).size(LabelSize::Small).color(Color::Muted));
    }
    Some(section.into_any_element())
}
