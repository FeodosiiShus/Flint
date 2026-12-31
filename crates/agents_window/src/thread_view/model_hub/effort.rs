use super::*;

impl ModelHub {
    fn set_task_level(&mut self, level: Option<&str>, cx: &mut Context<Self>) {
        let role = HubTab::Subagents.role();
        self.thread.update(cx, |thread, cx| {
            let Some(config) = &thread.omp.config else {
                return;
            };
            let model = config
                .role(role)
                .filter(|value| !follows_default(value))
                .map(|value| split_thinking(value).0);
            let value = role_value(model, level);
            thread.set_model_role(role, value, cx);
        });
    }

    /// What omp will do to `level` in this thread, when it is not to use it.
    fn effort_cap(&self, level: Option<&str>, cx: &App) -> Option<String> {
        let thread = self.thread.read(cx);
        if !thread.omp.config.as_ref()?.caps_effort_at_parent {
            return None;
        }
        // A model that can't reason reads as `off` and caps nothing.
        let main = &thread.option(OptionCategory::Model)?.current;
        let reasons = self.catalog.as_ref().is_some_and(|catalog| {
            catalog
                .iter()
                .any(|model| model.selector == *main && !model.efforts.is_empty())
        });
        if !reasons {
            return None;
        }
        let ceiling = thread.option(OptionCategory::Thinking)?.current.as_ref();
        if ceiling == "off" {
            return (level != Some("off"))
                .then(|| "This thread's effort is off, so subagents run with it off.".into());
        }
        let level = level.filter(|level| *level != "off")?;
        let rank = |level: &str| EFFORT_RANKS.iter().position(|known| *known == level);
        match rank(level).zip(rank(ceiling)) {
            Some((level, limit)) if level <= limit => None,
            Some(_) => Some(format!("omp caps this at the thread's effort, {ceiling}.")),
            None => Some("omp caps this at the thread's effort.".into()),
        }
    }

    pub(super) fn render_effort(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.tab != HubTab::Subagents {
            return None;
        }
        let config = self.thread.read(cx).omp.config.as_ref()?;
        let value = config.role(self.tab.role());
        let level: Option<SharedString> = value
            .and_then(|value| split_thinking(value).1)
            .map(|level| level.to_string().into());
        let model = value
            .filter(|value| !follows_default(value))
            .or_else(|| config.role("default"))
            .map(|value| split_thinking(value).0);
        let row = h_flex()
            .flex_none()
            .w_full()
            .min_w_0()
            .h(px(36.))
            .px(px(14.))
            .gap(px(8.))
            .border_b_1()
            .border_color(ui::separator_color(cx))
            .child(
                Label::new("Reasoning effort")
                    .size(LabelSize::Small)
                    .color(Color::Muted),
            );
        let Some(model) = model else {
            return Some(
                row.debug_selector(|| "model-hub-effort-needs-main-model".into())
                    .child(
                        Label::new("Choose a main model first")
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                    .into_any_element(),
            );
        };
        let efforts = self
            .catalog
            .as_ref()
            .and_then(|catalog| {
                catalog
                    .iter()
                    .find(|known| known.selector.as_ref() == model)
            })
            .map(|model| model.efforts.clone())
            .unwrap_or_default();
        if efforts.is_empty() && level.is_none() {
            return None;
        }
        let cap = self.effort_cap(level.as_deref(), cx);
        let label = level
            .as_deref()
            .map_or(AGENTS_OWN_EFFORT, effort_name)
            .to_string();
        let selector = format!("model-hub-effort-{label}");
        let hub = cx.weak_entity();
        let menu = PopoverMenu::new("model-hub-effort")
            .with_handle(self.effort_menu.clone())
            .menu(move |window, cx| {
                let hub = hub.clone();
                let level = level.clone();
                let efforts = efforts.clone();
                Some(ContextMenu::build(window, cx, move |mut menu, _, _| {
                    let thinking: &[&str] = if efforts.is_empty() {
                        &[]
                    } else {
                        &["off", "auto"]
                    };
                    let choices = std::iter::once(None)
                        .chain(
                            thinking
                                .iter()
                                .map(|level| Some(SharedString::from(*level))),
                        )
                        .chain(efforts.into_iter().map(Some));
                    for choice in choices {
                        let name = choice
                            .as_deref()
                            .map_or(AGENTS_OWN_EFFORT, effort_name)
                            .to_string();
                        let is_current = choice == level;
                        let hub = hub.clone();
                        menu = menu.toggleable_entry(
                            name,
                            is_current,
                            IconPosition::Start,
                            None,
                            move |_, cx| {
                                hub.update(cx, |hub, cx| hub.set_task_level(choice.as_deref(), cx))
                                    .log_err();
                            },
                        );
                    }
                    menu
                }))
            })
            .trigger_with_tooltip(
                Button::new("model-hub-effort-button", label)
                    .style(ButtonStyle::Ghost)
                    .size(ButtonSize::Medium)
                    .label_size(LabelSize::Small),
                Tooltip::for_action_title("Reasoning effort of subagents", &ModelHubEffort),
            );
        let row = row
            .child(div().debug_selector(move || selector).child(menu))
            .children(cap.map(|cap| {
                div()
                    .min_w_0()
                    .debug_selector(|| "model-hub-effort-capped".into())
                    .child(
                        Label::new(cap)
                            .size(LabelSize::Small)
                            .color(Color::Warning)
                            .truncate(),
                    )
            }));
        Some(row.into_any_element())
    }
}

/// What the main model's effort menu calls a level.
fn effort_name(level: &str) -> &str {
    match level {
        "off" => "Off",
        "auto" => "Auto",
        level => level,
    }
}
