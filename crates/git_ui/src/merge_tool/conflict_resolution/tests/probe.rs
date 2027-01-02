use std::{cell::RefCell, rc::Rc};

use gpui::App;

use super::super::driver::DriverEffects;
use super::{BranchNotice, DialogCall};
use crate::merge_tool::conflicts_dialog::request::{ConflictsDialogRequest, ConflictsDialogResult};
#[derive(Clone, Copy)]
pub(super) enum DialogBehavior {
    CloseUnresolved { should_finish_merge: bool },
    ResolveThenClose { should_finish_merge: bool },
    ResolveOutsideThenClose { should_finish_merge: bool },
    DropWithoutResult,
}

#[derive(Default)]
pub(super) struct Probe {
    pub(super) dialogs: Rc<RefCell<Vec<DialogCall>>>,
    pub(super) notices: Rc<RefCell<Vec<BranchNotice>>>,
}

impl Probe {
    pub(super) fn effects(&self, behavior: DialogBehavior) -> DriverEffects {
        let dialogs = self.dialogs.clone();
        let notices = Rc::downgrade(&self.notices);
        DriverEffects {
            open_dialog: Rc::new(move |request: ConflictsDialogRequest, cx: &mut App| {
                let ConflictsDialogRequest {
                    repository,
                    entries,
                    texts,
                    description,
                    reversed,
                    on_closed,
                    ..
                } = request;
                dialogs.borrow_mut().push(DialogCall {
                    paths: entries
                        .iter()
                        .map(|entry| entry.path.as_unix_str().to_string())
                        .collect(),
                    texts,
                    description,
                    reversed,
                });
                match behavior {
                    DialogBehavior::CloseUnresolved {
                        should_finish_merge,
                    } => on_closed(
                        ConflictsDialogResult {
                            processed_files: Vec::new(),
                            should_finish_merge,
                        },
                        cx,
                    ),
                    DialogBehavior::ResolveThenClose {
                        should_finish_merge,
                    }
                    | DialogBehavior::ResolveOutsideThenClose {
                        should_finish_merge,
                    } => {
                        let processed_files =
                            if matches!(behavior, DialogBehavior::ResolveThenClose { .. }) {
                                entries.iter().map(|entry| entry.path.clone()).collect()
                            } else {
                                Vec::new()
                            };
                        let conflicts: Vec<_> = entries
                            .iter()
                            .map(|entry| (entry.path.clone(), entry.stages))
                            .collect();
                        cx.spawn(async move |cx| {
                            let accepted = repository.update(cx, |repository, cx| {
                                repository.accept_conflict_side(conflicts, false, false, cx)
                            });
                            accepted.await.expect("the dialog accepts every conflict");
                            cx.update(|app| {
                                on_closed(
                                    ConflictsDialogResult {
                                        processed_files,
                                        should_finish_merge,
                                    },
                                    app,
                                )
                            });
                        })
                        .detach();
                    }
                    DialogBehavior::DropWithoutResult => drop(on_closed),
                }
            }),
            notify: Rc::new(move |notice: BranchNotice, _cx: &mut App| {
                if let Some(notices) = notices.upgrade() {
                    notices.borrow_mut().push(notice)
                }
            }),
            save_documents: Rc::new(|_cx: &mut App| gpui::Task::ready(Ok(()))),
        }
    }

    pub(super) fn dialog_count(&self) -> usize {
        self.dialogs.borrow().len()
    }

    pub(super) fn notice_titles(&self) -> Vec<Option<String>> {
        self.notices
            .borrow()
            .iter()
            .map(|notice| notice.title.as_ref().map(|title| title.to_string()))
            .collect()
    }
}

use super::{
    ConflictParams, RebaseCustomizerSpec, ResolveMode, ResolverBehavior, TestAppContext,
    both_modified, dot_git, rebase_in_progress, run, setup,
};
use git::repository::RepositoryOperation;

#[gpui::test]
async fn rebase_is_not_continued_by_a_dismissed_dialog_after_files_are_resolved_outside(
    cx: &mut TestAppContext,
) {
    let harness = setup(&[both_modified("a.txt")], cx).await;
    harness
        .fs
        .set_operation_in_progress_for_repo(dot_git(), Some(RepositoryOperation::Rebase));
    let probe = Probe::default();

    let outcome = run(
        &harness,
        &probe,
        DialogBehavior::ResolveOutsideThenClose {
            should_finish_merge: false,
        },
        ConflictParams::for_rebase_process(RebaseCustomizerSpec {
            upstream: None,
            branch: None,
            initial_branch: None,
        }),
        ResolverBehavior::ContinueRebase,
        ResolveMode::Initial,
        cx,
    )
    .await;

    assert!(!outcome.proceed);
    assert!(outcome.all_resolved);
    assert!(rebase_in_progress(&harness));
    assert!(probe.notices.borrow().is_empty());
}
