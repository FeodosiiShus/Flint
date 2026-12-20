//! The omp extension Flint ships, `flint_extension.ts`, which omp loads with
//! `omp acp -e`: it gives Flint the session tree, `/clear` in place and
//! `/btw`, which omp's ACP server leaves to its terminal.

use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
};

use agent_client_protocol_schema::v1::AGENT_METHOD_NAMES;
use anyhow::{Context as _, Result, anyhow};
use gpui::{AppContext as _, Context, SharedString};
use serde::Deserialize;
use serde_json::{Value, json};
use util::ResultExt as _;

use super::super::{AgentThread, ThreadEntry, ThreadEvent, ThreadStatus};
use crate::acp::AgentCommand;

const SOURCE: &str = include_str!("flint_extension.ts");
/// Every command of the extension starts with it; none is the user's to type.
pub const COMMAND_PREFIX: &str = "flint-";
const TREE_COMMAND: &str = "flint-tree";
const NAVIGATE_COMMAND: &str = "flint-navigate";
const CLEAR_COMMAND: &str = "flint-clear";
const BTW_COMMAND: &str = "flint-btw";

static NEXT_ANSWER: AtomicU64 = AtomicU64::new(0);

/// Where the extension is written for omp to load.
pub fn install_directory() -> PathBuf {
    std::env::temp_dir().join("flint-omp-extension")
}

/// Writes the extension into `directory` and has `command` load it. The
/// command is left alone when the file cannot be written: omp then runs
/// without the extension, and its tree commands go to its terminal.
pub fn attach(command: &mut AgentCommand, directory: &Path) {
    let path = directory.join("flint.ts");
    let written = (|| -> Result<()> {
        if std::fs::read_to_string(&path).ok().as_deref() == Some(SOURCE) {
            return Ok(());
        }
        std::fs::create_dir_all(directory)?;
        std::fs::write(&path, SOURCE)?;
        Ok(())
    })();
    if written
        .with_context(|| format!("writing Flint's omp extension to {}", path.display()))
        .log_err()
        .is_some()
    {
        command.arguments.push("-e".to_string());
        command.arguments.push(path.to_string_lossy().into_owned());
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TreeEntryKind {
    User,
    Assistant,
    BranchSummary,
    Compaction,
}

/// A message of the session tree, as omp's `/tree` lists it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeEntry {
    pub id: SharedString,
    /// How many branch points lie above it.
    pub depth: usize,
    pub kind: TreeEntryKind,
    pub text: SharedString,
    pub label: Option<SharedString>,
    /// Whether it is part of the conversation the model sees now.
    pub on_path: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionTree {
    pub leaf_id: Option<SharedString>,
    pub entries: Vec<TreeEntry>,
}

#[allow(dead_code)]
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NavigateAnswer {
    cancelled: bool,
    editor_text: Option<String>,
    tree: Option<SessionTree>,
}

#[derive(Debug, Deserialize)]
struct ClearAnswer {
    dropped: u64,
    tree: Option<SessionTree>,
}

#[derive(Debug, Deserialize)]
struct BtwAnswer {
    answer: String,
}

/// The extension's answer file: what the command returned, or the error it
/// threw.
pub fn parse_answer<T: serde::de::DeserializeOwned>(text: &str) -> Result<T> {
    let value: Value = serde_json::from_str(text).context("reading omp's answer")?;
    if let Some(error) = value.get("error").and_then(Value::as_str) {
        return Err(anyhow!("{error}"));
    }
    serde_json::from_value(value).context("reading omp's answer")
}

/// What the extension's commands left for the view.
#[derive(Default)]
pub struct ExtensionState {
    pub tree: Option<SessionTree>,
    pub tree_loading: bool,
    pub tree_error: Option<SharedString>,
    /// Set by `/tree` and `/branch`, for the view to open the tree tab.
    pub open_tree: bool,
    /// The text of a message the session went back before, for the
    /// composer, as the terminal puts it back into its editor.
    #[allow(dead_code)]
    pub composer_text: Option<String>,
    /// Commands typed during a turn: a prompt during a turn stops it in
    /// omp's ACP server, so they run once it ends.
    pub deferred: Vec<String>,
}

impl AgentThread {
    /// Whether omp loaded Flint's extension.
    pub fn has_flint_extension(&self) -> bool {
        self.agent_commands
            .iter()
            .any(|command| command.name.starts_with(COMMAND_PREFIX))
    }

    /// Runs one of the extension's commands as a prompt and hands its answer
    /// file to `on_answer`. The session counts as working meanwhile, so that
    /// a message sent then waits instead of stopping the command.
    fn call_flint_extension(
        &mut self,
        command: &'static str,
        mut arguments: Value,
        cx: &mut Context<Self>,
        on_answer: impl FnOnce(&mut Self, Result<String>, &mut Context<Self>) + 'static,
    ) {
        let (Some(connection), Some(session_id)) = (
            self.connection.as_ref().map(Rc::downgrade),
            self.session_id.clone(),
        ) else {
            return;
        };
        let directory = install_directory().join("answers");
        let answer_path = directory.join(format!(
            "{}-{}.json",
            std::process::id(),
            NEXT_ANSWER.fetch_add(1, Ordering::Relaxed)
        ));
        arguments["out"] = json!(answer_path.to_string_lossy());
        self.status = ThreadStatus::Working {
            since: std::time::Instant::now(),
        };
        cx.emit(ThreadEvent::StatusChanged);
        cx.notify();
        self._turn = cx.spawn(async move |this, cx| {
            let answer = async {
                cx.background_spawn({
                    let directory = directory.clone();
                    async move { std::fs::create_dir_all(&directory) }
                })
                .await
                .with_context(|| format!("creating {}", directory.display()))?;
                let request = connection
                    .upgrade()
                    .context("The agent stopped.")?
                    .request::<_, Value>(
                        AGENT_METHOD_NAMES.session_prompt,
                        json!({
                            "sessionId": session_id.0.as_ref(),
                            "prompt": [{"type": "text", "text": format!("/{command} {arguments}")}],
                        }),
                    );
                request.await?;
                cx.background_spawn(async move {
                    let text = std::fs::read_to_string(&answer_path)
                        .with_context(|| format!("omp left no answer for /{command}"))?;
                    std::fs::remove_file(&answer_path).log_err();
                    anyhow::Ok(text)
                })
                .await
            }
            .await;
            this.update(cx, |this, cx| {
                if matches!(this.status, ThreadStatus::Working { .. }) {
                    this.status = ThreadStatus::Idle;
                }
                on_answer(this, answer, cx);
                cx.emit(ThreadEvent::StatusChanged);
                this.run_waiting_work(cx);
                cx.notify();
            })
            .log_err();
        });
    }

    /// Runs what waited for the session to be free: commands typed during a
    /// turn, then a queued message.
    pub(in crate::thread) fn run_waiting_work(&mut self, cx: &mut Context<Self>) {
        while self.status == ThreadStatus::Idle && !self.omp.extension.deferred.is_empty() {
            let command = self.omp.extension.deferred.remove(0);
            self.send(command, cx);
        }
        if self.status == ThreadStatus::Idle
            && let Some(prompt) = self.queued_prompt.take()
        {
            self.run_turn(prompt, cx);
        }
    }

    /// Reads the session tree again for the tree tab.
    pub fn refresh_omp_tree(&mut self, cx: &mut Context<Self>) {
        if !self.has_flint_extension() || self.status != ThreadStatus::Idle {
            return;
        }
        self.omp.extension.tree_loading = true;
        self.omp.extension.tree_error = None;
        self.call_flint_extension(TREE_COMMAND, json!({}), cx, |this, answer, _| {
            this.omp.extension.tree_loading = false;
            match answer.and_then(|text| parse_answer::<SessionTree>(&text)) {
                Ok(tree) => this.omp.extension.tree = Some(tree),
                Err(error) => {
                    this.omp.extension.tree_error =
                        Some(format!("Could not read the session tree: {error:#}").into())
                }
            }
        });
    }

    /// Goes to `entry` of the session tree, as picking it in omp's `/tree`
    /// does: the conversation goes on from there, and the transcript shows
    /// the branch that leads to it.
    #[allow(dead_code)]
    pub fn navigate_omp_tree(
        &mut self,
        entry: SharedString,
        summarize: bool,
        cx: &mut Context<Self>,
    ) {
        if self.status != ThreadStatus::Idle {
            return;
        }
        self.omp.extension.tree_error = None;
        self.call_flint_extension(
            NAVIGATE_COMMAND,
            json!({"id": entry.as_ref(), "summarize": summarize}),
            cx,
            |this, answer, cx| match answer.and_then(|text| parse_answer::<NavigateAnswer>(&text)) {
                Ok(answer) if answer.cancelled => {}
                Ok(answer) => {
                    if let Some(tree) = answer.tree {
                        this.omp.extension.tree = Some(tree);
                    }
                    this.omp.extension.composer_text =
                        answer.editor_text.filter(|text| !text.is_empty());
                    this.replay_omp_session(cx);
                }
                Err(error) => {
                    this.omp.extension.tree_error =
                        Some(format!("Could not go there: {error:#}").into())
                }
            },
        );
    }

    /// Shows the session again as omp has it now, after its tree moved.
    #[allow(dead_code)]
    fn replay_omp_session(&mut self, cx: &mut Context<Self>) {
        let Some(session_id) = self.session_id.clone() else {
            return;
        };
        self.status = ThreadStatus::Idle;
        let title = self.has_agent_title.then(|| self.title.clone());
        self.resume_session(
            super::super::sessions::PastSession {
                id: session_id.0.to_string().into(),
                cwd: self.directory.clone(),
                title,
                updated_at: None,
            },
            cx,
        );
    }

    /// omp's `/clear`: the model's context starts over in the same session,
    /// whose earlier messages stay in its tree.
    pub(super) fn clear_omp_context(&mut self, text: &str, cx: &mut Context<Self>) {
        self.entries.push(ThreadEntry::User {
            text: text.to_string().into(),
        });
        self.call_flint_extension(CLEAR_COMMAND, json!({}), cx, |this, answer, _| match answer
            .and_then(|text| parse_answer::<ClearAnswer>(&text))
        {
            Ok(answer) => {
                this.reset_transcript();
                if let Some(tree) = answer.tree {
                    this.omp.extension.tree = Some(tree);
                }
                let noun = if answer.dropped == 1 {
                    "message"
                } else {
                    "messages"
                };
                this.push_notice(
                    format!(
                        "Context reset — {} {noun} dropped; session continues.",
                        answer.dropped
                    ),
                    false,
                );
            }
            Err(error) => this.push_notice(format!("Could not clear the context: {error:#}"), true),
        });
    }

    /// omp's `/btw`: a side question answered from the conversation, which
    /// stays out of it.
    pub(super) fn ask_omp_btw(&mut self, text: &str, question: &str, cx: &mut Context<Self>) {
        self.entries.push(ThreadEntry::User {
            text: text.to_string().into(),
        });
        if question.is_empty() {
            self.push_notice("Usage: /btw <question>", false);
            return;
        }
        self.call_flint_extension(
            BTW_COMMAND,
            json!({"question": question}),
            cx,
            |this, answer, cx| match answer.and_then(|text| parse_answer::<BtwAnswer>(&text)) {
                Ok(answer) => {
                    this.push_assistant_text(&answer.answer, cx);
                    this.push_notice("Side answer: it stays out of the conversation.", false);
                }
                Err(error) => this.push_notice(format!("/btw failed: {error:#}"), true),
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_branched_tree_reads_with_its_depths_and_path() {
        let tree = parse_answer::<SessionTree>(super::super::fixtures::TREE_ANSWER).unwrap();
        assert_eq!(tree.leaf_id.as_deref(), Some("f1df2998"));
        let rows = tree
            .entries
            .iter()
            .map(|entry| (entry.depth, entry.kind, entry.text.as_ref(), entry.on_path))
            .collect::<Vec<_>>();
        assert_eq!(
            rows,
            [
                (0, TreeEntryKind::User, "first question", true),
                (0, TreeEntryKind::Assistant, "Done: chat", true),
                (1, TreeEntryKind::User, "second question", false),
                (1, TreeEntryKind::Assistant, "Done: chat", false),
                (1, TreeEntryKind::User, "second again", true),
                (1, TreeEntryKind::Assistant, "Done: chat", true),
            ]
        );
    }

    #[test]
    fn an_answer_with_an_error_is_the_error() {
        let error = parse_answer::<SessionTree>(r#"{"error": "Entry x not found"}"#).unwrap_err();
        assert_eq!(error.to_string(), "Entry x not found");
        assert!(parse_answer::<SessionTree>("not json").is_err());
        assert!(parse_answer::<BtwAnswer>(r#"{"answer": 3}"#).is_err());
    }

    #[test]
    fn navigating_answers_with_the_text_to_put_back() {
        let answer =
            parse_answer::<NavigateAnswer>(super::super::fixtures::NAVIGATE_ANSWER).unwrap();
        assert!(!answer.cancelled);
        assert_eq!(answer.editor_text.as_deref(), Some("second question"));
        let tree = answer.tree.unwrap();
        assert_eq!(tree.leaf_id.as_deref(), Some("240ee5bc"));
    }

    #[test]
    fn the_extension_is_written_once_and_loaded_with_e() {
        let directory = tempfile::tempdir().unwrap();
        let mut command = AgentCommand {
            program: PathBuf::from("/bin/omp"),
            arguments: vec!["acp".to_string()],
            environment: Vec::new(),
        };
        let install = directory.path().join("extension");
        attach(&mut command, &install);
        let path = install.join("flint.ts");
        assert_eq!(
            command.arguments,
            ["acp", "-e", path.to_string_lossy().as_ref()]
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), SOURCE);
        for name in [TREE_COMMAND, NAVIGATE_COMMAND, CLEAR_COMMAND, BTW_COMMAND] {
            assert!(name.starts_with(COMMAND_PREFIX));
            assert!(
                SOURCE.contains(&format!("registerCommand(\"{name}\"")),
                "{name}"
            );
        }
    }

    #[test]
    fn an_unwritable_extension_leaves_the_command_alone() {
        let directory = tempfile::tempdir().unwrap();
        let blocker = directory.path().join("file");
        std::fs::write(&blocker, "").unwrap();
        let mut command = AgentCommand {
            program: PathBuf::from("/bin/omp"),
            arguments: vec!["acp".to_string()],
            environment: Vec::new(),
        };
        attach(&mut command, &blocker.join("extension"));
        assert_eq!(command.arguments, ["acp"]);
    }
}
