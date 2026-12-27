use std::path::{Path, PathBuf};

use gpui::{App, AppContext as _, Context, Entity, Task};
use project::{Project, ProjectEntryId, ProjectItem, ProjectPath};
use util::maybe;

const VIDEO_EXTENSIONS: &[&str] = &[
    "3g2", "3gp", "asf", "avi", "f4v", "flv", "m2ts", "m4v", "mkv", "mov", "mp4", "mpeg", "mpg",
    "ogm", "ogv", "qt", "vob", "webm", "wmv",
];

pub struct VideoItem {
    project: Entity<Project>,
    path: ProjectPath,
    entry_id: Option<ProjectEntryId>,
}

pub fn is_video_path(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        let extension = extension.to_string_lossy().to_lowercase();
        VIDEO_EXTENSIONS.contains(&extension.as_str())
    })
}

pub fn is_video_file(project: &Entity<Project>, path: &ProjectPath, cx: &App) -> bool {
    let extension = maybe!({
        let worktree_abs_path = project
            .read(cx)
            .worktree_for_id(path.worktree_id, cx)?
            .read(cx)
            .abs_path();
        path.path
            .extension()
            .or_else(|| worktree_abs_path.extension()?.to_str())
            .map(str::to_lowercase)
    });

    match extension {
        Some(extension) => VIDEO_EXTENSIONS.contains(&extension.as_str()),
        None => false,
    }
}

impl VideoItem {
    pub fn path(&self) -> &ProjectPath {
        &self.path
    }

    pub fn abs_path(&self, cx: &App) -> Option<PathBuf> {
        let worktree = self
            .project
            .read(cx)
            .worktree_for_id(self.path.worktree_id, cx)?;
        let worktree = worktree.read(cx);
        if !worktree.is_local() {
            return None;
        }
        Some(worktree.absolutize(&self.path.path))
    }

    pub fn file_name(&self) -> &str {
        self.path.path.file_name().unwrap_or("Video")
    }

    fn follow_entry(&mut self, project: &Entity<Project>, cx: &mut Context<Self>) {
        if let Some(entry_id) = self.entry_id
            && let Some(path) = project.read(cx).path_for_entry(entry_id, cx)
            && path != self.path
        {
            self.path = path;
            cx.notify();
        }
    }
}

impl ProjectItem for VideoItem {
    fn try_open(
        project: &Entity<Project>,
        path: &ProjectPath,
        cx: &mut App,
    ) -> Option<Task<anyhow::Result<Entity<Self>>>> {
        if !is_video_file(project, path, cx) {
            return None;
        }
        let worktree = project.read(cx).worktree_for_id(path.worktree_id, cx)?;
        let entry_id = worktree
            .read(cx)
            .entry_for_path(path.path.as_ref())
            .map(|entry| entry.id);
        let item = cx.new(|cx| {
            cx.subscribe(project, |this: &mut VideoItem, project, event, cx| {
                if matches!(event, project::Event::WorktreeUpdatedEntries(..)) {
                    this.follow_entry(&project, cx);
                }
            })
            .detach();
            VideoItem {
                project: project.clone(),
                path: path.clone(),
                entry_id,
            }
        });
        Some(Task::ready(Ok(item)))
    }

    fn entry_id(&self, _cx: &App) -> Option<ProjectEntryId> {
        self.entry_id
    }

    fn project_path(&self, _cx: &App) -> Option<ProjectPath> {
        Some(self.path.clone())
    }

    fn is_dirty(&self) -> bool {
        false
    }
}
