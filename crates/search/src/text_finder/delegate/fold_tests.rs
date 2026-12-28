use std::time::Duration;

use gpui::{AppContext as _, TestAppContext};
use picker::Picker;
use workspace::MultiWorkspace;

use super::tests::{init_test, project_with_file};
use super::{Delegate, Entry, SEARCH_DEBOUNCE};

#[gpui::test]
async fn test_header_keeps_its_match_count_while_folded(cx: &mut TestAppContext) {
    init_test(cx);
    let project = project_with_file(cx, "return 1;\nreturn 2;\n".into()).await;
    let window = cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace = window
        .read_with(cx, |mw, _| mw.workspace().clone())
        .unwrap();
    let delegate = window
        .update(cx, |_mw, window, cx| {
            workspace.update(cx, |workspace, cx| Delegate::new(workspace, window, cx))
        })
        .unwrap()
        .await;
    let picker = window
        .update(cx, |_mw, window, cx| {
            cx.new(|cx| Picker::list(delegate, window, cx))
        })
        .unwrap();
    window
        .update(cx, |_mw, window, cx| {
            picker.update(cx, |picker, cx| picker.set_query("return", window, cx))
        })
        .unwrap();
    cx.executor()
        .advance_clock(SEARCH_DEBOUNCE + Duration::from_millis(50));
    cx.run_until_parked();

    let path = picker.read_with(cx, |picker, _| match picker.delegate.entries.as_slice() {
        [
            Entry::Header { path, match_count },
            Entry::Match(_),
            Entry::Match(_),
        ] => {
            assert_eq!(match_count, &2);
            path.clone()
        }
        entries => panic!("expected a header with two matches, got {entries:?}"),
    });
    picker.update(cx, |picker, _| {
        picker.delegate.toggle_group_collapsed(&path);
    });
    picker.read_with(cx, |picker, _| match picker.delegate.entries.as_slice() {
        [Entry::Header { match_count, .. }] => assert_eq!(match_count, &2),
        entries => panic!("expected only the folded header, got {entries:?}"),
    });
}
