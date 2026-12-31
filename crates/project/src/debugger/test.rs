#![expect(clippy::result_large_err)]
use std::{path::Path, sync::Arc};

use dap::client::DebugAdapterClient;
use gpui::{App, Subscription};

use super::session::{Session, SessionStateEvent};

#[expect(clippy::unwrap_used, reason = "Has to return an error")]
pub fn intercept_debug_sessions<T: Fn(&Arc<DebugAdapterClient>) + 'static>(
    cx: &mut gpui::TestAppContext,
    configure: T,
) -> Subscription {
    cx.update(|cx| {
        let configure = Arc::new(configure);
        cx.observe_new::<Session>(move |_, _, cx| {
            let configure = configure.clone();
            cx.subscribe_self(move |session, event, cx| {
                let configure = configure.clone();
                if matches!(event, SessionStateEvent::Running) {
                    let client = session.adapter_client().unwrap();
                    register_default_handlers(session, &client, cx);
                    configure(&client);
                }
            })
            .detach();
        })
    })
}

#[expect(clippy::unwrap_used, reason = "Has to return an error")]
fn register_default_handlers(session: &Session, client: &Arc<DebugAdapterClient>, cx: &mut App) {
    client.on_request::<dap::requests::Initialize, _>(move |_, _| Ok(Default::default()));
    let paths = session.breakpoint_store.read(cx).breakpoint_paths();

    client.on_request::<dap::requests::SetBreakpoints, _>(move |_, args| {
        let p = Arc::from(Path::new(&args.source.path.unwrap()));
        if !paths.contains(&p) {
            panic!("Sent breakpoints for path without any")
        }

        Ok(dap::SetBreakpointsResponse {
            breakpoints: Vec::default(),
        })
    });

    client.on_request::<dap::requests::Launch, _>(move |_, _| Ok(()));

    client.on_request::<dap::requests::SetExceptionBreakpoints, _>(move |_, _| {
        Ok(dap::SetExceptionBreakpointsResponse { breakpoints: None })
    });

    client.on_request::<dap::requests::Disconnect, _>(move |_, _| Ok(()));

    client.on_request::<dap::requests::Threads, _>(move |_, _| {
        Ok(dap::ThreadsResponse { threads: vec![] })
    });
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::{Arc, Mutex};

    use super::super::breakpoint_store::{BreakpointState, BreakpointStore, SourceBreakpoint};
    use super::super::session::{Session, SessionQuirks};
    use super::intercept_debug_sessions;
    use crate::Project;
    use crate::buffer_store::BufferStore;
    use crate::worktree_store::{WorktreeIdCounter, WorktreeStore};
    use collections::BTreeMap;
    use dap::StartDebuggingRequestArguments;
    use dap::adapters::{DebugAdapterBinary, DebugAdapterName};
    use dap::client::SessionId;
    use fs::FakeFs;
    use gpui::{AppContext as _, TestAppContext};
    use serde_json::json;
    use settings::SettingsStore;
    use task::SharedTaskContext;
    use worktree::Worktree;

    #[gpui::test]
    async fn toggling_ignore_breakpoints_while_booting_does_not_panic(cx: &mut TestAppContext) {
        // The background worktree scan and the dap-store cleanup of the
        // js-debug companion never finish on their own; parking is fine.
        cx.executor().allow_parking();

        cx.update(|cx| {
            let store = SettingsStore::test(cx);
            cx.set_global(store);
        });
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree("/root", json!({ "main.rs": "fn main() {}\n" }))
            .await;
        let project = Project::test(fs.clone(), [Path::new("/root")], cx).await;
        let worktree: gpui::Entity<Worktree> = project.update(cx, |project, cx| {
            project.worktrees(cx).next().expect("a worktree")
        });
        let breakpoint_store = project.read_with(cx, |project, _| project.breakpoint_store());
        let dap_store = project.read_with(cx, |project, _| project.dap_store());

        // Seed one enabled breakpoint before booting: with an empty store both
        // ignore=true and ignore=false send nothing, which proves nothing.
        let bp_path: Arc<Path> = Arc::from(Path::new("/root/main.rs"));
        breakpoint_store
            .update(cx, |store, cx| {
                store.with_serialized_breakpoints(
                    BTreeMap::from([(
                        bp_path.clone(),
                        vec![SourceBreakpoint {
                            row: 0,
                            path: bp_path.clone(),
                            message: None,
                            condition: None,
                            hit_condition: None,
                            state: BreakpointState::Enabled,
                        }],
                    )]),
                    cx,
                )
            })
            .await
            .expect("seeding breakpoints");

        // Record every SetBreakpoints the session sends to the fake adapter.
        let recorded = Arc::new(Mutex::new(Vec::<(String, usize)>::new()));
        let _intercept = intercept_debug_sessions(cx, {
            let recorded = recorded.clone();
            move |client| {
                let recorded = recorded.clone();
                client.on_request::<dap::requests::SetBreakpoints, _>(move |_, args| {
                    recorded.lock().expect("recorded lock").push((
                        args.source.path.unwrap_or_default(),
                        args.breakpoints.as_ref().map_or(0, |bps| bps.len()),
                    ));
                    Ok(dap::SetBreakpointsResponse {
                        breakpoints: vec![],
                    })
                });
            }
        });

        let session = dap_store.update(cx, |dap_store, cx| {
            dap_store.new_session(
                None,
                DebugAdapterName("test".into()),
                SharedTaskContext::default(),
                None,
                SessionQuirks::default(),
                cx,
            )
        });

        // While booting, toggling just stores the flag (this used to panic).
        let errors = session.update(cx, |session, cx| session.set_ignore_breakpoints(true, cx));
        assert!(errors.await.is_empty());
        assert!(session.read_with(cx, |session, _| session.ignore_breakpoints()));

        let binary = DebugAdapterBinary {
            command: Some("command".into()),
            arguments: vec![],
            envs: Default::default(),
            connection: None,
            cwd: None,
            request_args: StartDebuggingRequestArguments {
                configuration: serde_json::Value::Null,
                request: dap::StartDebuggingRequestArgumentsRequest::Launch,
            },
        };
        let boot = session.update(cx, |session, cx| {
            session.boot(binary, worktree.clone(), dap_store.downgrade(), cx)
        });
        boot.await.expect("booting the session");
        cx.run_until_parked();

        // Boot completion applies the stored flag: the initial send goes out
        // with an empty breakpoint list for the seeded path.
        let expected_path = bp_path.to_string_lossy().into_owned();
        assert_eq!(
            recorded.lock().expect("recorded lock").as_slice(),
            [(expected_path.clone(), 0)],
            "initial breakpoints are suppressed by the flag set while booting"
        );

        // Control: un-ignoring a running session re-sends the real breakpoint,
        // so the empty list above cannot be an empty-store artifact.
        let errors = session.update(cx, |session, cx| session.set_ignore_breakpoints(false, cx));
        assert!(errors.await.is_empty());
        cx.run_until_parked();
        assert_eq!(
            recorded.lock().expect("recorded lock").as_slice(),
            [(expected_path.clone(), 0), (expected_path, 1)],
        );
    }

    #[gpui::test]
    async fn toggling_ignore_breakpoints_before_boot_stores_the_flag(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        let worktree_store =
            cx.new(|cx| WorktreeStore::local(false, fs.clone(), WorktreeIdCounter::get(cx)));
        let buffer_store = cx.new(|cx| BufferStore::local(worktree_store.clone(), cx));
        let breakpoint_store =
            cx.new(|_cx| BreakpointStore::local(worktree_store.clone(), buffer_store.clone()));
        let session = cx.update(|cx| {
            Session::new(
                breakpoint_store,
                SessionId(1),
                None,
                None,
                DebugAdapterName("test".into()),
                SharedTaskContext::default(),
                SessionQuirks::default(),
                cx,
            )
        });
        let errors = session.update(cx, |session, cx| session.set_ignore_breakpoints(true, cx));
        assert!(errors.await.is_empty());
        assert!(session.read_with(cx, |session, _| session.ignore_breakpoints()));
    }
}
