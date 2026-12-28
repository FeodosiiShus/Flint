use super::*;
use agent_client_protocol_schema::v1::PlanEntryStatus;
use std::path::{Path, PathBuf};

#[gpui::test]
async fn failed_resume_restores_plan_changes_and_context(cx: &mut TestAppContext) {
    let launcher = listing_agent(|message, agent| {
        agent.fail(&message["id"], "Session not found");
    });
    let thread = start(Harness::ClaudeCode, &launcher, Some("Hi"), cx);
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        thread.plan = vec![PlanItem {
            content: "Keep this plan".into(),
            status: PlanEntryStatus::InProgress,
        }];
        thread.context = Some(ContextUsage {
            used: 10,
            size: 100,
        });
        thread.context_percent = Some(12.5);
        thread.set_folder_changes(
            FolderChangeSet {
                diffs: vec![ComputedDiff::new(FileDiff {
                    path: PathBuf::from("/code/app/kept.rs"),
                    old_text: Some("old\n".into()),
                    new_text: "new\n".into(),
                })],
                ..FolderChangeSet::default()
            },
            cx,
        );
    });
    let sessions = thread
        .update(cx, |thread, cx| thread.list_sessions(cx))
        .await
        .unwrap();
    thread.update(cx, |thread, cx| {
        thread.resume_session(sessions[0].clone(), cx)
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread
                .plan
                .iter()
                .map(|item| item.content.as_ref())
                .collect::<Vec<_>>(),
            ["Keep this plan"]
        );
        assert_eq!(
            thread.context,
            Some(ContextUsage {
                used: 10,
                size: 100
            })
        );
        assert_eq!(thread.context_percent, Some(12.5));
        assert_eq!(
            thread
                .changed_diffs()
                .iter()
                .map(|diff| diff.path())
                .collect::<Vec<_>>(),
            [Path::new("/code/app/kept.rs")]
        );
        assert_eq!(thread.changed_file_count(), 1);
        assert_eq!(root_entries(thread)[0], "user: Hi");
    });
}
