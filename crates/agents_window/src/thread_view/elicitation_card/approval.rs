//! What a tool approval asks for: its arguments, and how they are drawn.

use super::*;

const COMMAND_ARGUMENT: &str = "command";
const ARGUMENTS_HEADING: &str = "Arguments:";
const ARGUMENTS_LINE: &str = "\nArguments:";

pub(in crate::thread_view) struct Approval {
    pub(in crate::thread_view) title: SharedString,
    pub(in crate::thread_view) tool: SharedString,
    pub(in crate::thread_view) details: Option<ApprovalDetails>,
    pub(in crate::thread_view) approving: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(in crate::thread_view) enum ApprovalDetails {
    Arguments {
        notes: SharedString,
        arguments: Vec<(SharedString, ArgumentValue)>,
    },
    Preformatted(SharedString),
}

#[derive(Debug, Clone, PartialEq)]
pub(in crate::thread_view) enum ArgumentValue {
    Text(SharedString),
    Command(SharedString),
}

impl Approval {
    pub(in crate::thread_view) fn new(asked: ToolApproval) -> Self {
        Self {
            title: format!("Allow {}?", asked.tool).into(),
            tool: asked.tool.clone(),
            details: approval_details(&asked.details),
            approving: asked
                .approval
                .values()
                .find_map(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        }
    }
}

fn approval_details(details: &str) -> Option<ApprovalDetails> {
    if details.is_empty() {
        return None;
    }
    let parts = match details.strip_prefix(ARGUMENTS_HEADING) {
        Some(arguments) => Some(("", arguments)),
        None => details.split_once(ARGUMENTS_LINE),
    };
    let parsed = parts.and_then(|(notes, arguments)| {
        serde_json::from_str::<Map<String, Value>>(arguments.trim())
            .ok()
            .map(|arguments| (notes, arguments))
    });
    Some(match parsed {
        Some((notes, arguments)) => ApprovalDetails::Arguments {
            notes: notes.trim().to_string().into(),
            arguments: arguments
                .into_iter()
                .map(|(name, value)| {
                    let value = argument_value(&name, value);
                    (name.into(), value)
                })
                .collect(),
        },
        None => ApprovalDetails::Preformatted(details.to_string().into()),
    })
}

fn argument_value(name: &str, value: Value) -> ArgumentValue {
    match value {
        Value::String(command) if name == COMMAND_ARGUMENT => {
            ArgumentValue::Command(command.into())
        }
        value => ArgumentValue::Text(argument_text(value).into()),
    }
}

fn argument_text(value: Value) -> String {
    match value {
        Value::String(text) if text.is_empty() => "(empty)".to_string(),
        Value::String(text) => text,
        Value::Array(items) if items.is_empty() => "(none)".to_string(),
        Value::Array(items) => items
            .into_iter()
            .map(|item| match item {
                Value::String(text) => text,
                item => format!("{item:#}"),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        value => format!("{value:#}"),
    }
}

/// The kind of an omp tool that asks for approval; `None` for one that only its name describes.
pub(in crate::thread_view) fn approval_kind(tool: &str) -> Option<ToolKind> {
    match tool {
        "bash" | "eval" => Some(ToolKind::Execute),
        "edit" | "write" | "ast_edit" => Some(ToolKind::Edit),
        "read" => Some(ToolKind::Read),
        "fetch" | "browser" | "web_search" => Some(ToolKind::Fetch),
        _ => None,
    }
}

impl ElicitationCard {
    pub(in crate::thread_view) fn render_details(
        &self,
        details: &ApprovalDetails,
        cx: &App,
    ) -> AnyElement {
        let inset = request_inset("approval-details", &self.scroll, cx)
            .debug_selector(|| "approval-details".into());
        let preformatted = |text: &SharedString| {
            div()
                .flex_none()
                .w_full()
                .min_w_0()
                .whitespace_normal()
                .child(text.clone())
        };
        match details {
            ApprovalDetails::Preformatted(text) => {
                inset.child(preformatted(text)).into_any_element()
            }
            ApprovalDetails::Arguments { notes, arguments } => inset
                .when(!notes.is_empty(), |inset| {
                    inset.child(preformatted(notes).text_color(cx.theme().colors().text_muted))
                })
                .children(
                    arguments
                        .iter()
                        .map(|(name, value)| self.render_argument(name, value, cx)),
                )
                .into_any_element(),
        }
    }

    fn render_argument(&self, name: &SharedString, value: &ArgumentValue, cx: &App) -> Div {
        let colors = cx.theme().colors();
        let selector = format!("approval-argument-{name}");
        let value = match value {
            ArgumentValue::Text(text) => div()
                .w_full()
                .min_w_0()
                .whitespace_normal()
                .child(text.clone()),
            ArgumentValue::Command(command) => h_flex()
                .debug_selector(|| "approval-command".into())
                .w_full()
                .min_w_0()
                .items_start()
                .gap_1()
                .p_2()
                .rounded(GLASS_RADIUS_SMALL)
                .bg(ui::flat_card_fill(cx))
                .child(div().flex_none().text_color(colors.text_accent).child("$"))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .whitespace_normal()
                        .child(command.clone()),
                ),
        };
        v_flex()
            .debug_selector(move || selector)
            .flex_none()
            .w_full()
            .min_w_0()
            .child(div().text_color(colors.text_muted).child(name.clone()))
            .child(value)
    }
}
