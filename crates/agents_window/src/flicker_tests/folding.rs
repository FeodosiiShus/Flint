use super::{frames::*, *};

#[test]
fn a_file_of_the_changes_folds_and_unfolds_in_one_step() {
    run(SEEDS, async |cx| {
        let mut window = with_a_change(1900., cx).await;
        click(&mut window.cx, "toggle-review");
        settle(&mut window);
        click(&mut window.cx, "inspector-changes-document");
        settle(&mut window);
        for fold_key in ["alt-cmd-[", "alt-cmd-]"] {
            let recording = record(&mut window.cx, LONG_QUIET, |cx| press(cx, fold_key));
            assert!(recording.0.len() > 1, "{fold_key} does something");
            recording.assert_direct(fold_key);
        }
    });
}
