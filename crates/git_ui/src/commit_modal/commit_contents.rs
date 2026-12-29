use gpui::*;
use ui::prelude::*;

use crate::git_panel::GitPanel;

const MAX_VISIBLE_FILES: usize = 4;

struct CommitContents {
    files: Vec<SharedString>,
    untracked_excluded: usize,
    staged_only: bool,
}

impl GitPanel {
    fn commit_contents(&self, staged_only: bool, cx: &App) -> CommitContents {
        let use_staged_only = staged_only || self.has_staged_changes();
        let Some(repository) = self.active_repository.as_ref() else {
            return CommitContents {
                files: Vec::new(),
                untracked_excluded: 0,
                staged_only: use_staged_only,
            };
        };
        let repository = repository.read(cx);
        let mut files = Vec::new();
        let mut untracked_excluded = 0;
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
                files.push(SharedString::from(
                    entry.repo_path.as_unix_str().to_string(),
                ));
            } else if !conflicted && entry.status.is_created() {
                untracked_excluded += 1;
            }
        }
        CommitContents {
            files,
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
    if contents.files.is_empty() && contents.untracked_excluded == 0 {
        return None;
    }
    let header = match contents.files.len() {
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
    for path in contents.files.iter().take(MAX_VISIBLE_FILES) {
        section = section.child(Label::new(path.clone()).size(LabelSize::Small).truncate());
    }
    if contents.files.len() > MAX_VISIBLE_FILES {
        let more = format!("+{} more", contents.files.len() - MAX_VISIBLE_FILES);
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
