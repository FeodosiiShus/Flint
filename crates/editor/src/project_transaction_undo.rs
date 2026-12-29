use collections::{HashMap, VecDeque};
use gpui::{
    App, AppContext as _, BorrowAppContext as _, Context, Entity, EntityId, Global, Subscription,
    WeakEntity, Window,
};
use language::{Buffer, TransactionId};
use multi_buffer::MultiBuffer;
use project::{Project, ProjectTransaction};
use text::BufferId;
use workspace::{Toast, Workspace, notifications::NotificationId};

use crate::Editor;

const MAX_UNDO_GROUPS: usize = 32;

struct ProjectTransactionUndoNotice;

#[derive(Default)]
struct ProjectTransactionUndo {
    next_group_id: usize,
    groups: HashMap<usize, UndoGroup>,
    order: VecDeque<usize>,
    lookup: HashMap<(EntityId, BufferId, TransactionId), usize>,
    release_listeners: HashMap<EntityId, Subscription>,
}

struct UndoGroup {
    project: WeakEntity<Project>,
    project_id: EntityId,
    entries: Vec<(Entity<Buffer>, TransactionId)>,
    keys: Vec<(EntityId, BufferId, TransactionId)>,
}

impl Global for ProjectTransactionUndo {}

pub(crate) fn register(transaction: &ProjectTransaction, project: &Entity<Project>, cx: &mut App) {
    if transaction.0.len() < 2 {
        return;
    }

    let project_id = project.entity_id();
    let entries = transaction
        .0
        .iter()
        .map(|(buffer, buffer_transaction)| (buffer.clone(), buffer_transaction.id))
        .collect::<Vec<_>>();
    let keys = entries
        .iter()
        .map(|(buffer, transaction_id)| (project_id, buffer.read(cx).remote_id(), *transaction_id))
        .collect::<Vec<_>>();

    let has_history = entries
        .iter()
        .all(|(buffer, transaction_id)| buffer.read(cx).get_transaction(*transaction_id).is_some());
    if !has_history {
        return;
    }
    let already_registered = cx.update_default_global::<ProjectTransactionUndo, _>(|groups, _| {
        keys.iter().any(|key| groups.lookup.contains_key(key))
    });
    if already_registered {
        return;
    }
    prune_invalid_groups(cx);

    cx.update_default_global::<ProjectTransactionUndo, _>(|groups, _| {
        while groups.groups.len() >= MAX_UNDO_GROUPS {
            let Some(oldest_group_id) = groups.order.pop_front() else {
                break;
            };
            remove_group_from(groups, oldest_group_id);
        }
        let group_id = groups.next_group_id;
        groups.next_group_id += 1;
        for key in &keys {
            groups.lookup.insert(*key, group_id);
        }
        groups.groups.insert(
            group_id,
            UndoGroup {
                project: project.downgrade(),
                project_id,
                entries,
                keys,
            },
        );
        groups.order.push_back(group_id);
    });

    let needs_release_listener =
        cx.update_default_global::<ProjectTransactionUndo, _>(|groups, _| {
            !groups.release_listeners.contains_key(&project_id)
        });
    if needs_release_listener {
        let subscription = cx.observe_release(project, move |_, cx| {
            cx.update_default_global::<ProjectTransactionUndo, _>(|groups, _| {
                let group_ids = groups
                    .groups
                    .iter()
                    .filter(|(_, group)| group.project_id == project_id)
                    .map(|(&group_id, _)| group_id)
                    .collect::<Vec<_>>();
                for group_id in group_ids {
                    remove_group_from(groups, group_id);
                }
                groups.release_listeners.remove(&project_id);
            });
        });
        cx.update_default_global::<ProjectTransactionUndo, _>(|groups, _| {
            groups.release_listeners.insert(project_id, subscription);
        });
    }
}

pub(crate) fn undo(
    buffer: &Entity<MultiBuffer>,
    active_buffer: Option<&Entity<Buffer>>,
    project: Option<&Entity<Project>>,
    workspace: Option<&Entity<Workspace>>,
    window: &mut Window,
    cx: &mut Context<Editor>,
) -> Option<TransactionId> {
    prune_invalid_groups(cx);
    if let Some(project) = project {
        for candidate in candidate_buffers(buffer, active_buffer, cx) {
            let is_current =
                active_buffer.is_none_or(|active| active.entity_id() == candidate.entity_id());
            let Some(transaction_id) = candidate
                .read(cx)
                .peek_undo_stack()
                .map(|entry| entry.transaction_id())
            else {
                continue;
            };
            let Some(entries) = lookup_group(project, &candidate, transaction_id, cx) else {
                continue;
            };
            let all_ready = entries.iter().all(|(entry_buffer, entry_transaction_id)| {
                entry_buffer
                    .read(cx)
                    .peek_undo_stack()
                    .map(|entry| entry.transaction_id())
                    == Some(*entry_transaction_id)
            });
            if all_ready {
                let mut undone = false;
                for (entry_buffer, entry_transaction_id) in &entries {
                    undone |= entry_buffer.update(cx, |buffer, cx| {
                        buffer
                            .undo(cx)
                            .is_some_and(|undone_id| undone_id == *entry_transaction_id)
                    });
                }
                if undone {
                    if let Some(workspace) = workspace {
                        save_peer_buffers(&entries, workspace, window, cx);
                    }
                    return Some(transaction_id);
                }
            } else if is_current {
                let transaction_id = candidate.update(cx, |buffer, cx| buffer.undo(cx));
                if transaction_id.is_some() {
                    notify_partial_undo(workspace, "Undid", cx);
                }
                return transaction_id;
            }
        }
    }
    buffer.update(cx, |buffer, cx| buffer.undo(cx))
}

pub(crate) fn redo(
    buffer: &Entity<MultiBuffer>,
    active_buffer: Option<&Entity<Buffer>>,
    project: Option<&Entity<Project>>,
    workspace: Option<&Entity<Workspace>>,
    window: &mut Window,
    cx: &mut Context<Editor>,
) -> Option<TransactionId> {
    prune_invalid_groups(cx);
    if let Some(project) = project {
        for candidate in candidate_buffers(buffer, active_buffer, cx) {
            let is_current =
                active_buffer.is_none_or(|active| active.entity_id() == candidate.entity_id());
            let Some(transaction_id) = candidate
                .read(cx)
                .peek_redo_stack()
                .map(|entry| entry.transaction_id())
            else {
                continue;
            };
            let Some(entries) = lookup_group(project, &candidate, transaction_id, cx) else {
                continue;
            };
            let all_ready = entries.iter().all(|(entry_buffer, entry_transaction_id)| {
                entry_buffer
                    .read(cx)
                    .peek_redo_stack()
                    .map(|entry| entry.transaction_id())
                    == Some(*entry_transaction_id)
            });
            if all_ready {
                let mut redone = false;
                for (entry_buffer, entry_transaction_id) in &entries {
                    redone |= entry_buffer.update(cx, |buffer, cx| {
                        buffer
                            .redo(cx)
                            .is_some_and(|redone_id| redone_id == *entry_transaction_id)
                    });
                }
                if redone {
                    if let Some(workspace) = workspace {
                        save_peer_buffers(&entries, workspace, window, cx);
                    }
                    return Some(transaction_id);
                }
            } else if is_current {
                let transaction_id = candidate.update(cx, |buffer, cx| buffer.redo(cx));
                if transaction_id.is_some() {
                    notify_partial_undo(workspace, "Redid", cx);
                }
                return transaction_id;
            }
        }
    }
    buffer.update(cx, |buffer, cx| buffer.redo(cx))
}

fn candidate_buffers(
    buffer: &Entity<MultiBuffer>,
    active_buffer: Option<&Entity<Buffer>>,
    cx: &App,
) -> Vec<Entity<Buffer>> {
    if let Some(single_buffer) = buffer.read(cx).as_singleton() {
        return vec![single_buffer];
    }
    let mut candidates = Vec::new();
    if let Some(active_buffer) = active_buffer {
        candidates.push(active_buffer.clone());
    }
    let mut buffers = buffer
        .read(cx)
        .all_buffers()
        .into_iter()
        .filter(|buffer| {
            !candidates
                .iter()
                .any(|existing| existing.entity_id() == buffer.entity_id())
        })
        .collect::<Vec<_>>();
    buffers.sort_by_key(|buffer| buffer.read(cx).remote_id());
    candidates.extend(buffers);
    candidates
}

fn lookup_group(
    project: &Entity<Project>,
    buffer: &Entity<Buffer>,
    transaction_id: TransactionId,
    cx: &mut App,
) -> Option<Vec<(Entity<Buffer>, TransactionId)>> {
    if !cx.has_global::<ProjectTransactionUndo>() {
        return None;
    }
    let key = (
        project.entity_id(),
        buffer.read(cx).remote_id(),
        transaction_id,
    );
    let group_id =
        cx.read_global::<ProjectTransactionUndo, _>(|groups, _| groups.lookup.get(&key).copied())?;
    let valid = cx.read_global::<ProjectTransactionUndo, _>(|groups, cx| {
        groups.groups.get(&group_id).is_some_and(|group| {
            group.project.upgrade().is_some()
                && group.entries.iter().all(|(buffer, transaction_id)| {
                    buffer.read(cx).get_transaction(*transaction_id).is_some()
                })
        })
    });
    if !valid {
        cx.update_default_global::<ProjectTransactionUndo, _>(|groups, _| {
            remove_group_from(groups, group_id);
        });
        return None;
    }
    cx.read_global::<ProjectTransactionUndo, _>(|groups, _| {
        groups
            .groups
            .get(&group_id)
            .map(|group| group.entries.clone())
    })
}

fn save_peer_buffers(
    entries: &[(Entity<Buffer>, TransactionId)],
    workspace: &Entity<Workspace>,
    window: &mut Window,
    cx: &mut Context<Editor>,
) {
    let buffers = entries
        .iter()
        .map(|(buffer, _)| buffer.clone())
        .collect::<Vec<_>>();
    let workspace = workspace.downgrade();
    cx.spawn_in(window, async move |_, cx| {
        crate::project_transaction_save::save_hidden_buffers(buffers, workspace, cx).await;
    })
    .detach();
}

fn notify_partial_undo(workspace: Option<&Entity<Workspace>>, action: &'static str, cx: &mut App) {
    let Some(workspace) = workspace else {
        return;
    };
    let message =
        format!("{action} only this file because the other changed files have their own changes");
    let notification_id =
        NotificationId::composite::<ProjectTransactionUndoNotice>(message.clone());
    workspace.update(cx, |workspace, cx| {
        workspace.show_toast(Toast::new(notification_id, message), cx);
    });
}

fn prune_invalid_groups(cx: &mut App) {
    if !cx.has_global::<ProjectTransactionUndo>() {
        return;
    }
    let mut invalid_groups = Vec::new();
    cx.read_global::<ProjectTransactionUndo, _>(|groups, cx| {
        for (&group_id, group) in &groups.groups {
            let valid = group.project.upgrade().is_some()
                && group.entries.iter().all(|(buffer, transaction_id)| {
                    buffer.read(cx).get_transaction(*transaction_id).is_some()
                });
            if !valid {
                invalid_groups.push(group_id);
            }
        }
    });
    if invalid_groups.is_empty() {
        return;
    }
    cx.update_default_global::<ProjectTransactionUndo, _>(|groups, _| {
        for group_id in invalid_groups {
            remove_group_from(groups, group_id);
        }
    });
}

fn remove_group_from(groups: &mut ProjectTransactionUndo, group_id: usize) {
    if let Some(group) = groups.groups.remove(&group_id) {
        for key in group.keys {
            groups.lookup.remove(&key);
        }
        groups.order.retain(|id| *id != group_id);
    }
}
