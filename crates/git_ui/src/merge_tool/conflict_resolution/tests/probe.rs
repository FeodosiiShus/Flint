use std::{cell::RefCell, rc::Rc};

use gpui::App;

use super::super::driver::DriverEffects;
use super::{BranchNotice, DialogBehavior, DialogCall};
use crate::merge_tool::conflicts_dialog::request::{ConflictsDialogRequest, ConflictsDialogResult};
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
                    } => {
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
                                        processed_files: Vec::new(),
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
