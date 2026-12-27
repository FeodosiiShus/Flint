//! The one strip above a file that says what another program did to it, and lets the user choose.

use std::sync::Arc;

use gpui::{
    App, AppContext as _, Context, Entity, EntityId, EventEmitter, Focusable as _, Render,
    Subscription, WeakEntity, Window,
};
use language::{Buffer, ReplacedEdits};
use project::Project;
use settings::{AutosaveSetting, Settings as _};
use ui::{Banner, CloseButton, CloseButtonSize, prelude::*};
use util::ResultExt as _;
use workspace::{
    Item as _, ItemHandle, Pane, ToolbarItemEvent, ToolbarItemLocation, ToolbarItemView, Workspace,
    WorkspaceSettings, item::SaveOptions, notifications::NotifyTaskExt as _,
};

use crate::Editor;
use changed_files::ChangedFiles;
use replaced_edits::Offer;
pub(crate) use replaced_edits::offer as offer_replaced_edits;

mod changed_files;
pub(crate) mod replaced_edits;

gpui::actions!(
    editor,
    [
        /// Shows how the text of the editor differs from the file on disk.
        ShowDifferenceWithDisk
    ]
);

pub(crate) fn init(cx: &mut App) {
    changed_files::init(cx);
    cx.observe_new(|workspace: &mut Workspace, window, cx| {
        let Some(window) = window else {
            return;
        };
        for pane in workspace.panes().to_vec() {
            add_to_pane(workspace, &pane, window, cx);
        }
        changed_files::follow_workspace(workspace, window, cx);
        let this = cx.entity();
        cx.subscribe_in(
            &this,
            window,
            |workspace, _, event, window, cx| match event {
                workspace::Event::PaneAdded(pane) => add_to_pane(workspace, pane, window, cx),
                workspace::Event::ItemAdded { item } => {
                    if let Some(editor) = item.downcast::<Editor>() {
                        changed_files::follow_editor(&editor, cx);
                    }
                    changed_files::sync_notifications(workspace, window, cx);
                }
                workspace::Event::ItemRemoved { .. }
                | workspace::Event::PaneRemoved
                | workspace::Event::ActiveItemChanged => {
                    changed_files::sync_notifications(workspace, window, cx)
                }
                _ => {}
            },
        )
        .detach();
    })
    .detach();
}

fn add_to_pane(
    workspace: &Workspace,
    pane: &Entity<Pane>,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let project = workspace.project().clone();
    let workspace = workspace.weak_handle();
    let toolbar = pane.read(cx).toolbar().clone();
    toolbar.update(cx, |toolbar, cx| {
        let banner = cx.new(|cx| DiskBanner::new(workspace, project, cx));
        toolbar.add_item(banner, window, cx);
    });
}

pub(crate) struct DiskBanner {
    workspace: WeakEntity<Workspace>,
    project: Entity<Project>,
    shown: Option<(Entity<Editor>, Entity<Buffer>)>,
    /// Not in a tab that compares the file already.
    can_show_difference: bool,
    _files_subscription: Subscription,
}

impl EventEmitter<ToolbarItemEvent> for DiskBanner {}

impl DiskBanner {
    fn new(
        workspace: WeakEntity<Workspace>,
        project: Entity<Project>,
        cx: &mut Context<Self>,
    ) -> Self {
        let files = ChangedFiles::global(cx);
        Self {
            workspace,
            project,
            shown: None,
            can_show_difference: false,
            _files_subscription: cx.observe(&files, |this, _, cx| {
                cx.emit(ToolbarItemEvent::ChangeLocation(this.location(cx)));
                cx.notify();
            }),
        }
    }

    fn shown_file(&self) -> Option<EntityId> {
        Some(self.shown.as_ref()?.1.entity_id())
    }

    fn has_conflict(&self, cx: &App) -> bool {
        self.shown_file()
            .is_some_and(|file| ChangedFiles::global(cx).read(cx).has_conflict(file))
    }

    fn offer(&self, cx: &App) -> Option<Arc<Offer>> {
        ChangedFiles::global(cx).read(cx).offer(self.shown_file()?)
    }

    fn take_offer(&self, cx: &mut App) -> Option<Arc<Offer>> {
        let file = self.shown_file()?;
        ChangedFiles::global(cx).update(cx, |files, cx| files.take_offer(file, cx))
    }

    fn location(&self, cx: &App) -> ToolbarItemLocation {
        if self.has_conflict(cx) || self.offer(cx).is_some() {
            ToolbarItemLocation::Secondary
        } else {
            ToolbarItemLocation::Hidden
        }
    }

    fn keep_mine(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((editor, _)) = self.shown.clone() else {
            return;
        };
        let options = SaveOptions {
            format: false,
            force_format: false,
            autosave: false,
        };
        let project = self.project.clone();
        editor
            .update(cx, |editor, cx| editor.save(options, project, window, cx))
            .detach_and_notify_err(self.workspace.clone(), window, cx);
    }

    fn load_from_disk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((editor, buffer)) = self.shown.clone() else {
            return;
        };
        let mine = buffer.update(cx, |buffer, cx| {
            let mine = ReplacedEdits::unsaved(buffer, cx.background_executor().now());
            buffer.forget_recent_edits();
            mine
        });
        let offer = Arc::new(Offer::after_loading(&buffer, mine, cx));
        let project = self.project.clone();
        let reload = editor.update(cx, |editor, cx| editor.reload(project, window, cx));
        let workspace = self.workspace.clone();
        cx.spawn_in(window, async move |_, cx| {
            reload.await?;
            workspace.update(cx, |workspace, cx| {
                replaced_edits::show_offer(workspace, offer, cx);
            })
        })
        .detach_and_notify_err(self.workspace.clone(), window, cx);
    }

    fn show_difference(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((editor, _)) = &self.shown {
            window.focus(&editor.focus_handle(cx), cx);
            window.dispatch_action(Box::new(ShowDifferenceWithDisk), cx);
        }
    }

    fn restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(offer) = self.take_offer(cx) else {
            return;
        };
        self.workspace
            .update(cx, |workspace, cx| {
                replaced_edits::restore(workspace, offer, window, cx)
            })
            .log_err();
    }
}

impl ToolbarItemView for DiskBanner {
    fn set_active_pane_item(
        &mut self,
        active_pane_item: Option<&dyn ItemHandle>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> ToolbarItemLocation {
        let shown = active_pane_item
            .and_then(|item| item.act_as::<Editor>(cx))
            .and_then(|editor| {
                let buffer = editor.read(cx).buffer().read(cx).as_singleton()?;
                Some((editor, buffer))
            });
        self.can_show_difference =
            active_pane_item.is_some_and(|item| item.downcast::<Editor>().is_some());
        self.shown = shown;
        self.location(cx)
    }
}

fn message(text: String) -> impl IntoElement {
    div()
        .min_w_0()
        .debug_selector(|| "disk-message".into())
        .child(Label::new(text).truncate())
}

fn action(
    id: &'static str,
    label: &'static str,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .flex_none()
        .debug_selector(move || id.into())
        .child(Button::new(id, label).on_click(move |_, window, cx| on_click(window, cx)))
}

impl Render for DiskBanner {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        let call = move |run: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            let this = this.clone();
            move |window: &mut Window, cx: &mut App| {
                this.update(cx, |this, cx| run(this, window, cx)).log_err();
            }
        };
        let offer = self.offer(cx);
        let banner = if self.has_conflict(cx) {
            let text = match WorkspaceSettings::get_global(cx).autosave {
                AutosaveSetting::Off => "Another program changed this file.",
                AutosaveSetting::AfterDelay { .. }
                | AutosaveSetting::OnFocusChange
                | AutosaveSetting::OnWindowChange => {
                    "Another program changed this file. Autosave has stopped."
                }
            };
            Banner::new()
                .severity(Severity::Warning)
                .child(message(text.to_string()))
                .action_slot(
                    h_flex()
                        .gap_1()
                        .child(action("disk-keep-mine", "Keep Mine", call(Self::keep_mine)))
                        .child(action(
                            "disk-load",
                            "Load from Disk",
                            call(Self::load_from_disk),
                        ))
                        .when(self.can_show_difference, |this| {
                            this.child(action(
                                "disk-show-difference",
                                "Show Difference",
                                call(Self::show_difference),
                            ))
                        }),
                )
        } else if let Some(offer) = offer {
            let dismiss = call(|this, _, cx| {
                this.take_offer(cx);
            });
            Banner::new()
                .severity(Severity::Warning)
                .child(message(offer.message()))
                .action_slot(
                    h_flex()
                        .gap_1()
                        .child(action(
                            "disk-restore",
                            "Restore My Edits",
                            call(Self::restore),
                        ))
                        .child(
                            CloseButton::new("disk-dismiss", CloseButtonSize::Inline)
                                .aria_label("Dismiss")
                                .on_click(move |_, window, cx| dismiss(window, cx)),
                        ),
                )
        } else {
            return div().into_any_element();
        };
        div()
            .debug_selector(|| "disk-banner".into())
            .w_full()
            .child(banner.wrap_content(true))
            .into_any_element()
    }
}

pub(crate) fn add_offer(offer: Arc<Offer>, cx: &mut App) -> bool {
    ChangedFiles::global(cx).update(cx, |files, cx| files.add_offer(offer, cx))
}

#[cfg(test)]
pub(crate) fn is_shown_in(pane: &Entity<Pane>, cx: &App) -> bool {
    pane.read(cx)
        .toolbar()
        .read(cx)
        .item_of_type::<DiskBanner>()
        .is_some_and(|banner| banner.read(cx).location(cx) == ToolbarItemLocation::Secondary)
}
