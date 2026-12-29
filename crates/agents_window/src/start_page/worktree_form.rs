use git_ui_core::worktree_dialog::{NewWorktreePrefill, is_valid_branch_name};
use gpui::{App, Context, Window};

use super::*;

const PROPOSAL_WORDS: usize = 5;
const PROPOSAL_LENGTH: usize = 48;

fn proposed_branch_name(prompt: &str) -> Option<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    for character in prompt.chars().flat_map(char::to_lowercase) {
        if character.is_alphanumeric() {
            current.push(character);
        } else if !current.is_empty() {
            words.push(std::mem::take(&mut current));
            if words.len() == PROPOSAL_WORDS {
                break;
            }
        }
    }
    if !current.is_empty() && words.len() < PROPOSAL_WORDS {
        words.push(current);
    }
    if words.is_empty() {
        return None;
    }
    let candidate: String = words.join("-").chars().take(PROPOSAL_LENGTH).collect();
    is_valid_branch_name(&candidate).then_some(candidate)
}

impl AgentsWindow {
    pub(crate) fn worktree_form_prefill(&self, cx: &App) -> NewWorktreePrefill {
        let prompt = self.prompt_editor.read(cx).text(cx);
        NewWorktreePrefill {
            repository: self.checkouts.work_directory.clone(),
            branch_name: proposed_branch_name(&prompt),
            ..NewWorktreePrefill::default()
        }
    }

    pub(crate) fn refuse_worktree(
        &mut self,
        problem: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.refused_worktree = Some(Err(problem.clone()));
        self.error = Some(problem.clone().into());
        if let Some(form) = self.worktree_form.clone() {
            form.update(cx, |form, cx| form.reject_submit(&problem, cx));
            let focus_handle = form.read(cx).problem_focus_handle(&problem, cx);
            window.focus(&focus_handle, cx);
        }
        cx.notify();
    }
}
