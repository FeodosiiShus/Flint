use collections::HashMap;
use gpui::Global;
use std::path::{Path, PathBuf};
use ui::ActivityIndicatorKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AgentActivityId(u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Starting,
    Working,
    NeedsApproval,
    Completed,
    Failed,
    Closed,
    Idle,
}

struct Session {
    directory: PathBuf,
    canonical_directory: Option<PathBuf>,
    phase: Phase,
}

impl Session {
    fn in_project(&self, project: &Path) -> bool {
        self.directory.starts_with(project)
            || self
                .canonical_directory
                .as_ref()
                .is_some_and(|path| path.starts_with(project))
    }
}

#[derive(Default)]
pub struct AgentActivity {
    next_id: u64,
    sessions: HashMap<AgentActivityId, Session>,
}

impl Global for AgentActivity {}

impl AgentActivity {
    pub fn register_session(&mut self, directory: PathBuf) -> AgentActivityId {
        self.next_id += 1;
        let id = AgentActivityId(self.next_id);
        self.sessions.insert(
            id,
            Session {
                directory,
                canonical_directory: None,
                phase: Phase::Starting,
            },
        );
        id
    }

    pub fn set_canonical_directory(&mut self, id: AgentActivityId, path: PathBuf) {
        if let Some(session) = self.sessions.get_mut(&id) {
            session.canonical_directory = Some(path);
        }
    }

    pub fn remove_session(&mut self, id: AgentActivityId) {
        self.sessions.remove(&id);
    }

    pub fn session_starting(&mut self, id: AgentActivityId) {
        self.set_phase(id, Phase::Starting);
    }

    pub fn session_working(&mut self, id: AgentActivityId) {
        self.set_phase(id, Phase::Working);
    }

    pub fn session_needs_approval(&mut self, id: AgentActivityId) {
        self.set_phase(id, Phase::NeedsApproval);
    }

    pub fn session_idle(&mut self, id: AgentActivityId) {
        if let Some(session) = self.sessions.get_mut(&id) {
            session.phase = match session.phase {
                Phase::Starting => Phase::Idle,
                Phase::Working | Phase::NeedsApproval => Phase::Completed,
                phase => phase,
            };
        }
    }

    pub fn session_failed(&mut self, id: AgentActivityId) {
        self.set_phase(id, Phase::Failed);
    }

    pub fn session_closed(&mut self, id: AgentActivityId) {
        self.set_phase(id, Phase::Closed);
    }

    pub fn session_turn_finished(&mut self, id: AgentActivityId) {
        if let Some(session) = self.sessions.get_mut(&id) {
            session.phase = match session.phase {
                Phase::Starting | Phase::Working | Phase::NeedsApproval | Phase::Completed => {
                    Phase::Completed
                }
                Phase::Failed => Phase::Failed,
                Phase::Closed => Phase::Closed,
                Phase::Idle => Phase::Idle,
            };
        }
    }

    pub fn visit_session(&mut self, id: AgentActivityId) {
        if let Some(session) = self.sessions.get_mut(&id) {
            if session.phase == Phase::Completed {
                session.phase = Phase::Idle;
            }
        }
    }

    pub fn visit_project(&mut self, project: &Path) {
        for session in self.sessions.values_mut() {
            if session.in_project(project) && session.phase == Phase::Completed {
                session.phase = Phase::Idle;
            }
        }
    }

    pub fn session_activity(&self, id: AgentActivityId) -> Option<ActivityIndicatorKind> {
        let session = self.sessions.get(&id)?;
        match session.phase {
            Phase::Starting | Phase::Working => Some(ActivityIndicatorKind::Running),
            Phase::NeedsApproval => Some(ActivityIndicatorKind::NeedsAttention),
            Phase::Completed => Some(ActivityIndicatorKind::Completed),
            Phase::Failed => Some(ActivityIndicatorKind::Failed),
            Phase::Closed => Some(ActivityIndicatorKind::Closed),
            Phase::Idle => None,
        }
    }

    pub fn project_activity(&self, project: &Path) -> Option<ActivityIndicatorKind> {
        self.matching_activity(|session| session.in_project(project))
    }

    pub fn workspace_activity(
        &self,
        workspace: &crate::Workspace,
        cx: &gpui::App,
    ) -> Option<ActivityIndicatorKind> {
        self.matching_activity(|session| {
            workspace
                .visible_worktrees(cx)
                .any(|worktree| session.in_project(&worktree.read(cx).abs_path()))
        })
    }

    fn matching_activity(
        &self,
        matches: impl Fn(&Session) -> bool,
    ) -> Option<ActivityIndicatorKind> {
        let mut activity = None;
        for session in self.sessions.values() {
            if !matches(session) {
                continue;
            }
            match session.phase {
                Phase::Starting | Phase::Working => {
                    return Some(ActivityIndicatorKind::Running);
                }
                Phase::NeedsApproval => {
                    activity = Some(ActivityIndicatorKind::NeedsAttention);
                }
                Phase::Failed => {
                    if activity != Some(ActivityIndicatorKind::NeedsAttention) {
                        activity = Some(ActivityIndicatorKind::Failed);
                    }
                }
                Phase::Completed => {
                    if activity.is_none() {
                        activity = Some(ActivityIndicatorKind::Completed);
                    }
                }
                Phase::Closed | Phase::Idle => {}
            }
        }
        activity
    }

    fn set_phase(&mut self, id: AgentActivityId, phase: Phase) {
        if let Some(session) = self.sessions.get_mut(&id) {
            session.phase = phase;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn project(path: &str) -> PathBuf {
        PathBuf::from(path)
    }

    #[test]
    fn starting_is_running_until_idle() {
        let mut activity = AgentActivity::default();
        let id = activity.register_session(project("/repo"));
        assert_eq!(
            activity.session_activity(id),
            Some(ActivityIndicatorKind::Running)
        );
        assert_eq!(
            activity.project_activity(Path::new("/repo")),
            Some(ActivityIndicatorKind::Running)
        );

        activity.session_idle(id);
        assert_eq!(activity.session_activity(id), None);
        assert_eq!(activity.project_activity(Path::new("/repo")), None);
    }

    #[test]
    fn working_then_idle_completes() {
        let mut activity = AgentActivity::default();
        let id = activity.register_session(project("/repo"));
        activity.session_working(id);
        assert_eq!(
            activity.session_activity(id),
            Some(ActivityIndicatorKind::Running)
        );

        activity.session_idle(id);
        assert_eq!(
            activity.session_activity(id),
            Some(ActivityIndicatorKind::Completed)
        );
    }

    #[test]
    fn turn_finished_marks_active_phases_completed() {
        let mut activity = AgentActivity::default();
        let starting = activity.register_session(project("/repo"));
        activity.session_turn_finished(starting);
        assert_eq!(
            activity.session_activity(starting),
            Some(ActivityIndicatorKind::Completed)
        );

        let working = activity.register_session(project("/repo"));
        activity.session_working(working);
        activity.session_turn_finished(working);
        assert_eq!(
            activity.session_activity(working),
            Some(ActivityIndicatorKind::Completed)
        );

        let needs_approval = activity.register_session(project("/repo"));
        activity.session_needs_approval(needs_approval);
        activity.session_turn_finished(needs_approval);
        assert_eq!(
            activity.session_activity(needs_approval),
            Some(ActivityIndicatorKind::Completed)
        );

        let completed = activity.register_session(project("/repo"));
        activity.session_working(completed);
        activity.session_turn_finished(completed);
        activity.session_turn_finished(completed);
        assert_eq!(
            activity.session_activity(completed),
            Some(ActivityIndicatorKind::Completed)
        );

        let failed = activity.register_session(project("/repo"));
        activity.session_failed(failed);
        activity.session_turn_finished(failed);
        assert_eq!(
            activity.session_activity(failed),
            Some(ActivityIndicatorKind::Failed)
        );

        let closed = activity.register_session(project("/repo"));
        activity.session_closed(closed);
        activity.session_turn_finished(closed);
        assert_eq!(
            activity.session_activity(closed),
            Some(ActivityIndicatorKind::Closed)
        );

        let idle = activity.register_session(project("/repo"));
        activity.session_idle(idle);
        activity.session_turn_finished(idle);
        assert_eq!(activity.session_activity(idle), None);
    }

    #[test]
    fn needs_approval_requests_attention_and_idle_completes() {
        let mut activity = AgentActivity::default();
        let id = activity.register_session(project("/repo"));
        activity.session_needs_approval(id);
        assert_eq!(
            activity.session_activity(id),
            Some(ActivityIndicatorKind::NeedsAttention)
        );
        assert_eq!(
            activity.project_activity(Path::new("/repo")),
            Some(ActivityIndicatorKind::NeedsAttention)
        );

        activity.session_idle(id);
        assert_eq!(
            activity.session_activity(id),
            Some(ActivityIndicatorKind::Completed)
        );
    }

    #[test]
    fn failed_and_closed_report_their_indicators() {
        let mut activity = AgentActivity::default();
        let failed = activity.register_session(project("/repo"));
        activity.session_failed(failed);
        assert_eq!(
            activity.session_activity(failed),
            Some(ActivityIndicatorKind::Failed)
        );
        activity.session_idle(failed);
        assert_eq!(
            activity.session_activity(failed),
            Some(ActivityIndicatorKind::Failed)
        );

        let closed = activity.register_session(project("/repo"));
        activity.session_closed(closed);
        assert_eq!(
            activity.session_activity(closed),
            Some(ActivityIndicatorKind::Closed)
        );
        activity.session_idle(closed);
        assert_eq!(
            activity.session_activity(closed),
            Some(ActivityIndicatorKind::Closed)
        );
    }

    #[test]
    fn visit_session_clears_only_completed() {
        let mut activity = AgentActivity::default();
        let completed = activity.register_session(project("/repo"));
        activity.session_working(completed);
        activity.session_idle(completed);
        activity.visit_session(completed);
        assert_eq!(activity.session_activity(completed), None);

        let running = activity.register_session(project("/repo"));
        activity.session_working(running);
        activity.visit_session(running);
        assert_eq!(
            activity.session_activity(running),
            Some(ActivityIndicatorKind::Running)
        );

        let failed = activity.register_session(project("/repo"));
        activity.session_failed(failed);
        activity.visit_session(failed);
        assert_eq!(
            activity.session_activity(failed),
            Some(ActivityIndicatorKind::Failed)
        );

        let needs_attention = activity.register_session(project("/repo"));
        activity.session_needs_approval(needs_attention);
        activity.visit_session(needs_attention);
        assert_eq!(
            activity.session_activity(needs_attention),
            Some(ActivityIndicatorKind::NeedsAttention)
        );
    }

    #[test]
    fn visit_project_clears_completed_sessions_in_project_tree() {
        let mut activity = AgentActivity::default();
        let root = activity.register_session(project("/repo"));
        activity.session_working(root);
        activity.session_idle(root);

        let nested = activity.register_session(project("/repo/packages/app"));
        activity.session_working(nested);
        activity.session_idle(nested);

        let sibling = activity.register_session(project("/repo-other"));
        activity.session_working(sibling);
        activity.session_idle(sibling);

        let running = activity.register_session(project("/repo/sub"));
        activity.session_working(running);

        let failed = activity.register_session(project("/repo/failed"));
        activity.session_failed(failed);

        activity.visit_project(Path::new("/repo"));

        assert_eq!(activity.session_activity(root), None);
        assert_eq!(activity.session_activity(nested), None);
        assert_eq!(
            activity.session_activity(sibling),
            Some(ActivityIndicatorKind::Completed)
        );
        assert_eq!(
            activity.session_activity(running),
            Some(ActivityIndicatorKind::Running)
        );
        assert_eq!(
            activity.session_activity(failed),
            Some(ActivityIndicatorKind::Failed)
        );
    }

    #[test]
    fn resuming_work_shows_running_again() {
        let mut activity = AgentActivity::default();
        let id = activity.register_session(project("/repo"));
        activity.session_working(id);
        activity.session_idle(id);
        assert_eq!(
            activity.session_activity(id),
            Some(ActivityIndicatorKind::Completed)
        );

        activity.session_working(id);
        assert_eq!(
            activity.session_activity(id),
            Some(ActivityIndicatorKind::Running)
        );

        activity.session_idle(id);
        activity.session_starting(id);
        assert_eq!(
            activity.session_activity(id),
            Some(ActivityIndicatorKind::Running)
        );
    }

    #[test]
    fn project_activity_prefers_highest_priority() {
        let mut activity = AgentActivity::default();
        let repo = Path::new("/repo");

        let completed = activity.register_session(project("/repo/completed"));
        activity.session_working(completed);
        activity.session_idle(completed);
        assert_eq!(
            activity.project_activity(repo),
            Some(ActivityIndicatorKind::Completed)
        );

        let failed = activity.register_session(project("/repo/failed"));
        activity.session_failed(failed);
        assert_eq!(
            activity.project_activity(repo),
            Some(ActivityIndicatorKind::Failed)
        );

        let needs_approval = activity.register_session(project("/repo/approval"));
        activity.session_needs_approval(needs_approval);
        assert_eq!(
            activity.project_activity(repo),
            Some(ActivityIndicatorKind::NeedsAttention)
        );

        let working = activity.register_session(project("/repo/working"));
        activity.session_working(working);
        assert_eq!(
            activity.project_activity(repo),
            Some(ActivityIndicatorKind::Running)
        );

        let closed = activity.register_session(project("/repo/closed"));
        activity.session_closed(closed);
        assert_eq!(
            activity.project_activity(repo),
            Some(ActivityIndicatorKind::Running)
        );
        assert_eq!(activity.project_activity(Path::new("/repo/closed")), None);
        assert_eq!(activity.project_activity(Path::new("/repo-other")), None);
    }

    #[test]
    fn remove_session_clears_project_activity() {
        let mut activity = AgentActivity::default();
        let id = activity.register_session(project("/repo"));
        activity.session_working(id);
        assert_eq!(
            activity.project_activity(Path::new("/repo")),
            Some(ActivityIndicatorKind::Running)
        );

        activity.remove_session(id);
        assert_eq!(activity.session_activity(id), None);
        assert_eq!(activity.project_activity(Path::new("/repo")), None);
    }

    #[test]
    fn missing_session_operations_are_noops() {
        let mut activity = AgentActivity::default();
        let id = activity.register_session(project("/repo"));
        activity.remove_session(id);
        activity.session_starting(id);
        activity.session_working(id);
        activity.session_needs_approval(id);
        activity.session_idle(id);
        activity.session_failed(id);
        activity.session_closed(id);
        activity.session_turn_finished(id);
        activity.visit_session(id);
        assert_eq!(activity.session_activity(id), None);
        assert_eq!(activity.project_activity(Path::new("/repo")), None);
    }
}
