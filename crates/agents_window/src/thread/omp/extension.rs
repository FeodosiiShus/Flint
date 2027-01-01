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

use super::super::{
    AgentThread, SessionChange, ThreadStatus,
    activity::{MidTurnMessages, RunningTurn, SentMessage},
};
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
        let argument = path.to_string_lossy().into_owned();
        let loaded = command
            .arguments
            .windows(2)
            .any(|pair| pair[0] == "-e" && pair[1] == argument);
        if !loaded {
            command.arguments.push("-e".to_string());
            command.arguments.push(argument);
        }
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
        let prompt = format!("/{command} {arguments}");
        self.turn = Some(RunningTurn::new(self.cost.as_ref(), MidTurnMessages::Wait));
        self.sent_messages.push(SentMessage {
            text: prompt.clone(),
            entry: None,
        });
        self.settle_status(cx);
        self._turn = cx.spawn(async move |this, cx| {
            let answer = async {
                cx.background_spawn({
                    let directory = directory.clone();
                    async move { std::fs::create_dir_all(&directory) }
                })
                .await
                .with_context(|| format!("creating {}", directory.display()))?;
                // A cancel sent before the prompt stops nothing.
                if this.read_with(cx, |this, _| this.is_stopping())? {
                    return Err(anyhow!("stopped"));
                }
                let request = connection
                    .upgrade()
                    .context("The agent stopped.")?
                    .request::<_, Value>(
                        AGENT_METHOD_NAMES.session_prompt,
                        json!({
                            "sessionId": session_id.0.as_ref(),
                            "prompt": [{"type": "text", "text": prompt}],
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
                let was_stopped = this.turn.take().is_some_and(|turn| turn.is_stopping());
                this.sent_messages.clear();
                let answer = if was_stopped {
                    answer.map_err(|_| anyhow!("stopped"))
                } else {
                    answer
                };
                on_answer(this, answer, cx);
                if this.is_agent_gone() {
                    // The connection's end follows, and ends the rest.
                    return;
                }
                this.settle_status(cx);
                this.run_waiting_work(cx);
            })
            .log_err();
        });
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
        let title = self.has_agent_title().then(|| self.title.clone());
        self.load_session(
            super::super::sessions::PastSession {
                id: session_id.0.to_string().into(),
                cwd: self.directory.clone(),
                title,
                updated_at: None,
            },
            false,
            SessionChange::Replaced,
            cx,
        );
    }

    /// omp's `/clear`: the model's context starts over in the same session,
    /// whose earlier messages stay in its tree.
    pub(super) fn clear_omp_context(&mut self, text: &str, cx: &mut Context<Self>) {
        self.push_user_entry(text.to_string());
        self.call_flint_extension(CLEAR_COMMAND, json!({}), cx, |this, answer, _| match answer
            .and_then(|text| parse_answer::<ClearAnswer>(&text))
        {
            Ok(answer) => {
                if let Some(message) = this.turn_files_deferred_turn.take() {
                    this.queue.push_front(message);
                }
                drop(this.reset_transcript());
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
        self.push_user_entry(text.to_string());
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

    fn extension_command() -> AgentCommand {
        AgentCommand {
            program: PathBuf::from("/bin/omp"),
            arguments: vec!["acp".to_string()],
            environment: Vec::new(),
        }
    }

    macro_rules! tree_kind_case {
        ($name:ident, $text:expr, $expected:expr) => {
            #[test]
            fn $name() {
                assert_eq!(
                    serde_json::from_str::<TreeEntryKind>($text).ok(),
                    Some($expected),
                    "{:?}",
                    $text
                );
            }
        };
    }

    tree_kind_case!(tree_kind_user_reads, "\"user\"", TreeEntryKind::User);
    tree_kind_case!(
        tree_kind_assistant_reads,
        "\"assistant\"",
        TreeEntryKind::Assistant
    );
    tree_kind_case!(
        tree_kind_branch_summary_reads,
        "\"branch_summary\"",
        TreeEntryKind::BranchSummary
    );
    tree_kind_case!(
        tree_kind_compaction_reads,
        "\"compaction\"",
        TreeEntryKind::Compaction
    );

    macro_rules! tree_kind_error {
        ($name:ident, $text:expr) => {
            #[test]
            fn $name() {
                assert!(
                    serde_json::from_str::<TreeEntryKind>($text).is_err(),
                    "{:?}",
                    $text
                );
            }
        };
    }

    tree_kind_error!(tree_kind_rejects_unknown_word, "\"unknown\"");
    tree_kind_error!(tree_kind_rejects_capitalized_user, "\"User\"");
    tree_kind_error!(tree_kind_rejects_camel_branch_summary, "\"branchSummary\"");
    tree_kind_error!(tree_kind_rejects_empty_string, "\"\"");
    tree_kind_error!(tree_kind_rejects_number, "1");

    #[test]
    fn tree_answer_without_leaf_or_entries() {
        let tree = parse_answer::<SessionTree>(r#"{"entries": []}"#).unwrap();
        assert_eq!(tree.leaf_id, None);
        assert!(tree.entries.is_empty());
        let tree = parse_answer::<SessionTree>(r#"{"leafId": null, "entries": []}"#).unwrap();
        assert_eq!(tree.leaf_id, None);
    }

    #[test]
    fn tree_answer_requires_every_field() {
        assert!(parse_answer::<SessionTree>(r#"{}"#).is_err());
        assert!(parse_answer::<SessionTree>(r#"{"leafId": "x"}"#).is_err());
        assert!(parse_answer::<SessionTree>(r#"{"entries": null}"#).is_err());
        assert!(parse_answer::<SessionTree>(r#"{"entries": {}}"#).is_err());
        assert!(
            parse_answer::<SessionTree>(
                r#"{"entries": [{"id": "e", "kind": "user", "text": "x", "onPath": true}]}"#
            )
            .is_err()
        );
        assert!(
            parse_answer::<SessionTree>(
                r#"{"entries": [{"depth": 0, "kind": "user", "text": "x", "onPath": true}]}"#
            )
            .is_err()
        );
        assert!(
            parse_answer::<SessionTree>(
                r#"{"entries": [{"id": "e", "depth": 0, "kind": "user", "onPath": true}]}"#
            )
            .is_err()
        );
        assert!(
            parse_answer::<SessionTree>(
                r#"{"entries": [{"id": "e", "depth": 0, "kind": "user", "text": "x"}]}"#
            )
            .is_err()
        );
    }

    #[test]
    fn tree_entry_reads_every_field() {
        let tree = parse_answer::<SessionTree>(
            r#"{"leafId": "leaf-1", "entries": [{"id": "e1", "depth": 2, "kind": "assistant",
                "text": "hello", "label": "checkpoint", "onPath": true, "parentId": "p",
                "timestamp": "2026-01-01T00:00:00Z"}]}"#,
        )
        .unwrap();
        assert_eq!(tree.leaf_id.as_deref(), Some("leaf-1"));
        assert_eq!(
            tree.entries,
            [TreeEntry {
                id: "e1".into(),
                depth: 2,
                kind: TreeEntryKind::Assistant,
                text: "hello".into(),
                label: Some("checkpoint".into()),
                on_path: true,
            }]
        );
    }

    #[test]
    fn tree_entry_label_defaults_to_none() {
        let tree = parse_answer::<SessionTree>(
            r#"{"entries": [{"id": "e", "depth": 0, "kind": "user", "text": "x", "onPath": false}]}"#,
        )
        .unwrap();
        assert_eq!(tree.entries[0].label, None);
        assert!(!tree.entries[0].on_path);
        let tree = parse_answer::<SessionTree>(
            r#"{"entries": [{"id": "e", "depth": 0, "kind": "user", "text": "x", "label": null, "onPath": true}]}"#,
        )
        .unwrap();
        assert_eq!(tree.entries[0].label, None);
        assert!(tree.entries[0].on_path);
    }

    #[test]
    fn tree_entry_reads_camel_case_on_path_only() {
        assert!(
            parse_answer::<SessionTree>(
                r#"{"entries": [{"id": "e", "depth": 0, "kind": "user", "text": "x", "on_path": true}]}"#
            )
            .is_err()
        );
    }

    #[test]
    fn tree_entry_reads_unicode_and_large_depth() {
        let tree = parse_answer::<SessionTree>(
            r#"{"entries": [{"id": "идентификатор", "depth": 4096, "kind": "compaction",
                "text": "сводка 🧭", "label": "ветка", "onPath": true}]}"#,
        )
        .unwrap();
        assert_eq!(tree.entries[0].id.as_ref(), "идентификатор");
        assert_eq!(tree.entries[0].depth, 4096);
        assert_eq!(tree.entries[0].text.as_ref(), "сводка 🧭");
        assert_eq!(tree.entries[0].label.as_deref(), Some("ветка"));
        assert_eq!(tree.entries[0].kind, TreeEntryKind::Compaction);
    }

    #[test]
    fn tree_entries_keep_their_order() {
        let tree = parse_answer::<SessionTree>(
            r#"{"entries": [
                {"id": "a", "depth": 0, "kind": "user", "text": "one", "onPath": true},
                {"id": "b", "depth": 1, "kind": "branch_summary", "text": "two", "onPath": false},
                {"id": "c", "depth": 0, "kind": "assistant", "text": "three", "onPath": true}
            ]}"#,
        )
        .unwrap();
        assert_eq!(
            tree.entries
                .iter()
                .map(|entry| (entry.id.as_ref(), entry.depth, entry.kind))
                .collect::<Vec<_>>(),
            [
                ("a", 0, TreeEntryKind::User),
                ("b", 1, TreeEntryKind::BranchSummary),
                ("c", 0, TreeEntryKind::Assistant),
            ]
        );
    }

    #[test]
    fn answer_error_wins_over_the_payload() {
        let error = parse_answer::<BtwAnswer>(r#"{"error": "failed", "answer": "x"}"#).unwrap_err();
        assert_eq!(error.to_string(), "failed");
        let error =
            parse_answer::<SessionTree>(r#"{"error": "no tree", "entries": []}"#).unwrap_err();
        assert_eq!(error.to_string(), "no tree");
    }

    #[test]
    fn answer_error_must_be_a_string() {
        let answer = parse_answer::<BtwAnswer>(r#"{"error": null, "answer": "ok"}"#).unwrap();
        assert_eq!(answer.answer, "ok");
        let answer = parse_answer::<BtwAnswer>(r#"{"error": 5, "answer": "ok"}"#).unwrap();
        assert_eq!(answer.answer, "ok");
    }

    #[test]
    fn answer_error_reports_invalid_json() {
        let error = parse_answer::<BtwAnswer>("not json").unwrap_err();
        assert_eq!(error.to_string(), "reading omp's answer");
        assert!(parse_answer::<BtwAnswer>("").is_err());
        assert!(parse_answer::<BtwAnswer>("{} trailing").is_err());
        assert!(parse_answer::<BtwAnswer>("{").is_err());
    }

    #[test]
    fn btw_answer_reads_its_string() {
        assert_eq!(
            parse_answer::<BtwAnswer>(r#"{"answer": "side thought"}"#)
                .unwrap()
                .answer,
            "side thought"
        );
        assert_eq!(
            parse_answer::<BtwAnswer>(r#"{"answer": "привет 🧠", "extra": true}"#)
                .unwrap()
                .answer,
            "привет 🧠"
        );
        assert!(parse_answer::<BtwAnswer>(r#"{"answer": ""}"#).is_ok());
    }

    #[test]
    fn btw_answer_requires_a_string_answer() {
        assert!(parse_answer::<BtwAnswer>(r#"{}"#).is_err());
        assert!(parse_answer::<BtwAnswer>(r#"{"answer": null}"#).is_err());
        assert!(parse_answer::<BtwAnswer>(r#"{"answer": 3}"#).is_err());
        assert!(parse_answer::<BtwAnswer>(r#"{"answer": ["a"]}"#).is_err());
    }

    #[test]
    fn clear_answer_reads_dropped_and_optional_tree() {
        let answer = parse_answer::<ClearAnswer>(r#"{"dropped": 3}"#).unwrap();
        assert_eq!(answer.dropped, 3);
        assert!(answer.tree.is_none());
        let answer = parse_answer::<ClearAnswer>(r#"{"dropped": 0, "tree": null}"#).unwrap();
        assert_eq!(answer.dropped, 0);
        assert!(answer.tree.is_none());
        let answer = parse_answer::<ClearAnswer>(
            r#"{"dropped": 1, "tree": {"leafId": "leaf", "entries": []}}"#,
        )
        .unwrap();
        assert_eq!(answer.dropped, 1);
        assert_eq!(answer.tree.unwrap().leaf_id.as_deref(), Some("leaf"));
    }

    #[test]
    fn clear_answer_requires_a_nonnegative_integer_count() {
        assert!(parse_answer::<ClearAnswer>(r#"{}"#).is_err());
        assert!(parse_answer::<ClearAnswer>(r#"{"dropped": -1}"#).is_err());
        assert!(parse_answer::<ClearAnswer>(r#"{"dropped": 1.5}"#).is_err());
        assert!(parse_answer::<ClearAnswer>(r#"{"dropped": "2"}"#).is_err());
        assert!(parse_answer::<ClearAnswer>(r#"{"dropped": null}"#).is_err());
    }

    #[test]
    fn navigate_answer_defaults_missing_optional_fields() {
        let answer = parse_answer::<NavigateAnswer>(r#"{"cancelled": true}"#).unwrap();
        assert!(answer.cancelled);
        assert_eq!(answer.editor_text, None);
        assert!(answer.tree.is_none());
        let answer = parse_answer::<NavigateAnswer>(
            r#"{"cancelled": false, "editorText": null, "tree": null}"#,
        )
        .unwrap();
        assert!(!answer.cancelled);
        assert_eq!(answer.editor_text, None);
        assert!(answer.tree.is_none());
    }

    #[test]
    fn navigate_answer_requires_cancelled() {
        assert!(parse_answer::<NavigateAnswer>(r#"{}"#).is_err());
        assert!(parse_answer::<NavigateAnswer>(r#"{"cancelled": "no"}"#).is_err());
        assert!(parse_answer::<NavigateAnswer>(r#"{"cancelled": null}"#).is_err());
    }

    #[test]
    fn navigate_answer_keeps_editor_text_and_tree() {
        let answer = parse_answer::<NavigateAnswer>(
            r#"{"cancelled": false, "editorText": "typed text",
                "tree": {"leafId": "l", "entries": [{"id": "i", "depth": 0, "kind": "user",
                "text": "t", "onPath": true}]}}"#,
        )
        .unwrap();
        assert!(!answer.cancelled);
        assert_eq!(answer.editor_text.as_deref(), Some("typed text"));
        let tree = answer.tree.unwrap();
        assert_eq!(tree.leaf_id.as_deref(), Some("l"));
        assert_eq!(tree.entries.len(), 1);
    }

    #[test]
    fn navigate_answer_reads_an_error() {
        let error = parse_answer::<NavigateAnswer>(r#"{"error": "Entry missing"}"#).unwrap_err();
        assert_eq!(error.to_string(), "Entry missing");
    }

    #[test]
    fn extension_state_starts_empty() {
        let state = ExtensionState::default();
        assert!(state.tree.is_none());
        assert!(!state.tree_loading);
        assert_eq!(state.tree_error, None);
        assert!(!state.open_tree);
        assert_eq!(state.composer_text, None);
        assert!(state.deferred.is_empty());
    }

    #[test]
    fn install_directory_is_named_for_omps_extension() {
        let directory = install_directory();
        assert_eq!(
            directory.file_name(),
            Some(std::ffi::OsStr::new("flint-omp-extension"))
        );
        assert!(directory.is_absolute());
    }

    #[test]
    fn command_prefix_is_flint_dash() {
        assert_eq!(COMMAND_PREFIX, "flint-");
        for command in [TREE_COMMAND, NAVIGATE_COMMAND, CLEAR_COMMAND, BTW_COMMAND] {
            assert!(command.starts_with(COMMAND_PREFIX), "{command}");
        }
    }

    #[test]
    fn attach_creates_nested_directories_and_preserves_arguments() {
        let directory = tempfile::tempdir().unwrap();
        let install = directory.path().join("one/two/three");
        let mut command = extension_command();
        command.arguments.push("--verbose".to_string());
        command
            .environment
            .push(("OMP_KEY".to_string(), "value".to_string()));
        attach(&mut command, &install);
        let path = install.join("flint.ts");
        assert_eq!(
            command.arguments,
            [
                "acp".to_string(),
                "--verbose".to_string(),
                "-e".to_string(),
                path.to_string_lossy().into_owned(),
            ]
        );
        assert_eq!(
            command.environment,
            [("OMP_KEY".to_string(), "value".to_string())]
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), SOURCE);
    }

    #[test]
    fn attach_appends_even_when_the_same_file_is_already_written() {
        let directory = tempfile::tempdir().unwrap();
        let install = directory.path().join("extension");
        std::fs::create_dir_all(&install).unwrap();
        std::fs::write(install.join("flint.ts"), SOURCE).unwrap();
        let mut command = extension_command();
        attach(&mut command, &install);
        assert_eq!(
            command.arguments,
            [
                "acp".to_string(),
                "-e".to_string(),
                install.join("flint.ts").to_string_lossy().into_owned(),
            ]
        );
        assert_eq!(
            std::fs::read_to_string(install.join("flint.ts")).unwrap(),
            SOURCE
        );
    }

    #[test]
    fn attach_does_not_repeat_its_extension_argument() {
        let directory = tempfile::tempdir().unwrap();
        let install = directory.path().join("extension");
        let mut command = extension_command();
        attach(&mut command, &install);
        attach(&mut command, &install);
        assert_eq!(
            command.arguments,
            [
                "acp".to_string(),
                "-e".to_string(),
                install.join("flint.ts").to_string_lossy().into_owned(),
            ]
        );
    }

    #[test]
    fn attach_overwrites_stale_extension_text() {
        let directory = tempfile::tempdir().unwrap();
        let install = directory.path().join("extension");
        std::fs::create_dir_all(&install).unwrap();
        std::fs::write(install.join("flint.ts"), "stale").unwrap();
        let mut command = extension_command();
        attach(&mut command, &install);
        assert_eq!(
            std::fs::read_to_string(install.join("flint.ts")).unwrap(),
            SOURCE
        );
        assert_eq!(
            command.arguments.last().unwrap().as_str(),
            install.join("flint.ts").to_string_lossy().as_ref()
        );
    }

    #[test]
    fn attach_failure_leaves_arguments_and_environment_alone() {
        let directory = tempfile::tempdir().unwrap();
        let blocker = directory.path().join("blocker");
        std::fs::write(&blocker, "not a directory").unwrap();
        let mut command = extension_command();
        command.arguments.push("--flag".to_string());
        command.environment.push(("K".to_string(), "V".to_string()));
        attach(&mut command, &blocker.join("extension"));
        assert_eq!(command.arguments, ["acp", "--flag"]);
        assert_eq!(command.environment, [("K".to_string(), "V".to_string())]);
    }

    #[test]
    fn attach_writes_into_a_directory_with_spaces() {
        let directory = tempfile::tempdir().unwrap();
        let install = directory.path().join("with spaces").join("ext dir");
        let mut command = extension_command();
        attach(&mut command, &install);
        let expected = install.join("flint.ts");
        assert_eq!(
            command.arguments,
            [
                "acp".to_string(),
                "-e".to_string(),
                expected.to_string_lossy().into_owned(),
            ]
        );
        assert!(expected.exists());
    }

    #[test]
    fn attach_keeps_an_existing_extension_argument_path() {
        let directory = tempfile::tempdir().unwrap();
        let install = directory.path().join("ext");
        let mut command = extension_command();
        command
            .arguments
            .extend(["-e".to_string(), "/old/path.ts".to_string()]);
        attach(&mut command, &install);
        assert_eq!(command.arguments[0], "acp");
        assert_eq!(command.arguments[1], "-e");
        assert_eq!(command.arguments[2], "/old/path.ts");
        assert_eq!(command.arguments[3], "-e");
        assert_eq!(
            command.arguments[4],
            install.join("flint.ts").to_string_lossy().into_owned()
        );
    }
}
