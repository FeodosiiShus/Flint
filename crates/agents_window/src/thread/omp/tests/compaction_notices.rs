use super::*;

#[gpui::test]
async fn omp_matrix_compaction_notices_follow_notifications(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    let agent = launcher.agent();
    for params in [
        json!({"sessionId": session_id()}),
        json!({"sessionId": session_id()}),
        json!({"sessionId": session_id(), "skipped": true}),
        json!({"sessionId": session_id(), "aborted": true}),
    ] {
        agent.send(json!({"jsonrpc": "2.0", "method": "_omp/compaction/start", "params": params}));
        agent.send(json!({"jsonrpc": "2.0", "method": "_omp/compaction/end", "params": params}));
    }
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let notices = thread
            .entries
            .iter()
            .filter_map(|entry| match entry {
                ThreadEntry::Notice { text, kind } if !kind.is_error() => Some(text.to_string()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            notices,
            [
                "Compacting the conversation…",
                "Compacted the conversation.",
                "Compacting the conversation…",
                "Compacted the conversation.",
                "Compacting the conversation…",
                "Compacting the conversation…",
                "Compacting stopped.",
            ]
        );
        assert!(
            thread.entries.iter().all(|entry| !matches!(
                entry,
                ThreadEntry::Notice {
                    kind: crate::thread::NoticeKind::Compacting,
                    ..
                }
            )),
            "no compacting notice keeps spinning after it ended"
        );
    });
}

#[gpui::test]
async fn omp_matrix_compaction_error_wins(cx: &mut TestAppContext) {
    let launcher = prompt_answering_omp();
    let thread = start_omp(&launcher, cx);
    launcher.agent().send(json!({
        "jsonrpc": "2.0", "method": "_omp/compaction/end",
        "params": {"sessionId": session_id(), "errorMessage": "  boom  ", "aborted": true}
    }));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Error }
                if text == "Compacting failed: boom"
        )));
    });
}
