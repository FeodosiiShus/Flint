use gpui::{Role, TestAppContext, VisualTestContext, px, size};

use super::{draw_window, init_test, painted_checkerboards};
use crate::ImageView;

fn shown_labels(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, cx| {
        window
            .read_accessibility_tree(cx)
            .into_iter()
            .filter(|node| node.role() == Role::Label)
            .filter_map(|node| node.value().map(|value| value.to_string()))
            .collect()
    })
}

#[gpui::test]
async fn a_transparent_svg_draws_a_checkerboard_of_its_own_size(cx: &mut TestAppContext) {
    init_test(cx);
    let directory = tempfile::tempdir().expect("a temporary folder");
    let path = directory.path().join("clear.svg");
    std::fs::write(
        &path,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100" viewBox="0 0 200 100"><rect x="10" y="10" width="20" height="20" fill="#ff0000"/></svg>"##,
    )
    .expect("the SVG can be written");
    let (_view, cx) = cx.add_window_view(move |_, cx| ImageView::for_file(path, cx));
    draw_window(cx);
    draw_window(cx);
    draw_window(cx);

    let checkered = painted_checkerboards(cx);
    assert_eq!(checkered.len(), 1);
    assert_eq!(checkered[0].size, size(px(200.), px(100.)));
    let preview = cx.debug_bounds("image-preview").expect("the SVG is shown");
    assert_eq!(preview.size, size(px(200.), px(100.)));
}

#[gpui::test]
async fn a_damaged_picture_says_it_is_not_a_valid_picture(cx: &mut TestAppContext) {
    init_test(cx);
    let directory = tempfile::tempdir().expect("a temporary folder");
    let path = directory.path().join("broken.png");
    std::fs::write(&path, b"this is not an image").expect("the file can be written");
    let (_view, cx) = cx.add_window_view(move |_, cx| ImageView::for_file(path, cx));
    draw_window(cx);
    draw_window(cx);
    draw_window(cx);

    assert!(cx.debug_bounds("image-error").is_some());
    let labels = shown_labels(cx);
    assert!(
        labels
            .iter()
            .any(|label| label.contains("This file is not a valid picture")),
        "{labels:?}"
    );
    assert!(
        !labels
            .iter()
            .any(|label| label.contains("svg error") || label.contains("SVG data parsing failed")),
        "the raw parser error is not shown: {labels:?}"
    );
}

#[gpui::test]
async fn a_missing_picture_says_it_no_longer_exists_without_a_default_app_action(
    cx: &mut TestAppContext,
) {
    init_test(cx);
    let directory = tempfile::tempdir().expect("a temporary folder");
    let path = directory.path().join("gone.png");
    let (_view, cx) = cx.add_window_view(move |_, cx| ImageView::for_file(path, cx));
    draw_window(cx);
    draw_window(cx);
    draw_window(cx);

    assert!(cx.debug_bounds("image-error").is_some());
    assert!(
        cx.debug_bounds("EMPTY_STATE-action").is_none(),
        "a file that no longer exists cannot be opened in the default app"
    );
    let labels = shown_labels(cx);
    assert!(
        labels
            .iter()
            .any(|label| label.contains("This file no longer exists")),
        "{labels:?}"
    );
    assert!(
        !labels
            .iter()
            .any(|label| label.contains("IO error") || label.contains("No such file or directory")),
        "the raw file system error is not shown: {labels:?}"
    );
}

#[gpui::test]
async fn an_unreadable_picture_says_it_cannot_be_read(cx: &mut TestAppContext) {
    init_test(cx);
    let directory = tempfile::tempdir().expect("a temporary folder");
    let path = directory.path().join("folder.png");
    std::fs::create_dir(&path).expect("the folder is made");
    let (_view, cx) = cx.add_window_view(move |_, cx| ImageView::for_file(path, cx));
    draw_window(cx);
    draw_window(cx);
    draw_window(cx);

    assert!(cx.debug_bounds("image-error").is_some());
    let labels = shown_labels(cx);
    assert!(
        labels
            .iter()
            .any(|label| label.contains("This file can't be read")),
        "{labels:?}"
    );
    assert!(
        !labels
            .iter()
            .any(|label| label.contains("not a valid picture")
                || label.contains("IO error")
                || label.contains("Is a directory")),
        "the raw file system error is not shown: {labels:?}"
    );
}
