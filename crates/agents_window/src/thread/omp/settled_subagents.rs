use serde_json::Value;

use super::string_at;
use crate::thread::{AgentThread, SubagentStatus, ThreadEntry, ToolEntry};

const COMPLETED: &str = "completed";
const FAILED: &str = "failed";
const ABORTED: &str = "aborted";
const ENDED: [&str; 3] = [COMPLETED, FAILED, ABORTED];

struct SettledSubagent<'a> {
    id: &'a str,
    status: &'static str,
    milliseconds: Option<u64>,
}

impl AgentThread {
    pub(in crate::thread) fn settle_waited_subagents(&mut self, raw_output: &Value) {
        let jobs = raw_output
            .pointer("/details/jobs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten();
        let settled = jobs
            .filter(|job| string_at(Some(job), "type") == Some("task"))
            .filter_map(|job| {
                Some(SettledSubagent {
                    id: string_at(Some(job), "id")?,
                    status: match string_at(Some(job), "status")? {
                        "completed" => COMPLETED,
                        "failed" => FAILED,
                        "cancelled" => ABORTED,
                        _ => return None,
                    },
                    milliseconds: job.get("durationMs").and_then(Value::as_u64),
                })
            })
            .collect::<Vec<_>>();
        self.settle_subagents(&settled);
    }

    pub(in crate::thread) fn settle_reported_subagents(&mut self, report: &str) {
        let settled = report
            .lines()
            .filter_map(|line| {
                let (id, outcome) = line.strip_prefix("Background job ")?.split_once(' ')?;
                let status = if outcome.starts_with("finished") {
                    COMPLETED
                } else if outcome.starts_with("failed") {
                    FAILED
                } else if outcome.starts_with("was cancelled") {
                    ABORTED
                } else {
                    return None;
                };
                Some(SettledSubagent {
                    id,
                    status,
                    milliseconds: None,
                })
            })
            .collect::<Vec<_>>();
        self.settle_subagents(&settled);
    }

    fn settle_subagents(&mut self, settled: &[SettledSubagent]) {
        if settled.is_empty() {
            return;
        }
        self.settle_unfinished_subagents(|id| settled.iter().find(|subagent| subagent.id == id));
    }

    pub(in crate::thread) fn has_unfinished_subagents(&self) -> bool {
        self.entries.iter().any(|entry| match entry {
            ThreadEntry::Tool(tool) => {
                tool.reading(ToolEntry::subagents)
                    .iter()
                    .any(|subagent| match subagent.status {
                        SubagentStatus::Pending | SubagentStatus::Running => true,
                        SubagentStatus::Completed
                        | SubagentStatus::Failed
                        | SubagentStatus::Aborted => false,
                    })
            }
            ThreadEntry::User { .. }
            | ThreadEntry::Assistant { .. }
            | ThreadEntry::Thought { .. }
            | ThreadEntry::Subagent(_)
            | ThreadEntry::Notice { .. }
            | ThreadEntry::TurnEnd(_) => false,
        })
    }

    pub(in crate::thread) fn stop_unfinished_subagents(&mut self) {
        let stopped = SettledSubagent {
            id: "",
            status: ABORTED,
            milliseconds: None,
        };
        self.settle_unfinished_subagents(|_| Some(&stopped));
    }

    fn settle_unfinished_subagents<'a>(
        &mut self,
        outcome_of: impl Fn(&str) -> Option<&'a SettledSubagent<'a>>,
    ) {
        self.entries.update_each(|entry| match entry {
            ThreadEntry::Tool(tool) => settle_unfinished_subagents_of(tool, &outcome_of),
            ThreadEntry::User { .. }
            | ThreadEntry::Assistant { .. }
            | ThreadEntry::Thought { .. }
            | ThreadEntry::Subagent(_)
            | ThreadEntry::Notice { .. }
            | ThreadEntry::TurnEnd(_) => false,
        });
    }
}

fn settle_unfinished_subagents_of<'a>(
    tool: &mut ToolEntry,
    outcome_of: impl Fn(&str) -> Option<&'a SettledSubagent<'a>>,
) -> bool {
    let progress = tool
        .raw_output
        .as_mut()
        .and_then(|output| output.pointer_mut("/details/progress"))
        .and_then(Value::as_array_mut);
    let mut has_changed = false;
    for subagent in progress.into_iter().flatten() {
        let has_ended =
            string_at(Some(subagent), "status").is_some_and(|status| ENDED.contains(&status));
        let outcome = string_at(Some(subagent), "id")
            .filter(|_| !has_ended)
            .and_then(&outcome_of);
        let (Some(outcome), Some(subagent)) = (outcome, subagent.as_object_mut()) else {
            continue;
        };
        subagent.insert("status".into(), outcome.status.into());
        if let Some(milliseconds) = outcome.milliseconds {
            subagent.insert("durationMs".into(), milliseconds.into());
        }
        has_changed = true;
    }
    if has_changed {
        tool.forget_readings();
    }
    has_changed
}
