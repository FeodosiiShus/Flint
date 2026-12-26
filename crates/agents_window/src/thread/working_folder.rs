//! Where an agent works now, which can be another worktree or folder than its session's.
//!
//! Only what the agent reports counts, and the files it has edited:
//! - Codex names the folder of each command.
//! - Claude Code tells when it enters or leaves a worktree. A `cd` of its shell is not told, and
//!   the folder it gives a command's terminal is always the session's.
//! - omp's `bash` names a folder that a leading `cd` chose, and Flint's extension adds the folder
//!   of the session.
//! - Kiro CLI tells no folder.

use std::path::{Path, PathBuf};

use agent_client_protocol_schema::v1::{self as schema, ToolCallStatus, ToolKind};
use anyhow::Result;
use fs::Fs;
use gpui::{Context, SharedString};
use serde_json::Value;

use super::{AgentThread, ThreadEvent, ToolEntry};
use crate::{harness::Harness, worktree};

/// The newest thing that says where the agent works.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum WorkEvidence {
    /// The agent said it is in this folder.
    Folder(PathBuf),
    /// The agent changed this file, which says something only if it is in a worktree of the
    /// session's repository.
    Edited(PathBuf),
}

#[derive(Default)]
pub(super) struct WorkTrail {
    /// The folder the agent reported last. Codex reports one with every command, so only a change
    /// of it says that the agent went somewhere.
    reported: Option<PathBuf>,
    evidence: Option<WorkEvidence>,
}

impl AgentThread {
    pub(crate) fn work_evidence(&self) -> Option<&WorkEvidence> {
        self.work_trail.evidence.as_ref()
    }

    /// The folder to remember before the agent's commands change something there.
    pub(super) fn reported_folder(&self) -> Option<&PathBuf> {
        self.work_trail.reported.as_ref()
    }

    #[cfg(test)]
    pub(crate) fn shell_folder_file(&self) -> Option<&Path> {
        None
    }

    pub(super) fn note_working_folder(
        &mut self,
        id: &str,
        meta: Option<&schema::Meta>,
        cx: &mut Context<Self>,
    ) {
        let Some(tool) = self.entries.tool(id) else {
            return;
        };
        let reported = reported_by(self.harness, tool, meta).map(|folder| {
            // Joining an absolute path gives that path.
            self.directory.join(folder)
        });
        let edited = edited_file(tool).map(|file| self.directory.join(file));
        let mut evidence = None;
        if let Some(folder) = reported
            && folder != *self.work_trail.reported.as_ref().unwrap_or(&self.directory)
        {
            self.work_trail.reported = Some(folder.clone());
            evidence = Some(WorkEvidence::Folder(folder));
        }
        if let Some(file) = edited {
            evidence = Some(WorkEvidence::Edited(file));
        }
        if let Some(evidence) = evidence
            && self.work_trail.evidence.as_ref() != Some(&evidence)
        {
            self.work_trail.evidence = Some(evidence);
            cx.emit(ThreadEvent::WorkingFolderMoved);
        }
    }
}

fn reported_by(harness: Harness, tool: &ToolEntry, meta: Option<&schema::Meta>) -> Option<PathBuf> {
    let folder = match harness {
        Harness::Codex => {
            if tool.kind != ToolKind::Execute {
                return None;
            }
            tool.raw_input.as_ref()?.get("cwd")?
        }
        Harness::ClaudeCode => {
            let claude = meta?.get("claudeCode")?;
            let key = match claude.get("toolName").and_then(Value::as_str)? {
                "EnterWorktree" => "worktreePath",
                "ExitWorktree" => "originalCwd",
                _ => return None,
            };
            claude.get("toolResponse")?.get(key)?
        }
        Harness::Omp => {
            if tool.kind != ToolKind::Execute {
                return None;
            }
            let details = tool.raw_output.as_ref()?.get("details")?;
            details.get("cwd").or_else(|| details.get("flintCwd"))?
        }
        Harness::KiroCli => return None,
    };
    let folder = folder.as_str()?;
    (!folder.is_empty()).then(|| PathBuf::from(folder))
}

fn edited_file(tool: &ToolEntry) -> Option<&Path> {
    if tool.status != ToolCallStatus::Completed {
        return None;
    }
    if let Some(diff) = tool.diffs.last() {
        return Some(diff.file.path.as_path());
    }
    match tool.kind {
        ToolKind::Edit | ToolKind::Delete | ToolKind::Move => {
            tool.paths.last().map(PathBuf::as_path)
        }
        _ => None,
    }
}

/// The folder the agent works in, when it is not the checkout of its session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WorkingFolder {
    pub folder: PathBuf,
    pub branch: Option<SharedString>,
    pub is_linked_worktree: bool,
}

/// `current` is what was found last, which stays when `evidence` says nothing.
pub(crate) async fn locate(
    fs: &dyn Fs,
    session_folder: &Path,
    git_binary: Option<&Path>,
    evidence: Option<&WorkEvidence>,
    current: Option<&Path>,
) -> Result<Option<WorkingFolder>> {
    let folder = match evidence {
        None => return Ok(None),
        Some(WorkEvidence::Folder(folder)) => folder.as_path(),
        Some(WorkEvidence::Edited(file)) => {
            let folder = file.parent().unwrap_or(file);
            if is_same_repository(fs, session_folder, folder, git_binary).await? {
                folder
            } else {
                match current {
                    Some(current) => current,
                    None => return Ok(None),
                }
            }
        }
    };
    // A worktree that was removed is not where anybody works.
    if fs.metadata(folder).await?.is_none() {
        return Ok(None);
    }
    let home = worktree::repository_for_folder(fs, session_folder, git_binary).await?;
    let Some(found) = worktree::repository_for_folder(fs, folder, git_binary).await? else {
        return Ok((folder != session_folder).then(|| WorkingFolder {
            folder: folder.to_path_buf(),
            branch: None,
            is_linked_worktree: false,
        }));
    };
    let work_directory = fs.canonicalize(&found.work_directory).await?;
    if let Some(home) = home
        && fs.canonicalize(&home.work_directory).await? == work_directory
    {
        return Ok(None);
    }
    let entry = worktree::list_worktrees(found.repository.as_ref())
        .await?
        .into_iter()
        .find(|entry| entry.path == work_directory || entry.path == found.work_directory);
    Ok(Some(WorkingFolder {
        folder: found.work_directory,
        is_linked_worktree: entry.as_ref().is_some_and(|entry| !entry.is_main),
        branch: entry.and_then(|entry| entry.branch).map(Into::into),
    }))
}

async fn is_same_repository(
    fs: &dyn Fs,
    session_folder: &Path,
    folder: &Path,
    git_binary: Option<&Path>,
) -> Result<bool> {
    let home = worktree::repository_for_folder(fs, session_folder, git_binary).await?;
    let found = worktree::repository_for_folder(fs, folder, git_binary).await?;
    let (Some(home), Some(found)) = (home, found) else {
        return Ok(false);
    };
    Ok(fs
        .canonicalize(&home.repository.main_repository_path())
        .await?
        == fs
            .canonicalize(&found.repository.main_repository_path())
            .await?)
}
