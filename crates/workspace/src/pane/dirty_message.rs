use project::ProjectPath;
use util::{paths::PathStyle, truncate_and_remove_front};

use crate::prompt_detail;

pub(super) fn dirty_message_for(
    buffer_path: Option<ProjectPath>,
    path_style: PathStyle,
    system_prompts: bool,
) -> String {
    let path = buffer_path.as_ref().and_then(|p| {
        let path = p.path.display(path_style);
        if path.is_empty() { None } else { Some(path) }
    });
    match path {
        Some(path) => {
            let path = truncate_and_remove_front(&path, 80);
            prompt_detail::question_about(
                &path,
                "contains unsaved edits. Do you want to save it?",
                system_prompts,
            )
        }
        None => "This buffer contains unsaved edits. Do you want to save it?".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use project::WorktreeId;

    use super::*;

    #[test]
    fn test_dirty_message_for_escapes_markdown_in_path() {
        let project_path = ProjectPath {
            worktree_id: WorktreeId::from_usize(0),
            path: util::rel_path::rel_path("dir/__init__.py").into(),
        };
        assert_eq!(
            dirty_message_for(Some(project_path.clone()), PathStyle::Unix, false),
            util::markdown::markdown_detail(
                "`dir/__init__.py` contains unsaved edits. Do you want to save it?"
            )
        );
        assert_eq!(
            dirty_message_for(Some(project_path), PathStyle::Unix, true),
            "dir/__init__.py contains unsaved edits. Do you want to save it?"
        );
        assert_eq!(
            dirty_message_for(None, PathStyle::Unix, false),
            "This buffer contains unsaved edits. Do you want to save it?"
        );
    }
}
