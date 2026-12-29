use super::*;

impl ComposerArea {
    pub(super) fn render_kiro_hooks(&self, cx: &Context<Self>) -> (AnyElement, Option<AnyElement>) {
        let Some(kiro) = self.thread.read(cx).kiro() else {
            return (div().into_any_element(), None);
        };
        let mut rows: Vec<AnyElement> = Vec::new();
        if kiro.hooks.is_empty() {
            rows.push(muted(
                "No hooks. Kiro reads them from the agent's configuration and .kiro/hooks.",
            ));
        }
        for hook in &kiro.hooks {
            let mut detail = Vec::new();
            if let Some(trigger) = &hook.trigger {
                detail.push(trigger.to_string());
            }
            if let Some(matcher) = &hook.matcher {
                detail.push(format!("matches {matcher}"));
            }
            if !hook.action.is_empty() {
                detail.push(hook.action.to_string());
            }
            if !hook.enabled {
                detail.push("disabled".to_string());
            }
            rows.push(value_row(hook.name.clone(), detail.join(" · ").into()));
        }
        (v_flex().w_full().children(rows).into_any_element(), None)
    }
}
