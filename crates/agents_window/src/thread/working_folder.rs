//! Where an agent works now, which can be another worktree or folder than its session's.
//!
//! Only what the agent reports counts, and the files it has edited:
//! - Codex names the folder of each command.
//! - Claude Code gives a command's terminal the session's folder, wherever its shell is. A hook
//!   that Flint adds to the session writes the shell's folder to a file after each `Bash` call,
//!   and Claude Code tells when it enters or leaves a worktree itself.
//! - omp's `bash` names a folder that a leading `cd` chose, and Flint's extension adds the folder
//!   of the session.
//! - Kiro CLI puts no folder into what it sends, and reads hooks only from the user's and the
//!   project's files, so Flint doesn't yet receive it.

use std::{
    collections::{BTreeSet, HashSet},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use agent_client_protocol_schema::v1::{self as schema, ToolCallStatus, ToolKind};
use anyhow::Result;
use fs::Fs;
use gpui::{Context, SharedString};
use serde_json::{Value, json};

use super::{AgentThread, ThreadEntry, ThreadEvent, ToolEntry};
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
    /// The folder the agent reported last. Codex reports one with every command, the session's
    /// own by default, so that one says something only after another.
    reported: Option<PathBuf>,
    evidence: Option<WorkEvidence>,
    /// The calls whose folder or file has counted: agents go on reporting on a call, also after
    /// later ones.
    reporting_calls: HashSet<SharedString>,
    editing_calls: HashSet<SharedString>,
    finished_commands: HashSet<SharedString>,
    /// Where Claude Code's hook writes the folder of its shell.
    shell_folder_file: Option<PathBuf>,
    working_folder: Option<PathBuf>,
}

impl WorkTrail {
    pub(super) fn new(harness: Harness) -> Self {
        static NEXT_FILE: AtomicU64 = AtomicU64::new(0);
        Self {
            shell_folder_file: (harness == Harness::ClaudeCode).then(|| {
                std::env::temp_dir().join("flint-claude-cwd").join(format!(
                    "{}-{}",
                    std::process::id(),
                    NEXT_FILE.fetch_add(1, Ordering::Relaxed)
                ))
            }),
            ..Self::default()
        }
    }
}

/// Has Claude Code write the folder of its shell to `file` after each command, which its
/// adapter doesn't tell. The hooks are added to the user's own.
pub(super) fn ask_for_shell_folder(mut params: Value, file: Option<&Path>) -> Value {
    let Some(file) = file else {
        return params;
    };
    let quoted = |path: &Path| format!("'{}'", path.to_string_lossy().replace('\'', r"'\''"));
    let Some(directory) = file.parent() else {
        return params;
    };
    // A subagent's shell is its own. Only the input of its hooks names an `agent_id`, and the
    // same words in a command are escaped there.
    let command = format!(
        "input=$(cat); case $input in *'\"agent_id\":'*) ;; *) mkdir -p {} && pwd > {} ;; esac",
        quoted(directory),
        quoted(file)
    );
    let hook = json!([{"matcher": "Bash", "hooks": [{"type": "command", "command": command}]}]);
    params["_meta"]["claudeCode"]["options"]["settings"]["hooks"] =
        json!({"PostToolUse": hook, "PostToolUseFailure": hook});
    params
}

impl AgentThread {
    pub(crate) fn working_directory(&self) -> &Path {
        self.work_trail
            .working_folder
            .as_deref()
            .unwrap_or(&self.directory)
    }

    pub(crate) fn set_working_folder(&mut self, folder: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.work_trail.working_folder == folder {
            return;
        }
        self.work_trail.working_folder = folder;
        cx.notify();
    }

    pub(crate) fn work_evidence(&self) -> Option<&WorkEvidence> {
        self.work_trail.evidence.as_ref()
    }

    pub(crate) fn subagent_folders(&self) -> impl Iterator<Item = &PathBuf> {
        self.children.iter().filter_map(|child| child.cwd.as_ref())
    }

    pub(crate) fn edited_folders(&self) -> BTreeSet<PathBuf> {
        let own_tools = self.entries.iter().filter_map(|entry| match entry {
            ThreadEntry::Tool(tool) => Some(tool),
            _ => None,
        });
        own_tools
            .chain(self.children.iter().flat_map(|child| child.tools()))
            .flat_map(|tool| &tool.diffs)
            .filter_map(|diff| Some(self.directory.join(diff.path()).parent()?.to_path_buf()))
            .collect()
    }

    pub(crate) fn turn_started(&self) -> Option<std::time::Instant> {
        self.turn.as_ref().map(|turn| turn.started)
    }

    pub(crate) fn shell_folder_file(&self) -> Option<&Path> {
        self.work_trail.shell_folder_file.as_deref()
    }

    /// The file to read for where the shell is, once for each command of Claude Code that has
    /// finished.
    pub(crate) fn shell_folder_of_finished_command(&mut self, row: usize) -> Option<PathBuf> {
        let file = self.work_trail.shell_folder_file.clone()?;
        let ThreadEntry::Tool(tool) = self.shown_entries().get(row)? else {
            return None;
        };
        let is_finished = tool.kind == ToolKind::Execute
            && matches!(
                tool.status,
                ToolCallStatus::Completed | ToolCallStatus::Failed
            );
        let id = tool.id.clone();
        (is_finished && self.work_trail.finished_commands.insert(id)).then_some(file)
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
        let reported = reported_by(self.harness, tool, meta);
        let edited = edited_file(tool).map(|file| self.directory.join(file));
        let id = SharedString::from(id.to_string());
        if let Some(folder) = reported
            && self.work_trail.reporting_calls.insert(id.clone())
        {
            self.note_reported_folder(folder, cx);
        }
        if let Some(file) = edited
            && self.work_trail.editing_calls.insert(id)
        {
            self.set_work_evidence(WorkEvidence::Edited(file), cx);
        }
    }

    pub(crate) fn note_reported_folder(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        // Joining an absolute path gives that path.
        let folder = self.directory.join(folder);
        let last = self.work_trail.reported.as_ref();
        if folder == self.directory && folder == *last.unwrap_or(&self.directory) {
            return;
        }
        self.work_trail.reported = Some(folder.clone());
        self.set_work_evidence(WorkEvidence::Folder(folder), cx);
    }

    fn set_work_evidence(&mut self, evidence: WorkEvidence, cx: &mut Context<Self>) {
        let says_the_same = match (&self.work_trail.evidence, &evidence) {
            (Some(WorkEvidence::Edited(last)), WorkEvidence::Edited(file)) => {
                last.parent() == file.parent()
            }
            (last, evidence) => last.as_ref() == Some(evidence),
        };
        self.work_trail.evidence = Some(evidence);
        if !says_the_same {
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
    let mut folder = match evidence {
        None => return Ok(None),
        Some(WorkEvidence::Folder(folder)) => folder.clone(),
        Some(WorkEvidence::Edited(file)) => {
            // The file and its folders may be gone again.
            let mut folder = file.parent().unwrap_or(file);
            while fs.metadata(folder).await?.is_none()
                && let Some(parent) = folder.parent()
            {
                folder = parent;
            }
            if is_same_repository(fs, session_folder, folder, git_binary).await? {
                folder.to_path_buf()
            } else {
                match current {
                    Some(current) => current.to_path_buf(),
                    None => return Ok(None),
                }
            }
        }
    };
    if fs.metadata(&folder).await?.is_none() {
        // A folder inside the worktree can go while the agent stays in the worktree. A worktree
        // that was removed is not where anybody works.
        match current {
            Some(current)
                if folder.starts_with(current) && fs.metadata(current).await?.is_some() =>
            {
                folder = current.to_path_buf();
            }
            _ => return Ok(None),
        }
    }
    let folder = folder.as_path();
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
