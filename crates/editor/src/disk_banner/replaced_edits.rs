//! Offers back what the user typed when another program's write of the file took it away.

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use edit_history::History;

use gpui::{App, AppContext as _, Context, Entity, TaskExt as _, WeakEntity, Window};
use language::{Buffer, Language};
use settings::Settings as _;
use ui::prelude::*;
use workspace::{
    Toast, Workspace,
    notifications::{NotificationId, simple_message_notification::MessageNotification},
};

use crate::{Editor, EditorSettings, disk_banner};

struct ReplacedEditsToast;
struct OverlapToast;
static OFFERS: AtomicU64 = AtomicU64::new(1);

/// The editor of the app, which keeps a history of what is saved. Tests and measurements
/// use `init`: they choose their data directory later, or need no history.
pub fn init_for_app(cx: &mut App) {
    crate::init(cx);
    let directory = paths::data_dir().join("edit-history");
    let history = History::new(directory, edit_history::SIZE_LIMIT);
    language::set_edit_history(Arc::new(history), cx);
}

pub(crate) fn init(cx: &mut App) {
    cx.observe_global::<settings::SettingsStore>(follow_settings)
        .detach();
    cx.observe_global::<language::HistoryStarted>(follow_settings)
        .detach();
    follow_settings(cx);
    cx.on_app_quit(|cx| language::edit_history_written(cx))
        .detach();
    cx.observe_new(|_: &mut Workspace, _, cx| {
        cx.observe_global::<language::EditHistoryFailure>(report_failure)
            .detach();
    })
    .detach();
}

fn follow_settings(cx: &mut App) {
    let private_files = project::WorktreeSettings::get_global(cx)
        .private_files
        .clone();
    language::never_record_in_history(private_files, cx);
    let is_kept = EditorSettings::get_global(cx).keep_file_history;
    let Some(history) = language::edit_history(cx) else {
        return;
    };
    history.keep(is_kept);
    if !is_kept {
        let removed = cx.background_spawn(async move { history.remove_unless_kept() });
        cx.spawn(async move |cx| {
            if let Err(error) = removed.await {
                log::error!("removing the edit history: {error:#}");
                let message =
                    format!("File history is off, but the copies could not be removed: {error:#}");
                cx.update(|cx| cx.set_global(language::EditHistoryFailure(message)));
            }
        })
        .detach();
    }
}

struct HistoryFailureToast;

fn report_failure(workspace: &mut Workspace, cx: &mut Context<Workspace>) {
    let Some(failure) = cx.try_global::<language::EditHistoryFailure>() else {
        return;
    };
    let id = NotificationId::unique::<HistoryFailureToast>();
    let toast = Toast::new(id, failure.0.clone());
    workspace.show_toast(toast, cx);
}

pub(crate) fn offer(editor: &Editor, event: &multi_buffer::Event, cx: &mut Context<Editor>) {
    if !matches!(event, multi_buffer::Event::Reloaded) {
        return;
    }
    let multibuffer = editor.buffer();
    let Some(workspace) = editor.workspace() else {
        return;
    };
    for buffer in multibuffer.read(cx).all_buffers() {
        let Some(replaced) = buffer.update(cx, |buffer, _| buffer.take_replaced_edits()) else {
            continue;
        };
        // What a commit already has is not lost.
        let committed = multibuffer
            .read(cx)
            .diff_for(buffer.read(cx).remote_id())
            .and_then(|diff| diff.read(cx).base_text_string(cx));
        let weak_workspace = workspace.downgrade();
        let weak_buffer = buffer.downgrade();
        let lost = cx.background_spawn(async move {
            let is_lost = replaced.are_lost()
                && !committed.is_some_and(|committed| replaced.are_kept_by(&committed));
            is_lost.then_some(replaced)
        });
        let buffer_of_offer = weak_buffer.clone();
        cx.spawn(async move |_, cx| {
            if let Some(replaced) = lost.await {
                // Offered once: a later write doesn't ask again.
                buffer_of_offer
                    .update(cx, |buffer, _| buffer.forget_recent_edits())
                    .ok();
                cx.update(|cx| {
                    let Some(buffer) = weak_buffer.upgrade() else {
                        return;
                    };
                    let offer = Arc::new(Offer::new(&buffer, replaced, cx));
                    weak_workspace
                        .update(cx, |workspace, cx| show_offer(workspace, offer, cx))
                        .ok();
                });
            }
        })
        .detach();
    }
}

/// What a strip or a notification holds on to: it outlives the tab, and the buffer, of its file.
pub(crate) struct Offer {
    was_asked_for: bool,
    buffer: WeakEntity<Buffer>,
    name: String,
    language: Option<Arc<Language>>,
    replaced: Arc<language::ReplacedEdits>,
    path: Option<PathBuf>,
}

impl Offer {
    pub(crate) fn new(
        buffer: &Entity<Buffer>,
        replaced: language::ReplacedEdits,
        cx: &App,
    ) -> Self {
        let read = buffer.read(cx);
        Self {
            was_asked_for: false,
            buffer: buffer.downgrade(),
            name: read
                .file()
                .map_or_else(String::new, |file| file.file_name(cx).to_string()),
            language: read.language().cloned(),
            replaced: Arc::new(replaced),
            path: read
                .file()
                .and_then(|file| Some(file.as_local()?.abs_path(cx))),
        }
    }

    /// For edits that the user gave up for the text on disk, and may want back.
    pub(crate) fn after_loading(
        buffer: &Entity<Buffer>,
        mine: language::ReplacedEdits,
        cx: &App,
    ) -> Self {
        Self {
            was_asked_for: true,
            ..Self::new(buffer, mine, cx)
        }
    }

    pub(crate) fn buffer(&self) -> Option<Entity<Buffer>> {
        self.buffer.upgrade()
    }

    /// The same offer for the file opened anew.
    fn for_buffer(&self, buffer: &Entity<Buffer>) -> Self {
        Self {
            buffer: buffer.downgrade(),
            was_asked_for: self.was_asked_for,
            name: self.name.clone(),
            language: self.language.clone(),
            replaced: self.replaced.clone(),
            path: self.path.clone(),
        }
    }

    pub(crate) fn message(&self) -> String {
        if self.was_asked_for {
            format!("{} was loaded from disk without your edits.", self.name)
        } else {
            format!("Another program removed your edits to {}.", self.name)
        }
    }
}

/// Shows the offer above its file, or as a notification if no tab has the file.
pub(crate) fn show_offer(
    workspace: &mut Workspace,
    offer: Arc<Offer>,
    cx: &mut Context<Workspace>,
) {
    if !disk_banner::add_offer(offer.clone(), cx) {
        show_as_notification(workspace, offer, cx);
    }
}

/// Each loss has a notification of its own, so that a later one takes nothing from an earlier.
pub(crate) fn show_as_notification(
    workspace: &mut Workspace,
    offer: Arc<Offer>,
    cx: &mut Context<Workspace>,
) {
    let number = OFFERS.fetch_add(1, Ordering::Relaxed);
    let id = NotificationId::composite::<ReplacedEditsToast>(("offer", number));
    let this = cx.weak_entity();
    let restore_in = this.clone();
    let restored = offer.clone();
    workspace.show_notification(id, cx, |cx| {
        cx.new(|cx| {
            MessageNotification::new(offer.message(), cx)
                .primary_message("Restore My Edits")
                .primary_on_click(move |window, cx| {
                    if let Some(workspace) = restore_in.upgrade() {
                        workspace.update(cx, |workspace, cx| {
                            restore(workspace, restored.clone(), window, cx)
                        });
                    }
                })
                .when_some(offer.path.clone(), |this_notification, path| {
                    this_notification
                        .secondary_message("Show File")
                        .secondary_on_click(move |window, cx| {
                            show_file(this.clone(), path.clone(), offer.clone(), window, cx)
                        })
                })
        })
    });
}

/// Opens the file again, with the offer above it.
fn show_file(
    workspace: WeakEntity<Workspace>,
    path: PathBuf,
    offer: Arc<Offer>,
    window: &mut Window,
    cx: &mut App,
) {
    window
        .spawn(cx, async move |cx| {
            let opened = workspace
                .update_in(cx, |workspace, window, cx| {
                    workspace.open_abs_path(path, Default::default(), window, cx)
                })?
                .await;
            workspace.update(cx, |workspace, cx| {
                let buffer = match opened {
                    Ok(item) => item
                        .act_as::<Editor>(cx)
                        .and_then(|editor| editor.read(cx).buffer().read(cx).as_singleton()),
                    Err(error) => {
                        workspace.show_error(error, cx);
                        None
                    }
                };
                let offer =
                    buffer.map_or(offer.clone(), |buffer| Arc::new(offer.for_buffer(&buffer)));
                show_offer(workspace, offer, cx);
            })
        })
        .detach_and_log_err(cx);
}

/// Puts the edits back into the file while a tab shows it. Elsewhere they would sit unseen or
/// be gone, so then, as where they overlap newer changes, the user's version opens by itself.
pub(crate) fn restore(
    workspace: &mut Workspace,
    offer: Arc<Offer>,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let shown = offer.buffer.upgrade().filter(|buffer| {
        workspace.items_of_type::<Editor>(cx).any(|editor| {
            editor
                .read(cx)
                .buffer()
                .read(cx)
                .all_buffers()
                .contains(buffer)
        })
    });
    let (version, message) = match shown {
        Some(buffer) => match offer.replaced.restored_into(&buffer.read(cx).text()) {
            Ok(restored) => return apply(&buffer, restored, cx),
            Err(version) => (
                version,
                format!(
                    "Your edits overlap newer changes in {}, so the file was not changed. Your \
                     version is in a new tab. Copy what you need from it.",
                    offer.name
                ),
            ),
        },
        None => (
            offer.replaced.users_version(),
            format!(
                "{} is no longer open. Your version is in a new tab. Copy what you need from it.",
                offer.name
            ),
        ),
    };
    open_version(workspace, offer, version, message, window, cx);
}

fn apply(buffer: &Entity<Buffer>, restored: String, cx: &mut App) {
    let diff = buffer.update(cx, |buffer, cx| buffer.diff(restored, cx));
    let buffer = buffer.downgrade();
    cx.spawn(async move |cx| {
        let diff = diff.await;
        buffer
            .update(cx, |buffer, cx| {
                buffer.finalize_last_transaction();
                buffer.apply_diff(diff, cx);
                buffer.finalize_last_transaction();
            })
            .ok();
    })
    .detach();
}

/// Opens the user's version in a tab without a file, so that neither the file nor its buffer
/// changes and nothing is written by itself.
fn open_version(
    workspace: &mut Workspace,
    offer: Arc<Offer>,
    version: String,
    message: String,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let language = offer.language.clone();
    let draft = workspace
        .project()
        .clone()
        .update(cx, |project, cx| project.create_buffer(language, true, cx));
    cx.spawn_in(window, async move |workspace, cx| {
        let draft = draft.await;
        workspace.update_in(cx, |workspace, window, cx| {
            show_draft(workspace, draft, offer, version, message, window, cx);
        })
    })
    .detach_and_log_err(cx);
}

/// Shows the user's version in `draft`. Without one, the offer is made again, so that nothing
/// is lost.
pub(crate) fn show_draft(
    workspace: &mut Workspace,
    draft: anyhow::Result<Entity<Buffer>>,
    offer: Arc<Offer>,
    version: String,
    message: String,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let draft = match draft {
        Ok(draft) => draft,
        Err(error) => {
            workspace.show_error(error, cx);
            let workspace = cx.weak_entity();
            cx.defer(move |cx| {
                workspace
                    .update(cx, |workspace, cx| show_offer(workspace, offer, cx))
                    .ok();
            });
            return;
        }
    };
    draft.update(cx, |draft, cx| {
        draft.set_line_ending(offer.replaced.line_ending(), cx);
        draft.edit([(0..0, version)], None, cx);
    });
    let project = workspace.project().clone();
    let editor = cx.new(|cx| Editor::for_buffer(draft, Some(project), window, cx));
    workspace.add_item_to_active_pane(Box::new(editor), None, true, window, cx);
    let toast = Toast::new(NotificationId::unique::<OverlapToast>(), message);
    workspace.show_toast(toast, cx);
}
