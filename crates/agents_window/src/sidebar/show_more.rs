use std::path::Path;

use ui::{ButtonLike, ButtonStyle};

use super::*;
use crate::design::SESSION_ROW_HEIGHT;

pub(super) const VISIBLE_SESSIONS_PER_PROJECT: usize = 5;

pub(super) fn is_shown_when_folded(
    session: &SessionSummary,
    active_session: Option<ThreadId>,
    renaming_session: Option<ThreadId>,
    selected_session: Option<ThreadId>,
) -> bool {
    Some(session.id) == active_session
        || Some(session.id) == renaming_session
        || Some(session.id) == selected_session
        || session.status != AgentThreadStatus::Completed
        || matches!(
            session.activity,
            Some(
                ActivityIndicatorKind::Running
                    | ActivityIndicatorKind::Completed
                    | ActivityIndicatorKind::NeedsAttention
                    | ActivityIndicatorKind::Failed
            )
        )
}

impl AgentsSidebar {
    pub(super) fn toggle_project_sessions(&mut self, project: &Arc<Path>, cx: &mut Context<Self>) {
        self.set_project_expanded(project, !self.expanded_projects.contains(project), cx);
    }

    fn first_folded_hidden_session(&self, project: &Arc<Path>) -> Option<ThreadId> {
        let renaming_session = self.renaming.as_ref().map(|renaming| renaming.id);
        let selected_session = match self.selection {
            Some(EntryId::Session(id)) => Some(id),
            Some(EntryId::Project(_)) | Some(EntryId::ShowMore(_)) | None => None,
        };
        let mut position = 0;
        for session in &self.snapshot.sessions {
            if session.project.as_ref() != project.as_ref() {
                continue;
            }
            if position >= VISIBLE_SESSIONS_PER_PROJECT
                && !is_shown_when_folded(
                    session,
                    self.snapshot.active_session,
                    renaming_session,
                    selected_session,
                )
            {
                return Some(session.id);
            }
            position += 1;
        }
        None
    }

    pub(super) fn toggle_project_sessions_from_keyboard(
        &mut self,
        project: &Arc<Path>,
        cx: &mut Context<Self>,
    ) {
        let expanded = !self.expanded_projects.contains(project);
        let first_new = expanded
            .then(|| self.first_folded_hidden_session(project))
            .flatten();
        self.set_project_expanded(project, expanded, cx);
        let target = match first_new {
            Some(id) => EntryId::Session(id),
            None => EntryId::ShowMore(project.clone()),
        };
        if let Some(index) = self.index_of(&target) {
            self.select_index(index, cx);
        }
    }

    pub(super) fn set_project_expanded(
        &mut self,
        project: &Arc<Path>,
        expanded: bool,
        cx: &mut Context<Self>,
    ) {
        if expanded {
            self.expanded_projects.insert(project.clone());
        } else {
            self.expanded_projects.remove(project);
        }
        self.update_entries(cx);
    }

    pub(super) fn render_show_more(
        &self,
        row: &ShowMoreEntry,
        has_keyboard_cursor: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let path = row.project.to_string_lossy();
        let label = row.label;
        let selector = format!(
            "agent-project-{}-{path}",
            if row.expanded {
                "show-less"
            } else {
                "show-more"
            }
        );
        let focus_border = cx.theme().colors().panel_focused_border;
        let project = row.project.clone();
        let button = ButtonLike::new(SharedString::from(selector.clone()))
            .style(ButtonStyle::Ghost)
            .full_width()
            .height(SESSION_ROW_HEIGHT.into())
            .horizontal_padding(px(8.), px(8.))
            .aria_label(label)
            .aria_expanded(row.expanded)
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(
                        Icon::new(if row.expanded {
                            IconName::ChevronUp
                        } else {
                            IconName::ChevronDown
                        })
                        .size(IconSize::Small)
                        .color(Color::Muted),
                    )
                    .child(Label::new(label).color(Color::Muted)),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.selection = None;
                this.toggle_project_sessions(&project, cx);
                if let Some(index) = this.index_of(&EntryId::ShowMore(project.clone())) {
                    this.reveal_entry(index);
                }
            }));

        div()
            .px(SIDE_INSET)
            .pb(px(2.))
            .child(
                div()
                    .debug_selector(move || selector)
                    .when(has_keyboard_cursor, |this| {
                        this.shadow(vec![keyboard_focus_ring(focus_border)])
                    })
                    .child(button),
            )
            .into_any_element()
    }
}
