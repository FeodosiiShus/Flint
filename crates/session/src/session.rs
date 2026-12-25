#[cfg(test)]
mod session_tests;

use db::kvp::KeyValueStore;
use gpui::{
    App, AppContext as _, Context, Subscription, SystemWindowTabController, Task, WindowId,
};
use std::time::Duration;
use util::ResultExt;

pub struct Session {
    session_id: String,
    old_session_id: Option<String>,
    old_window_ids: Option<Vec<WindowId>>,
    /// Not so for the sessions that tests of other crates start: they have no database.
    is_stored: bool,
}

const SESSION_ID_KEY: &str = "session_id";
const SESSION_WINDOW_STACK_KEY: &str = "session_window_stack";

impl Session {
    /// Reads what the last session stored. Its ID stays in place until [`AppSession::start`].
    pub async fn new(session_id: String, db: KeyValueStore) -> Self {
        let old_session_id = db.read_kvp(SESSION_ID_KEY).ok().flatten();

        let old_window_ids = db
            .read_kvp(SESSION_WINDOW_STACK_KEY)
            .ok()
            .flatten()
            .and_then(|json| serde_json::from_str::<Vec<u64>>(&json).ok())
            .map(|vec: Vec<u64>| {
                vec.into_iter()
                    .map(WindowId::from)
                    .collect::<Vec<WindowId>>()
            });

        Self {
            session_id,
            old_session_id,
            old_window_ids,
            is_stored: true,
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn test() -> Self {
        Self {
            session_id: uuid::Uuid::new_v4().to_string(),
            old_session_id: None,
            old_window_ids: None,
            is_stored: false,
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn test_with_old_session(old_session_id: String) -> Self {
        Self {
            session_id: uuid::Uuid::new_v4().to_string(),
            old_session_id: Some(old_session_id),
            old_window_ids: None,
            is_stored: false,
        }
    }

    pub fn id(&self) -> &str {
        &self.session_id
    }
}

pub struct AppSession {
    session: Session,
    stored_window_stack: Vec<u64>,
    /// Set while a change of the window order waits to be stored.
    store_window_stack: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

/// The windows change their order several times while one opens, closes or takes another's place.
const WINDOW_STACK_DEBOUNCE: Duration = Duration::from_millis(500);

impl AppSession {
    pub fn new(session: Session, cx: &mut Context<Self>) -> Self {
        let _subscriptions = vec![
            cx.on_app_quit(Self::app_will_quit),
            // GPUI updates it whenever a window opens, becomes active or closes, and nothing else
            // changes the order. Asking for the order again and again would keep an idle app awake.
            cx.observe_global::<SystemWindowTabController>(|this, cx| {
                this.window_stack_changed(cx);
            }),
        ];

        let mut this = Self {
            session,
            stored_window_stack: Vec::new(),
            store_window_stack: None,
            _subscriptions,
        };
        this.window_stack_changed(cx);
        this
    }

    fn window_stack_changed(&mut self, cx: &mut Context<Self>) {
        if self.store_window_stack.is_some() || !self.session.is_stored {
            return;
        }
        let db = KeyValueStore::global(cx);
        self.store_window_stack = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(WINDOW_STACK_DEBOUNCE).await;
            let changed = this
                .update(cx, |this, cx| {
                    // A change from here on needs another look at the order.
                    if let Some(task) = this.store_window_stack.take() {
                        task.detach();
                    }
                    let windows = window_stack(cx)?;
                    if windows.is_empty() || windows == this.stored_window_stack {
                        return None;
                    }
                    this.stored_window_stack = windows.clone();
                    Some(windows)
                })
                .ok()
                .flatten();
            if let Some(windows) = changed {
                store_window_stack(db, &windows).await;
            }
        }));
    }

    /// Makes this the session that the next launch restores. Call it right before restoring the
    /// last one, and only in the copy of the app that keeps running: after a launch that ends
    /// earlier, the next one still has to find the last session.
    pub fn start(&self, cx: &App) -> Task<()> {
        let db = KeyValueStore::global(cx);
        let session_id = self.session.session_id.clone();
        cx.background_spawn(async move {
            db.write_kvp(SESSION_ID_KEY.to_string(), session_id)
                .await
                .log_err();
        })
    }

    fn app_will_quit(&mut self, cx: &mut Context<Self>) -> Task<()> {
        if let Some(window_stack) = window_stack(cx)
            && !window_stack.is_empty()
        {
            let db = KeyValueStore::global(cx);
            cx.background_spawn(async move { store_window_stack(db, &window_stack).await })
        } else {
            Task::ready(())
        }
    }

    pub fn id(&self) -> &str {
        self.session.id()
    }

    pub fn last_session_id(&self) -> Option<&str> {
        self.session.old_session_id.as_deref()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn replace_session_for_test(&mut self, session: Session) {
        self.session = session;
    }

    pub fn last_session_window_stack(&self) -> Option<Vec<WindowId>> {
        self.session.old_window_ids.clone()
    }
}

fn window_stack(cx: &App) -> Option<Vec<u64>> {
    Some(
        cx.window_stack()?
            .into_iter()
            .map(|window| window.window_id().as_u64())
            .collect(),
    )
}

async fn store_window_stack(db: KeyValueStore, windows: &[u64]) {
    if let Ok(window_ids_json) = serde_json::to_string(windows) {
        db.write_kvp(SESSION_WINDOW_STACK_KEY.to_string(), window_ids_json)
            .await
            .log_err();
    }
}
