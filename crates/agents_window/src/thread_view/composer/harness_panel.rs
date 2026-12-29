use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{AnyElement, App, Context, FocusHandle, Window};
use menu::{Cancel, Confirm, SelectChild, SelectNext, SelectParent, SelectPrevious};

use super::super::suggestions::stepped_selection;
use super::*;

type PanelAction = Rc<dyn Fn(&mut ComposerArea, &mut Window, &mut Context<ComposerArea>)>;

struct PanelEntry {
    action: PanelAction,
    active: Rc<Cell<bool>>,
}

pub(super) struct PanelState {
    focus: FocusHandle,
    focus_pending: bool,
    selected: usize,
    entries: RefCell<Vec<PanelEntry>>,
    cursor: Cell<usize>,
}

impl PanelState {
    pub(super) fn new(cx: &mut Context<ComposerArea>) -> Self {
        Self {
            focus: cx.focus_handle(),
            focus_pending: false,
            selected: 0,
            entries: RefCell::new(Vec::new()),
            cursor: Cell::new(0),
        }
    }
}

impl ComposerArea {
    pub(super) fn is_harness_panel_loading(&self, cx: &App) -> bool {
        let thread = self.thread.read(cx);
        match self.harness_panel {
            Some(HarnessPanel::Kiro(KiroTab::Knowledge)) => {
                thread.kiro().is_some_and(|kiro| kiro.knowledge.is_none())
            }
            Some(HarnessPanel::Kiro(_)) | None => false,
            Some(HarnessPanel::Omp(tab)) => {
                (thread.omp.loading && thread.omp.config.is_none())
                    || (tab == OmpTab::Tree && thread.omp.extension.tree_loading)
            }
        }
    }

    pub(super) fn panel_render_start(&self) {
        self.panel.entries.borrow_mut().clear();
        self.panel.cursor.set(0);
    }

    pub(super) fn panel_render_end(&mut self) {
        let count = self.panel.entries.borrow().len();
        if self.panel.selected >= count {
            self.panel.selected = 0;
        }
    }

    pub(super) fn panel_focus_pending(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.panel.focus_pending || (self.kiro_tab.is_none() && self.omp_tab.is_none()) {
            return;
        }
        self.panel.focus_pending = false;
        if self.model_hub.is_some()
            || self.effort_menu.is_deployed()
            || self.model_menu.is_deployed()
            || self.history_menu.is_deployed()
            || !self.composer.focus_handle(cx).is_focused(window)
        {
            return;
        }
        window.focus(&self.panel.focus, cx);
    }

    pub(crate) fn panel_opening(&mut self) {
        if self.kiro_tab.is_none() && self.omp_tab.is_none() {
            self.panel.focus_pending = true;
        }
        self.panel.selected = 0;
    }

    pub(crate) fn panel_action(
        &self,
        action: impl Fn(&mut ComposerArea, &mut Window, &mut Context<ComposerArea>) + 'static,
    ) -> bool {
        self.panel_action_shared(Rc::new(Cell::new(true)), action)
    }

    pub(crate) fn panel_action_shared(
        &self,
        active: Rc<Cell<bool>>,
        action: impl Fn(&mut ComposerArea, &mut Window, &mut Context<ComposerArea>) + 'static,
    ) -> bool {
        let index = self.panel.cursor.get();
        self.panel.cursor.set(index + 1);
        let action: PanelAction = Rc::new(action);
        self.panel
            .entries
            .borrow_mut()
            .push(PanelEntry { action, active });
        index == self.panel.selected
    }

    pub(crate) fn panel_keys(&self, panel: impl IntoElement, cx: &Context<Self>) -> AnyElement {
        div()
            .track_focus(&self.panel.focus)
            .key_context("menu")
            .on_action(cx.listener(Self::panel_cancel))
            .on_action(cx.listener(Self::panel_confirm))
            .on_action(cx.listener(Self::panel_select_next))
            .on_action(cx.listener(Self::panel_select_previous))
            .on_action(cx.listener(Self::panel_select_child))
            .on_action(cx.listener(Self::panel_select_parent))
            .child(panel)
            .into_any_element()
    }

    pub(crate) fn close_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.kiro_tab = None;
        self.omp_tab = None;
        self.panel.focus_pending = false;
        self.panel.selected = 0;
        window.focus(&self.composer.focus_handle(cx), cx);
        cx.notify();
    }

    fn panel_cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        self.close_panel(window, cx);
    }

    fn panel_confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        let entries = self.panel.entries.borrow();
        let count = entries.len();
        if count == 0 {
            return;
        }
        let start = self.panel.selected.min(count - 1);
        let action = (0..count).find_map(|offset| {
            let index = (start + offset) % count;
            entries[index]
                .active
                .get()
                .then(|| entries[index].action.clone())
        });
        drop(entries);
        if let Some(action) = action {
            action(self, window, cx);
        }
    }

    fn panel_step(&mut self, step: isize, cx: &mut Context<Self>) {
        let entries = self.panel.entries.borrow();
        let count = entries.len();
        if count == 0 {
            drop(entries);
            self.panel_scroll(step, cx);
            return;
        }
        let current = self.panel.selected.min(count - 1);
        let next = (1..=count)
            .map(|offset| stepped_selection(current, step * offset as isize, count))
            .find(|index| entries[*index].active.get());
        drop(entries);
        if let Some(index) = next {
            self.panel.selected = index;
            cx.notify();
        } else {
            self.panel_scroll(step, cx);
        }
    }

    fn panel_scroll(&mut self, step: isize, cx: &mut Context<Self>) {
        let max = self.harness_panel_scroll.max_offset().y;
        if max <= px(0.) {
            return;
        }
        let mut offset = self.harness_panel_scroll.offset();
        offset.y = (offset.y - px(40.) * step as f32).max(-max).min(px(0.));
        self.harness_panel_scroll.set_offset(offset);
        cx.notify();
    }

    fn panel_select_next(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        self.panel_step(1, cx);
    }

    fn panel_select_previous(
        &mut self,
        _: &SelectPrevious,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.panel_step(-1, cx);
    }

    fn panel_select_child(&mut self, _: &SelectChild, _: &mut Window, cx: &mut Context<Self>) {
        self.panel_step_tab(1, cx);
    }

    fn panel_select_parent(&mut self, _: &SelectParent, _: &mut Window, cx: &mut Context<Self>) {
        self.panel_step_tab(-1, cx);
    }

    fn panel_step_tab(&mut self, step: isize, cx: &mut Context<Self>) {
        if let Some(tab) = self.kiro_tab {
            let all = KiroTab::ALL;
            let current = all.iter().position(|each| *each == tab).unwrap_or(0);
            let index = stepped_selection(current, step, all.len());
            self.open_kiro_tab(all[index], cx);
        } else if let Some(tab) = self.omp_tab {
            let next = match (tab, step) {
                (OmpTab::Roles, -1) => OmpTab::Extensions,
                (OmpTab::Roles, _) => OmpTab::Agents,
                (OmpTab::Agents, -1) => OmpTab::Roles,
                (OmpTab::Agents, _) => OmpTab::Tree,
                (OmpTab::Tree, -1) => OmpTab::Agents,
                (OmpTab::Tree, _) => OmpTab::Extensions,
                (OmpTab::Extensions, -1) => OmpTab::Tree,
                (OmpTab::Extensions, _) => OmpTab::Roles,
            };
            self.open_omp_tab(next, cx);
        }
    }
}
