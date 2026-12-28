use super::*;
use gpui::size;
use serde_json::json;

#[test]
fn line_counts_stay_while_an_edit_goes_on() {
    run(SEEDS, async |cx| {
        let mut window = working(Harness::ClaudeCode, cx).await;
        write_main(&window, 6).await;
        update(&window, edit("edit", &lines(0..4), &lines(0..6)));
        settle(&mut window);
        let before = Frame::take(&mut window.cx);
        assert!(before.text_in("thread-tool-header-1").contains("+2"));
        assert!(before.text_in("thread-edits-header").contains("+2"));

        write_main(&window, 8).await;
        let recording = record(&mut window.cx, LONG_QUIET, |_| {
            window
                .launcher
                .agent()
                .update("s", edit("edit", &lines(0..4), &lines(0..8)));
        });
        for name in ["thread-tool-header-1", "thread-edits-header"] {
            assert_stays(&recording, name, "+");
        }
        recording.assert_steady("the same tool edits on");
        let last = recording.0.last().expect("a frame");
        assert!(last.text_in("thread-tool-header-1").contains("+4"));
    });
}

#[test]
fn line_counts_stay_while_another_file_is_compared() {
    run(SEEDS, async |cx| {
        let mut window = working(Harness::ClaudeCode, cx).await;
        write_main(&window, 6).await;
        update(&window, edit("edit", &lines(0..4), &lines(0..6)));
        settle(&mut window);
        write_lines(&window.app_state, "src/lib.rs", 5).await;
        let recording = record(&mut window.cx, LONG_QUIET, |_| {
            let mut other = edit("other", &lines(0..4), &lines(0..5));
            other["content"][0]["path"] = json!("/code/app/src/lib.rs");
            window.launcher.agent().update("s", other);
        });
        assert_stays(&recording, "thread-edits-header", "+");
        recording.assert_steady("an edit of another file");
    });
}

#[test]
fn line_counts_stay_while_one_file_is_edited_again() {
    run(SEEDS, async |cx| {
        let mut window = working(Harness::ClaudeCode, cx).await;
        write_main(&window, 5).await;
        update(&window, edit("first", "one\n", "one\ntwo\n"));
        settle(&mut window);
        for (id, old_text, new_text, count) in [
            ("second", "ten\n", "ten\neleven\n", 6),
            ("third", "two\n", "two\nthree\n", 7),
        ] {
            write_main(&window, count).await;
            let recording = record(&mut window.cx, LONG_QUIET, |_| {
                window
                    .launcher
                    .agent()
                    .update("s", edit(id, old_text, new_text));
            });
            assert_stays(&recording, "thread-edits-header", "+");
            recording.assert_steady(id);
        }
    });
}

#[test]
fn the_changes_panel_keeps_its_counts_while_an_edit_goes_on() {
    run(SEEDS, async |cx| {
        let mut window = working(Harness::ClaudeCode, cx).await;
        window.cx.simulate_resize(size(px(1900.), px(900.)));
        write_main(&window, 6).await;
        update(&window, edit("edit", &lines(0..4), &lines(0..6)));
        settle(&mut window);
        click(&mut window.cx, "toggle-review");
        settle(&mut window);
        write_main(&window, 8).await;
        let recording = record(&mut window.cx, LONG_QUIET, |_| {
            window
                .launcher
                .agent()
                .update("s", edit("edit", &lines(0..4), &lines(0..8)));
        });
        let counts = recording
            .0
            .iter()
            .map(|frame| {
                frame
                    .text_in("inspector-changes-header")
                    .matches('+')
                    .count()
            })
            .collect::<Vec<_>>();
        assert!(
            counts.first().is_some_and(|count| *count > 0)
                && counts.iter().all(|count| Some(count) == counts.first()),
            "the counts shown in each frame: {counts:?}"
        );
        recording.assert_steady("an edit while the changes are shown");
    });
}
