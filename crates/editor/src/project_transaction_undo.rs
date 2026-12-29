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
    multibuffer_lookup: HashMap<(EntityId, EntityId, TransactionId), usize>,
    release_listeners: HashMap<EntityId, Subscription>,
}

struct UndoGroup {
    project: WeakEntity<Project>,
    project_id: EntityId,
    entries: Vec<(Entity<Buffer>, TransactionId)>,
    keys: Vec<(EntityId, BufferId, TransactionId)>,
    multibuffer: Option<(WeakEntity<MultiBuffer>, EntityId, TransactionId)>,
}

impl Global for ProjectTransactionUndo {}

pub(crate) fn register(
    transaction: &ProjectTransaction,
    project: &Entity<Project>,
    source_buffer: Option<&Entity<MultiBuffer>>,
    cx: &mut App,
) {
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

    let source_multibuffer = source_buffer.and_then(|source_buffer| {
        let multibuffer = source_buffer.read(cx);
        let holds_a_changed_buffer = transaction
            .0
            .keys()
            .any(|buffer| multibuffer.buffer(buffer.read(cx).remote_id()).is_some());
        if multibuffer.is_singleton() || !holds_a_changed_buffer {
            return None;
        }
        let multibuffer_id = source_buffer.entity_id();
        let transaction_id = source_buffer.update(cx, |multibuffer, cx| {
            multibuffer.push_transaction(transaction.0.iter(), cx);
            multibuffer.last_transaction_id(cx)
        })?;
        Some((source_buffer.downgrade(), multibuffer_id, transaction_id))
    });
    let multibuffer_key = source_multibuffer
        .as_ref()
        .map(|(_, multibuffer_id, transaction_id)| (*multibuffer_id, *transaction_id));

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
        if let Some((multibuffer_id, transaction_id)) = multibuffer_key {
            groups
                .multibuffer_lookup
                .insert((project_id, multibuffer_id, transaction_id), group_id);
        }
        groups.groups.insert(
            group_id,
            UndoGroup {
                project: project.downgrade(),
                project_id,
                entries,
                keys,
                multibuffer: source_multibuffer,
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
    project: Option<&Entity<Project>>,
    workspace: Option<&Entity<Workspace>>,
    window: &mut Window,
    cx: &mut Context<Editor>,
) -> Option<TransactionId> {
    prune_invalid_groups(cx);
    let Some(project) = project else {
        return buffer.update(cx, |buffer, cx| buffer.undo(cx));
    };
    if let Some(single_buffer) = buffer.read(cx).as_singleton() {
        return undo_single_buffer(buffer, &single_buffer, project, workspace, window, cx);
    }
    undo_multibuffer(buffer, project, workspace, window, cx)
}

pub(crate) fn redo(
    buffer: &Entity<MultiBuffer>,
    project: Option<&Entity<Project>>,
    workspace: Option<&Entity<Workspace>>,
    window: &mut Window,
    cx: &mut Context<Editor>,
) -> Option<TransactionId> {
    prune_invalid_groups(cx);
    let Some(project) = project else {
        return buffer.update(cx, |buffer, cx| buffer.redo(cx));
    };
    if let Some(single_buffer) = buffer.read(cx).as_singleton() {
        return redo_single_buffer(buffer, &single_buffer, project, workspace, window, cx);
    }
    redo_multibuffer(buffer, project, workspace, window, cx)
}

fn undo_single_buffer(
    multibuffer: &Entity<MultiBuffer>,
    buffer: &Entity<Buffer>,
    project: &Entity<Project>,
    workspace: Option<&Entity<Workspace>>,
    window: &mut Window,
    cx: &mut Context<Editor>,
) -> Option<TransactionId> {
    let Some(transaction_id) = buffer
        .read(cx)
        .peek_undo_stack()
        .map(|entry| entry.transaction_id())
    else {
        return multibuffer.update(cx, |multibuffer, cx| multibuffer.undo(cx));
    };
    let Some(entries) = lookup_group(project, buffer, transaction_id, cx) else {
        return multibuffer.update(cx, |multibuffer, cx| multibuffer.undo(cx));
    };
    let all_ready = entries.iter().all(|(entry_buffer, entry_transaction_id)| {
        entry_buffer
            .read(cx)
            .peek_undo_stack()
            .map(|entry| entry.transaction_id())
            == Some(*entry_transaction_id)
    });
    if !all_ready {
        let undone = multibuffer.update(cx, |multibuffer, cx| multibuffer.undo(cx));
        if undone.is_some() {
            notify_partial_undo(workspace, "Undid", cx);
        }
        return undone;
    }
    if undo_entries(&entries, cx) {
        if let Some(workspace) = workspace {
            save_peer_buffers(&entries, workspace, window, cx);
        }
        return Some(transaction_id);
    }
    None
}

fn redo_single_buffer(
    multibuffer: &Entity<MultiBuffer>,
    buffer: &Entity<Buffer>,
    project: &Entity<Project>,
    workspace: Option<&Entity<Workspace>>,
    window: &mut Window,
    cx: &mut Context<Editor>,
) -> Option<TransactionId> {
    let Some(transaction_id) = buffer
        .read(cx)
        .peek_redo_stack()
        .map(|entry| entry.transaction_id())
    else {
        return multibuffer.update(cx, |multibuffer, cx| multibuffer.redo(cx));
    };
    let Some(entries) = lookup_group(project, buffer, transaction_id, cx) else {
        return multibuffer.update(cx, |multibuffer, cx| multibuffer.redo(cx));
    };
    let all_ready = entries.iter().all(|(entry_buffer, entry_transaction_id)| {
        entry_buffer
            .read(cx)
            .peek_redo_stack()
            .map(|entry| entry.transaction_id())
            == Some(*entry_transaction_id)
    });
    if !all_ready {
        let redone = multibuffer.update(cx, |multibuffer, cx| multibuffer.redo(cx));
        if redone.is_some() {
            notify_partial_undo(workspace, "Redid", cx);
        }
        return redone;
    }
    if redo_entries(&entries, cx) {
        if let Some(workspace) = workspace {
            save_peer_buffers(&entries, workspace, window, cx);
        }
        return Some(transaction_id);
    }
    None
}

fn undo_multibuffer(
    buffer: &Entity<MultiBuffer>,
    project: &Entity<Project>,
    workspace: Option<&Entity<Workspace>>,
    window: &mut Window,
    cx: &mut Context<Editor>,
) -> Option<TransactionId> {
    let Some(transaction_id) = buffer.read(cx).last_transaction_id(cx) else {
        return buffer.update(cx, |buffer, cx| buffer.undo(cx));
    };
    let Some(entries) = lookup_multibuffer_group(project, buffer, transaction_id, cx) else {
        return buffer.update(cx, |buffer, cx| buffer.undo(cx));
    };
    let all_ready = entries.iter().all(|(entry_buffer, entry_transaction_id)| {
        entry_buffer
            .read(cx)
            .peek_undo_stack()
            .map(|entry| entry.transaction_id())
            == Some(*entry_transaction_id)
    });
    let missing = missing_group_entries(buffer, &entries, cx);
    if !all_ready {
        buffer.update(cx, |buffer, cx| buffer.undo_transaction(transaction_id, cx));
        for (entry_buffer, entry_transaction_id) in &missing {
            entry_buffer.update(cx, |buffer, cx| {
                buffer.undo_transaction(*entry_transaction_id, cx);
            });
        }
        if let Some(workspace) = workspace {
            save_peer_buffers(&entries, workspace, window, cx);
        }
        return Some(transaction_id);
    }
    let undone = buffer.update(cx, |buffer, cx| buffer.undo(cx));
    let mut undone_any = undone.is_some();
    undone_any |= undo_entries(&missing, cx);
    if undone_any {
        if let Some(workspace) = workspace {
            save_peer_buffers(&entries, workspace, window, cx);
        }
        return Some(transaction_id);
    }
    None
}

fn redo_multibuffer(
    buffer: &Entity<MultiBuffer>,
    project: &Entity<Project>,
    workspace: Option<&Entity<Workspace>>,
    window: &mut Window,
    cx: &mut Context<Editor>,
) -> Option<TransactionId> {
    let Some(transaction_id) = buffer.read(cx).last_redo_transaction_id(cx) else {
        return buffer.update(cx, |buffer, cx| buffer.redo(cx));
    };
    let Some(entries) = lookup_multibuffer_group(project, buffer, transaction_id, cx) else {
        return buffer.update(cx, |buffer, cx| buffer.redo(cx));
    };
    let all_ready = entries.iter().all(|(entry_buffer, entry_transaction_id)| {
        entry_buffer
            .read(cx)
            .peek_redo_stack()
            .map(|entry| entry.transaction_id())
            == Some(*entry_transaction_id)
    });
    if !all_ready {
        return None;
    }
    let missing = missing_group_entries(buffer, &entries, cx);
    let redone = buffer.update(cx, |buffer, cx| buffer.redo(cx));
    let mut redone_any = redone.is_some();
    redone_any |= redo_entries(&missing, cx);
    if redone_any {
        if let Some(workspace) = workspace {
            save_peer_buffers(&entries, workspace, window, cx);
        }
        return Some(transaction_id);
    }
    None
}

fn undo_entries(entries: &[(Entity<Buffer>, TransactionId)], cx: &mut Context<Editor>) -> bool {
    let mut undone = false;
    for (entry_buffer, entry_transaction_id) in entries {
        undone |= entry_buffer.update(cx, |buffer, cx| {
            buffer
                .undo(cx)
                .is_some_and(|undone_id| undone_id == *entry_transaction_id)
        });
    }
    undone
}

fn redo_entries(entries: &[(Entity<Buffer>, TransactionId)], cx: &mut Context<Editor>) -> bool {
    let mut redone = false;
    for (entry_buffer, entry_transaction_id) in entries {
        redone |= entry_buffer.update(cx, |buffer, cx| {
            buffer
                .redo(cx)
                .is_some_and(|redone_id| redone_id == *entry_transaction_id)
        });
    }
    redone
}

fn missing_group_entries(
    buffer: &Entity<MultiBuffer>,
    entries: &[(Entity<Buffer>, TransactionId)],
    cx: &App,
) -> Vec<(Entity<Buffer>, TransactionId)> {
    let multibuffer = buffer.read(cx);
    entries
        .iter()
        .filter(|(entry_buffer, _)| {
            multibuffer
                .buffer(entry_buffer.read(cx).remote_id())
                .is_none()
        })
        .cloned()
        .collect()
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
    group_entries(group_id, cx)
}

fn lookup_multibuffer_group(
    project: &Entity<Project>,
    multibuffer: &Entity<MultiBuffer>,
    transaction_id: TransactionId,
    cx: &mut App,
) -> Option<Vec<(Entity<Buffer>, TransactionId)>> {
    if !cx.has_global::<ProjectTransactionUndo>() {
        return None;
    }
    let key = (project.entity_id(), multibuffer.entity_id(), transaction_id);
    let group_id = cx.read_global::<ProjectTransactionUndo, _>(|groups, _| {
        groups.multibuffer_lookup.get(&key).copied()
    })?;
    group_entries(group_id, cx)
}

fn group_entries(group_id: usize, cx: &mut App) -> Option<Vec<(Entity<Buffer>, TransactionId)>> {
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
        if let Some((_, multibuffer_id, transaction_id)) = group.multibuffer {
            groups
                .multibuffer_lookup
                .remove(&(group.project_id, multibuffer_id, transaction_id));
        }
        for key in group.keys {
            groups.lookup.remove(&key);
        }
        groups.order.retain(|id| *id != group_id);
    }
}
