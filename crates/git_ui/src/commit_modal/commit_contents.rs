use gpui::*;
use ui::prelude::*;

use crate::changes_panel::{status_color, status_letter};
use crate::git_panel::{
    GitPanel,
    commit_contents::{CommitContents, CommitContentsList},
};
use git::repository::RepoPath;
use git::status::{FileStatus, StatusCode, TrackedStatus};

pub(super) fn render(
    git_panel: &Entity<GitPanel>,
    staged_only: bool,
    cx: &App,
) -> Option<AnyElement> {
    render_contents(&CommitContentsList.commit_contents(&git_panel.read(cx), staged_only, cx))
}

fn render_contents(contents: &CommitContents) -> Option<AnyElement> {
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
    for file in &contents.files {
        section = section.child(
            h_flex()
                .min_w_0()
                .gap(px(6.))
                .child(
                    Label::new(status_letter(file.status))
                        .size(LabelSize::Small)
                        .color(status_color(file.status))
                        .flex_none(),
                )
                .child(
                    div().min_w_0().flex_1().child(
                        Label::new(file.path.clone())
                            .size(LabelSize::Small)
                            .truncate(),
                    ),
                ),
        );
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
