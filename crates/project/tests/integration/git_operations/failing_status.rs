use pretty_assertions::assert_eq;

use super::*;

#[gpui::test]
async fn a_failing_status_keeps_the_listed_changes_and_is_reported_once(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    write(&main, "a.txt", BOTH_CHANGED);
    let checkout = open(&main, cx).await;
    wait_until(&checkout, cx, "the change", |repository| {
        changed_paths(repository) == ["a.txt"]
    })
    .await;
    let reported = Rc::new(RefCell::new(Vec::new()));
    let git_store = checkout
        .project
        .read_with(cx, |project, _| project.git_store().clone());
    let _subscription = cx.update(|cx| {
        let reported = reported.clone();
        cx.subscribe(&git_store, move |_, event: &GitStoreEvent, _| {
            if let GitStoreEvent::RepositoryUpdated(_, RepositoryEvent::ScanError(Some(error)), _) =
                event
            {
                reported.borrow_mut().push(error.clone());
            }
        })
    });
    let intact_index = std::fs::read(main.join(".git/index")).expect("index should be read");

    rewrite_index(&checkout, &main, b"damaged", cx).await;
    rewrite_index(&checkout, &main, b"damaged again", cx).await;

    assert_eq!(
        checkout
            .repository
            .read_with(cx, |repository, _| changed_paths(repository)),
        ["a.txt"]
    );
    assert_eq!(reported.borrow().len(), 1, "{:?}", reported.borrow());
    assert!(
        reported.borrow()[0].contains("index file smaller than expected"),
        "{:?}",
        reported.borrow()
    );

    rewrite_index(&checkout, &main, &intact_index, cx).await;
    rewrite_index(&checkout, &main, b"damaged", cx).await;

    assert_eq!(reported.borrow().len(), 2, "{:?}", reported.borrow());
}
