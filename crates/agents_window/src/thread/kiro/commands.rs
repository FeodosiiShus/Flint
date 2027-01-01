//! The Kiro terminal's commands that take more than one extension call:
//! saving and loading chats with `kiro-cli chat _ export-session` and
//! `import-session`, tangents as forks Kiro lists with their parent, MCP
//! sign-ins, the model's fallback and default, agent files, permission
//! policies, powers, memories, workflows and background jobs.
//! Each follows what Kiro's own terminal client (`tui.js`) does over the V3
//! engine; where the terminal runs `kiro-cli` itself, so does Flint.
#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 2980 lines")
)]

use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use anyhow::{Context as _, Result, anyhow};
use chrono::{DateTime, FixedOffset};
use futures::future::{BoxFuture, Either};
use gpui::{BackgroundExecutor, Context, SharedString, Task};
use serde_json::{Map, Value, json};
use util::ResultExt as _;

use super::{KiroTab, permission_presets, text};
use crate::{
    acp::AgentCommand,
    thread::{
        AgentThread, OptionCategory, SessionChange, ThreadEntry, ThreadEvent, sessions::PastSession,
    },
};

/// What Kiro's terminal names the agent that writes workflow recipes.
const WORKFLOW_CREATOR: &str = "wf-workflow-creator";

fn kiro_preset_id(presets: &[(SharedString, SharedString)], typed: &str) -> String {
    let wanted = typed.trim().to_lowercase();
    presets
        .iter()
        .find(|(id, name)| {
            id.as_ref().to_lowercase() == wanted || name.as_ref().to_lowercase() == wanted
        })
        .map(|(id, _)| id.to_string())
        .unwrap_or_else(|| typed.to_string())
}

/// How long `kiro-cli` may take: it reads and writes files, or signs a
/// server out.
pub(crate) const CLI_TIMEOUT: Duration = Duration::from_secs(120);
/// How long `git` may take with a checkpoint of a large folder.
const GIT_TIMEOUT: Duration = Duration::from_secs(600);
pub(in crate::thread) const APPROVE_FOR_ME: &str = "approve-for-me";
const ASK_FOR_APPROVAL: &str = "ask-for-approval";
const MODEL_FALLBACK_SETTING: &str = "krn:::setting/modelFallback/";
/// How much of a message the tangent merge quotes, as the terminal does.
const BRANCH_QUOTE_CHARS: usize = 120;
const MAX_LIST_PAGES: usize = 10;
const AGENT_FILE_EXTENSIONS: [&str; 2] = ["json", "md"];

/// What `kiro-cli` printed and whether it succeeded.
#[derive(Debug, Clone, PartialEq)]
pub struct CliOutput {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

/// The `kiro-cli` program and the files Kiro's terminal reads and writes
/// beside the agent. Tests replace it.
pub trait KiroCli: Send + Sync {
    fn run(&self, arguments: Vec<String>) -> BoxFuture<'static, Result<CliOutput>>;
    fn read_file(&self, path: PathBuf) -> BoxFuture<'static, Result<String>>;
    /// Writes `text` to `path`; with `create_new`, only when nothing is
    /// there yet.
    fn write_file(
        &self,
        path: PathBuf,
        text: String,
        create_new: bool,
    ) -> BoxFuture<'static, Result<()>>;
    #[allow(dead_code)]
    fn remove_file(&self, path: PathBuf) -> BoxFuture<'static, Result<()>>;
    fn remove_directory(&self, path: PathBuf) -> BoxFuture<'static, Result<()>>;
    /// The folder `~` stands for in typed paths and agent folders.
    fn home(&self) -> PathBuf;
    /// Runs `git`, which keeps checkpoints in a shadow repository.
    fn git(&self, arguments: Vec<String>) -> BoxFuture<'static, Result<CliOutput>>;
    /// Where the shadow repositories of checkpoints go.
    fn checkpoint_root(&self) -> PathBuf;
}

pub struct ProcessKiroCli {
    program: PathBuf,
    environment: Vec<(String, String)>,
    directory: PathBuf,
    executor: BackgroundExecutor,
}

impl ProcessKiroCli {
    pub fn new(command: &AgentCommand, directory: &Path, executor: BackgroundExecutor) -> Self {
        Self {
            program: command.program.clone(),
            environment: command.environment.clone(),
            directory: directory.to_path_buf(),
            executor,
        }
    }

    pub fn run_within(
        &self,
        arguments: &[String],
        limit: Duration,
    ) -> BoxFuture<'static, Result<CliOutput>> {
        let mut command = util::command::new_command(&self.program);
        command
            .args(arguments)
            .envs(self.environment.iter().cloned())
            .current_dir(&self.directory);
        self.output_of(command, limit)
    }

    /// Runs `command` to its end, and ends it when that takes too long or no
    /// one waits for it any more.
    fn output_of(
        &self,
        mut command: util::command::Command,
        limit: Duration,
    ) -> BoxFuture<'static, Result<CliOutput>> {
        let timeout = self.executor.timer(limit);
        Box::pin(async move {
            let program = command.get_program().to_string_lossy().into_owned();
            command.kill_on_drop(true);
            let output = std::pin::pin!(command.output());
            let output = match futures::future::select(output, timeout).await {
                Either::Left((output, _)) => {
                    output.with_context(|| format!("running {program}"))?
                }
                Either::Right(_) => {
                    return Err(anyhow!(
                        "{program} did not finish within {} seconds",
                        limit.as_secs()
                    ));
                }
            };
            Ok(CliOutput {
                success: output.status.success(),
                stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            })
        })
    }
}

impl KiroCli for ProcessKiroCli {
    fn run(&self, arguments: Vec<String>) -> BoxFuture<'static, Result<CliOutput>> {
        self.run_within(&arguments, CLI_TIMEOUT)
    }

    fn read_file(&self, path: PathBuf) -> BoxFuture<'static, Result<String>> {
        Box::pin(async move {
            smol::fs::read_to_string(&path)
                .await
                .with_context(|| format!("reading {}", path.display()))
        })
    }

    fn write_file(
        &self,
        path: PathBuf,
        text: String,
        create_new: bool,
    ) -> BoxFuture<'static, Result<()>> {
        Box::pin(smol::unblock(move || {
            use std::io::Write as _;
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)
                    .with_context(|| format!("creating {}", parent.display()))?;
            }
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .create_new(create_new)
                .truncate(true)
                .open(&path)
                .with_context(|| format!("writing {}", path.display()))?;
            file.write_all(text.as_bytes())
                .with_context(|| format!("writing {}", path.display()))
        }))
    }

    fn remove_file(&self, path: PathBuf) -> BoxFuture<'static, Result<()>> {
        Box::pin(async move {
            smol::fs::remove_file(&path)
                .await
                .with_context(|| format!("removing {}", path.display()))
        })
    }

    fn remove_directory(&self, path: PathBuf) -> BoxFuture<'static, Result<()>> {
        Box::pin(async move {
            smol::fs::remove_dir_all(&path)
                .await
                .with_context(|| format!("removing {}", path.display()))
        })
    }

    fn home(&self) -> PathBuf {
        util::paths::home_dir().clone()
    }

    fn git(&self, arguments: Vec<String>) -> BoxFuture<'static, Result<CliOutput>> {
        // The shadow repository is named on the command line; git's own
        // variables from Flint's environment would point it elsewhere.
        let mut command = util::command::new_command("git");
        command
            .args(&arguments)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE");
        self.output_of(command, GIT_TIMEOUT)
    }

    fn checkpoint_root(&self) -> PathBuf {
        std::env::temp_dir().join("flint-kiro-checkpoints")
    }
}

/// What a switch to another session does once it is shown: a notice, and
/// a prompt to send there.
#[derive(Debug, Clone, PartialEq)]
pub struct FollowUp {
    pub notice: Option<String>,
    /// What the transcript shows, and what is sent.
    pub prompt: Option<(SharedString, String)>,
}

/// A `/tangent merge` waiting for its summary turn to end.
#[derive(Debug, Clone, PartialEq)]
pub struct Merge {
    /// The transcript entry of the summary request.
    pub request_entry: usize,
    pub destination: KiroSession,
    pub source_label: String,
    pub branch: Option<String>,
}

/// One of Kiro's stored sessions with the family `session/list` gives it.
#[derive(Debug, Clone, PartialEq)]
pub struct KiroSession {
    pub id: SharedString,
    pub title: SharedString,
    pub parent: Option<SharedString>,
    pub created_at: Option<SharedString>,
    pub updated_at: Option<SharedString>,
}

/// A background job Kiro reports with `_kiro/job/update`.
#[derive(Debug, Clone, PartialEq)]
pub struct Job {
    pub id: SharedString,
    pub kind: SharedString,
    pub description: SharedString,
    pub status: SharedString,
}

/// How the summary turn of a merge ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnOutcome {
    Finished,
    Cancelled,
    Failed,
}

/// The sessions `session/list` returned, as Kiro's terminal reads them.
pub fn parse_sessions(response: &Value) -> Vec<KiroSession> {
    response
        .get("sessions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|session| {
            let kiro = session.pointer("/_meta/kiro");
            let id = text(session, "sessionId")?;
            Some(KiroSession {
                title: text(session, "title")
                    .unwrap_or_else(|| SharedString::from(id.chars().take(8).collect::<String>())),
                parent: kiro.and_then(|kiro| text(kiro, "parentSessionId")),
                created_at: kiro.and_then(|kiro| text(kiro, "createdAt")),
                updated_at: text(session, "updatedAt"),
                id,
            })
        })
        .collect()
}

fn session<'a>(sessions: &'a [KiroSession], id: &str) -> Option<&'a KiroSession> {
    sessions.iter().find(|session| session.id == id)
}

/// The session `id` descends from, following parents Kiro still lists.
pub fn root_of<'a>(sessions: &'a [KiroSession], id: &str) -> Option<&'a KiroSession> {
    let mut current = session(sessions, id)?;
    for _ in 0..100 {
        match current
            .parent
            .as_ref()
            .and_then(|parent| session(sessions, parent))
        {
            Some(parent) => current = parent,
            None => return Some(current),
        }
    }
    None
}

fn parent_of<'a>(sessions: &'a [KiroSession], id: &str) -> Option<&'a KiroSession> {
    session(sessions, session(sessions, id)?.parent.as_ref()?)
}

fn children<'a>(sessions: &'a [KiroSession], id: &str) -> Vec<&'a KiroSession> {
    sessions
        .iter()
        .filter(|session| session.parent.as_deref() == Some(id))
        .collect()
}

/// The sessions of `current`'s family, root first, each with its depth.
fn family<'a>(sessions: &'a [KiroSession], current: &str) -> Vec<(usize, &'a KiroSession)> {
    let Some(root) = root_of(sessions, current) else {
        return Vec::new();
    };
    let mut family = Vec::new();
    let mut stack = vec![(0, root)];
    while let Some((depth, session)) = stack.pop() {
        if family.len() > sessions.len() {
            break;
        }
        family.push((depth, session));
        for child in children(sessions, &session.id).into_iter().rev() {
            stack.push((depth + 1, child));
        }
    }
    family
}

/// The tangent of `current`'s family named `name`; the root goes by "root".
pub fn find_in_family<'a>(
    sessions: &'a [KiroSession],
    current: &str,
    name: &str,
) -> Option<&'a KiroSession> {
    let name = name.to_lowercase();
    family(sessions, current)
        .into_iter()
        .find(|(depth, session)| {
            let title = if *depth == 0 {
                "root".to_string()
            } else {
                session.title.to_lowercase()
            };
            title == name
        })
        .map(|(_, session)| session)
}

/// `/tangent ls`: the family as a tree, the way the terminal draws it.
pub fn tangent_tree(sessions: &[KiroSession], current: &str) -> Vec<String> {
    let family = family(sessions, current);
    let mut lines = Vec::new();
    for (index, (depth, session)) in family.iter().enumerate() {
        let title = if *depth == 0 {
            "root".to_string()
        } else {
            session.title.to_string()
        };
        let mut prefix = String::new();
        for level in 1..*depth {
            let continues = family[index + 1..]
                .iter()
                .take_while(|(later, _)| *later >= level)
                .any(|(later, _)| *later == level);
            prefix.push_str(if continues { "│  " } else { "   " });
        }
        if *depth > 0 {
            let last = !family[index + 1..]
                .iter()
                .take_while(|(later, _)| *later >= *depth)
                .any(|(later, _)| later == depth);
            prefix.push_str(if last { "└─ " } else { "├─ " });
        }
        let marker = if session.id == current {
            " [current]"
        } else {
            ""
        };
        lines.push(format!("{prefix}{title}{marker}"));
    }
    lines
}

/// The first `tangent-N` no session of the family is called yet.
pub fn next_tangent_name(sessions: &[KiroSession], current: &str) -> String {
    (1..)
        .map(|number| format!("tangent-{number}"))
        .find(|name| find_in_family(sessions, current, name).is_none())
        .unwrap_or_else(|| "tangent".to_string())
}

fn parse_time(text: &str) -> Option<DateTime<FixedOffset>> {
    DateTime::parse_from_rfc3339(text).ok()
}

/// A message as the merge quotes it: on one line, cut at 120 characters.
pub fn quote(message: &str) -> String {
    let collapsed = message.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= BRANCH_QUOTE_CHARS {
        collapsed
    } else {
        format!(
            "{}…",
            collapsed
                .chars()
                .take(BRANCH_QUOTE_CHARS)
                .collect::<String>()
        )
    }
}

/// What the summary turn of a merge asks, word for word as the terminal.
pub fn merge_summary_prompt(branch: Option<&str>, is_tangent: bool) -> String {
    let start = match branch {
        Some(branch) => format!(
            "This side conversation branched from a main conversation after the message: \"{branch}\". Summarize ONLY what was explored after that branch point"
        ),
        None => format!(
            "Summarize what this {} explored",
            if is_tangent {
                "side conversation"
            } else {
                "conversation"
            }
        ),
    };
    format!(
        "{start}: state the key findings, decisions, and conclusions as a self-contained summary that can be merged into another conversation. Reply with the summary text only — no preamble, no tools."
    )
}

fn source_label(title: &str, is_tangent: bool) -> String {
    if is_tangent {
        format!("tangent \"{title}\"")
    } else {
        "the root session".to_string()
    }
}

/// The data of a `kiro-cli chat _ …` answer of `kind`, or its error.
pub fn chat_subcommand_data(output: &CliOutput, kind: &str) -> Result<Value> {
    let answer = output
        .stdout
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str::<Value>(line.trim()).ok())
        .filter(|answer| answer.get("kind").is_some());
    let Some(answer) = answer else {
        let reason = output
            .stderr
            .lines()
            .chain(output.stdout.lines())
            .find(|line| !line.trim().is_empty())
            .unwrap_or("kiro-cli printed no answer")
            .trim()
            .to_string();
        return Err(anyhow!(reason));
    };
    let data = answer.get("data").cloned().unwrap_or(Value::Null);
    match answer.get("kind").and_then(Value::as_str) {
        Some("error") => Err(anyhow!(
            text(&data, "message")
                .map(|message| message.to_string())
                .unwrap_or_else(|| "kiro-cli failed".to_string())
        )),
        Some(found) if found == kind => Ok(data),
        found => Err(anyhow!(
            "Unexpected response kind from kiro-cli: {}",
            found.unwrap_or("none")
        )),
    }
}

/// A plain `kiro-cli` command's answer: its output, or why it failed.
fn plain_output(output: Result<CliOutput>) -> Result<String> {
    let output = output?;
    let stdout = output.stdout.trim().to_string();
    if output.success {
        return Ok(stdout);
    }
    let reason = output
        .stderr
        .lines()
        .chain(output.stdout.lines())
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("kiro-cli failed")
        .to_string();
    Err(anyhow!(reason))
}

/// Splits arguments on spaces, keeping quoted parts together.
pub fn split_arguments(args: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut open_quote: Option<char> = None;
    let mut has_word = false;
    for (index, character) in args.char_indices() {
        match open_quote {
            Some(open) if character == open => open_quote = None,
            Some(_) => current.push(character),
            // An apostrophe, as in `user's`. After a closing quote it opens the next one.
            None if character == '\''
                && args
                    .get(..index)
                    .is_some_and(|typed| typed.ends_with(char::is_alphanumeric)) =>
            {
                current.push(character);
            }
            None if character == '"' || character == '\'' => {
                open_quote = Some(character);
                has_word = true;
            }
            None if character.is_whitespace() => {
                if has_word {
                    words.push(std::mem::take(&mut current));
                    has_word = false;
                }
            }
            None => {
                current.push(character);
                has_word = true;
            }
        }
    }
    if has_word {
        words.push(current);
    }
    words
}

/// A path as typed: `~` is the home folder, a relative one is in `base`.
pub fn resolve_path(typed: &str, base: &Path, home: &Path) -> PathBuf {
    let path = if typed == "~" {
        home.to_path_buf()
    } else if let Some(rest) = typed.strip_prefix("~/") {
        home.join(rest)
    } else {
        PathBuf::from(typed)
    };
    if path.is_absolute() {
        path
    } else {
        base.join(path)
    }
}

/// The folders Kiro reads agents from: the workspace's, then the user's.
fn agent_directories(directory: &Path, home: &Path) -> [PathBuf; 2] {
    [
        directory.join(".kiro").join("agents"),
        home.join(".kiro").join("agents"),
    ]
}

fn agent_candidates(name: &str, directory: &Path, home: &Path) -> Vec<PathBuf> {
    agent_directories(directory, home)
        .into_iter()
        .flat_map(|folder| {
            AGENT_FILE_EXTENSIONS
                .iter()
                .map(move |extension| folder.join(format!("{name}.{extension}")))
        })
        .collect()
}

/// The first of `paths` that can be read, with its text.
async fn first_readable(cli: &Arc<dyn KiroCli>, paths: Vec<PathBuf>) -> Option<(PathBuf, String)> {
    for path in paths {
        if let Ok(text) = cli.read_file(path.clone()).await {
            return Some((path, text));
        }
    }
    None
}

/// A copy of an agent file named `name`: a JSON agent gets the new name,
/// a Markdown one has it in its front matter.
fn renamed_agent(path: &Path, text: &str, name: &str) -> Result<String> {
    if path.extension().and_then(|extension| extension.to_str()) == Some("md") {
        let Some(rest) = text.strip_prefix("---") else {
            return Ok(text.to_string());
        };
        let Some((front, body)) = rest.split_once("\n---") else {
            return Ok(text.to_string());
        };
        let front = front
            .lines()
            .map(|line| {
                if line.starts_with("name:") {
                    format!("name: {name}")
                } else {
                    line.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        return Ok(format!("---{front}\n---{body}"));
    }
    let mut config: Value = serde_json::from_str(text)?;
    let Some(object) = config.as_object_mut() else {
        return Err(anyhow!(
            "Agent config at {} is not a JSON object",
            path.display()
        ));
    };
    object.insert("name".into(), json!(name));
    Ok(format!("{}\n", serde_json::to_string_pretty(&config)?))
}

/// `/spawn`'s task and the `--name` given to its session.
pub fn spawn_arguments(args: &str) -> (String, Option<String>) {
    let mut words = split_arguments(args).into_iter();
    let mut name = None;
    let mut task = Vec::new();
    while let Some(word) = words.next() {
        match (word.as_str(), name.is_none()) {
            ("--name", true) => match words.next() {
                Some(value) => name = Some(value),
                None => task.push(word),
            },
            _ => task.push(word),
        }
    }
    (task.join(" "), name)
}

/// What `/powers` hands `kiro-cli powers`: a power to install from a
/// folder is a path, resolved as typed; anything else is a name.
pub fn power_target(subcommand: &str, typed: &str, directory: &Path, home: &Path) -> String {
    let is_path = typed.starts_with('.') || typed.starts_with('~') || typed.contains('/');
    if subcommand == "install" && is_path {
        resolve_path(typed, directory, home)
            .to_string_lossy()
            .into_owned()
    } else {
        typed.to_string()
    }
}

/// `/workflow run`'s inputs: `--name value` pairs, the rest as `prompt`.
pub fn workflow_inputs(words: &[String]) -> Map<String, Value> {
    let mut inputs = Map::new();
    let mut rest = Vec::new();
    let mut index = 0;
    while index < words.len() {
        let word = &words[index];
        if let Some(flag) = word.strip_prefix("--").filter(|flag| {
            flag.chars()
                .next()
                .is_some_and(|first| first.is_ascii_alphabetic())
        }) {
            let (name, value) = match flag.split_once('=') {
                Some((name, value)) => (name.to_string(), Some(value.to_string())),
                None => (flag.to_string(), None),
            };
            let value = match value {
                Some(value) => value,
                None => match words.get(index + 1) {
                    Some(next) if !next.starts_with("--") => {
                        index += 1;
                        next.clone()
                    }
                    _ => String::new(),
                },
            };
            inputs.insert(name, json!(value));
        } else {
            rest.push(word.clone());
        }
        index += 1;
    }
    if !rest.is_empty() && !inputs.contains_key("prompt") {
        inputs.insert("prompt".into(), json!(rest.join(" ")));
    }
    inputs
}

/// The runs `_kiro/workflow/list` returned, each as one line; with
/// `failed_only`, only those `/workflow retry` can retry.
pub fn workflow_runs(response: &Value, failed_only: bool) -> Vec<String> {
    response
        .get("runs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|run| {
            !failed_only || matches!(text(run, "status").as_deref(), Some("failed" | "aborted"))
        })
        .filter_map(|run| {
            let id = text(run, "workflowId")?;
            let name = text(run, "workflowName")
                .or_else(|| text(run, "name"))
                .unwrap_or_default();
            let status = text(run, "status").unwrap_or_default();
            let steps = match (
                run.get("stepsCompleted").and_then(Value::as_u64),
                run.get("stepsTotal").and_then(Value::as_u64),
            ) {
                (Some(done), Some(total)) => format!(" ({done}/{total} steps)"),
                _ => String::new(),
            };
            Some(format!("{name} — {status}{steps} · {id}"))
        })
        .collect()
}

/// The recipes `_kiro/workflow/listRecipes` returned, each with the inputs
/// it takes and what it does, or why it cannot run.
pub fn recipe_lines(recipes: &[Value]) -> Vec<String> {
    recipes
        .iter()
        .filter_map(|recipe| {
            let name = text(recipe, "name")?;
            let inputs = recipe
                .get("inputs")
                .and_then(Value::as_object)
                .map(|inputs| {
                    inputs
                        .keys()
                        .map(|input| format!(" --{input} …"))
                        .collect::<String>()
                })
                .unwrap_or_default();
            let about = text(recipe, "validationError")
                .map(|problem| format!("invalid: {problem}"))
                .or_else(|| text(recipe, "description").map(|about| about.to_string()))
                .unwrap_or_default();
            Some(if about.is_empty() {
                format!("{name}{inputs}")
            } else {
                format!("{name}{inputs} — {about}")
            })
        })
        .collect()
}

/// The recipe `/workflow run` names, by its name or its source.
pub fn find_recipe<'a>(recipes: &'a [Value], name: &str) -> Option<&'a Value> {
    let bundled = format!("bundled://{name}");
    recipes.iter().find(|recipe| {
        let source = text(recipe, "source");
        text(recipe, "name").as_deref() == Some(name)
            || source.as_deref() == Some(name)
            || source.as_deref() == Some(bundled.as_str())
    })
}

/// A `_kiro/memory/get` answer as the title, summary and content.
pub fn memory_text(response: &Value) -> String {
    let Some(memory) = response.get("memory") else {
        return "Kiro returned no memory.".into();
    };
    let parts = ["title", "summary", "content"]
        .into_iter()
        .filter_map(|key| text(memory, key))
        .map(|part| part.to_string())
        .collect::<Vec<_>>();
    if parts.is_empty() {
        "The memory is empty.".into()
    } else {
        parts.join("\n")
    }
}

/// A `_kiro/memory/list` answer, one line a memory, with its id for
/// `/memories show`, `edit` and `delete`.
pub fn memory_lines(response: &Value) -> Vec<String> {
    response
        .get("memories")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|memory| {
            let title = text(memory, "title").or_else(|| text(memory, "content"))?;
            let detail = [text(memory, "summary"), text(memory, "id")]
                .into_iter()
                .flatten()
                .filter(|part| !part.is_empty() && *part != title)
                .map(|part| part.to_string())
                .collect::<Vec<_>>()
                .join(" · ");
            Some(if detail.is_empty() {
                format!("• {title}")
            } else {
                format!("• {title} — {detail}")
            })
        })
        .collect()
}

/// Whether the approve-for-me preset is on in a store of permissions and takes effect.
pub fn has_approve_for_me(store: &Value) -> bool {
    store
        .pointer("/read/presets")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .any(|preset| {
            text(preset, "id").as_deref() == Some(APPROVE_FOR_ME)
                && text(preset, "status").as_deref() == Some("applies")
        })
}

/// Whether a `_kiro/permissions/presets/stores` answer has the
/// approve-for-me preset on in any store.
pub fn approves_for_me(response: &Value) -> bool {
    response
        .get("stores")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|store| store.pointer("/read/presets").and_then(Value::as_array))
        .flatten()
        .any(|preset| text(preset, "id").as_deref() == Some(APPROVE_FOR_ME))
}

/// The fallback a `_kiro/configuration/getState` answer has for the
/// setting `krn`.
pub fn model_fallback(state: &Value, krn: &str) -> Option<String> {
    state
        .get("settings")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|entry| text(entry, "krn").as_deref() == Some(krn))
        .and_then(|entry| entry.get("value"))
        .and_then(Value::as_array)
        .and_then(|values| values.first())
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// A `_kiro/job/update`'s job.
pub fn parse_job(params: &Value) -> Option<Job> {
    Some(Job {
        id: text(params, "id")?,
        kind: text(params, "kind").unwrap_or_else(|| "shell".into()),
        description: text(params, "description").unwrap_or_default(),
        status: text(params, "status").unwrap_or_else(|| "running".into()),
    })
}

/// What the transcript says when a background job ends.
pub fn job_ended_notice(job: &Job) -> Option<(String, bool)> {
    if job.status == "running" {
        return None;
    }
    let status = job.status.replace('_', " ");
    let message = if job.description.is_empty() {
        format!("Background {} job {status}", job.kind)
    } else {
        format!("Background job {} {status}", job.description)
    };
    Some((
        message,
        matches!(job.status.as_ref(), "failed" | "timed_out"),
    ))
}

/// `/jobs`: the session's background jobs, one a line.
pub fn jobs_report(jobs: &[Job]) -> String {
    if jobs.is_empty() {
        return "No background jobs in this session.".into();
    }
    let lines = jobs
        .iter()
        .map(|job| {
            format!(
                "{} {} — {} · {}",
                job.kind,
                job.description,
                job.status.replace('_', " "),
                job.id
            )
        })
        .collect::<Vec<_>>();
    format!("Background jobs:\n{}", lines.join("\n"))
}

/// A `_kiro/job/output` answer: the lines the job printed.
pub fn job_output(response: &Value) -> String {
    let lines = response
        .get("lines")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>();
    if lines.is_empty() {
        "The job printed nothing yet.".into()
    } else {
        lines.join("\n")
    }
}

/// A `_kiro/job/cancel` answer: how many of the jobs were still running.
pub fn cancelled_jobs(response: &Value) -> String {
    let running = response
        .get("jobs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|job| job.get("wasRunning").and_then(Value::as_bool) == Some(true))
        .count();
    format!(
        "Cancelled {running} running job{}",
        if running == 1 { "" } else { "s" }
    )
}

/// What a `_kiro/job/moveToBackground` outcome means.
pub fn background_outcome(outcome: Option<&str>) -> (&'static str, bool) {
    match outcome {
        Some("moved") => ("Moved to the background", false),
        Some("ended") => ("The command already ended", false),
        Some("move_failed") => ("Moving to the background failed", true),
        _ => ("This tool call cannot move to the background", true),
    }
}

/// What `/workflow new` asks, word for word as Kiro's terminal.
pub fn workflow_new_prompt(description: &str) -> String {
    [
        format!("Create a reusable workflow recipe for this goal: {description}"),
        String::new(),
        format!("Your FIRST action must be delegating to the `{WORKFLOW_CREATOR}`"),
        "agent — do not investigate the codebase, plan the workflow yourself, or".into(),
        "write anything before delegating. It owns the workflow schema. Pass it".into(),
        "the goal verbatim (plus any context I gave above) and these".into(),
        "instructions: author the workflow, validate it with".into(),
        "save_workflow_definition, then return the complete validated workflow".into(),
        "JSON as the final response — the JSON itself, not just a `generated://`".into(),
        "reference, because the caller cannot read server-side references.".into(),
        "Declare any inputs the recipe needs in its `inputs` block, and pass".into(),
        "step data through `{{...}}` references in each step `prompt` — there".into(),
        "is no step-level `input` field.".into(),
        String::new(),
        "When the delegation returns, write the returned JSON verbatim to".into(),
        "`.kiro/workflows/<name>.workflow.json` in the workspace (kebab-case".into(),
        "`<name>` from the workflow's `name` field). It is already validated —".into(),
        "do not edit, reformat, or re-validate it.".into(),
        String::new(),
        format!("If `{WORKFLOW_CREATOR}` is unavailable, do not author the"),
        "definition yourself: nothing else in this session can validate it.".into(),
        "Tell me workflows cannot be created in this session and stop.".into(),
        String::new(),
        "End with one short sentence naming the recipe and that I can launch it".into(),
        "with `/workflow run <name>`.".into(),
    ]
    .join("\n")
}

impl AgentThread {
    #[cfg(test)]
    pub fn set_kiro_cli(&mut self, cli: Arc<dyn KiroCli>) {
        if let Some(kiro) = self.kiro.as_mut() {
            kiro.cli = Some(super::CliHandle(cli));
        }
    }

    pub fn agent_command(&self) -> &AgentCommand {
        &self.agent_command
    }

    /// Names a session `/spawn --name` started.
    pub fn name_spawned_session(&mut self, title: SharedString, cx: &mut Context<Self>) {
        self.title = title;
        self.mark_agent_title();
        cx.emit(ThreadEvent::TitleChanged);
        cx.notify();
    }

    fn kiro_cli(&self) -> Option<Arc<dyn KiroCli>> {
        self.kiro.as_ref()?.cli.as_ref().map(|cli| cli.0.clone())
    }

    fn home(&self) -> PathBuf {
        match self.kiro_cli() {
            Some(cli) => cli.home(),
            None => util::paths::home_dir().clone(),
        }
    }

    /// Runs `kiro-cli` and hands its answer to `then`.
    fn run_kiro_cli(
        &self,
        arguments: Vec<String>,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Result<CliOutput>, &mut Context<Self>) + 'static,
    ) {
        let output = match self.kiro_cli() {
            Some(cli) => cli.run(arguments),
            None => Box::pin(futures::future::ready(Err(anyhow!(
                "kiro-cli is not available"
            )))),
        };
        cx.spawn(async move |this, cx| {
            let output = output.await;
            this.update(cx, |this, cx| {
                then(this, output, cx);
                cx.notify();
            })
            .log_err();
        })
        .detach();
    }

    /// Like `kiro_run`, with the error kept for the caller to word.
    fn kiro_request(
        &self,
        method: &'static str,
        params: Value,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Result<Value>, &mut Context<Self>) + 'static,
    ) {
        let params = match params {
            Value::Object(params) => params,
            _ => Map::new(),
        };
        let call = self.kiro_call(method, params, cx);
        cx.spawn(async move |this, cx| {
            let result = call.await;
            this.update(cx, |this, cx| {
                then(this, result, cx);
                cx.notify();
            })
            .log_err();
        })
        .detach();
    }

    fn require_kiro_session(&mut self) -> Option<SharedString> {
        match self.session_id() {
            Some(id) => Some(id.to_string().into()),
            None => {
                self.push_notice("No active session", true);
                None
            }
        }
    }

    /// Shows the session `id`, then does `follow_up` there.
    fn switch_kiro_session(
        &mut self,
        id: SharedString,
        title: Option<SharedString>,
        follow_up: FollowUp,
        cx: &mut Context<Self>,
    ) {
        if self.status.is_running() {
            self.push_notice("Stop the running turn before switching sessions.", true);
            return;
        }
        if !self.can_resume() || self.connection.is_none() {
            self.push_notice("Kiro cannot load sessions in this connection.", true);
            return;
        }
        if self.shows_running_session(&id, cx) {
            return;
        }
        if let Some(kiro) = self.kiro.as_mut() {
            kiro.follow_up = Some(follow_up);
        }
        self.resume_session(
            PastSession {
                id,
                cwd: self.directory.clone(),
                title,
                updated_at: None,
            },
            cx,
        );
    }

    /// Does what a switch asked for once the new session shows, or drops
    /// it when the switch failed.
    pub(in crate::thread) fn finish_kiro_switch(
        &mut self,
        succeeded: bool,
        cx: &mut Context<Self>,
    ) {
        self.settle_kiro_checkpoints(succeeded, cx);
        let Some(follow_up) = self.kiro.as_mut().and_then(|kiro| kiro.follow_up.take()) else {
            return;
        };
        if !succeeded {
            return;
        }
        if let Some(notice) = follow_up.notice {
            self.push_notice(notice, false);
        }
        if let Some((display, prompt)) = follow_up.prompt {
            self.push_user_entry(display);
            self.run_turn(prompt.into(), cx);
        }
        cx.notify();
    }

    /// `/chat [new [prompt] | save [--force] <path> | load <path> | <id>]`.
    pub(super) fn run_kiro_chat(&mut self, args: &str, cx: &mut Context<Self>) {
        let (subcommand, rest) = args.split_once(char::is_whitespace).unwrap_or((args, ""));
        let rest = rest.trim();
        match subcommand {
            "" => self.open_kiro_tab(KiroTab::Rewind, cx),
            "new" => {
                if self.status.is_running() {
                    self.new_conversation(cx);
                    return;
                }
                if self.connection.is_none() {
                    self.push_notice("The session has not started.", true);
                    return;
                }
                if let Some(kiro) = self.kiro.as_mut() {
                    kiro.follow_up = Some(FollowUp {
                        notice: Some("New conversation started. Use /chat to switch back.".into()),
                        prompt: (!rest.is_empty())
                            .then(|| (SharedString::from(rest.to_string()), rest.to_string())),
                    });
                }
                self.new_conversation(cx);
            }
            "save" => self.save_kiro_chat(rest, cx),
            "load" => self.load_kiro_chat(rest, cx),
            id => self.load_kiro_session(id.to_string(), format!("Loaded session {id}"), cx),
        }
    }

    fn save_kiro_chat(&mut self, args: &str, cx: &mut Context<Self>) {
        let mut force = false;
        let mut words = Vec::new();
        for word in split_arguments(args) {
            if word == "--force" || word == "-f" {
                force = true;
            } else {
                words.push(word);
            }
        }
        let typed = words.join(" ");
        if typed.is_empty() {
            self.push_notice("Usage: /chat save [--force] <path>", true);
            return;
        }
        let Some(session_id) = self.session_id().map(str::to_string) else {
            self.push_notice("No active session to save", true);
            return;
        };
        let out = resolve_path(&typed, &self.directory, &self.home());
        let mut arguments = vec![
            "chat".to_string(),
            "_".into(),
            "export-session".into(),
            "--id".into(),
            session_id,
            "--cwd".into(),
            self.directory.to_string_lossy().into_owned(),
            "--out".into(),
            out.to_string_lossy().into_owned(),
        ];
        if force {
            arguments.push("--force".into());
        }
        self.run_kiro_cli(arguments, cx, |this, output, _| {
            match output.and_then(|output| chat_subcommand_data(&output, "exportSession")) {
                Ok(data) => {
                    let path = text(&data, "path").unwrap_or_default();
                    let zip = Path::new(path.as_ref())
                        .extension()
                        .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"));
                    this.push_notice(
                        if zip {
                            format!("Saved session to {path}")
                        } else {
                            format!("Saved session to {path} (zip archive)")
                        },
                        false,
                    );
                }
                Err(error) => this.push_notice(format!("{error:#}"), true),
            }
        });
    }

    fn load_kiro_chat(&mut self, args: &str, cx: &mut Context<Self>) {
        let typed = split_arguments(args).join(" ");
        if typed.is_empty() {
            self.push_notice("Usage: /chat load <path>", true);
            return;
        }
        let archive = resolve_path(&typed, &self.directory, &self.home());
        let arguments = vec![
            "chat".to_string(),
            "_".into(),
            "import-session".into(),
            "--archive".into(),
            archive.to_string_lossy().into_owned(),
            "--cwd".into(),
            self.directory.to_string_lossy().into_owned(),
        ];
        self.run_kiro_cli(arguments, cx, move |this, output, cx| {
            match output.and_then(|output| chat_subcommand_data(&output, "importSession")) {
                Ok(data) => {
                    let path = text(&data, "path").unwrap_or_default();
                    match Path::new(path.as_ref())
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                    {
                        Some(id) => {
                            this.load_kiro_session(id, format!("Loaded session from {typed}"), cx)
                        }
                        None => this.push_notice(
                            format!("Imported but couldn't derive session id from {path}"),
                            true,
                        ),
                    }
                }
                Err(error) => this.push_notice(format!("{error:#}"), true),
            }
        });
    }

    /// Finds the session Kiro stores as `id` in the form V3 loads, as the
    /// terminal does with `chat _ ensure-session`, then shows it.
    fn load_kiro_session(&mut self, id: String, notice: String, cx: &mut Context<Self>) {
        let arguments = vec![
            "chat".to_string(),
            "_".into(),
            "ensure-session".into(),
            "--source-format".into(),
            "auto".into(),
            "--source-session-id".into(),
            id,
            "--target-format".into(),
            "kas".into(),
            "--cwd".into(),
            self.directory.to_string_lossy().into_owned(),
        ];
        self.run_kiro_cli(arguments, cx, move |this, output, cx| {
            match output.and_then(|output| chat_subcommand_data(&output, "ensureSession")) {
                Ok(data) => match text(&data, "sessionId") {
                    Some(session_id) => this.switch_kiro_session(
                        session_id,
                        None,
                        FollowUp {
                            notice: Some(notice),
                            prompt: None,
                        },
                        cx,
                    ),
                    None => this.push_notice("Failed to load session: Kiro named no session", true),
                },
                Err(error) => this.push_notice(format!("Failed to load session: {error:#}"), true),
            }
        });
    }

    /// Every session Kiro stores for this folder, with its parent.
    fn kiro_sessions(&self, cx: &mut Context<Self>) -> Task<Result<Vec<KiroSession>>> {
        let Some(connection) = self.connection.as_ref().map(Rc::downgrade) else {
            return Task::ready(Err(anyhow!("the session has not started")));
        };
        let directory = self.directory.clone();
        cx.spawn(async move |_, _| {
            let mut sessions = Vec::new();
            let mut cursor: Option<String> = None;
            for _ in 0..MAX_LIST_PAGES {
                let mut params = json!({ "cwd": directory });
                if let Some(cursor) = &cursor {
                    params["cursor"] = json!(cursor);
                }
                let response = connection
                    .upgrade()
                    .context("the agent stopped")?
                    .request::<_, Value>("session/list", params);
                let response = response.await?;
                sessions.extend(parse_sessions(&response));
                match response.get("nextCursor").and_then(Value::as_str) {
                    Some(next) if Some(next) != cursor.as_deref() => cursor = Some(next.into()),
                    _ => break,
                }
            }
            Ok(sessions)
        })
    }

    /// `/tangent [<name> | ls | root | merge [dest]]`.
    pub(super) fn run_kiro_tangent(&mut self, args: &str, cx: &mut Context<Self>) {
        let Some(current) = self.require_kiro_session() else {
            return;
        };
        let args = args.trim().to_string();
        let list = self.kiro_sessions(cx);
        cx.spawn(async move |this, cx| {
            let sessions = list.await;
            this.update(cx, |this, cx| {
                match sessions {
                    Ok(sessions) => this.tangent_with(&sessions, &current, &args, cx),
                    Err(error) => {
                        log::warn!("listing Kiro's sessions failed: {error:#}");
                        this.push_notice("Failed to list sessions", true);
                    }
                }
                cx.notify();
            })
            .log_err();
        })
        .detach();
    }

    fn tangent_with(
        &mut self,
        sessions: &[KiroSession],
        current: &str,
        args: &str,
        cx: &mut Context<Self>,
    ) {
        let lower = args.to_lowercase();
        let is_tangent = parent_of(sessions, current).is_some();
        if args.is_empty() {
            match parent_of(sessions, current).cloned() {
                Some(parent) => {
                    let name = if parent.parent.is_none() {
                        "root".to_string()
                    } else {
                        format!("\"{}\"", parent.title)
                    };
                    self.switch_kiro_session(
                        parent.id.clone(),
                        Some(parent.title),
                        FollowUp {
                            notice: Some(format!("Returned to {name}")),
                            prompt: None,
                        },
                        cx,
                    );
                }
                None => {
                    let name = next_tangent_name(sessions, current);
                    self.create_kiro_tangent(name, cx);
                }
            }
        } else if lower == "ls" {
            let lines = tangent_tree(sessions, current);
            if lines.len() <= 1 {
                self.push_notice("No tangents yet. Use /tangent <name> to create one.", false);
            } else {
                self.push_notice(
                    format!(
                        "Tangents (switch with /tangent <name>):\n{}",
                        lines.join("\n")
                    ),
                    false,
                );
            }
        } else if lower == "root" {
            match root_of(sessions, current).cloned() {
                None => self.push_notice("Failed to resolve the root session", true),
                Some(root) if root.id == current => {
                    self.push_notice("Already on root session", false)
                }
                Some(root) => self.switch_kiro_session(
                    root.id.clone(),
                    Some(root.title),
                    FollowUp {
                        notice: Some("Returned to root".into()),
                        prompt: None,
                    },
                    cx,
                ),
            }
        } else if lower == "merge" || lower.starts_with("merge ") {
            let destination = args.get(5..).unwrap_or("").trim();
            self.merge_kiro_tangent(sessions, current, destination, is_tangent, cx);
        } else if let Some(target) = session(sessions, args)
            .or_else(|| find_in_family(sessions, current, args))
            .cloned()
        {
            if target.id == current {
                self.push_notice(format!("Already on \"{}\"", target.title), false);
                return;
            }
            let is_root = target.parent.is_none();
            let name = if is_root {
                "root".to_string()
            } else {
                format!("\"{}\"", target.title)
            };
            self.switch_kiro_session(
                target.id.clone(),
                Some(target.title),
                FollowUp {
                    notice: Some(format!("Switched to {name}")),
                    prompt: None,
                },
                cx,
            );
        } else {
            self.create_kiro_tangent(args.to_string(), cx);
        }
    }

    /// Branches a side conversation off this one, as `session/fork` with
    /// `createdReason: "tangent"`, and shows it.
    fn create_kiro_tangent(&mut self, name: String, cx: &mut Context<Self>) {
        if !self
            .entries
            .iter()
            .any(|entry| matches!(entry, ThreadEntry::User { .. }))
        {
            self.push_notice(
                "Nothing to branch from yet — send a message first, then /tangent",
                false,
            );
            return;
        }
        if self.status.is_running() || self.turn_files_snapshot_pending {
            self.push_notice("Stop the running turn before switching sessions.", true);
            return;
        }
        if !self.can_resume() || self.connection.is_none() {
            self.push_notice("Kiro cannot load sessions in this connection.", true);
            return;
        }
        if let Some(kiro) = self.kiro.as_mut() {
            kiro.follow_up = Some(FollowUp {
                notice: Some(format!("On tangent \"{name}\"")),
                prompt: None,
            });
        }
        self.fork_kiro_session(
            json!({"createdReason": "tangent", "title": name}),
            name.into(),
            SessionChange::Switched,
            "Failed to create tangent",
            cx,
        );
    }

    fn merge_kiro_tangent(
        &mut self,
        sessions: &[KiroSession],
        current: &str,
        destination: &str,
        is_tangent: bool,
        cx: &mut Context<Self>,
    ) {
        let target = if destination.is_empty() {
            match parent_of(sessions, current) {
                Some(parent) => parent.clone(),
                None => {
                    self.push_notice(
                        "Already on the root session — nothing to merge into. Use /tangent merge <name> to target a specific session.",
                        false,
                    );
                    return;
                }
            }
        } else if destination.eq_ignore_ascii_case("root") {
            match root_of(sessions, current) {
                Some(root) => root.clone(),
                None => {
                    self.push_notice("Failed to resolve the destination session", true);
                    return;
                }
            }
        } else {
            match find_in_family(sessions, current, destination) {
                Some(found) => found.clone(),
                None => {
                    self.push_notice(
                        format!("No session named \"{destination}\" to merge into"),
                        true,
                    );
                    return;
                }
            }
        };
        if target.id == current {
            self.push_notice("Cannot merge a session into itself", false);
            return;
        }
        let created_at = session(sessions, current)
            .and_then(|session| session.created_at.clone())
            .and_then(|created| parse_time(&created));
        let timestamps = self
            .kiro
            .as_ref()
            .map(|kiro| kiro.user_timestamps.clone())
            .unwrap_or_default();
        let inherited = |index: usize| {
            let Some(created_at) = created_at else {
                return false;
            };
            timestamps
                .iter()
                .find(|(entry, _)| *entry == index)
                .and_then(|(_, timestamp)| parse_time(timestamp))
                .is_some_and(|timestamp| timestamp < created_at)
        };
        let mut branch = None;
        let mut own = 0;
        for (index, entry) in self.entries.iter().enumerate() {
            if let ThreadEntry::User { text } = entry {
                if inherited(index) {
                    branch = Some(quote(text));
                } else {
                    own += 1;
                }
            }
        }
        if own == 0 {
            self.push_notice(
                "Nothing to merge yet — this conversation has no findings of its own",
                false,
            );
            return;
        }
        if self.status.is_running() {
            self.push_notice("Finish the current turn before merging", false);
            return;
        }
        let title = session(sessions, current)
            .map(|session| session.title.to_string())
            .unwrap_or_else(|| "tangent".into());
        let display = format!(
            "Summarizing this {} for merge",
            if is_tangent {
                "tangent"
            } else {
                "conversation"
            }
        );
        let prompt = merge_summary_prompt(branch.as_deref(), is_tangent);
        if let Some(kiro) = self.kiro.as_mut() {
            kiro.merge = Some(Merge {
                request_entry: self.entries.len(),
                destination: target,
                source_label: source_label(&title, is_tangent),
                branch,
            });
        }
        self.push_user_entry(display);
        self.run_turn(prompt.into(), cx);
    }

    /// What Kiro's terminal does once a turn ends: keep its checkpoint and
    /// finish a tangent's merge.
    pub(in crate::thread) fn finish_kiro_turn(
        &mut self,
        outcome: TurnOutcome,
        prompt_entry: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        self.note_kiro_turn_end(prompt_entry, cx);
        self.finish_kiro_merge(outcome, cx);
    }

    /// Ends a merge once its summary turn is over: the summary goes to the
    /// destination as a prompt of its own.
    fn finish_kiro_merge(&mut self, outcome: TurnOutcome, cx: &mut Context<Self>) {
        let Some(merge) = self.kiro.as_mut().and_then(|kiro| kiro.merge.take()) else {
            return;
        };
        if outcome == TurnOutcome::Cancelled {
            self.push_notice("Merge cancelled — the summary was interrupted", true);
            return;
        }
        let summary = self
            .entries
            .iter()
            .skip(merge.request_entry + 1)
            .filter_map(|entry| match entry {
                ThreadEntry::Assistant { text, .. } => Some(text.trim()),
                _ => None,
            })
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
        if outcome == TurnOutcome::Failed || summary.is_empty() {
            self.push_notice(
                "Merge cancelled — could not summarize this conversation",
                true,
            );
            return;
        }
        let branched = merge
            .branch
            .as_ref()
            .map(|branch| format!(" (branched after: \"{branch}\")"))
            .unwrap_or_default();
        let content = format!(
            "Merged findings from {}{branched}:\n\n{summary}\n\nAbsorb these findings into our conversation and continue from here.",
            merge.source_label
        );
        let display = format!(
            "Merging findings from {} into this conversation",
            merge.source_label
        );
        self.switch_kiro_session(
            merge.destination.id.clone(),
            Some(merge.destination.title),
            FollowUp {
                notice: None,
                prompt: Some((display.into(), content)),
            },
            cx,
        );
    }

    /// A replayed user message's time, which tells a tangent's own messages
    /// from those it branched with.
    pub(in crate::thread) fn note_kiro_user_timestamp(
        &mut self,
        meta: Option<&Map<String, Value>>,
    ) {
        let Some(timestamp) = meta
            .and_then(|meta| meta.get("kiro"))
            .and_then(|kiro| text(kiro, "timestamp"))
        else {
            return;
        };
        let Some(index) = self
            .entries
            .iter()
            .rposition(|entry| matches!(entry, ThreadEntry::User { .. }))
        else {
            return;
        };
        if let Some(kiro) = self.kiro.as_mut()
            && !kiro
                .user_timestamps
                .iter()
                .any(|(entry, _)| *entry == index)
        {
            kiro.user_timestamps.push((index, timestamp));
        }
    }

    /// `/spawn <task> [--name <name>]`: the task runs in a session of its
    /// own beside this one, as the terminal's `/spawn` did before V3.
    pub(super) fn spawn_kiro_session(&mut self, args: &str, cx: &mut Context<Self>) {
        let (task, name) = spawn_arguments(args);
        if task.is_empty() {
            self.push_notice("Task description is required", true);
            return;
        }
        let preview: String = task.chars().take(40).collect();
        let ellipsis = if task.chars().count() > 40 { "…" } else { "" };
        self.push_notice(
            format!(
                "Spawned {}: {preview}{ellipsis}",
                name.as_deref().unwrap_or("a new session")
            ),
            false,
        );
        cx.emit(ThreadEvent::SpawnSession {
            prompt: task,
            title: name.map(Into::into),
        });
    }

    /// `/mcp [list | auth <server> | cancel-auth <server> | logout [server]]`.
    pub(super) fn run_kiro_mcp(&mut self, args: &str, cx: &mut Context<Self>) {
        let words = split_arguments(args);
        let server = words.get(1).cloned();
        match (words.first().map(String::as_str), server) {
            (None, _) => self.open_kiro_tab(KiroTab::Mcp, cx),
            (Some("list"), _) => {
                self.open_kiro_tab(KiroTab::Mcp, cx);
                let count = self
                    .kiro
                    .as_ref()
                    .map_or(0, |kiro| kiro.mcp_servers.len());
                self.push_notice(
                    format!(
                        "{count} configured server{}",
                        if count == 1 { "" } else { "s" }
                    ),
                    false,
                );
            }
            (Some(subcommand @ ("auth" | "cancel-auth")), None) => {
                self.push_notice(format!("Usage: /mcp {subcommand} <server>"), true);
            }
            (Some("auth"), Some(server)) => {
                self.push_notice(format!("Starting OAuth for \"{server}\""), false);
                self.kiro_request(
                    "_kiro/mcp/resetServer",
                    json!({"serverName": server, "startOAuth": true}),
                    cx,
                    move |this, result, _| {
                        if let Err(error) = result {
                            this.push_notice(
                                format!("Failed to start OAuth for \"{server}\": {error:#}"),
                                true,
                            );
                        }
                    },
                );
            }
            (Some("cancel-auth"), Some(server)) => {
                self.kiro_request(
                    "_kiro/mcp/resetServer",
                    json!({"serverName": server, "startOAuth": false}),
                    cx,
                    move |this, result, _| match result {
                        Ok(_) => {
                            if let Some(kiro) = this.kiro.as_mut() {
                                kiro.external_urls
                                    .retain(|url| url.server.as_deref() != Some(server.as_str()));
                            }
                            this.push_notice(
                                format!("Cancelled the sign-in for \"{server}\""),
                                false,
                            );
                        }
                        Err(error) => this.push_notice(
                            format!("Could not cancel the sign-in for \"{server}\": {error:#}"),
                            true,
                        ),
                    },
                );
            }
            (Some("logout"), server) => {
                self.kiro_request(
                    "_kiro/mcp/identityProvider/signOut",
                    json!({}),
                    cx,
                    move |this, result, cx| match result {
                        Ok(_) => match server {
                            Some(server) => {
                                this.push_notice(
                                    format!(
                                        "Signed out of the organization sign-in; \"{server}\" reconnects and asks again."
                                    ),
                                    false,
                                );
                                this.kiro_request(
                                    "_kiro/mcp/resetServer",
                                    json!({"serverName": server, "startOAuth": false}),
                                    cx,
                                    move |this, result, _| {
                                        if let Err(error) = result {
                                            this.push_notice(
                                                format!("Could not reset \"{server}\": {error:#}"),
                                                true,
                                            );
                                        }
                                    },
                                );
                            }
                            None => this
                                .push_notice("Signed out of the organization sign-in", false),
                        },
                        Err(error) => this.push_notice(format!("Sign-out failed: {error:#}"), true),
                    },
                );
            }
            (Some(other), _) => self.push_notice(
                format!(
                    "Unknown /mcp subcommand: {other}. Use list, auth <server>, cancel-auth <server> or logout [server]."
                ),
                true,
            ),
        }
    }

    /// `/model fallback …` and `/model set-current-as-default`; returns
    /// whether `args` was one of them.
    pub(super) fn run_kiro_model_subcommand(&mut self, args: &str, cx: &mut Context<Self>) -> bool {
        let words = split_arguments(args);
        match words.first().map(String::as_str) {
            Some("fallback") => {
                self.set_kiro_model_fallback(&words[1..], cx);
                true
            }
            Some("set-current-as-default") => {
                self.save_kiro_default_model(cx);
                true
            }
            _ => false,
        }
    }

    fn current_kiro_model(&self) -> Option<(SharedString, SharedString)> {
        let option = self.option(OptionCategory::Model)?;
        Some((option.current.clone(), option.current_name()))
    }

    fn set_kiro_model_fallback(&mut self, words: &[String], cx: &mut Context<Self>) {
        if words.len() > 1 {
            self.push_notice(
                "A model has one fallback. Set it with /model fallback <model-id>.",
                true,
            );
            return;
        }
        let Some((model, model_name)) = self.current_kiro_model() else {
            self.push_notice("No model currently selected", true);
            return;
        };
        let setting = format!("{MODEL_FALLBACK_SETTING}{model}");
        let Some(target) = words.first().cloned() else {
            let Some(session_id) = self.require_kiro_session() else {
                return;
            };
            self.kiro_request(
                "_kiro/configuration/getState",
                json!({"observer": "session", "sessionId": session_id.as_ref()}),
                cx,
                move |this, result, _| match result {
                    Ok(state) => {
                        let fallback = model_fallback(&state, &setting);
                        this.push_notice(
                            match fallback {
                                Some(fallback) => {
                                    format!("Fallback for {model_name} is {fallback}.")
                                }
                                None => format!("Fallback for {model_name} is not set."),
                            },
                            false,
                        );
                    }
                    Err(error) => this.push_notice(
                        format!("Could not read model fallback settings: {error:#}"),
                        true,
                    ),
                },
            );
            return;
        };
        let target = (target != "clear").then_some(target);
        if let Some(target) = &target {
            let known = self.option(OptionCategory::Model).is_some_and(|option| {
                option
                    .choices
                    .iter()
                    .any(|choice| choice.value.as_ref() == target)
            });
            if !known {
                self.push_notice(
                    format!("Unknown model: {target}. Run /model to browse available models."),
                    true,
                );
                return;
            }
            if *target == model.as_ref() {
                self.push_notice("A model cannot fall back to itself", true);
                return;
            }
        }
        let value = match &target {
            Some(target) => json!([target]),
            None => json!([]),
        };
        self.kiro_request(
            "_kiro/configuration/set",
            json!({"krn": setting, "value": value, "layer": "user-synced"}),
            cx,
            move |this, result, _| match result {
                Ok(_) => this.push_notice(
                    match target {
                        Some(target) => format!("Fallback for {model_name} is now {target}."),
                        None => format!("Fallback for {model_name} cleared."),
                    },
                    false,
                ),
                Err(error) => {
                    this.push_notice(format!("Could not change the fallback: {error:#}"), true)
                }
            },
        );
    }

    /// Saves the model as the one new chats start with, as the terminal
    /// does with the `chat.defaultModel` setting.
    fn save_kiro_default_model(&mut self, cx: &mut Context<Self>) {
        let Some((model, model_name)) = self.current_kiro_model() else {
            self.push_notice("Select a model to save as the default", true);
            return;
        };
        let workspace_settings = self.directory.join(".kiro/settings/cli.json");
        let cli = self.kiro_cli();
        self.run_kiro_cli(
            vec![
                "settings".into(),
                "chat.defaultModel".into(),
                model.to_string(),
            ],
            cx,
            move |this, output, cx| {
                if let Err(error) = plain_output(output) {
                    this.push_notice(
                        format!("Failed to save {model_name} as default model: {error:#}"),
                        true,
                    );
                    return;
                }
                let Some(cli) = cli else {
                    return;
                };
                let read = cli.read_file(workspace_settings);
                cx.spawn(async move |this, cx| {
                    let pinned = read
                        .await
                        .ok()
                        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                        .is_some_and(|settings| settings.get("chat.defaultModel").is_some());
                    this.update(cx, |this, cx| {
                        this.push_notice(
                            if pinned {
                                format!(
                                    "Saved {model_name} as your global default — this workspace pins chat.defaultModel in .kiro/settings/cli.json, which stays in effect here"
                                )
                            } else {
                                format!("Saved {model_name} as default model")
                            },
                            false,
                        );
                        cx.notify();
                    })
                    .log_err();
                })
                .detach();
            },
        );
    }

    /// `/agent create|edit|swap|set-default …`; returns whether `args` was
    /// one of them.
    pub(super) fn run_kiro_agent_subcommand(&mut self, args: &str, cx: &mut Context<Self>) -> bool {
        let words = split_arguments(args);
        match words.first().map(String::as_str) {
            Some("create") => self.create_kiro_agent(&words[1..], cx),
            Some("edit") => self.edit_kiro_agent(words.get(1).cloned(), cx),
            Some("swap") => match words.get(1) {
                Some(name) => {
                    let name = name.clone();
                    self.choose_by_command("mode", OptionCategory::Mode, &name, cx);
                }
                None => self.push_notice("Usage: /agent swap <name>", true),
            },
            Some("set-default") => match words.get(1).cloned() {
                Some(name) => self.run_kiro_cli(
                    vec!["agent".into(), "set-default".into(), name.clone()],
                    cx,
                    move |this, output, _| match plain_output(output) {
                        Ok(printed) if !printed.is_empty() => this.push_notice(printed, false),
                        Ok(_) => {
                            this.push_notice(format!("Kiro starts new chats with {name}"), false)
                        }
                        Err(error) => this.push_notice(format!("{error:#}"), true),
                    },
                ),
                None => self.push_notice("Usage: /agent set-default <name>", true),
            },
            _ => return false,
        }
        true
    }

    fn create_kiro_agent(&mut self, words: &[String], cx: &mut Context<Self>) {
        let mut name = None;
        let mut from = None;
        let mut directory = None;
        let mut index = 0;
        while index < words.len() {
            match words[index].as_str() {
                "--from" | "-f" => {
                    from = words.get(index + 1).cloned();
                    index += 2;
                }
                "--directory" | "-d" => {
                    directory = words.get(index + 1).cloned();
                    index += 2;
                }
                word => {
                    if name.is_none() {
                        name = Some(word.to_string());
                    }
                    index += 1;
                }
            }
        }
        let Some(name) = name else {
            self.push_notice(
                "Agent name is required. Usage: /agent create <name> [--from <agent>] [--directory <path>]",
                true,
            );
            return;
        };
        let Some(cli) = self.kiro_cli() else {
            self.push_notice("kiro-cli is not available", true);
            return;
        };
        let home = self.home();
        let folder = match directory.as_deref() {
            None | Some("global") => home.join(".kiro").join("agents"),
            Some("workspace") => self.directory.join(".kiro").join("agents"),
            Some(typed) => resolve_path(typed, &self.directory, &home),
        };
        let workspace = self.directory.clone();
        cx.spawn(async move |this, cx| {
            let result: Result<PathBuf> = async {
                let existing = AGENT_FILE_EXTENSIONS
                    .iter()
                    .map(|extension| folder.join(format!("{name}.{extension}")))
                    .collect::<Vec<_>>();
                if let Some((path, _)) = first_readable(&cli, existing).await {
                    return Err(anyhow!(
                        "File already exists at {}. Aborting",
                        path.display()
                    ));
                }
                let (extension, config) = match &from {
                    Some(from) => {
                        let Some((path, text)) =
                            first_readable(&cli, agent_candidates(from, &workspace, &home)).await
                        else {
                            return Err(anyhow!("No agent with name '{from}' found"));
                        };
                        let extension = if path.extension().and_then(|extension| extension.to_str())
                            == Some("md")
                        {
                            "md"
                        } else {
                            "json"
                        };
                        let config = renamed_agent(&path, &text, &name)
                            .map_err(|error| anyhow!("Failed to read agent '{from}': {error:#}"))?;
                        (extension, config)
                    }
                    None => (
                        "json",
                        format!(
                            "{}\n",
                            serde_json::to_string_pretty(&json!({
                                "name": name, "description": "", "prompt": "", "tools": [],
                            }))?
                        ),
                    ),
                };
                let path = folder.join(format!("{name}.{extension}"));
                cli.write_file(path.clone(), config, true)
                    .await
                    .map_err(|error| anyhow!("Failed to write agent config: {error:#}"))?;
                Ok(path)
            }
            .await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(path) => {
                        this.push_notice(
                            format!("Agent '{name}' created at {}", path.display()),
                            false,
                        );
                        this.request_kiro_file(path);
                    }
                    Err(error) => this.push_notice(format!("{error:#}"), true),
                }
                cx.notify();
            })
            .log_err();
        })
        .detach();
    }

    fn edit_kiro_agent(&mut self, name: Option<String>, cx: &mut Context<Self>) {
        let agents = self
            .options
            .iter()
            .find(|option| option.id == "mode")
            .cloned();
        let Some(name) = name.or_else(|| agents.as_ref().map(|agents| agents.current.to_string()))
        else {
            self.push_notice("No agent selected. Usage: /agent edit [name]", true);
            return;
        };
        let known = agents.as_ref().and_then(|agents| {
            agents
                .choices
                .iter()
                .find(|choice| choice.value == name.as_str())
        });
        let bundled = known.is_some_and(|choice| {
            matches!(
                choice.group.as_deref(),
                Some("Kiro") | Some("More Kiro agents")
            )
        });
        if bundled {
            self.push_notice(
                format!(
                    "Cannot edit built-in agent '{name}'. Create a new agent with '/agent create'"
                ),
                true,
            );
            return;
        }
        let Some(cli) = self.kiro_cli() else {
            self.push_notice("kiro-cli is not available", true);
            return;
        };
        let is_known = known.is_some();
        let candidates = agent_candidates(&name, &self.directory, &self.home());
        cx.spawn(async move |this, cx| {
            let found = first_readable(&cli, candidates).await;
            this.update(cx, |this, cx| {
                match found {
                    Some((path, _)) => {
                        this.push_notice(
                            format!("Opened agent '{name}' at {}", path.display()),
                            false,
                        );
                        this.request_kiro_file(path);
                    }
                    None if is_known => {
                        this.push_notice(format!("Agent '{name}' has no config file on disk"), true)
                    }
                    None => this.push_notice(format!("Agent '{name}' not found"), true),
                }
                cx.notify();
            })
            .log_err();
        })
        .detach();
    }

    /// Asks the view to open `path` in Flint's editor, where the terminal
    /// opens `$EDITOR`.
    pub(crate) fn request_kiro_file(&mut self, path: PathBuf) {
        if let Some(kiro) = self.kiro.as_mut() {
            kiro.requested_files.push(path);
        }
    }

    pub fn take_requested_kiro_files(&mut self) -> Vec<PathBuf> {
        self.kiro
            .as_mut()
            .map(|kiro| std::mem::take(&mut kiro.requested_files))
            .unwrap_or_default()
    }

    /// `/permissions policies …`, `add` and `remove`; returns whether `args`
    /// was one of them.
    pub(super) fn run_kiro_permissions(&mut self, args: &str, cx: &mut Context<Self>) -> bool {
        let words: Vec<String> = split_arguments(args);
        let Some(subcommand) = words.first().map(|word| word.to_lowercase()) else {
            return false;
        };
        let workspace_root = self.directory.to_string_lossy().into_owned();
        match subcommand.as_str() {
            "policies" => match words.get(1).map(|word| word.to_lowercase()).as_deref() {
                None => self.kiro_request(
                    "_kiro/permissions/presets/stores",
                    json!({"workspaceRoots": [workspace_root]}),
                    cx,
                    |this, result, _| match result {
                        Ok(response) => {
                            let approves = approves_for_me(&response);
                            this.push_notice(
                                format!(
                                    "Kiro {} in this workspace.\n/permissions policies ask-for-approval — Kiro asks your permission for any action not in your permission rules.\n/permissions policies approve-for-me — The model approves actions it thinks are safe, blocks things it thinks are unsafe, and asks when it isn't sure.",
                                    if approves {
                                        "approves for you"
                                    } else {
                                        "asks for approval"
                                    }
                                ),
                                false,
                            );
                        }
                        Err(error) => this.push_notice(format!("{error:#}"), true),
                    },
                ),
                Some(ASK_FOR_APPROVAL) => {
                    self.set_auto_approval(false, cx);
                    self.change_kiro_preset(
                        "_kiro/permissions/presets/remove",
                        "workspace",
                        APPROVE_FOR_ME.into(),
                        (
                            "Permission policy changed to ask for approval".into(),
                            "Ask for approval is already on".into(),
                        ),
                        cx,
                    );
                }
                Some(APPROVE_FOR_ME) => {
                    // Kiro decides now, so what it still asks about is for the user.
                    self.set_auto_approval(false, cx);
                    self.change_kiro_preset(
                        "_kiro/permissions/presets/add",
                        "workspace",
                        APPROVE_FOR_ME.into(),
                        (
                            "Permission policy changed to approve for me".into(),
                            "Approve for me is already on".into(),
                        ),
                        cx,
                    );
                }
                Some(other) => self.push_notice(format!("Unknown policy: {other}"), true),
            },
            "add" | "remove" => {
                let scope = if words.iter().any(|word| word == "--user") {
                    "user"
                } else {
                    "workspace"
                };
                let preset = words
                    .iter()
                    .skip(1)
                    .filter(|word| !word.starts_with("--"))
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(" ");
                if preset.is_empty() {
                    self.push_notice(
                        format!("Usage: /permissions {subcommand} <preset> [--user]"),
                        true,
                    );
                    return true;
                }
                let messages = if subcommand == "add" {
                    (
                        format!("Turned on the {preset} preset for the {scope}"),
                        format!("The {preset} preset is already on for the {scope}"),
                    )
                } else {
                    (
                        format!("Turned off the {preset} preset for the {scope}"),
                        format!("The {preset} preset is already off for the {scope}"),
                    )
                };
                let method = if subcommand == "add" {
                    "_kiro/permissions/presets/add"
                } else {
                    "_kiro/permissions/presets/remove"
                };
                self.resolve_kiro_preset(preset, cx, move |this, preset_id, cx| {
                    this.change_kiro_preset(method, scope, preset_id, messages, cx);
                });
            }
            other => self.push_notice(format!("Unknown /permissions option: {other}"), true),
        }
        true
    }

    fn resolve_kiro_preset(
        &mut self,
        typed: String,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, String, &mut Context<Self>) + 'static,
    ) {
        let known = self
            .kiro
            .as_ref()
            .map(|kiro| kiro.permission_presets.clone())
            .unwrap_or_default();
        if !known.is_empty() {
            let preset = kiro_preset_id(&known, &typed);
            then(self, preset, cx);
            return;
        }
        let fallback = typed;
        self.kiro_request(
            "_kiro/permissions/presets/list",
            json!({}),
            cx,
            move |this, result, cx| {
                let preset = match result {
                    Ok(response) => {
                        let presets = permission_presets(&response);
                        let resolved = kiro_preset_id(&presets, &fallback);
                        if let Some(kiro) = this.kiro.as_mut() {
                            kiro.permission_presets = presets;
                        }
                        resolved
                    }
                    Err(_) => fallback,
                };
                then(this, preset, cx);
            },
        );
    }

    fn change_kiro_preset(
        &mut self,
        method: &'static str,
        scope: &'static str,
        preset: String,
        (changed, unchanged): (String, String),
        cx: &mut Context<Self>,
    ) {
        let is_approve_for_me = preset == APPROVE_FOR_ME;
        self.kiro_request(
            method,
            json!({
                "scope": scope,
                "workspaceRoot": self.directory.to_string_lossy(),
                "presetId": preset,
            }),
            cx,
            move |this, result, _| match result {
                Ok(response) => {
                    let was_changed =
                        response.get("changed").and_then(Value::as_bool) == Some(true);
                    let file = response
                        .pointer("/store/file")
                        .and_then(Value::as_str)
                        .map(|file| format!(" ({file})"))
                        .unwrap_or_default();
                    if is_approve_for_me && let Some(store) = response.get("store") {
                        this.set_approves_for_me(has_approve_for_me(store));
                    }
                    this.push_notice(
                        format!("{}{file}", if was_changed { changed } else { unchanged }),
                        false,
                    );
                }
                Err(error) => this.push_notice(format!("{error:#}"), true),
            },
        );
    }

    /// `/powers [install <name|path> | uninstall <name>]`, through
    /// `kiro-cli powers`, then Kiro reloads them.
    pub(super) fn run_kiro_powers(&mut self, args: &str, cx: &mut Context<Self>) {
        let words = split_arguments(args);
        match (words.first().map(String::as_str), words.get(1)) {
            (None, _) => self.open_kiro_tab(KiroTab::Tools, cx),
            (Some(subcommand @ ("install" | "uninstall")), Some(target)) => {
                let target = power_target(subcommand, target, &self.directory, &self.home());
                let subcommand = subcommand.to_string();
                self.run_kiro_cli(
                    vec!["powers".into(), subcommand.clone(), target.clone()],
                    cx,
                    move |this, output, _| match plain_output(output) {
                        Ok(printed) => {
                            this.push_notice(
                                if printed.is_empty() {
                                    format!("Ran kiro-cli powers {subcommand} {target}")
                                } else {
                                    printed
                                },
                                false,
                            );
                            if let Some(connection) = &this.connection {
                                connection
                                    .notify("_kiro/powers/refresh", json!({}))
                                    .log_err();
                            }
                        }
                        Err(error) => this.push_notice(format!("{error:#}"), true),
                    },
                );
            }
            (Some(subcommand @ ("install" | "uninstall")), None) => self.push_notice(
                if subcommand == "install" {
                    "Usage: /powers install <name|path>"
                } else {
                    "Usage: /powers uninstall <name>"
                },
                true,
            ),
            (Some(other), _) => self.push_notice(
                format!("Unknown /powers subcommand: {other}. Use install or uninstall."),
                true,
            ),
        }
    }

    /// `/memories [list | show <id> | add <title>: <content> | edit <id>
    /// <content> | delete <id> | import <file> | export <file>]`.
    #[expect(clippy::too_many_lines, reason = "Has to be split")]
    pub(super) fn run_kiro_memories(&mut self, args: &str, cx: &mut Context<Self>) {
        let (subcommand, rest) = args.split_once(char::is_whitespace).unwrap_or((args, ""));
        let rest = rest.trim().to_string();
        match (subcommand, rest.is_empty()) {
            ("" | "list", _) => self.list_kiro_memories(cx),
            ("show", false) => self.kiro_request(
                "_kiro/memory/get",
                json!({ "id": rest }),
                cx,
                |this, result, _| match result {
                    Ok(response) => this.push_notice(memory_text(&response), false),
                    Err(error) => this.push_notice(format!("{error:#}"), true),
                },
            ),
            ("delete", false) => self.kiro_request(
                "_kiro/memory/delete",
                json!({ "id": rest }),
                cx,
                |this, result, _| match result {
                    Ok(response) => this.push_notice(
                        format!(
                            "Deleted memory \"{}\"",
                            text(&response, "title").unwrap_or_else(|| "memory".into())
                        ),
                        false,
                    ),
                    Err(error) => this.push_notice(format!("{error:#}"), true),
                },
            ),
            ("add", false) => {
                let Some((title, content)) = rest
                    .split_once(':')
                    .map(|(title, content)| (title.trim(), content.trim()))
                    .filter(|(title, content)| !title.is_empty() && !content.is_empty())
                else {
                    self.push_notice("Usage: /memories add <title>: <content>", true);
                    return;
                };
                let summary = quote(content.lines().next().unwrap_or(content));
                self.kiro_request(
                    "_kiro/memory/create",
                    json!({
                        "memoryType": "USER_PREFERENCE",
                        "scopes": ["Global"],
                        "title": title,
                        "summary": summary,
                        "content": content,
                    }),
                    cx,
                    |this, result, _| match result {
                        Ok(response) => this.push_notice(
                            format!(
                                "Saved memory \"{}\"",
                                response
                                    .get("memory")
                                    .and_then(|memory| text(memory, "title"))
                                    .unwrap_or_default()
                            ),
                            false,
                        ),
                        Err(error) => this.push_notice(format!("{error:#}"), true),
                    },
                );
            }
            ("edit", false) => {
                let Some((id, content)) = rest
                    .split_once(char::is_whitespace)
                    .map(|(id, content)| (id.to_string(), content.trim().to_string()))
                    .filter(|(_, content)| !content.is_empty())
                else {
                    self.push_notice("Usage: /memories edit <id> <content>", true);
                    return;
                };
                self.kiro_request(
                    "_kiro/memory/update",
                    json!({ "id": id, "content": content }),
                    cx,
                    |this, result, _| match result {
                        Ok(_) => this.push_notice("Updated the memory", false),
                        Err(error) => this.push_notice(format!("{error:#}"), true),
                    },
                );
            }
            ("import", false) => {
                let Some(cli) = self.kiro_cli() else {
                    self.push_notice("kiro-cli is not available", true);
                    return;
                };
                let path = resolve_path(&rest, &self.directory, &self.home());
                let read = cli.read_file(path);
                cx.spawn(async move |this, cx| {
                    let content = read.await;
                    this.update(cx, |this, cx| {
                        match content {
                            Ok(content) => this.kiro_request(
                                "_kiro/memory/import",
                                json!({ "content": content }),
                                cx,
                                |this, result, _| match result {
                                    Ok(report) => this.push_notice(import_report(&report), false),
                                    Err(error) => this.push_notice(format!("{error:#}"), true),
                                },
                            ),
                            Err(error) => this.push_notice(format!("{error:#}"), true),
                        }
                        cx.notify();
                    })
                    .log_err();
                })
                .detach();
            }
            ("export", false) => {
                let path = resolve_path(&rest, &self.directory, &self.home());
                let cli = self.kiro_cli();
                self.kiro_request(
                    "_kiro/memory/export",
                    json!({}),
                    cx,
                    move |this, result, cx| {
                        let (Ok(export), Some(cli)) = (result.as_ref(), cli) else {
                            if let Err(error) = result {
                                this.push_notice(format!("{error:#}"), true);
                            }
                            return;
                        };
                        let content = export
                            .get("content")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string();
                        let count = export
                            .get("recordCount")
                            .and_then(Value::as_u64)
                            .unwrap_or(0);
                        let write = cli.write_file(path.clone(), content, false);
                        cx.spawn(async move |this, cx| {
                            let written = write.await;
                            this.update(cx, |this, cx| {
                                match written {
                                    Ok(()) => this.push_notice(
                                        format!(
                                            "Exported {count} {} to {}",
                                            if count == 1 { "memory" } else { "memories" },
                                            path.display()
                                        ),
                                        false,
                                    ),
                                    Err(error) => this.push_notice(format!("{error:#}"), true),
                                }
                                cx.notify();
                            })
                            .log_err();
                        })
                        .detach();
                    },
                );
            }
            ("show" | "delete" | "import" | "export", true) => {
                let argument = match subcommand {
                    "import" | "export" => "<file>",
                    _ => "<id>",
                };
                self.push_notice(format!("Usage: /memories {subcommand} {argument}"), true);
            }
            ("add", true) => self.push_notice("Usage: /memories add <title>: <content>", true),
            ("edit", true) => self.push_notice("Usage: /memories edit <id> <content>", true),
            (other, _) => self.push_notice(
                format!(
                    "Unknown /memories subcommand: {other}. Use list, show, add, edit, delete, import or export."
                ),
                true,
            ),
        }
    }

    fn list_kiro_memories(&mut self, cx: &mut Context<Self>) {
        self.kiro_run("_kiro/memory/list", json!({}), cx, |this, response, _| {
            let memories = memory_lines(&response);
            this.push_notice(
                if memories.is_empty() {
                    "No memories yet.".to_string()
                } else {
                    memories.join("\n")
                },
                false,
            );
        });
    }

    /// `/workflow [list | run <recipe> [inputs] | new <description> |
    /// retry [id] [node] | pause|resume|status|cancel <id>]`.
    pub(super) fn run_kiro_workflow(&mut self, args: &str, cx: &mut Context<Self>) {
        let (subcommand, rest) = args.split_once(char::is_whitespace).unwrap_or((args, ""));
        let rest = rest.trim().to_string();
        match subcommand {
            "" | "list" => self.list_kiro_workflows(false, cx),
            "new" if rest.is_empty() => {
                self.push_notice("Usage: /workflow new <description>", true)
            }
            "new" => {
                let message = self.message_with_images(workflow_new_prompt(&rest));
                self.send_to_agent(message, cx)
            }
            "run" => self.run_kiro_recipe(&rest, cx),
            "retry" => {
                let words = split_arguments(&rest);
                match words.as_slice() {
                    [] => self.list_kiro_workflows(true, cx),
                    [id] | [id, _] => {
                        let mut params = json!({ "workflowId": id });
                        if let Some(node) = words.get(1) {
                            params["nodeId"] = json!(node);
                        }
                        let id = id.clone();
                        self.kiro_request(
                            "_kiro/workflow/retry",
                            params,
                            cx,
                            move |this, result, _| match result {
                                Ok(response) => {
                                    let count = response
                                        .get("retriedNodeIds")
                                        .and_then(Value::as_array)
                                        .map_or(0, Vec::len);
                                    this.push_notice(
                                        format!(
                                            "Retrying {count} workflow {}; status is {}.",
                                            if count == 1 { "step" } else { "steps" },
                                            text(&response, "status").unwrap_or_default()
                                        ),
                                        false,
                                    );
                                }
                                Err(error) => this.push_notice(
                                    format!("Failed to retry workflow {id}: {error:#}"),
                                    true,
                                ),
                            },
                        );
                    }
                    _ => self.push_notice("Usage: /workflow retry <workflowId> [nodeId]", true),
                }
            }
            "pause" | "resume" | "status" | "cancel" => {
                if rest.is_empty() {
                    self.push_notice(format!("Usage: /workflow {subcommand} <workflowId>"), true);
                    return;
                }
                let method = match subcommand {
                    "pause" => "_kiro/workflow/pause",
                    "resume" => "_kiro/workflow/resume",
                    "status" => "_kiro/workflow/inspect",
                    _ => "_kiro/workflow/cancel",
                };
                let mut params = json!({ "workflowId": rest });
                if subcommand != "status" {
                    params["initiator"] = json!("user");
                }
                let verb = if subcommand == "status" {
                    "inspect".to_string()
                } else {
                    subcommand.to_string()
                };
                let subcommand = subcommand.to_string();
                self.kiro_request(method, params, cx, move |this, result, _| match result {
                    Ok(response) => this.push_notice(
                        match subcommand.as_str() {
                            "status" => {
                                let state = response.get("state").cloned().unwrap_or_default();
                                format!(
                                    "Workflow \"{}\" is {}.",
                                    text(&state, "workflowName").unwrap_or_default(),
                                    text(&state, "status").unwrap_or_default()
                                )
                            }
                            "pause" => "Workflow paused".to_string(),
                            "resume" => format!(
                                "Workflow is {}",
                                text(&response, "status").unwrap_or_default()
                            ),
                            _ => "Workflow cancelled".to_string(),
                        },
                        false,
                    ),
                    Err(error) => {
                        this.push_notice(format!("Failed to {verb} workflow: {error:#}"), true)
                    }
                });
            }
            other => self.push_notice(
                format!("Unknown /workflow subcommand: {other}. Try run, list, or new."),
                true,
            ),
        }
    }

    fn list_kiro_workflows(&mut self, failed_only: bool, cx: &mut Context<Self>) {
        let session = self.session_id().map(str::to_string);
        let mut params = json!({"workspacePaths": [self.directory.to_string_lossy()]});
        if let Some(session) = &session {
            params["sessionId"] = json!(session);
        }
        self.kiro_request(
            "_kiro/workflow/list",
            params,
            cx,
            move |this, result, _| match result {
                Ok(response) => {
                    let runs = workflow_runs(&response, failed_only);
                    if runs.is_empty() {
                        this.push_notice(
                            if failed_only {
                                "No failed or aborted workflows to retry."
                            } else {
                                "No workflows in this session yet. Start one with /workflow run."
                            },
                            false,
                        );
                    } else {
                        this.push_notice(format!("Workflows:\n{}", runs.join("\n")), false);
                    }
                }
                Err(error) => {
                    this.push_notice(format!("Failed to list workflow history: {error:#}"), true)
                }
            },
        );
    }

    fn run_kiro_recipe(&mut self, args: &str, cx: &mut Context<Self>) {
        let words = split_arguments(args);
        let recipe = words.first().cloned();
        let inputs = workflow_inputs(words.get(1..).unwrap_or_default());
        let model = self
            .current_kiro_model()
            .map(|(model, _)| model)
            .filter(|model| model != "auto");
        let parent = self.session_id().map(str::to_string);
        let directory = self.directory.to_string_lossy().into_owned();
        self.kiro_request(
            "_kiro/workflow/listRecipes",
            json!({ "workspacePaths": [directory] }),
            cx,
            move |this, result, cx| {
                let recipes = match result {
                    Ok(response) => response
                        .get("recipes")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default(),
                    Err(error) => {
                        this.push_notice(
                            format!("Failed to list workflow recipes: {error:#}"),
                            true,
                        );
                        return;
                    }
                };
                let Some(name) = recipe else {
                    if recipes.is_empty() {
                        this.push_notice(
                            "No workflow recipes available in this workspace. Recipes must be named <name>.workflow.json in .kiro/workflows/",
                            false,
                        );
                    } else {
                        let lines = recipe_lines(&recipes);
                        this.push_notice(
                            format!(
                                "Workflow recipes (run one with /workflow run <recipe>):\n{}",
                                lines.join("\n")
                            ),
                            false,
                        );
                    }
                    return;
                };
                let Some(found) = find_recipe(&recipes, &name) else {
                    this.push_notice(
                        format!(
                            "Failed to run workflow {name}: No workflow recipe named \"{name}\" was found."
                        ),
                        true,
                    );
                    return;
                };
                if let Some(problem) = text(found, "validationError") {
                    this.push_notice(
                        format!("Workflow recipe \"{name}\" is invalid: {problem}"),
                        true,
                    );
                    return;
                }
                let source = text(found, "source")
                    .map(|source| source.to_string())
                    .filter(|source| !source.is_empty())
                    .unwrap_or_else(|| format!("bundled://{name}"));
                let mut params = json!({
                    "workflowPath": source,
                    "inputs": inputs,
                    "parentSessionId": parent,
                });
                if let Some(model) = &model {
                    params["modelId"] = json!(model.as_ref());
                }
                this.kiro_request(
                    "_kiro/workflow/new",
                    params,
                    cx,
                    move |this, result, cx| {
                        let workflow = match result
                            .and_then(|response| {
                                text(&response, "workflowId")
                                    .context("Kiro started no workflow")
                            }) {
                            Ok(workflow) => workflow,
                            Err(error) => {
                                this.push_notice(
                                    format!("Failed to run workflow {name}: {error:#}"),
                                    true,
                                );
                                return;
                            }
                        };
                        this.kiro_request(
                            "_kiro/workflow/invoke",
                            json!({ "workflowId": workflow.as_ref() }),
                            cx,
                            move |this, result, _| match result {
                                Ok(_) => this.push_notice(
                                    format!("Started workflow {name} ({workflow})"),
                                    false,
                                ),
                                Err(error) => this.push_notice(
                                    format!("Failed to run workflow {name}: {error:#}"),
                                    true,
                                ),
                            },
                        );
                    },
                );
            },
        );
    }

    /// A `_kiro/job/update`: the job is listed until it ends.
    pub(super) fn note_kiro_job(&mut self, params: &Value) -> Option<(String, bool)> {
        let kiro = self.kiro.as_mut()?;
        let job = parse_job(params)?;
        let notice = job_ended_notice(&job);
        match kiro.jobs.iter_mut().find(|known| known.id == job.id) {
            Some(known) => *known = job,
            None => kiro.jobs.push(job),
        }
        notice
    }

    /// `/jobs [output <id> [lines] | cancel <id|all> | background [toolCallId]]`.
    pub(super) fn run_kiro_jobs(&mut self, args: &str, cx: &mut Context<Self>) {
        let words = split_arguments(args);
        match (words.first().map(String::as_str), words.get(1).cloned()) {
            (None, _) => {
                let jobs = self
                    .kiro
                    .as_ref()
                    .map(|kiro| kiro.jobs.as_slice())
                    .unwrap_or_default();
                self.push_notice(jobs_report(jobs), false);
            }
            (Some("output"), Some(id)) => {
                let mut params = json!({ "jobId": id });
                if let Some(lines) = words.get(2).and_then(|lines| lines.parse::<u64>().ok()) {
                    params["lines"] = json!(lines);
                }
                self.kiro_request(
                    "_kiro/job/output",
                    params,
                    cx,
                    |this, result, _| match result {
                        Ok(response) => this.push_notice(job_output(&response), false),
                        Err(error) => this.push_notice(format!("{error:#}"), true),
                    },
                );
            }
            (Some("cancel"), Some(id)) => {
                let params = if id == "all" {
                    json!({ "all": true })
                } else {
                    json!({ "jobId": id })
                };
                self.kiro_request(
                    "_kiro/job/cancel",
                    params,
                    cx,
                    |this, result, _| match result {
                        Ok(response) => this.push_notice(cancelled_jobs(&response), false),
                        Err(error) => this.push_notice(format!("{error:#}"), true),
                    },
                );
            }
            (Some("background"), tool_call) => {
                let tool_call = tool_call.or_else(|| {
                    self.entries.iter().rev().find_map(|entry| match entry {
                        ThreadEntry::Tool(tool)
                            if matches!(
                                tool.status,
                                agent_client_protocol_schema::v1::ToolCallStatus::InProgress
                                    | agent_client_protocol_schema::v1::ToolCallStatus::Pending
                            ) =>
                        {
                            Some(tool.id.to_string())
                        }
                        _ => None,
                    })
                });
                let Some(tool_call) = tool_call else {
                    self.push_notice("No running tool call to move to the background.", true);
                    return;
                };
                self.kiro_request(
                    "_kiro/job/moveToBackground",
                    json!({ "toolCallId": tool_call }),
                    cx,
                    |this, result, _| match result {
                        Ok(response) => {
                            let (message, is_error) =
                                background_outcome(text(&response, "outcome").as_deref());
                            this.push_notice(message, is_error);
                        }
                        Err(error) => this.push_notice(format!("{error:#}"), true),
                    },
                );
            }
            (Some(subcommand @ ("output" | "cancel")), None) => self.push_notice(
                if subcommand == "output" {
                    "Usage: /jobs output <jobId> [lines]"
                } else {
                    "Usage: /jobs cancel <jobId|all>"
                },
                true,
            ),
            (Some(other), _) => self.push_notice(
                format!("Unknown /jobs subcommand: {other}. Use output, cancel or background."),
                true,
            ),
        }
    }
}

/// `/memories import`'s report, as counts and the lines that failed.
fn import_report(report: &Value) -> String {
    let count = |key: &str| {
        report
            .get(key)
            .and_then(Value::as_array)
            .map_or(0, Vec::len)
    };
    let total = report
        .get("totalLines")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let mut lines = vec![format!(
        "Imported {} of {total} lines ({} duplicates, {} skipped, {} failed)",
        count("added"),
        count("duplicates"),
        count("skipped"),
        count("failed")
    )];
    for failure in report
        .get("failed")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        lines.push(format!(
            "line {}: {}",
            failure.get("line").and_then(Value::as_u64).unwrap_or(0),
            text(failure, "detail").unwrap_or_default()
        ));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests;
