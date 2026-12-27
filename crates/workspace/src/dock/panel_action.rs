use gpui::Action;

pub struct PanelHeaderAction {
    pub id: &'static str,
    pub icon: ui::IconName,
    pub tooltip: &'static str,
    pub action: Box<dyn Action>,
    pub toggled: Option<bool>,
}

impl PanelHeaderAction {
    pub fn new(
        id: &'static str,
        icon: ui::IconName,
        tooltip: &'static str,
        action: Box<dyn Action>,
    ) -> Self {
        Self {
            id,
            icon,
            tooltip,
            action,
            toggled: None,
        }
    }

    pub fn toggled(mut self, toggled: bool) -> Self {
        self.toggled = Some(toggled);
        self
    }
}

impl Clone for PanelHeaderAction {
    fn clone(&self) -> Self {
        Self {
            id: self.id,
            icon: self.icon,
            tooltip: self.tooltip,
            action: self.action.boxed_clone(),
            toggled: self.toggled,
        }
    }
}
