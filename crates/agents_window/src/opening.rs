//! Reads ahead the end of the conversation that the next agents window shows first, so that it
//! comes up with it without waiting for the disk.

use gpui::{App, AppContext as _, Global, Subscription, Task};
use workspace::AppState;

use crate::{
    thread::transcript_tail::TranscriptTail,
    thread_store::{ThreadId, ThreadStore},
};

/// The end of the stored conversation of a session.
pub(crate) struct StoredConversation {
    pub id: ThreadId,
    pub tail: Option<TranscriptTail>,
}

#[derive(Default)]
struct NextOpening {
    conversation: Option<StoredConversation>,
    _read: Option<Task<()>>,
    _store_loaded: Option<Subscription>,
}

impl Global for NextOpening {}

/// Hands over what was read. The window changes the conversation from then on, so it is read anew
/// once the window is closed.
pub(crate) fn take_conversation(cx: &mut App) -> Option<StoredConversation> {
    std::mem::take(cx.default_global::<NextOpening>()).conversation
}

/// Reads in the background what the next window needs. No agent is started for it.
pub(crate) fn prepare(cx: &mut App) {
    let store = ThreadStore::global(cx);
    if !store.read(cx).is_loaded() {
        let store_loaded = cx.observe(&store, |store, cx| {
            if store.read(cx).is_loaded() {
                // Deferred because this subscription ends with it.
                cx.defer(prepare);
            }
        });
        *cx.default_global::<NextOpening>() = NextOpening {
            _store_loaded: Some(store_loaded),
            ..NextOpening::default()
        };
        return;
    }
    let last_session = store
        .read(cx)
        .window_state()
        .and_then(|state| state.active_session)
        .and_then(|id| store.read(cx).entry(id))
        .filter(|stored| !stored.archived)
        .map(|stored| (stored.id, stored.directory.clone()));
    let read = last_session.map(|(id, directory)| {
        let tail = store.read(cx).transcript(id, cx);
        let fs = AppState::try_global(cx).map(|app_state| app_state.fs.clone());
        let conversation = cx.background_spawn(async move {
            let has_folder = fs?.is_dir(&directory).await;
            has_folder.then_some(StoredConversation {
                id,
                tail: tail.await,
            })
        });
        cx.spawn(async move |cx| {
            let conversation = conversation.await;
            cx.update_global::<NextOpening, _>(|next, _| next.conversation = conversation);
        })
    });
    *cx.default_global::<NextOpening>() = NextOpening {
        _read: read,
        ..NextOpening::default()
    };
}
