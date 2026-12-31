use super::*;

pub(super) fn thread_options(
    config_options: &[SessionConfigOption],
    modes: Option<&schema::SessionModeState>,
) -> Vec<ThreadOption> {
    let mut options = config_options
        .iter()
        .filter_map(|option| {
            let SessionConfigKind::Select(select) = &option.kind else {
                return None;
            };
            let choice = |choice: &schema::SessionConfigSelectOption,
                          group: Option<SharedString>| {
                OptionChoice {
                    value: choice.value.0.to_string().into(),
                    name: choice.name.clone().into(),
                    description: choice.description.clone().map(Into::into),
                    group,
                }
            };
            let choices: Vec<OptionChoice> = match &select.options {
                SessionConfigSelectOptions::Ungrouped(choices) => {
                    choices.iter().map(|value| choice(value, None)).collect()
                }
                SessionConfigSelectOptions::Grouped(groups) => groups
                    .iter()
                    .flat_map(|group| {
                        let name = SharedString::from(group.name.clone());
                        group
                            .options
                            .iter()
                            .map(move |value| choice(value, Some(name.clone())))
                    })
                    .collect(),
                _ => Vec::new(),
            };
            let category = match &option.category {
                Some(SessionConfigOptionCategory::Model) => OptionCategory::Model,
                Some(SessionConfigOptionCategory::Mode) => OptionCategory::Mode,
                Some(SessionConfigOptionCategory::ThoughtLevel) => OptionCategory::Thinking,
                _ => OptionCategory::Other,
            };
            Some(ThreadOption {
                id: option.id.0.to_string().into(),
                name: option.name.clone().into(),
                category,
                current: select.current_value.0.to_string().into(),
                choices: if category == OptionCategory::Model {
                    with_provider_groups(choices)
                } else {
                    choices
                },
                source: OptionSource::ConfigOption,
            })
        })
        .collect::<Vec<_>>();
    let has_mode_option = options
        .iter()
        .any(|option| option.category == OptionCategory::Mode);
    if let Some(modes) = modes
        && !has_mode_option
        && !modes.available_modes.is_empty()
    {
        options.push(ThreadOption {
            id: "mode".into(),
            name: "Mode".into(),
            category: OptionCategory::Mode,
            current: modes.current_mode_id.0.to_string().into(),
            choices: modes
                .available_modes
                .iter()
                .map(|mode| OptionChoice {
                    value: mode.id.0.to_string().into(),
                    name: mode.name.clone().into(),
                    description: mode.description.clone().map(Into::into),
                    group: None,
                })
                .collect(),
            source: OptionSource::LegacyMode,
        });
    }
    options
}

/// Lists `provider/id` models under their provider, the way omp's model
/// picker does, when the agent did not group them itself.
pub(super) fn with_provider_groups(mut choices: Vec<OptionChoice>) -> Vec<OptionChoice> {
    let has_groups = choices.iter().any(|choice| choice.group.is_some());
    let all_routed = choices.iter().all(|choice| {
        choice
            .value
            .split_once('/')
            .is_some_and(|(provider, id)| !provider.is_empty() && !id.is_empty())
    });
    if has_groups || !all_routed {
        return choices;
    }
    for choice in &mut choices {
        choice.group = choice
            .value
            .split_once('/')
            .map(|(provider, _)| SharedString::from(provider.to_string()));
    }
    choices
}

/// The models Kiro's V2 agent lists beside the protocol's config options.
pub(super) fn legacy_models(session: &Value) -> Option<ThreadOption> {
    let models = session.get("models")?;
    let current = models.get("currentModelId")?.as_str()?;
    let text = |model: &Value, key: &str| {
        model
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(ToOwned::to_owned)
    };
    let choices: Vec<OptionChoice> = models
        .get("availableModels")?
        .as_array()?
        .iter()
        .filter_map(|model| {
            let value = text(model, "modelId")?;
            Some(OptionChoice {
                name: text(model, "name").unwrap_or_else(|| value.clone()).into(),
                description: text(model, "description").map(Into::into),
                value: value.into(),
                group: None,
            })
        })
        .collect();
    if choices.is_empty() {
        return None;
    }
    Some(ThreadOption {
        id: "model".into(),
        name: "Model".into(),
        category: OptionCategory::Model,
        current: current.to_string().into(),
        choices: with_provider_groups(choices),
        source: OptionSource::LegacyModel,
    })
}

pub(crate) fn permission_mode_option(options: &[ThreadOption]) -> Option<&ThreadOption> {
    options
        .iter()
        .find(|option| {
            option.category == OptionCategory::Mode && option.source == OptionSource::ConfigOption
        })
        .or_else(|| {
            options
                .iter()
                .find(|option| option.category == OptionCategory::Mode)
        })
}

pub(crate) fn access_option(harness: Harness, options: &[ThreadOption]) -> Option<&ThreadOption> {
    match harness {
        Harness::ClaudeCode | Harness::Codex => permission_mode_option(options),
        Harness::KiroCli => options
            .iter()
            .find(|option| option.id == kiro::AUTOPILOT_OPTION),
        Harness::Omp => options.iter().find(|option| offers_yolo(option)),
    }
}

/// The modes a new session is put into, the first the agent offers.
pub(crate) fn default_modes(harness: Harness) -> &'static [&'static str] {
    match harness {
        Harness::ClaudeCode => &["bypassPermissions", "auto", "acceptEdits"],
        Harness::Codex => &["agent-full-access", "agent", "workspace-write"],
        Harness::KiroCli | Harness::Omp => &[YOLO],
    }
}

/// The choice Flint adds for an agent that has no mode without questions while it runs: Flint
/// answers yes to all of them.
pub(crate) const YOLO: &str = "yolo";

/// The value of the option with the [`YOLO`] choice under which the agent does the ordinary work
/// by itself and asks about the rest. The agent runs under it in either case.
pub(crate) fn asking_value(harness: Harness) -> Option<&'static str> {
    match harness {
        Harness::KiroCli => Some("on"),
        Harness::Omp => Some("default"),
        Harness::ClaudeCode | Harness::Codex => None,
    }
}

pub(crate) fn offers_yolo(option: &ThreadOption) -> bool {
    option.choices.iter().any(|choice| choice.value == YOLO)
}

/// Names what the agent does under `asking_value`, and adds [`YOLO`] beside it.
pub(crate) fn offer_yolo(
    option: &mut ThreadOption,
    asking_value: &str,
    name: &'static str,
    description: &'static str,
) {
    let mut group = None;
    for choice in &mut option.choices {
        if choice.value == asking_value {
            choice.name = name.into();
            choice.description = Some(description.into());
            group = Some(choice.group.clone());
        }
    }
    if let Some(group) = group
        && !offers_yolo(option)
    {
        option.choices.push(OptionChoice {
            value: YOLO.into(),
            name: "YOLO".into(),
            description: Some("Auto-approve all tools".into()),
            group,
        });
    }
}

impl super::AgentThread {
    pub fn option(&self, category: OptionCategory) -> Option<&ThreadOption> {
        self.options
            .iter()
            .find(|option| option.category == category)
    }
}
