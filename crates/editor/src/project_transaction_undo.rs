use collections::HashMap;
use gpui::{App, AppContext as _, BorrowAppContext as _, Entity, Global};
use language::{Buffer, TransactionId};
use multi_buffer::MultiBuffer;
use project::ProjectTransaction;
use text::BufferId;

#[derive(Default)]
struct ProjectTransactionUndo {
    next_group_id: usize,
    groups: HashMap<usize, UndoGroup>,
    lookup: HashMap<(BufferId, TransactionId), usize>,
}

struct UndoGroup {
    entries: Vec<(Entity<Buffer>, TransactionId)>,
    keys: Vec<(BufferId, TransactionId)>,
}

impl Global for ProjectTransactionUndo {}

pub(crate) fn register(transaction: &ProjectTransaction, cx: &mut App) {
    if transaction.0.len() < 2 {
        return;
    }

    let entries = transaction
        .0
        .iter()
        .map(|(buffer, buffer_transaction)| (buffer.clone(), buffer_transaction.id))
        .collect::<Vec<_>>();
    let keys = entries
        .iter()
        .map(|(buffer, transaction_id)| (buffer.read(cx).remote_id(), *transaction_id))
        .collect::<Vec<_>>();

    let has_history = entries
        .iter()
        .all(|(buffer, transaction_id)| buffer.read(cx).get_transaction(*transaction_id).is_some());
    if !has_history {
        return;
    }
    let already_registered = cx.read_global::<ProjectTransactionUndo, _>(|groups, _| {
        keys.iter().any(|key| groups.lookup.contains_key(key))
    });
    if already_registered {
        return;
    }

    cx.update_default_global::<ProjectTransactionUndo, _>(|groups, _| {
        let group_id = groups.next_group_id;
        groups.next_group_id += 1;
        for key in &keys {
            groups.lookup.insert(*key, group_id);
        }
        groups.groups.insert(group_id, UndoGroup { entries, keys });
    });
}

pub(crate) fn undo(buffer: &Entity<MultiBuffer>, cx: &mut App) -> Option<TransactionId> {
    prune_invalid_groups(cx);
    let single_buffer = buffer.read(cx).as_singleton();
    if let Some(single_buffer) = single_buffer {
        let transaction_id = single_buffer
            .read(cx)
            .peek_undo_stack()
            .map(|entry| entry.transaction_id());
        if let Some(transaction_id) = transaction_id
            && undo_group(&single_buffer, transaction_id, cx)
        {
            return Some(transaction_id);
        }
    }
    buffer.update(cx, |buffer, cx| buffer.undo(cx))
}

pub(crate) fn redo(buffer: &Entity<MultiBuffer>, cx: &mut App) -> Option<TransactionId> {
    prune_invalid_groups(cx);
    let single_buffer = buffer.read(cx).as_singleton();
    if let Some(single_buffer) = single_buffer {
        let transaction_id = single_buffer
            .read(cx)
            .peek_redo_stack()
            .map(|entry| entry.transaction_id());
        if let Some(transaction_id) = transaction_id
            && redo_group(&single_buffer, transaction_id, cx)
        {
            return Some(transaction_id);
        }
    }
    buffer.update(cx, |buffer, cx| buffer.redo(cx))
}

fn undo_group(buffer: &Entity<Buffer>, transaction_id: TransactionId, cx: &mut App) -> bool {
    let Some((group_id, mut entries)) = lookup_group(buffer, transaction_id, cx) else {
        return false;
    };
    let mut undone = false;
    for (entry_buffer, entry_transaction_id) in &mut entries {
        let undo_to = *entry_transaction_id;
        if let Some(entry) = entry_buffer.read(cx).peek_undo_stack() {
            *entry_transaction_id = entry.transaction_id();
        }
        undone |= entry_buffer.update(cx, |buffer, cx| buffer.undo_to_transaction(undo_to, cx));
    }
    update_entries(group_id, entries, cx);
    undone
}

fn redo_group(buffer: &Entity<Buffer>, transaction_id: TransactionId, cx: &mut App) -> bool {
    let Some((group_id, mut entries)) = lookup_group(buffer, transaction_id, cx) else {
        return false;
    };
    let mut redone = false;
    for (entry_buffer, entry_transaction_id) in &mut entries {
        let redo_to = *entry_transaction_id;
        if let Some(entry) = entry_buffer.read(cx).peek_redo_stack() {
            *entry_transaction_id = entry.transaction_id();
        }
        redone |= entry_buffer.update(cx, |buffer, cx| buffer.redo_to_transaction(redo_to, cx));
    }
    update_entries(group_id, entries, cx);
    redone
}

fn lookup_group(
    buffer: &Entity<Buffer>,
    transaction_id: TransactionId,
    cx: &mut App,
) -> Option<(usize, Vec<(Entity<Buffer>, TransactionId)>)> {
    if !cx.has_global::<ProjectTransactionUndo>() {
        return None;
    }
    let key = (buffer.read(cx).remote_id(), transaction_id);
    let group_id =
        cx.read_global::<ProjectTransactionUndo, _>(|groups, _| groups.lookup.get(&key).copied())?;
    let valid = cx.read_global::<ProjectTransactionUndo, _>(|groups, cx| {
        groups.groups.get(&group_id).is_some_and(|group| {
            group.entries.iter().all(|(buffer, transaction_id)| {
                buffer.read(cx).get_transaction(*transaction_id).is_some()
            })
        })
    });
    if !valid {
        remove_group(group_id, cx);
        return None;
    }
    let entries = cx.read_global::<ProjectTransactionUndo, _>(|groups, _| {
        groups
            .groups
            .get(&group_id)
            .map(|group| group.entries.clone())
    })?;
    Some((group_id, entries))
}

fn update_entries(group_id: usize, entries: Vec<(Entity<Buffer>, TransactionId)>, cx: &mut App) {
    cx.update_default_global::<ProjectTransactionUndo, _>(|groups, _| {
        if let Some(group) = groups.groups.get_mut(&group_id) {
            group.entries = entries;
        }
    });
}

fn prune_invalid_groups(cx: &mut App) {
    if !cx.has_global::<ProjectTransactionUndo>() {
        return;
    }
    let mut invalid_groups = Vec::new();
    cx.read_global::<ProjectTransactionUndo, _>(|groups, cx| {
        for (&group_id, group) in &groups.groups {
            let valid = group.entries.iter().all(|(buffer, transaction_id)| {
                buffer.read(cx).get_transaction(*transaction_id).is_some()
            });
            if !valid {
                invalid_groups.push(group_id);
            }
        }
    });
    for group_id in invalid_groups {
        remove_group(group_id, cx);
    }
}

fn remove_group(group_id: usize, cx: &mut App) {
    cx.update_default_global::<ProjectTransactionUndo, _>(|groups, _| {
        if let Some(group) = groups.groups.remove(&group_id) {
            for key in group.keys {
                groups.lookup.remove(&key);
            }
        }
    });
}
