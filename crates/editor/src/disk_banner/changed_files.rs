//! What other programs did to the open files, once for each file. The strips of all panes and
//! the notifications only show it, so that a choice made in one place counts everywhere.

use std::sync::Arc;

use collections::HashMap;
use fs::{ContentDigest, MTime};
use gpui::{
    App, AppContext as _, Context, Entity, EntityId, Global, Subscription, Task, WeakEntity, Window,
};
use language::{Buffer, BufferEvent, LineEnding};
use util::ResultExt as _;
use workspace::{Toast, Workspace, notifications::NotificationId};

use super::replaced_edits::{self, Offer};
use crate::Editor;

struct ChangedFileToast;

#[derive(Default)]
pub(super) struct ChangedFiles {
    files: HashMap<EntityId, ChangedFile>,
}

struct GlobalChangedFiles(Entity<ChangedFiles>);

impl Global for GlobalChangedFiles {}

struct ChangedFile {
    buffer: WeakEntity<Buffer>,
    workspace: WeakEntity<Workspace>,
    /// The file on disk has another text than both the editor and what the editor saved last.
    has_conflict: bool,
    /// When the file was written that the conflict is with. A later write is news again.
    conflict_with: Option<MTime>,
    comparison: Option<Task<()>>,
    offers: Vec<Arc<Offer>>,
    /// The user was told about it, by a strip in the window they use or by a notification.
    is_announced: bool,
    _subscriptions: [Subscription; 3],
}

impl ChangedFile {
    fn needs_a_choice(&self) -> bool {
        self.has_conflict || !self.offers.is_empty()
    }

    fn message(&self, cx: &App) -> String {
        if !self.has_conflict
            && let Some(offer) = self.offers.last()
        {
            return offer.message();
        }
        let name = self
            .buffer
            .upgrade()
            .and_then(|buffer| Some(buffer.read(cx).file()?.file_name(cx).to_string()))
            .unwrap_or_else(|| "a file".to_string());
        format!("Another program changed {name}, which has unsaved edits.")
    }
}

/// What a workspace has to do so that its notifications fit the files.
enum Step {
    Announce(EntityId, String),
    Withdraw(EntityId),
    /// Its tabs are closed, and what the user typed must not be lost with them.
    OfferWithoutTab(Arc<Offer>),
}

pub(super) fn init(cx: &mut App) {
    let files = cx.new(|_| ChangedFiles::default());
    cx.set_global(GlobalChangedFiles(files));
}

impl ChangedFiles {
    pub fn global(cx: &App) -> Entity<Self> {
        cx.global::<GlobalChangedFiles>().0.clone()
    }

    pub fn has_conflict(&self, buffer: EntityId) -> bool {
        self.files
            .get(&buffer)
            .is_some_and(|file| file.has_conflict)
    }

    pub fn offer(&self, buffer: EntityId) -> Option<Arc<Offer>> {
        self.files.get(&buffer)?.offers.last().cloned()
    }

    pub fn take_offer(&mut self, buffer: EntityId, cx: &mut Context<Self>) -> Option<Arc<Offer>> {
        let offer = self.files.get_mut(&buffer)?.offers.pop();
        cx.notify();
        offer
    }

    /// Returns false if no tab shows the file.
    pub fn add_offer(&mut self, offer: Arc<Offer>, cx: &mut Context<Self>) -> bool {
        let Some(file) = offer
            .buffer()
            .and_then(|buffer| self.files.get_mut(&buffer.entity_id()))
        else {
            return false;
        };
        file.offers.push(offer);
        file.is_announced = false;
        cx.notify();
        true
    }

    fn follow(
        &mut self,
        buffer: &Entity<Buffer>,
        workspace: WeakEntity<Workspace>,
        cx: &mut Context<Self>,
    ) {
        let id = buffer.entity_id();
        if self.files.contains_key(&id) {
            return;
        }
        let subscriptions = [
            cx.observe(buffer, move |this, _, cx| this.sync_conflict(id, false, cx)),
            cx.subscribe(buffer, move |this, _, event, cx| {
                if matches!(event, BufferEvent::FileHandleChanged) {
                    this.sync_conflict(id, true, cx);
                }
            }),
            cx.observe_release(buffer, move |this, _, _| {
                this.files.remove(&id);
            }),
        ];
        self.files.insert(
            id,
            ChangedFile {
                buffer: buffer.downgrade(),
                workspace,
                has_conflict: false,
                conflict_with: None,
                comparison: None,
                offers: Vec::new(),
                is_announced: false,
                _subscriptions: subscriptions,
            },
        );
        self.sync_conflict(id, true, cx);
    }

    /// Notes or forgets the conflict. A file that was written without another text is no
    /// conflict, so both are compared before anything is said.
    fn sync_conflict(&mut self, id: EntityId, file_changed: bool, cx: &mut Context<Self>) {
        let Some(file) = self.files.get_mut(&id) else {
            return;
        };
        let Some(buffer) = file.buffer.upgrade() else {
            return;
        };
        if !buffer.read(cx).has_conflict() {
            file.comparison = None;
            file.conflict_with = None;
            if std::mem::take(&mut file.has_conflict) {
                cx.notify();
            }
            return;
        }
        if !file_changed && (file.has_conflict || file.comparison.is_some()) {
            return;
        }
        let Some(on_disk) = buffer
            .read(cx)
            .file()
            .and_then(|file| file.as_local())
            .map(|file| file.load(cx))
        else {
            return;
        };
        file.comparison = Some(cx.spawn(async move |this, cx| {
            // Files in another encoding can't be read like this. They count as different.
            let on_disk = on_disk.await.log_err();
            let shown = buffer.read_with(cx, |buffer, _| buffer.as_rope().clone());
            let (is_same, digest) = cx
                .background_spawn(async move {
                    on_disk.map_or((false, None), |mut on_disk| {
                        let digest = ContentDigest::of_bytes(on_disk.as_bytes());
                        LineEnding::normalize(&mut on_disk);
                        let same = shown.len() == on_disk.len() && shown.to_string() == on_disk;
                        (same, Some(digest))
                    })
                })
                .await;
            this.update(cx, |this, cx| this.compared(&buffer, is_same, digest, cx))
                .ok();
        }));
    }

    fn compared(
        &mut self,
        buffer: &Entity<Buffer>,
        is_same: bool,
        digest: Option<ContentDigest>,
        cx: &mut Context<Self>,
    ) {
        let Some(file) = self.files.get_mut(&buffer.entity_id()) else {
            return;
        };
        file.comparison = None;
        let still_conflicts = buffer.read(cx).has_conflict();
        if still_conflicts
            && is_same
            && let Some(digest) = digest
        {
            buffer.update(cx, |buffer, cx| {
                buffer.accept_unchanged_text(digest, cx);
            });
        }
        let has_conflict = still_conflicts && !is_same;
        let written = buffer
            .read(cx)
            .file()
            .and_then(|file| file.disk_state().mtime())
            .filter(|_| has_conflict);
        if file.has_conflict != has_conflict || file.conflict_with != written {
            file.has_conflict = has_conflict;
            file.conflict_with = written;
            file.is_announced &= !has_conflict;
            cx.notify();
        }
    }

    fn steps_for(
        &mut self,
        workspace: &Workspace,
        this: &WeakEntity<Workspace>,
        is_window_active: bool,
        cx: &App,
    ) -> Vec<Step> {
        let mut steps = Vec::new();
        self.files.retain(|id, file| {
            if file.workspace != *this {
                return true;
            }
            let Some(buffer) = file.buffer.upgrade() else {
                return false;
            };
            if !has_tab(workspace, &buffer, cx) {
                steps.push(Step::Withdraw(*id));
                steps.extend(file.offers.drain(..).map(Step::OfferWithoutTab));
                return false;
            }
            if !file.needs_a_choice() {
                file.is_announced = false;
                steps.push(Step::Withdraw(*id));
            } else if is_on_screen(workspace, &buffer, cx) {
                // In a window behind others the strip may not have been seen yet.
                file.is_announced |= is_window_active;
                steps.push(Step::Withdraw(*id));
            } else if !std::mem::replace(&mut file.is_announced, true) {
                steps.push(Step::Announce(*id, file.message(cx)));
            }
            true
        });
        steps
    }
}

fn shows(editor: &Entity<Editor>, buffer: &Entity<Buffer>, cx: &App) -> bool {
    editor.read(cx).buffer().read(cx).as_singleton().as_ref() == Some(buffer)
}

/// Whether a tab of the workspace shows this file alone, so that it has a strip.
fn has_tab(workspace: &Workspace, buffer: &Entity<Buffer>, cx: &App) -> bool {
    workspace
        .items_of_type::<Editor>(cx)
        .any(|editor| shows(&editor, buffer, cx))
}

fn is_on_screen(workspace: &Workspace, buffer: &Entity<Buffer>, cx: &App) -> bool {
    workspace.panes().iter().any(|pane| {
        pane.read(cx)
            .active_item()
            .and_then(|item| item.act_as::<Editor>(cx))
            .is_some_and(|editor| shows(&editor, buffer, cx))
    })
}

fn notification_id(file: EntityId) -> NotificationId {
    NotificationId::composite::<ChangedFileToast>(("file", file))
}

/// Follows the files of a workspace and keeps its notifications in line with them.
pub(super) fn follow_workspace(
    workspace: &Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let files = ChangedFiles::global(cx);
    cx.observe_in(&files, window, |workspace, _, window, cx| {
        sync_notifications(workspace, window, cx)
    })
    .detach();
    cx.observe_window_activation(window, |workspace, window, cx| {
        sync_notifications(workspace, window, cx)
    })
    .detach();
    for editor in workspace.items_of_type::<Editor>(cx).collect::<Vec<_>>() {
        follow_editor(&editor, cx);
    }
}

pub(super) fn follow_editor(editor: &Entity<Editor>, cx: &mut Context<Workspace>) {
    if let Some(buffer) = editor.read(cx).buffer().read(cx).as_singleton() {
        let workspace = cx.weak_entity();
        ChangedFiles::global(cx).update(cx, |files, cx| files.follow(&buffer, workspace, cx));
    }
}

pub(super) fn sync_notifications(
    workspace: &mut Workspace,
    window: &Window,
    cx: &mut Context<Workspace>,
) {
    let this = cx.weak_entity();
    let steps = ChangedFiles::global(cx).update(cx, |files, cx| {
        files.steps_for(workspace, &this, window.is_window_active(), cx)
    });
    for step in steps {
        match step {
            Step::Withdraw(file) => workspace.dismiss_notification(&notification_id(file), cx),
            Step::OfferWithoutTab(offer) => {
                replaced_edits::show_as_notification(workspace, offer, cx)
            }
            Step::Announce(file, message) => announce(workspace, file, message, cx),
        }
    }
}

fn announce(
    workspace: &mut Workspace,
    file: EntityId,
    message: String,
    cx: &mut Context<Workspace>,
) {
    let this = cx.weak_entity();
    let toast =
        Toast::new(notification_id(file), message).on_click("Show File", move |window, cx| {
            this.update(cx, |workspace, cx| {
                let editor = workspace.items_of_type::<Editor>(cx).find(|editor| {
                    let buffer = editor.read(cx).buffer().read(cx).as_singleton();
                    buffer.is_some_and(|buffer| buffer.entity_id() == file)
                });
                if let Some(editor) = editor {
                    workspace.activate_item(&editor, true, true, window, cx);
                }
            })
            .log_err();
        });
    workspace.show_toast(toast, cx);
}
