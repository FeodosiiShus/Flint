//! `/checkpoint` as Kiro CLI V2 keeps it: a shadow bare git repository
//! beside the session snapshots the folder after every turn and after every
//! tool that can change files, without touching the project's own git. The
//! V3 engine has no checkpoint method, so Flint keeps the repository itself.
#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1124 lines")
)]

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use super::commands::{FollowUp, KiroCli, quote, split_arguments};
use crate::thread::{AgentThread, ThreadEntry};
use agent_client_protocol_schema::v1::{ToolCallStatus, ToolKind};
use anyhow::{Result, anyhow};
use futures::lock::Mutex;
use gpui::{App, AppContext as _, Context, SharedString, TaskExt as _};
use serde_json::{Map, Value};
use util::ResultExt as _;

const TAG_PREFIX: &str = "refs/tags/flint-checkpoint/";
/// How many paths one `git rm` is given, to stay under the argument limit.
const PATHS_PER_COMMAND: usize = 200;
const OFF: &str = "Checkpoints are off for this session. Turn them on with /checkpoint init, or run `kiro-cli settings chat.enableCheckpoint true` to have them start in every git repository.";

static REPOSITORIES: AtomicUsize = AtomicUsize::new(0);

/// A checkpoint: `N` is the folder after turn N (`0` when checkpoints
/// started), `N.M` the folder after the M-th tool of turn N.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Tag {
    pub turn: usize,
    pub tool: Option<usize>,
}

impl Tag {
    pub fn turn(turn: usize) -> Self {
        Self { turn, tool: None }
    }

    pub fn reference(&self) -> String {
        format!("{TAG_PREFIX}{self}")
    }
}

impl std::fmt::Display for Tag {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.tool {
            Some(tool) => write!(formatter, "{}.{tool}", self.turn),
            None => write!(formatter, "{}", self.turn),
        }
    }
}

/// A tag as typed: `N`, `N.M`, either in brackets as the list shows them.
pub fn parse_tag(typed: &str) -> Option<Tag> {
    let typed = typed.trim();
    let typed = typed
        .strip_prefix('[')
        .and_then(|typed| typed.strip_suffix(']'))
        .unwrap_or(typed);
    let number = |digits: &str| -> Option<usize> {
        if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        digits.parse().ok()
    };
    match typed.split_once('.') {
        Some((turn, tool)) => {
            let (turn, tool) = (number(turn)?, number(tool)?);
            (turn > 0 && tool > 0).then_some(Tag {
                turn,
                tool: Some(tool),
            })
        }
        None => Some(Tag::turn(number(typed)?)),
    }
}

/// What `/checkpoint` was asked to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Init,
    List { limit: Option<usize> },
    Expand(Tag),
    Diff { from: Tag, to: Option<Tag> },
    Restore { tag: Option<Tag>, hard: bool },
    Clean,
}

/// `/checkpoint [init | list [--limit N] | expand <tag> | diff <tag>
/// [tag|HEAD] | restore [<tag>] [--hard] | clean]`, or the message for what
/// was typed wrong.
pub fn parse_request(words: &[String]) -> Result<Request, String> {
    let rest = words.get(1..).unwrap_or_default();
    match words.first().map(String::as_str) {
        None => Ok(Request::List { limit: None }),
        Some("list") => {
            const USAGE: &str = "Usage: /checkpoint list [--limit N]";
            match rest {
                [] => Ok(Request::List { limit: None }),
                [flag, limit] if flag == "--limit" => match limit.parse() {
                    Ok(limit) if limit > 0 => Ok(Request::List { limit: Some(limit) }),
                    _ => Err(USAGE.into()),
                },
                _ => Err(USAGE.into()),
            }
        }
        Some("init") => Ok(Request::Init),
        Some("expand") => match rest {
            [tag] => match parse_tag(tag) {
                Some(tag) if tag.tool.is_none() => Ok(Request::Expand(tag)),
                _ => Err("Usage: /checkpoint expand <tag> (a turn, such as 2)".into()),
            },
            _ => Err("Usage: /checkpoint expand <tag>".into()),
        },
        Some("diff") => {
            const USAGE: &str = "Usage: /checkpoint diff <tag1> [tag2|HEAD]";
            let from = rest.first().and_then(|tag| parse_tag(tag)).ok_or(USAGE)?;
            match rest.get(1..).unwrap_or_default() {
                [] => Ok(Request::Diff { from, to: None }),
                [head] if head.eq_ignore_ascii_case("HEAD") => Ok(Request::Diff { from, to: None }),
                [to] => Ok(Request::Diff {
                    from,
                    to: Some(parse_tag(to).ok_or(USAGE)?),
                }),
                _ => Err(USAGE.into()),
            }
        }
        Some("restore") => {
            const USAGE: &str = "Usage: /checkpoint restore [<tag>] [--hard]";
            let mut hard = false;
            let mut tag = None;
            for word in rest {
                if word == "--hard" {
                    hard = true;
                } else if tag.is_none() {
                    tag = Some(parse_tag(word).ok_or(USAGE)?);
                } else {
                    return Err(USAGE.into());
                }
            }
            Ok(Request::Restore { tag, hard })
        }
        Some("clean") => Ok(Request::Clean),
        Some(other) => Err(format!(
            "Unknown /checkpoint subcommand: {other}. Use init, list, expand, diff, restore or clean."
        )),
    }
}

/// Whether the user turned checkpoints on with `kiro-cli settings
/// chat.enableCheckpoint true`, read from what `initialize` tells Kiro.
pub fn enabled_in(client_meta: &Map<String, Value>) -> bool {
    client_meta
        .get("kiro")
        .and_then(|kiro| kiro.pointer("/settings/checkpoint/enabled"))
        .and_then(Value::as_bool)
        == Some(true)
}

/// Whether a tool of this kind can change the folder, so a checkpoint is
/// kept after it.
pub fn changes_files(kind: ToolKind, has_diffs: bool) -> bool {
    has_diffs
        || matches!(
            kind,
            ToolKind::Edit | ToolKind::Delete | ToolKind::Move | ToolKind::Execute
        )
}

/// One file between two checkpoints, with the lines added and removed, or
/// none for a binary file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    pub path: String,
    pub lines: Option<(usize, usize)>,
}

/// `git diff --numstat -z`: `added\tremoved\tpath\0` for each file, with
/// `-` for both counts of a binary file.
pub fn parse_numstat(output: &str) -> Vec<FileChange> {
    output
        .split('\0')
        .filter_map(|record| {
            let mut fields = record.trim_start_matches('\n').splitn(3, '\t');
            let added = fields.next()?;
            let removed = fields.next()?;
            let path = fields.next().filter(|path| !path.is_empty())?;
            Some(FileChange {
                path: path.to_string(),
                lines: added.parse().ok().zip(removed.parse().ok()),
            })
        })
        .collect()
}

/// `git diff --name-only -z`.
pub fn parse_paths(output: &str) -> Vec<String> {
    output
        .split('\0')
        .map(|path| path.trim_start_matches('\n'))
        .filter(|path| !path.is_empty())
        .map(ToString::to_string)
        .collect()
}

pub fn change_line(change: &FileChange) -> String {
    match change.lines {
        Some((added, removed)) => format!("{} (+{added} −{removed})", change.path),
        None => format!("{} (binary)", change.path),
    }
}

pub fn change_summary(changes: &[FileChange]) -> String {
    let (added, removed) = changes
        .iter()
        .filter_map(|change| change.lines)
        .fold((0, 0), |(added, removed), (more_added, more_removed)| {
            (added + more_added, removed + more_removed)
        });
    match changes.len() {
        0 => "no file changes".into(),
        1 => format!("1 file (+{added} −{removed})"),
        count => format!("{count} files (+{added} −{removed})"),
    }
}

fn plural(count: usize, word: &str) -> String {
    if count == 1 {
        format!("1 {word}")
    } else {
        format!("{count} {word}s")
    }
}

/// `/checkpoint list`: the newest turns first, each with what it changed.
pub fn list_report(turns: &[(usize, SharedString, Vec<FileChange>)], total: usize) -> String {
    let mut lines = vec!["Checkpoints:".to_string()];
    for (turn, prompt, changes) in turns {
        lines.push(format!(
            "[{turn}] {} — {}",
            quote(prompt),
            change_summary(changes)
        ));
    }
    if turns.len() == total {
        lines.push("[0] When checkpoints started".into());
    } else {
        lines.push(format!(
            "… {} older",
            plural(total - turns.len(), "checkpoint")
        ));
    }
    lines.join("\n")
}

/// `/checkpoint expand N`: the tools of turn N that could change files.
pub fn expand_report(turn: usize, tools: &[(SharedString, Vec<FileChange>)]) -> String {
    if tools.is_empty() {
        return format!("[{turn}] ran no tools that change files.");
    }
    tools
        .iter()
        .enumerate()
        .map(|(index, (title, changes))| {
            let changes = if changes.is_empty() {
                "no file changes".to_string()
            } else {
                changes
                    .iter()
                    .map(change_line)
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            format!("[{turn}.{}] {title}: {changes}", index + 1)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `/checkpoint diff`: the files that differ between two checkpoints, or
/// between one and the folder now.
pub fn diff_report(from: Tag, to: Option<Tag>, changes: &[FileChange]) -> String {
    let to = match to {
        Some(to) => format!("[{to}]"),
        None => "now".into(),
    };
    if changes.is_empty() {
        return format!("No file changes between [{from}] and {to}.");
    }
    let lines = changes.iter().map(change_line).collect::<Vec<_>>();
    format!("Changes between [{from}] and {to}:\n{}", lines.join("\n"))
}

/// What a restore did to the folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restored {
    pub put_back: usize,
    pub removed: usize,
    pub kept: usize,
}

pub fn restore_notice(tag: Tag, restored: &Restored) -> String {
    let mut notice = format!(
        "Restored checkpoint [{tag}]: {} put back",
        plural(restored.put_back, "file")
    );
    if restored.removed > 0 {
        notice.push_str(&format!(
            "; removed {} created since",
            plural(restored.removed, "file")
        ));
    }
    if restored.kept > 0 {
        notice.push_str(&format!(
            "; kept {} created since (restore with --hard to remove them)",
            plural(restored.kept, "file")
        ));
    }
    notice
}

/// The shadow repository: its own git folder, with the session's folder as
/// its work tree. Every command goes through one lock, as git's index does.
#[derive(Debug, Clone)]
pub struct Repository {
    pub git_dir: PathBuf,
    pub work_tree: PathBuf,
    lock: Arc<Mutex<()>>,
}

impl Repository {
    pub fn new(git_dir: PathBuf, work_tree: PathBuf) -> Self {
        Self {
            git_dir,
            work_tree,
            lock: Arc::new(Mutex::new(())),
        }
    }

    /// A new repository's folder under `root`, unique to this Flint.
    pub fn new_in(root: &Path, work_tree: PathBuf) -> Self {
        let number = REPOSITORIES.fetch_add(1, Ordering::Relaxed);
        let name = format!("{}-{number}.git", std::process::id());
        Self::new(root.join(name), work_tree)
    }

    /// `git` on the shadow repository. The user's own git settings must not
    /// sign, convert line endings, run hooks or start a file monitor for it.
    pub fn arguments(&self, arguments: &[&str]) -> Vec<String> {
        let git_dir = self.git_dir.to_string_lossy().into_owned();
        let hooks = self.git_dir.join("no-hooks").to_string_lossy().into_owned();
        let mut all = vec![
            "-C".to_string(),
            self.work_tree.to_string_lossy().into_owned(),
            "--git-dir".into(),
            git_dir,
            "--work-tree".into(),
            self.work_tree.to_string_lossy().into_owned(),
        ];
        for setting in [
            "core.autocrlf=false",
            "core.safecrlf=false",
            "core.fsmonitor=false",
            "commit.gpgsign=false",
            "gc.auto=0",
            "user.name=Flint",
            "user.email=flint@localhost",
        ] {
            all.push("-c".into());
            all.push(setting.into());
        }
        all.push("-c".into());
        all.push(format!("core.hooksPath={hooks}"));
        all.extend(arguments.iter().map(ToString::to_string));
        all
    }

    async fn git(&self, cli: &dyn KiroCli, arguments: &[&str]) -> Result<String> {
        let command = arguments.first().copied().unwrap_or_default();
        run_git(cli, command, self.arguments(arguments)).await
    }

    async fn commit(&self, cli: &dyn KiroCli, tag: Tag) -> Result<()> {
        self.git(cli, &["add", "-A"]).await?;
        let message = format!("Checkpoint {tag}");
        self.git(
            cli,
            &[
                "commit",
                "-q",
                "--allow-empty",
                "--no-verify",
                "-m",
                &message,
            ],
        )
        .await?;
        self.git(cli, &["update-ref", &tag.reference(), "HEAD"])
            .await?;
        Ok(())
    }

    /// Makes the repository and keeps checkpoint `0`.
    pub async fn create(&self, cli: &dyn KiroCli) -> Result<()> {
        let _guard = self.lock.lock().await;
        let git_dir = self.git_dir.to_string_lossy().into_owned();
        run_git(
            cli,
            "init",
            vec!["init".into(), "--bare".into(), "-q".into(), git_dir],
        )
        .await?;
        self.commit(cli, Tag::turn(0)).await
    }

    pub async fn snapshot(&self, cli: &dyn KiroCli, tag: Tag) -> Result<()> {
        let _guard = self.lock.lock().await;
        self.commit(cli, tag).await
    }

    /// The files that differ between `from` and `to`, or the folder now.
    pub async fn changes(
        &self,
        cli: &dyn KiroCli,
        from: Tag,
        to: Option<Tag>,
    ) -> Result<Vec<FileChange>> {
        let _guard = self.lock.lock().await;
        let from = from.reference();
        let output = match to {
            Some(to) => {
                self.git(
                    cli,
                    &[
                        "diff",
                        "--numstat",
                        "-z",
                        "--no-renames",
                        &from,
                        &to.reference(),
                    ],
                )
                .await?
            }
            None => {
                self.git(cli, &["add", "-A"]).await?;
                self.git(
                    cli,
                    &["diff", "--cached", "--numstat", "-z", "--no-renames", &from],
                )
                .await?
            }
        };
        Ok(parse_numstat(&output))
    }

    /// Puts the folder back as `tag` had it. Files created since stay
    /// unless `hard`.
    pub async fn restore(&self, cli: &dyn KiroCli, tag: Tag, hard: bool) -> Result<Restored> {
        let _guard = self.lock.lock().await;
        let reference = tag.reference();
        self.git(cli, &["add", "-A"]).await?;
        let changed = parse_paths(
            &self
                .git(
                    cli,
                    &[
                        "diff",
                        "--cached",
                        "--name-only",
                        "-z",
                        "--no-renames",
                        &reference,
                    ],
                )
                .await?,
        );
        let created = parse_paths(
            &self
                .git(
                    cli,
                    &[
                        "diff",
                        "--cached",
                        "--name-only",
                        "-z",
                        "--no-renames",
                        "--diff-filter=A",
                        &reference,
                    ],
                )
                .await?,
        );
        if hard {
            for paths in created.chunks(PATHS_PER_COMMAND) {
                let mut arguments = vec!["rm", "-q", "-f", "--ignore-unmatch", "--"];
                arguments.extend(paths.iter().map(String::as_str));
                self.git(cli, &arguments).await?;
            }
        }
        self.git(cli, &["read-tree", &reference]).await?;
        self.git(cli, &["checkout-index", "-a", "-f"]).await?;
        Ok(Restored {
            put_back: changed.len().saturating_sub(created.len()),
            removed: if hard { created.len() } else { 0 },
            kept: if hard { 0 } else { created.len() },
        })
    }

    pub async fn remove(&self, cli: &dyn KiroCli) -> Result<()> {
        let _guard = self.lock.lock().await;
        cli.remove_directory(self.git_dir.clone()).await
    }
}

async fn run_git(cli: &dyn KiroCli, command: &str, arguments: Vec<String>) -> Result<String> {
    let output = cli.git(arguments).await?;
    if output.success {
        return Ok(output.stdout);
    }
    let reason = output
        .stderr
        .lines()
        .chain(output.stdout.lines())
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("it exited with an error")
        .to_string();
    Err(anyhow!("git {command} failed: {reason}"))
}

/// Whether `directory` is inside a git work tree, where checkpoints start
/// by themselves.
pub async fn is_git_work_tree(cli: &dyn KiroCli, directory: &Path) -> bool {
    let arguments = vec![
        "-C".to_string(),
        directory.to_string_lossy().into_owned(),
        "rev-parse".into(),
        "--is-inside-work-tree".into(),
    ];
    matches!(cli.git(arguments).await, Ok(output) if output.success && output.stdout.trim() == "true")
}

/// One turn the checkpoints know: the message that started it and the
/// tools that could change files, in the order they ran.
#[derive(Debug, Clone, PartialEq)]
pub struct Turn {
    pub prompt: SharedString,
    /// How many messages the transcript showed up to its prompt. Messages
    /// that joined the turn follow, so the turn's number does not tell.
    pub messages: usize,
    pub tools: Vec<SharedString>,
}

/// The session's checkpoints, kept in Kiro's state.
#[derive(Debug, Clone)]
pub struct Checkpoints {
    pub repository: Repository,
    pub turns: Vec<Turn>,
    /// The tools of the running turn kept so far, by id and title.
    pub running_tools: Vec<(SharedString, SharedString)>,
    /// How many user messages the transcript showed when checkpoints
    /// started.
    pub first_message: usize,
}

impl Checkpoints {
    pub fn new(repository: Repository, first_message: usize) -> Self {
        Self {
            repository,
            turns: Vec::new(),
            running_tools: Vec::new(),
            first_message,
        }
    }

    pub fn exists(&self, tag: Tag) -> bool {
        match tag.tool {
            None => tag.turn <= self.turns.len(),
            Some(tool) => match self.turns.get(tag.turn.wrapping_sub(1)) {
                Some(turn) => tool <= turn.tools.len(),
                None => tag.turn == self.turns.len() + 1 && tool <= self.running_tools.len(),
            },
        }
    }

    /// The checkpoint before `tag`: the previous tool of its turn, or the
    /// turn before it.
    pub fn previous(tag: Tag) -> Tag {
        match tag.tool {
            Some(tool) if tool > 1 => Tag {
                turn: tag.turn,
                tool: Some(tool - 1),
            },
            Some(_) => Tag::turn(tag.turn.saturating_sub(1)),
            None => Tag::turn(tag.turn.saturating_sub(1)),
        }
    }
}

pub(in crate::thread) fn user_messages(entries: &[ThreadEntry]) -> usize {
    entries
        .iter()
        .filter(|entry| matches!(entry, ThreadEntry::User { .. }))
        .count()
}

impl AgentThread {
    fn checkpoint_cli(&self) -> Option<Arc<dyn KiroCli>> {
        self.kiro.as_ref()?.cli.as_ref().map(|cli| cli.0.clone())
    }

    /// How many messages came before the running turn, whose files the first
    /// checkpoint may already hold changes of.
    fn user_messages_before_turn(&self) -> usize {
        let turn = self.sent_messages.first().and_then(|sent| sent.entry);
        user_messages(
            turn.and_then(|turn| self.entries.get(..turn))
                .unwrap_or(&self.entries),
        )
    }

    /// Starts checkpoints for a new session when the user turned them on
    /// and the folder is a git repository, as V2 does.
    pub(in crate::thread) fn start_kiro_checkpoints(
        &mut self,
        replayed_messages: usize,
        cx: &mut Context<Self>,
    ) {
        let Some(kiro) = self.kiro.as_ref() else {
            return;
        };
        if !kiro.checkpoints_on_start || kiro.checkpoints.is_some() {
            return;
        }
        let Some(cli) = self.checkpoint_cli() else {
            return;
        };
        let directory = self.directory.clone();
        cx.spawn(async move |this, cx| {
            if is_git_work_tree(cli.as_ref(), &directory).await {
                this.update(cx, |this, cx| {
                    this.create_kiro_checkpoints(replayed_messages, false, cx)
                })
                .log_err();
            }
        })
        .detach();
    }

    /// `first_message` is how many messages the session had before its first
    /// checkpoint.
    fn create_kiro_checkpoints(
        &mut self,
        first_message: usize,
        announce: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(cli) = self.checkpoint_cli() else {
            return;
        };
        let repository = Repository::new_in(&cli.checkpoint_root(), self.directory.clone());
        let Some(kiro) = self.kiro.as_mut() else {
            return;
        };
        if kiro.checkpoints.is_some() {
            return;
        }
        kiro.checkpoints = Some(Checkpoints::new(repository.clone(), first_message));
        cx.spawn(async move |this, cx| {
            let created = repository.create(cli.as_ref()).await;
            this.update(cx, |this, cx| {
                match created {
                    Ok(()) if announce => this.push_notice(
                        "Checkpoints are on: Flint snapshots this folder after every turn. See them with /checkpoint list.",
                        false,
                    ),
                    Ok(()) => {}
                    Err(error) => {
                        if let Some(kiro) = this.kiro.as_mut()
                            && kiro
                                .checkpoints
                                .as_ref()
                                .is_some_and(|checkpoints| checkpoints.repository.git_dir == repository.git_dir)
                        {
                            kiro.checkpoints = None;
                        }
                        this.push_notice(format!("Could not start checkpoints: {error:#}"), true);
                    }
                }
                cx.notify();
            })
            .log_err();
        })
        .detach();
    }

    /// Deletes the checkpoints of a thread that goes away: nothing can reach
    /// them any more.
    pub(in crate::thread) fn remove_kiro_checkpoints(&mut self, cx: &mut App) {
        let Some(cli) = self.checkpoint_cli() else {
            return;
        };
        if let Some(checkpoints) = self.kiro.as_mut().and_then(|kiro| kiro.checkpoints.take()) {
            cx.background_spawn(async move { checkpoints.repository.remove(cli.as_ref()).await })
                .detach_and_log_err(cx);
        }
    }

    fn snapshot_kiro(&mut self, tag: Tag, cx: &mut Context<Self>) {
        let (Some(cli), Some(repository)) = (
            self.checkpoint_cli(),
            self.kiro
                .as_ref()
                .and_then(|kiro| kiro.checkpoints.as_ref())
                .map(|checkpoints| checkpoints.repository.clone()),
        ) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            if let Err(error) = repository.snapshot(cli.as_ref(), tag).await {
                this.update(cx, |this, cx| {
                    this.push_notice(format!("Checkpoint [{tag}] failed: {error:#}"), true);
                    cx.notify();
                })
                .log_err();
            }
        })
        .detach();
    }

    /// Keeps a checkpoint once a tool that can change files finishes.
    pub(in crate::thread) fn note_kiro_tool(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.status.is_running() {
            return;
        }
        let Some(tool) = self.tool(id) else {
            return;
        };
        if !matches!(
            tool.status,
            ToolCallStatus::Completed | ToolCallStatus::Failed
        ) || !changes_files(tool.kind, !tool.diffs.is_empty())
        {
            return;
        }
        let (id, title) = (tool.id.clone(), tool.title.clone());
        let Some(checkpoints) = self
            .kiro
            .as_mut()
            .and_then(|kiro| kiro.checkpoints.as_mut())
        else {
            return;
        };
        if checkpoints
            .running_tools
            .iter()
            .any(|(kept, _)| *kept == id)
        {
            return;
        }
        checkpoints.running_tools.push((id, title));
        let tag = Tag {
            turn: checkpoints.turns.len() + 1,
            tool: Some(checkpoints.running_tools.len()),
        };
        self.snapshot_kiro(tag, cx);
    }

    /// Keeps the checkpoint of the turn that just ended.
    /// `prompt_entry` is where the transcript shows the turn's prompt.
    pub(in crate::thread) fn note_kiro_turn_end(
        &mut self,
        prompt_entry: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let shown = prompt_entry
            .and_then(|entry| self.entries.get(..=entry))
            .unwrap_or(&self.entries);
        let messages = user_messages(shown);
        let prompt = shown
            .iter()
            .rev()
            .find_map(|entry| match entry {
                ThreadEntry::User { text } => Some(text.clone()),
                _ => None,
            })
            .unwrap_or_default();
        let Some(checkpoints) = self
            .kiro
            .as_mut()
            .and_then(|kiro| kiro.checkpoints.as_mut())
        else {
            return;
        };
        let tools = std::mem::take(&mut checkpoints.running_tools)
            .into_iter()
            .map(|(_, title)| title)
            .collect();
        checkpoints.turns.push(Turn {
            prompt,
            messages,
            tools,
        });
        let tag = Tag::turn(checkpoints.turns.len());
        self.snapshot_kiro(tag, cx);
    }

    /// After a switch to another session: a restore keeps its
    /// checkpoints, a failed switch keeps the old ones, and anything else
    /// drops them for the new session's own.
    pub(in crate::thread) fn settle_kiro_checkpoints(
        &mut self,
        succeeded: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(kiro) = self.kiro.as_mut() else {
            return;
        };
        let previous = kiro.previous_checkpoints.take();
        let keep = std::mem::take(&mut kiro.keep_checkpoints);
        if keep || !succeeded {
            if kiro.checkpoints.is_none() {
                kiro.checkpoints = previous;
            }
            return;
        }
        if let (Some(previous), Some(cli)) = (previous, self.checkpoint_cli()) {
            cx.background_spawn(async move { previous.repository.remove(cli.as_ref()).await })
                .detach_and_log_err(cx);
        }
        self.start_kiro_checkpoints(user_messages(&self.entries), cx);
    }

    /// `/checkpoint …`, from the words after it.
    pub(super) fn run_kiro_checkpoint(&mut self, args: &str, cx: &mut Context<Self>) {
        let request = match parse_request(&split_arguments(args)) {
            Ok(request) => request,
            Err(usage) => {
                self.push_notice(usage, true);
                return;
            }
        };
        let Some(cli) = self.checkpoint_cli() else {
            self.push_notice("kiro-cli is not available", true);
            return;
        };
        let checkpoints = self.kiro.as_ref().and_then(|kiro| kiro.checkpoints.clone());
        let checkpoints = match (request.clone(), checkpoints) {
            (Request::Init, Some(_)) => {
                self.push_notice("Checkpoints are already on for this session.", false);
                return;
            }
            (Request::Init, None) => {
                self.create_kiro_checkpoints(self.user_messages_before_turn(), true, cx);
                return;
            }
            (_, None) => {
                self.push_notice(OFF, true);
                return;
            }
            (_, Some(checkpoints)) => checkpoints,
        };
        match request {
            Request::Init => {}
            Request::Clean => {
                if let Some(kiro) = self.kiro.as_mut() {
                    kiro.checkpoints = None;
                }
                cx.spawn(async move |this, cx| {
                    let removed = checkpoints.repository.remove(cli.as_ref()).await;
                    this.update(cx, |this, cx| {
                        match removed {
                            Ok(()) => {
                                this.push_notice("Deleted this session's checkpoints.", false)
                            }
                            Err(error) => this.push_notice(
                                format!("Could not delete the checkpoints: {error:#}"),
                                true,
                            ),
                        }
                        cx.notify();
                    })
                    .log_err();
                })
                .detach();
            }
            Request::List { limit } => {
                self.list_kiro_checkpoints(checkpoints, cli, limit, None, cx)
            }
            Request::Expand(tag) => {
                let Some(turn) = checkpoints.turns.get(tag.turn.wrapping_sub(1)).cloned() else {
                    self.push_notice(format!("No checkpoint [{tag}] with tools to expand."), true);
                    return;
                };
                cx.spawn(async move |this, cx| {
                    let mut tools = Vec::new();
                    let mut failure = None;
                    for (index, title) in turn.tools.iter().enumerate() {
                        let tool = Tag {
                            turn: tag.turn,
                            tool: Some(index + 1),
                        };
                        match checkpoints
                            .repository
                            .changes(cli.as_ref(), Checkpoints::previous(tool), Some(tool))
                            .await
                        {
                            Ok(changes) => tools.push((title.clone(), changes)),
                            Err(error) => {
                                failure = Some(error);
                                break;
                            }
                        }
                    }
                    this.update(cx, |this, cx| {
                        match failure {
                            None => this.push_notice(expand_report(tag.turn, &tools), false),
                            Some(error) => this.push_notice(format!("{error:#}"), true),
                        }
                        cx.notify();
                    })
                    .log_err();
                })
                .detach();
            }
            Request::Diff { from, to } => {
                if let Some(missing) = [Some(from), to]
                    .into_iter()
                    .flatten()
                    .find(|tag| !checkpoints.exists(*tag))
                {
                    self.push_notice(format!("No checkpoint [{missing}]."), true);
                    return;
                }
                cx.spawn(async move |this, cx| {
                    let changes = checkpoints.repository.changes(cli.as_ref(), from, to).await;
                    this.update(cx, |this, cx| {
                        match changes {
                            Ok(changes) => this.push_notice(diff_report(from, to, &changes), false),
                            Err(error) => this.push_notice(format!("{error:#}"), true),
                        }
                        cx.notify();
                    })
                    .log_err();
                })
                .detach();
            }
            Request::Restore { tag: None, .. } => self.list_kiro_checkpoints(
                checkpoints,
                cli,
                None,
                Some("Restore one with /checkpoint restore <tag> [--hard]."),
                cx,
            ),
            Request::Restore {
                tag: Some(tag),
                hard,
            } => self.restore_kiro_checkpoint(checkpoints, cli, tag, hard, cx),
        }
    }

    fn list_kiro_checkpoints(
        &mut self,
        checkpoints: Checkpoints,
        cli: Arc<dyn KiroCli>,
        limit: Option<usize>,
        hint: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        if checkpoints.turns.is_empty() {
            let mut notice = "No checkpoints yet beyond [0], when checkpoints started.".to_string();
            if let Some(hint) = hint {
                notice.push(' ');
                notice.push_str(hint);
            }
            self.push_notice(notice, false);
            return;
        }
        let total = checkpoints.turns.len();
        let shown = limit.unwrap_or(total).min(total);
        cx.spawn(async move |this, cx| {
            let mut turns = Vec::new();
            let mut failure = None;
            for number in (total + 1 - shown..=total).rev() {
                let prompt = checkpoints
                    .turns
                    .get(number - 1)
                    .map(|turn| turn.prompt.clone())
                    .unwrap_or_default();
                match checkpoints
                    .repository
                    .changes(cli.as_ref(), Tag::turn(number - 1), Some(Tag::turn(number)))
                    .await
                {
                    Ok(changes) => turns.push((number, prompt, changes)),
                    Err(error) => {
                        failure = Some(error);
                        break;
                    }
                }
            }
            this.update(cx, |this, cx| {
                match failure {
                    None => {
                        let mut report = list_report(&turns, total);
                        if let Some(hint) = hint {
                            report.push('\n');
                            report.push_str(hint);
                        }
                        this.push_notice(report, false);
                    }
                    Some(error) => this.push_notice(format!("{error:#}"), true),
                }
                cx.notify();
            })
            .log_err();
        })
        .detach();
    }

    /// Puts the folder back as checkpoint `tag` had it, then the
    /// conversation, as a V2 restore unwinds both.
    fn restore_kiro_checkpoint(
        &mut self,
        checkpoints: Checkpoints,
        cli: Arc<dyn KiroCli>,
        tag: Tag,
        hard: bool,
        cx: &mut Context<Self>,
    ) {
        if self.status.is_running() {
            self.push_notice("Stop the running turn before restoring a checkpoint.", true);
            return;
        }
        if !checkpoints.exists(tag) {
            self.push_notice(format!("No checkpoint [{tag}]."), true);
            return;
        }
        language::note_user_restore(self.directory.clone(), cx);
        cx.spawn(async move |this, cx| {
            let restored = checkpoints
                .repository
                .restore(cli.as_ref(), tag, hard)
                .await;
            this.update(cx, |this, cx| {
                match restored {
                    Ok(restored) => this.unwind_kiro_to(tag, restore_notice(tag, &restored), cx),
                    Err(error) => this.push_notice(
                        format!("Could not restore checkpoint [{tag}]: {error:#}"),
                        true,
                    ),
                }
                cx.notify();
            })
            .log_err();
        })
        .detach();
    }

    /// Unwinds the conversation to the end of turn `tag.turn`, keeping the
    /// checkpoints up to there.
    fn unwind_kiro_to(&mut self, tag: Tag, notice: String, cx: &mut Context<Self>) {
        let user_entries: Vec<usize> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| matches!(entry, ThreadEntry::User { .. }))
            .map(|(index, _)| index)
            .collect();
        let Some(kiro) = self.kiro.as_mut() else {
            return;
        };
        let Some(checkpoints) = kiro.checkpoints.as_mut() else {
            return;
        };
        let latest = tag.turn == checkpoints.turns.len();
        checkpoints.turns.truncate(tag.turn);
        checkpoints.running_tools.clear();
        let message = match checkpoints.turns.last() {
            Some(turn) => turn.messages,
            None => checkpoints.first_message,
        };
        if latest {
            self.push_notice(notice, false);
            return;
        }
        let follow_up = FollowUp {
            notice: Some(notice.clone()),
            prompt: None,
        };
        if message == 0 {
            kiro.keep_checkpoints = true;
            kiro.follow_up = Some(follow_up);
            self.new_conversation(cx);
            return;
        }
        match message
            .checked_sub(1)
            .and_then(|index| user_entries.get(index))
            .copied()
        {
            Some(entry_index) if self.can_rewind_kiro(entry_index) => {
                if let Some(kiro) = self.kiro.as_mut() {
                    kiro.keep_checkpoints = true;
                    kiro.follow_up = Some(follow_up);
                }
                self.rewind_kiro(entry_index, cx);
            }
            _ => self.push_notice(
                format!("{notice}. The conversation was kept: Kiro cannot rewind to that turn."),
                false,
            ),
        }
    }
}
