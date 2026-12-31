use super::*;

#[gpui::test]
async fn a_scheduled_prompt_waits_while_the_session_is_in_the_terminal(cx: &mut TestAppContext) {
    let launcher = omp_agent(|_, _| {});
    let thread = start_omp(&launcher, cx);
    thread.update(cx, |thread, cx| {
        thread.send("/schedule 10m check the build".into(), cx)
    });
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        assert!(thread.continue_in_terminal(cx).is_some());
        thread.omp.scheduling.scheduled[0].due = chrono::Utc::now() - chrono::Duration::seconds(1);
    });

    cx.executor()
        .advance_clock(std::time::Duration::from_secs(11 * 60));
    cx.run_until_parked();

    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread
                .omp
                .scheduling
                .scheduled
                .iter()
                .map(|prompt| prompt.text.as_str())
                .collect::<Vec<_>>(),
            ["check the build"],
            "the prompt cannot be sent from here, so it stays scheduled"
        );
    });
}
