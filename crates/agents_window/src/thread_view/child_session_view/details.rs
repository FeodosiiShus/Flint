use super::*;

pub(super) fn subagent_role(subagent: &Subagent) -> Option<SharedString> {
    (!subagent.agent.trim().is_empty()
        && !subagent_name(subagent).eq_ignore_ascii_case(&subagent.agent))
    .then(|| subagent.agent.clone())
}

pub(super) fn child_role(child: &ChildSession) -> Option<SharedString> {
    child
        .description
        .clone()
        .filter(|role| Some(role) != child.title.as_ref() && *role != child.label())
}

pub(super) fn child_time(child: &ChildSession, now: Instant) -> Option<Duration> {
    child.duration.or_else(|| {
        child
            .timed
            .then(|| now.saturating_duration_since(child.started))
    })
}

pub(super) fn family<'a>(thread: &'a AgentThread, id: &str) -> Vec<(usize, &'a ChildSession)> {
    fn gather<'a>(
        thread: &'a AgentThread,
        id: &str,
        depth: usize,
        found: &mut Vec<(usize, &'a ChildSession)>,
    ) {
        let Some(child) = thread.children.get(id) else {
            return;
        };
        if found.iter().any(|(_, seen)| seen.id == child.id) {
            return;
        }
        found.push((depth, child));
        for entry in &child.entries {
            if let ChildEntry::Child(id) = entry {
                gather(thread, id, depth + 1, found);
            }
        }
    }
    let mut found = Vec::new();
    gather(thread, id, 0, &mut found);
    found
}

pub(super) fn numbers(tool_count: u64, time: Option<Duration>) -> String {
    let tools = match tool_count {
        0 => None,
        1 => Some("1 tool".to_string()),
        count => Some(format!("{count} tools")),
    };
    tools
        .into_iter()
        .chain(time.map(format_duration))
        .collect::<Vec<_>>()
        .join(" · ")
}

pub(super) fn holds_running_subagent(thread: &AgentThread, entry: &ThreadEntry) -> bool {
    match entry {
        ThreadEntry::Tool(tool) => tool
            .reading(ToolEntry::subagents)
            .iter()
            .any(|subagent| SubagentState::of_subagent(subagent.status).is_running()),
        ThreadEntry::Subagent(id) => family(thread, id)
            .iter()
            .any(|(_, child)| child.is_running()),
        ThreadEntry::User { .. }
        | ThreadEntry::Assistant { .. }
        | ThreadEntry::Thought { .. }
        | ThreadEntry::Notice { .. }
        | ThreadEntry::TurnEnd(_) => false,
    }
}
