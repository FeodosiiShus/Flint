use crate::commit_view::CommitView;
use git::Oid;
use gpui::{
    Action, ClipboardItem, Entity, FocusHandle, Pixels, SharedString, WeakEntity, Window, actions,
    px,
};
use project::git_store::Repository;
use ui::{ContextMenu, ContextMenuEntry, prelude::*};
use workspace::Workspace;

actions!(
    git_graph,
    [
        /// Copies the SHA of the selected commit to the clipboard.
        CopyCommitSha,
        /// Copies a tag from the selected commit to the clipboard.
        CopyCommitTag,
        /// Opens the commit view for the selected commit.
        OpenCommitView,
    ]
);

const COMMIT_TAG_LIST_WIDTH: Pixels = px(180.);

pub(crate) struct CommitContextMenuData {
    pub(crate) sha: Oid,
    pub(crate) tag_names: Vec<SharedString>,
}

pub(crate) fn commit_context_menu(
    commit: CommitContextMenuData,
    ref_names: Vec<SharedString>,
    focus_handle: FocusHandle,
    repository: Option<WeakEntity<Repository>>,
    workspace: WeakEntity<Workspace>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<ContextMenu> {
    let sha = commit.sha;
    let sha_short = sha.display_short();
    let header = match ref_names.as_slice() {
        [ref_name] => format!("Ref {ref_name}"),
        [] | [_, _, ..] => format!("Commit {sha_short}"),
    };

    ContextMenu::build(window, cx, move |context_menu, _, _| {
        context_menu
            .context(focus_handle)
            .header(header)
            .entry("View Diff", Some(OpenCommitView.boxed_clone()), {
                let repository = repository.clone();
                let workspace = workspace.clone();
                move |window, cx| {
                    let Some(repository) = repository.clone() else {
                        return;
                    };
                    CommitView::open(
                        sha.to_string(),
                        repository,
                        workspace.clone(),
                        None,
                        None,
                        window,
                        cx,
                    );
                }
            })
            .entry(
                "Copy SHA",
                Some(CopyCommitSha.boxed_clone()),
                move |_window, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(sha.to_string()));
                },
            )
            .map(|menu| match ref_names.as_slice() {
                [] => menu,
                [ref_name] => copy_ref_name_entry(menu, ref_name.clone()),
                // One chip can stand for several refs, and each needs its own actions.
                [_, _, ..] => ref_names.iter().fold(menu, |menu, ref_name| {
                    let ref_name = ref_name.clone();
                    menu.submenu(ref_name.clone(), move |menu, _window, _cx| {
                        copy_ref_name_entry(menu, ref_name.clone())
                    })
                }),
            })
            .when(ref_names.is_empty(), |menu| {
                menu.map(|menu| {
                    let tag_names = commit.tag_names.clone();
                    let copy_tag_label = "Copy Tag";

                    match tag_names.as_slice() {
                        [] => menu.item(
                            ContextMenuEntry::new(copy_tag_label)
                                .action(CopyCommitTag.boxed_clone())
                                .disabled(true),
                        ),
                        [tag_name] => {
                            let tag_name = tag_name.clone();
                            let label = format!("{copy_tag_label}: {tag_name}");
                            menu.entry(
                                label,
                                Some(CopyCommitTag.boxed_clone()),
                                move |_window, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        tag_name.to_string(),
                                    ));
                                },
                            )
                        }
                        _ => menu.submenu(copy_tag_label, move |menu, _window, _cx| {
                            let mut menu = menu.fixed_width(COMMIT_TAG_LIST_WIDTH.into());

                            for tag_name in tag_names.clone() {
                                let tag_name_to_copy = tag_name.clone();
                                menu = menu.entry(tag_name, None, move |_window, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        tag_name_to_copy.to_string(),
                                    ));
                                });
                            }
                            menu
                        }),
                    }
                })
            })
    })
}

fn copy_ref_name_entry(menu: ContextMenu, ref_name: SharedString) -> ContextMenu {
    menu.entry("Copy Ref Name", None, move |_window, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(ref_name.to_string()));
    })
}
