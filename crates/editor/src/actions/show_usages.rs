use gpui::Action;
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(PartialEq, Clone, Default, Deserialize, JsonSchema, Action)]
#[action(namespace = editor)]
#[serde(deny_unknown_fields)]
pub struct ShowUsages {
    #[serde(skip)]
    pub at_mouse_position: bool,
    #[serde(skip)]
    pub from_go_to_definition: bool,
}

impl ShowUsages {
    pub(crate) fn for_mouse_click() -> Self {
        Self {
            at_mouse_position: true,
            ..Self::default()
        }
    }

    pub(crate) fn for_go_to_definition() -> Self {
        Self {
            from_go_to_definition: true,
            ..Self::default()
        }
    }
}
