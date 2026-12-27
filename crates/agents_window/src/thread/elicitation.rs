//! Forms an agent asks the user to fill in through `elicitation/create`.
//!
//! omp sends one for its `ask` tool (an HTML form turned into a schema), for
//! plan approval (one `value` to pick from "Approve and execute" and "Refine
//! plan"), and for extension dialogs (select, confirm, input, editor). A
//! choice that takes a typed answer too comes with a `<key>__other` text
//! property beside it, which is shown inside the choice instead of as a
//! question of its own. Claude Code's AskUserQuestion does the same with a
//! `<question>_custom` property that names its question in `_meta`, or by its
//! key when the marker is absent, and gives its options a preview there.
#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 2849 lines")
)]

use agent_client_protocol_schema::v1::PermissionOptionKind;
use gpui::{Context, SharedString};
use serde_json::{Map, Value};
use util::ResultExt as _;

use super::AgentThread;

/// The property omp puts beside a choice for an answer of the user's own.
const OTHER_SUFFIX: &str = "__other";
const CUSTOM_ANSWER_SUFFIX: &str = "_custom";
/// Where Claude Code's free-text answer names the question it belongs to.
const CUSTOM_ANSWER_META: &str = "_askUserQuestionCustomAnswer";
/// Where Claude Code puts an option's preview.
const OPTION_META: &str = "_claude/askUserQuestionOption";
const TOOL_APPROVAL_PREFIX: &str = "Allow tool: ";
const TOOL_APPROVAL_FIELD: &str = "value";
const APPROVE_ONCE_VALUES: [&str; 2] = ["Approve", "Approve Once"];
const DENY_VALUE: &str = "Deny";
const PLAN_APPROVE_VALUE: &str = "Approve and execute";
const PLAN_REFINE_VALUE: &str = "Refine plan";
const UNNAMED_OMP_FORM: &str = "Fill in the form";

pub(crate) fn is_web_address(address: &str) -> bool {
    let lower = address.trim().to_ascii_lowercase();
    ["http://", "https://"].iter().any(|scheme| {
        lower
            .strip_prefix(scheme)
            .is_some_and(|rest| !rest.trim().is_empty() && !rest.starts_with('/'))
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolApproval {
    pub tool: SharedString,
    pub details: SharedString,
    pub approval: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Elicitation {
    pub request_id: Value,
    pub message: SharedString,
    pub kind: ElicitationKind,
    /// The session that asks, which is a subagent's own when Claude Code's
    /// subagent asks.
    pub session_id: Option<SharedString>,
    /// The tool call the form belongs to, such as AskUserQuestion's.
    pub tool_call_id: Option<SharedString>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ElicitationKind {
    Form(Vec<ElicitationField>),
    /// The agent asks the user to open a page, such as an MCP server's or
    /// Codex's sign-in.
    Url {
        url: SharedString,
        /// The id `elicitation/complete` names once the page is done.
        elicitation_id: Option<SharedString>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct ElicitationField {
    pub key: String,
    pub title: SharedString,
    pub description: Option<SharedString>,
    pub required: bool,
    pub input: FieldInput,
    /// The text property that holds a typed answer for this choice.
    pub other_key: Option<String>,
}

impl ElicitationField {
    fn has_title(&self) -> bool {
        self.title != self.key.as_str()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum FieldInput {
    Choice {
        options: Vec<ChoiceOption>,
        default: Option<String>,
    },
    MultiChoice {
        options: Vec<ChoiceOption>,
        default: Vec<String>,
    },
    Boolean {
        default: Option<bool>,
    },
    Text {
        default: Option<String>,
        min_length: Option<u64>,
        max_length: Option<u64>,
    },
    Number {
        default: Option<f64>,
        minimum: Option<f64>,
        maximum: Option<f64>,
        integer: bool,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChoiceOption {
    pub value: String,
    pub title: SharedString,
    pub description: Option<SharedString>,
    /// What picking the option would look like, as Claude Code shows it.
    pub preview: Option<SharedString>,
}

/// What the user entered for one field so far.
#[derive(Debug, Clone, PartialEq)]
pub enum FieldValue {
    Choice(Option<String>),
    MultiChoice(Vec<String>),
    Boolean(Option<bool>),
    Text(String),
}

/// How the user answered a form.
#[derive(Debug, Clone, PartialEq)]
pub enum ElicitationResponse {
    Accept(Map<String, Value>),
    /// The user opened the page of a url elicitation.
    Opened,
    Decline,
    Cancel,
}

impl ElicitationResponse {
    pub fn to_json(&self) -> Value {
        match self {
            ElicitationResponse::Accept(content) => {
                serde_json::json!({"action": "accept", "content": content})
            }
            ElicitationResponse::Opened => serde_json::json!({"action": "accept"}),
            ElicitationResponse::Decline => serde_json::json!({"action": "decline"}),
            ElicitationResponse::Cancel => serde_json::json!({"action": "cancel"}),
        }
    }
}

impl Elicitation {
    /// Reads an `elicitation/create` request. A form whose schema has no
    /// property Flint can show is refused, so the agent can tell the user
    /// cannot answer it here.
    pub fn parse(request_id: Value, params: &Value) -> Result<Self, String> {
        let id_of = |key: &str| {
            params
                .get(key)
                .and_then(Value::as_str)
                .map(|id| SharedString::from(id.to_string()))
        };
        let session_id = id_of("sessionId");
        let tool_call_id = id_of("toolCallId");
        let message = params
            .get("message")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or_default()
            .to_string();
        let mode = params.get("mode").and_then(Value::as_str).unwrap_or("form");
        if mode == "url" {
            let url = params
                .get("url")
                .and_then(Value::as_str)
                .filter(|url| !url.trim().is_empty())
                .ok_or_else(|| "the elicitation has no url".to_string())?;
            let url = url.trim();
            if !is_web_address(url) {
                return Err(format!(
                    "Flint only opens http and https addresses, not {url}"
                ));
            }
            return Ok(Self {
                request_id,
                message: message.into(),
                kind: ElicitationKind::Url {
                    url: url.to_string().into(),
                    elicitation_id: id_of("elicitationId"),
                },
                session_id,
                tool_call_id,
            });
        }
        if mode != "form" {
            return Err(format!("Flint cannot show a {mode} elicitation"));
        }
        let schema = params
            .get("requestedSchema")
            .ok_or_else(|| "the elicitation has no requestedSchema".to_string())?;
        let fields = parse_fields(schema)?;
        Ok(Self {
            request_id,
            message: message.into(),
            kind: ElicitationKind::Form(fields),
            session_id,
            tool_call_id,
        })
    }

    pub fn fields(&self) -> &[ElicitationField] {
        match &self.kind {
            ElicitationKind::Form(fields) => fields,
            ElicitationKind::Url { .. } => &[],
        }
    }

    /// A form that is one pick from a few options, such as omp's plan
    /// approval or an extension's `select`: each option answers it at once.
    pub fn single_pick(&self) -> Option<(&ElicitationField, &[ChoiceOption])> {
        let [field] = self.fields() else {
            return None;
        };
        match &field.input {
            FieldInput::Choice { options, .. } if field.other_key.is_none() => {
                Some((field, options.as_slice()))
            }
            _ => None,
        }
    }

    pub fn tool_approval(&self) -> Option<ToolApproval> {
        let asked = self.message.strip_prefix(TOOL_APPROVAL_PREFIX)?;
        let (tool, details) = asked.split_once('\n').unwrap_or((asked, ""));
        let (field, options) = self.single_pick()?;
        let has_deny = options.iter().any(|option| option.value == DENY_VALUE);
        let approve = options
            .iter()
            .find(|option| APPROVE_ONCE_VALUES.contains(&option.value.as_str()))
            .filter(|_| has_deny && field.key == TOOL_APPROVAL_FIELD)?;
        Some(ToolApproval {
            tool: tool.trim().to_string().into(),
            details: details.trim().to_string().into(),
            approval: Map::from_iter([(field.key.clone(), Value::String(approve.value.clone()))]),
        })
    }

    pub fn approval_option(
        &self,
        kind: PermissionOptionKind,
    ) -> Option<(&ElicitationField, &ChoiceOption)> {
        self.tool_approval()?;
        let (field, options) = self.single_pick()?;
        let option = match kind {
            PermissionOptionKind::AllowOnce => options
                .iter()
                .find(|option| APPROVE_ONCE_VALUES.contains(&option.value.as_str())),
            PermissionOptionKind::AllowAlways => options.iter().find(|option| {
                !APPROVE_ONCE_VALUES.contains(&option.value.as_str()) && option.value != DENY_VALUE
            }),
            PermissionOptionKind::RejectOnce => {
                options.iter().find(|option| option.value == DENY_VALUE)
            }
            _ => None,
        }?;
        Some((field, option))
    }

    pub fn refusal_option(&self) -> Option<(&ElicitationField, &ChoiceOption)> {
        if self.tool_approval().is_some() {
            self.approval_option(PermissionOptionKind::RejectOnce)
        } else {
            let (field, options) = self.single_pick()?;
            options
                .iter()
                .find(|option| option.value == PLAN_APPROVE_VALUE)?;
            let option = options
                .iter()
                .find(|option| option.value == PLAN_REFINE_VALUE)?;
            Some((field, option))
        }
    }

    pub fn refusal_content(&self) -> Option<Map<String, Value>> {
        let (field, option) = self.refusal_option()?;
        Some(Map::from_iter([(
            field.key.clone(),
            Value::String(option.value.clone()),
        )]))
    }

    pub fn takes_text_answer(&self) -> bool {
        let [field] = self.fields() else {
            return false;
        };
        match &field.input {
            FieldInput::Text { .. } | FieldInput::Number { .. } => true,
            FieldInput::Choice { .. } | FieldInput::MultiChoice { .. } => field.other_key.is_some(),
            FieldInput::Boolean { .. } => false,
        }
    }

    pub fn text_answer(&self, text: &str) -> Result<Map<String, Value>, String> {
        let [field] = self.fields() else {
            return Err("the form asks more than one question".to_string());
        };
        let (values, other) = match &field.input {
            FieldInput::Text { .. } | FieldInput::Number { .. } => {
                (vec![FieldValue::Text(text.to_string())], String::new())
            }
            FieldInput::Choice { .. } if field.other_key.is_some() => {
                (vec![FieldValue::Choice(None)], text.to_string())
            }
            FieldInput::MultiChoice { .. } if field.other_key.is_some() => {
                (vec![FieldValue::MultiChoice(Vec::new())], text.to_string())
            }
            _ => return Err("the question cannot be answered with text".to_string()),
        };
        self.content(&values, &[other])
    }

    /// A form that is one yes-or-no question, such as an extension's
    /// `confirm`.
    pub fn single_confirmation(&self) -> Option<&ElicitationField> {
        let [field] = self.fields() else {
            return None;
        };
        matches!(field.input, FieldInput::Boolean { .. }).then_some(field)
    }

    /// The values a field starts with, from the schema's defaults.
    pub fn initial_values(&self) -> Vec<FieldValue> {
        self.fields()
            .iter()
            .map(|field| match &field.input {
                FieldInput::Choice { default, .. } => FieldValue::Choice(default.clone()),
                FieldInput::MultiChoice { default, .. } => FieldValue::MultiChoice(default.clone()),
                FieldInput::Boolean { default } => FieldValue::Boolean(*default),
                FieldInput::Text { default, .. } => {
                    FieldValue::Text(default.clone().unwrap_or_default())
                }
                FieldInput::Number { default, .. } => {
                    FieldValue::Text(default.map(format_number).unwrap_or_default())
                }
            })
            .collect()
    }

    pub fn question(&self) -> SharedString {
        let is_unnamed = self.message.is_empty() || self.message == UNNAMED_OMP_FORM;
        match self.fields() {
            [field] if is_unnamed && field.has_title() => field.title.clone(),
            _ if self.message.is_empty() => "The agent asks".into(),
            _ => self.message.clone(),
        }
    }

    pub fn needs_title(&self, field: &ElicitationField) -> bool {
        self.fields().len() > 1
            || field.has_title() && !self.question().contains(field.title.as_ref())
    }

    /// The `content` to accept the form with, or why it cannot be sent yet.
    /// `others` holds the typed answer of each choice that offers one.
    pub fn content(
        &self,
        values: &[FieldValue],
        others: &[String],
    ) -> Result<Map<String, Value>, String> {
        let mut content = Map::new();
        for (index, field) in self.fields().iter().enumerate() {
            let other = others
                .get(index)
                .map(|other| other.trim())
                .filter(|other| !other.is_empty() && field.other_key.is_some());
            if let (Some(other), Some(other_key)) = (other, &field.other_key) {
                content.insert(other_key.clone(), Value::String(other.to_string()));
            }
            let value = values.get(index);
            let answered = match (&field.input, value) {
                (_, None) => None,
                (FieldInput::Choice { .. }, Some(FieldValue::Choice(choice))) => {
                    choice.clone().map(Value::String)
                }
                (FieldInput::MultiChoice { .. }, Some(FieldValue::MultiChoice(choices))) => {
                    // An empty pick is an answer too, unless the field must
                    // have one.
                    (!choices.is_empty() || !field.required)
                        .then(|| Value::Array(choices.iter().cloned().map(Value::String).collect()))
                }
                (FieldInput::Boolean { .. }, Some(FieldValue::Boolean(answer))) => {
                    answer.map(Value::Bool)
                }
                (
                    FieldInput::Text {
                        min_length,
                        max_length,
                        ..
                    },
                    Some(FieldValue::Text(text)),
                ) => {
                    let length = text.chars().count() as u64;
                    if !text.is_empty() {
                        if let Some(min_length) = min_length.filter(|min| length < *min) {
                            return Err(format!(
                                "{} needs at least {min_length} characters",
                                field.title
                            ));
                        }
                        if let Some(max_length) = max_length.filter(|max| length > *max) {
                            return Err(format!(
                                "{} takes at most {max_length} characters",
                                field.title
                            ));
                        }
                    }
                    (!text.is_empty()).then(|| Value::String(text.clone()))
                }
                (
                    FieldInput::Number {
                        minimum,
                        maximum,
                        integer,
                        ..
                    },
                    Some(FieldValue::Text(text)),
                ) => {
                    let text = text.trim();
                    if text.is_empty() {
                        None
                    } else {
                        let number: f64 = text
                            .parse()
                            .ok()
                            .filter(|number: &f64| number.is_finite())
                            .ok_or_else(|| format!("{} needs a number", field.title))?;
                        if *integer && number.fract() != 0. {
                            return Err(format!("{} needs a whole number", field.title));
                        }
                        if minimum.is_some_and(|minimum| number < minimum)
                            || maximum.is_some_and(|maximum| number > maximum)
                        {
                            return Err(format!("{} is out of range", field.title));
                        }
                        // `as` saturates: a larger whole number would be
                        // sent as i64::MAX instead of what was typed.
                        Some(if *integer && number.abs() < i64::MAX as f64 {
                            Value::from(number as i64)
                        } else {
                            Value::from(number)
                        })
                    }
                }
                _ => None,
            };
            match answered {
                Some(answer) => {
                    content.insert(field.key.clone(), answer);
                }
                None if field.required && other.is_none() => {
                    return Err(format!("{} needs an answer", field.title));
                }
                None => {}
            }
        }
        Ok(content)
    }
}

fn format_number(number: f64) -> String {
    if number.fract() == 0. && number.abs() < 1e15 {
        format!("{}", number as i64)
    } else {
        number.to_string()
    }
}

/// The question that Codex's note field adds to or answers instead.
fn codex_note_question(property: &Value) -> Option<&str> {
    let meta = property.get("_meta")?.get("codex")?;
    if meta.get("role")?.as_str()? != "user_note" {
        return None;
    }
    meta.get("questionId")?.as_str()
}

fn parse_fields(schema: &Value) -> Result<Vec<ElicitationField>, String> {
    let properties = schema
        .get("properties")
        .and_then(Value::as_object)
        .ok_or_else(|| "the form has no properties".to_string())?;
    let required: Vec<&str> = schema
        .get("required")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let text = |value: &Value, key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(|text| SharedString::from(text.to_string()))
    };
    let mut fields: Vec<ElicitationField> = Vec::new();
    // For each field, the choice it gives a typed answer to, if it does.
    let mut answers_for: Vec<Option<String>> = Vec::new();
    for (key, property) in properties {
        let input = match property.get("type").and_then(Value::as_str) {
            Some("string") => match choice_options(property) {
                Some(options) => FieldInput::Choice {
                    default: property
                        .get("default")
                        .and_then(Value::as_str)
                        .filter(|default| options.iter().any(|option| option.value == *default))
                        .map(ToOwned::to_owned),
                    options,
                },
                None => FieldInput::Text {
                    default: property
                        .get("default")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned),
                    min_length: property.get("minLength").and_then(Value::as_u64),
                    max_length: property.get("maxLength").and_then(Value::as_u64),
                },
            },
            Some("array") => {
                let options = property
                    .get("items")
                    .and_then(choice_options)
                    .ok_or_else(|| format!("the list {key} offers no options"))?;
                FieldInput::MultiChoice {
                    default: property
                        .get("default")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .filter(|default| options.iter().any(|option| option.value == *default))
                        .map(ToOwned::to_owned)
                        .collect(),
                    options,
                }
            }
            Some("boolean") => FieldInput::Boolean {
                default: property.get("default").and_then(Value::as_bool),
            },
            Some(kind @ ("number" | "integer")) => FieldInput::Number {
                default: property.get("default").and_then(Value::as_f64),
                minimum: property.get("minimum").and_then(Value::as_f64),
                maximum: property.get("maximum").and_then(Value::as_f64),
                integer: kind == "integer",
            },
            other => {
                return Err(format!(
                    "Flint cannot show the {} field {key}",
                    other.unwrap_or("untyped")
                ));
            }
        };
        answers_for.push(
            property
                .get("_meta")
                .and_then(|meta| meta.get(CUSTOM_ANSWER_META))
                .and_then(|answer| answer.get("questionId"))
                .and_then(Value::as_str)
                .or_else(|| codex_note_question(property))
                .or_else(|| key.strip_suffix(OTHER_SUFFIX))
                .or_else(|| key.strip_suffix(CUSTOM_ANSWER_SUFFIX))
                .filter(|_| matches!(input, FieldInput::Text { .. }))
                .map(ToOwned::to_owned),
        );
        fields.push(ElicitationField {
            key: key.clone(),
            title: text(property, "title").unwrap_or_else(|| key.clone().into()),
            description: text(property, "description"),
            required: required.contains(&key.as_str()),
            input,
            other_key: None,
        });
    }
    // A typed-answer property is shown inside the choice it belongs to.
    let mut merged = Vec::with_capacity(fields.len());
    let mut others = Vec::new();
    for (field, owner) in fields.into_iter().zip(answers_for) {
        match owner {
            Some(owner) => others.push((owner, field)),
            None => merged.push(field),
        }
    }
    for (owner, other) in others {
        let choice = merged.iter_mut().find(|field| {
            field.key == owner
                && field.other_key.is_none()
                && matches!(
                    field.input,
                    FieldInput::Choice { .. } | FieldInput::MultiChoice { .. }
                )
        });
        match choice {
            Some(choice) => choice.other_key = Some(other.key),
            None => merged.push(other),
        }
    }
    let fields = merged;
    if fields.is_empty() {
        return Err("the form asks nothing".to_string());
    }
    Ok(fields)
}

/// The options of a choice: `oneOf`/`anyOf` entries with a `const` and a
/// `title`, or a plain `enum` (with `enumNames` titles when given).
fn choice_options(property: &Value) -> Option<Vec<ChoiceOption>> {
    let titled = property
        .get("oneOf")
        .or_else(|| property.get("anyOf"))
        .and_then(Value::as_array);
    if let Some(entries) = titled {
        let options: Vec<ChoiceOption> = entries
            .iter()
            .filter_map(|entry| {
                let value = entry.get("const")?.as_str()?.to_string();
                Some(ChoiceOption {
                    title: entry
                        .get("title")
                        .and_then(Value::as_str)
                        .filter(|title| !title.trim().is_empty())
                        .unwrap_or(&value)
                        .to_string()
                        .into(),
                    description: entry
                        .get("description")
                        .and_then(Value::as_str)
                        .filter(|description| !description.trim().is_empty())
                        .map(|description| description.trim().to_string().into()),
                    preview: entry
                        .get("_meta")
                        .and_then(|meta| meta.get(OPTION_META))
                        .and_then(|option| option.get("preview"))
                        .and_then(Value::as_str)
                        .filter(|preview| !preview.trim().is_empty())
                        .map(|preview| preview.to_string().into()),
                    value,
                })
            })
            .collect();
        return (!options.is_empty()).then_some(options);
    }
    let values = property.get("enum")?.as_array()?;
    let names = property.get("enumNames").and_then(Value::as_array);
    let options: Vec<ChoiceOption> = values
        .iter()
        .enumerate()
        .filter_map(|(index, value)| {
            let value = value.as_str()?.to_string();
            let title = names
                .and_then(|names| names.get(index))
                .and_then(Value::as_str)
                .unwrap_or(&value)
                .to_string();
            Some(ChoiceOption {
                value,
                title: title.into(),
                description: None,
                preview: None,
            })
        })
        .collect();
    (!options.is_empty()).then_some(options)
}

/// JSON-RPC's code for parameters the receiver cannot use.
const INVALID_PARAMS: i64 = -32602;

impl AgentThread {
    pub(super) fn receive_elicitation(
        &mut self,
        request_id: Value,
        params: Value,
        cx: &mut Context<Self>,
    ) {
        match Elicitation::parse(request_id.clone(), &params) {
            Ok(elicitation) if self.is_stopping() => {
                self.cancel_elicitation(elicitation.request_id)
            }
            Ok(elicitation) => {
                self.note_elicitation_update(&elicitation);
                self.elicitations.push(elicitation);
                self.auto_approve(cx);
                self.settle_status(cx);
            }
            Err(reason) => {
                // An error, not a decline: the agent then tells the model the
                // question could not be asked, rather than that the user
                // turned it down.
                self.push_notice(
                    format!("The agent asked a question Flint cannot show: {reason}."),
                    true,
                );
                if let Some(connection) = &self.connection {
                    connection
                        .respond_error(request_id, INVALID_PARAMS, &reason)
                        .log_err();
                }
            }
        }
        cx.notify();
    }

    pub fn answer_elicitation(
        &mut self,
        request_id: &Value,
        response: ElicitationResponse,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self
            .elicitations
            .iter()
            .position(|elicitation| &elicitation.request_id == request_id)
        else {
            return;
        };
        let elicitation = self.elicitations.remove(index);
        self.note_elicitation_update(&elicitation);
        if let Some(connection) = &self.connection {
            connection
                .respond(elicitation.request_id, response.to_json())
                .log_err();
        }
        self.settle_status(cx);
    }

    /// `elicitation/complete`: the page a url elicitation opened is done, so
    /// its card goes away.
    pub(super) fn complete_elicitation(&mut self, params: &Value, cx: &mut Context<Self>) {
        let Some(id) = params.get("elicitationId").and_then(Value::as_str) else {
            return;
        };
        let (completed, waiting) = std::mem::take(&mut self.elicitations)
            .into_iter()
            .partition::<Vec<_>, _>(|elicitation| {
                matches!(
                    &elicitation.kind,
                    ElicitationKind::Url { elicitation_id: Some(elicitation_id), .. }
                        if elicitation_id.as_ref() == id
                )
            });
        self.elicitations = waiting;
        for elicitation in completed {
            self.note_elicitation_update(&elicitation);
        }
        self.settle_status(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// What omp 19.8.4 sent for an `ask` call with a radio group, a checkbox
    /// group and a text field.
    pub(crate) const OMP_ASK_FORM: &str = r#"{"mode": "form", "sessionId": "01a28ffd-8c3b-76e3-901b-e61a2375b0de", "message": "Fill in the form", "requestedSchema": {"type": "object", "properties": {"db": {"type": "string", "title": "Which database?", "oneOf": [{"const": "pg", "title": "Postgres"}, {"const": "sqlite", "title": "SQLite"}], "default": "pg"}, "db__other": {"type": "string", "title": "Which database? \u2014 Other", "description": "Your own answer instead"}, "features": {"type": "array", "title": "Features", "items": {"anyOf": [{"const": "auth", "title": "Auth"}, {"const": "billing", "title": "Billing"}]}, "default": []}, "features__other": {"type": "string", "title": "Features \u2014 Other", "description": "Another answer, added to those checked"}, "title": {"type": "string", "title": "Project name", "description": "my app"}}}}"#;

    #[test]
    fn omps_ask_form_reads_as_three_questions() {
        let params: Value = serde_json::from_str(OMP_ASK_FORM).unwrap();
        let form = Elicitation::parse(json!(0), &params).unwrap();
        assert_eq!(form.message.as_ref(), "Fill in the form");
        let fields = form.fields();
        assert_eq!(
            fields
                .iter()
                .map(|field| (field.key.as_str(), field.other_key.as_deref()))
                .collect::<Vec<_>>(),
            [
                ("db", Some("db__other")),
                ("features", Some("features__other")),
                ("title", None)
            ]
        );
        assert_eq!(fields[0].title.as_ref(), "Which database?");
        assert!(matches!(
            &fields[0].input,
            FieldInput::Choice { options, default: Some(default) }
                if options.len() == 2 && default == "pg" && options[1].title.as_ref() == "SQLite"
        ));
        assert!(matches!(
            &fields[1].input,
            FieldInput::MultiChoice { options, default } if options.len() == 2 && default.is_empty()
        ));
        assert_eq!(fields[2].description.as_deref(), Some("my app"));
        assert!(form.single_pick().is_none());
        assert_eq!(
            form.initial_values(),
            [
                FieldValue::Choice(Some("pg".into())),
                FieldValue::MultiChoice(Vec::new()),
                FieldValue::Text(String::new()),
            ]
        );
    }

    #[test]
    fn answers_become_the_content_omp_reads() {
        let params: Value = serde_json::from_str(OMP_ASK_FORM).unwrap();
        let form = Elicitation::parse(json!(0), &params).unwrap();
        let content = form
            .content(
                &[
                    FieldValue::Choice(Some("sqlite".into())),
                    FieldValue::MultiChoice(vec!["auth".into()]),
                    FieldValue::Text("Demo".into()),
                ],
                &[String::new(), "  exports ".into(), String::new()],
            )
            .unwrap();
        assert_eq!(
            Value::Object(content),
            json!({"db": "sqlite", "features": ["auth"], "features__other": "exports", "title": "Demo"})
        );
        let empty_text = form
            .content(
                &[
                    FieldValue::Choice(None),
                    FieldValue::MultiChoice(Vec::new()),
                    FieldValue::Text(String::new()),
                ],
                &["Mongo".into(), String::new(), String::new()],
            )
            .unwrap();
        assert_eq!(
            Value::Object(empty_text),
            json!({"db__other": "Mongo", "features": []})
        );
    }

    #[test]
    fn the_question_is_shown_once_wherever_the_agent_puts_it() {
        let shown = |message: &str, properties: Value| {
            let params = json!({"mode": "form", "message": message,
                "requestedSchema": {"type": "object", "properties": properties}});
            let form = Elicitation::parse(json!("r1"), &params).unwrap();
            let titles = form
                .fields()
                .iter()
                .filter(|field| form.needs_title(field))
                .map(|field| field.title.to_string())
                .collect::<Vec<_>>();
            (form.question().to_string(), titles)
        };
        let file = json!({"file": {"type": "string", "title": "Which file?", "enum": ["a", "b"]}});
        let expected = |question: &str, titles: &[&str]| {
            (
                question.to_string(),
                titles
                    .iter()
                    .map(|title| title.to_string())
                    .collect::<Vec<_>>(),
            )
        };
        assert_eq!(
            shown("Fill in the form", file.clone()),
            expected("Which file?", &[])
        );
        assert_eq!(shown("", file.clone()), expected("Which file?", &[]));
        assert_eq!(
            shown("Which file? It is deleted.", file.clone()),
            expected("Which file? It is deleted.", &[])
        );
        assert_eq!(
            shown("Two files are alike.", file),
            expected("Two files are alike.", &["Which file?"])
        );
        let value = json!({"value": {"type": "string", "enum": ["a", "b"]}});
        assert_eq!(
            shown("Approve plan?", value.clone()),
            expected("Approve plan?", &[])
        );
        assert_eq!(shown("", value), expected("The agent asks", &[]));
        assert_eq!(
            shown(
                "Fill in the form",
                json!({"a": {"type": "string", "title": "A"}, "b": {"type": "boolean", "title": "B"}})
            ),
            expected("Fill in the form", &["A", "B"])
        );
    }

    #[test]
    fn claude_codes_ask_user_question_keeps_its_other_answer_and_previews() {
        let params = json!({
            "sessionId": "child-session",
            "toolCallId": "toolu_1",
            "mode": "form",
            "message": "Claude has questions",
            "requestedSchema": {"type": "object", "properties": {
                "Which layout?": {"type": "string", "title": "Which layout?", "oneOf": [
                    {"const": "Grid", "title": "Grid", "description": "Cards in rows",
                     "_meta": {"_claude/askUserQuestionOption": {"preview": "[ ][ ]\n[ ][ ]"}}},
                    {"const": "List", "title": "List"}
                ]},
                "Which layout?_custom": {"type": "string", "title": "Other",
                    "_meta": {"_askUserQuestionCustomAnswer": {"questionId": "Which layout?"}}},
                "Extras": {"type": "array", "title": "Extras", "items": {"type": "string", "enum": ["Dark", "Light"]}}
            }, "required": ["Which layout?"]}
        });
        let form = Elicitation::parse(json!("r1"), &params).unwrap();
        assert_eq!(form.session_id.as_deref(), Some("child-session"));
        assert_eq!(form.tool_call_id.as_deref(), Some("toolu_1"));
        let fields = form.fields();
        assert_eq!(fields.len(), 2);
        assert_eq!(fields[0].other_key.as_deref(), Some("Which layout?_custom"));
        let FieldInput::Choice { options, .. } = &fields[0].input else {
            panic!("expected a choice, got {:?}", fields[0].input);
        };
        assert_eq!(options[0].preview.as_deref(), Some("[ ][ ]\n[ ][ ]"));
        assert_eq!(options[0].description.as_deref(), Some("Cards in rows"));
        assert!(
            matches!(&fields[1].input, FieldInput::MultiChoice { options, .. } if options.len() == 2)
        );
        let typed = form
            .content(
                &[
                    FieldValue::Choice(None),
                    FieldValue::MultiChoice(vec!["Dark".into()]),
                ],
                &["Masonry".into(), String::new()],
            )
            .unwrap();
        assert_eq!(
            Value::Object(typed),
            json!({"Which layout?_custom": "Masonry", "Extras": ["Dark"]})
        );
    }

    #[test]
    fn claude_codes_ask_user_question_merges_a_custom_answer_without_meta() {
        let params = json!({
            "sessionId": "child-session",
            "toolCallId": "toolu_1",
            "mode": "form",
            "message": "Claude has questions",
            "requestedSchema": {"type": "object", "properties": {
                "question_0": {"type": "string", "title": "Which layout?", "oneOf": [
                    {"const": "Grid", "title": "Grid", "description": "Cards in rows",
                     "_meta": {"_claude/askUserQuestionOption": {"preview": "[ ][ ]\n[ ][ ]"}}},
                    {"const": "List", "title": "List"}
                ]},
                "question_0_custom": {"type": "string", "title": "Other"},
                "Extras": {"type": "array", "title": "Extras", "items": {"type": "string", "enum": ["Dark", "Light"]}}
            }, "required": ["question_0"]}
        });
        let form = Elicitation::parse(json!("r1"), &params).unwrap();
        assert_eq!(form.session_id.as_deref(), Some("child-session"));
        assert_eq!(form.tool_call_id.as_deref(), Some("toolu_1"));
        let fields = form.fields();
        assert_eq!(fields.len(), 2);
        assert_eq!(fields[0].other_key.as_deref(), Some("question_0_custom"));
        let FieldInput::Choice { options, .. } = &fields[0].input else {
            panic!("expected a choice, got {:?}", fields[0].input);
        };
        assert_eq!(options[0].preview.as_deref(), Some("[ ][ ]\n[ ][ ]"));
        assert_eq!(options[0].description.as_deref(), Some("Cards in rows"));
        assert!(
            matches!(&fields[1].input, FieldInput::MultiChoice { options, .. } if options.len() == 2)
        );
        let typed = form
            .content(
                &[
                    FieldValue::Choice(None),
                    FieldValue::MultiChoice(vec!["Dark".into()]),
                ],
                &["Masonry".into(), String::new()],
            )
            .unwrap();
        assert_eq!(
            Value::Object(typed),
            json!({"question_0_custom": "Masonry", "Extras": ["Dark"]})
        );
    }

    #[test]
    fn a_typed_answer_without_its_choice_stays_a_question() {
        let form = Elicitation::parse(
            json!(1),
            &json!({"requestedSchema": {"properties": {"name__other": {"type": "string", "title": "Name"}}}}),
        )
        .unwrap();
        assert_eq!(form.fields().len(), 1);
        assert_eq!(form.fields()[0].key, "name__other");
        assert!(form.fields()[0].other_key.is_none());
    }

    #[test]
    fn plan_approval_is_a_single_pick() {
        let params = json!({"mode": "form", "sessionId": "s", "message": "Approve plan \"Cache\" and start implementation?\n\n# Cache",
            "requestedSchema": {"type": "object", "properties": {"value": {"type": "string", "enum": ["Approve and execute", "Refine plan"]}}, "required": ["value"]}});
        let form = Elicitation::parse(json!(4), &params).unwrap();
        let (field, options) = form.single_pick().unwrap();
        assert_eq!(field.key, "value");
        assert!(field.required);
        assert_eq!(
            options
                .iter()
                .map(|option| option.title.as_ref())
                .collect::<Vec<_>>(),
            ["Approve and execute", "Refine plan"]
        );
        assert_eq!(
            form.content(&[FieldValue::Choice(None)], &[]),
            Err("value needs an answer".to_string())
        );
        assert_eq!(
            Value::Object(
                form.content(&[FieldValue::Choice(Some("Refine plan".into()))], &[])
                    .unwrap()
            ),
            json!({"value": "Refine plan"})
        );
    }

    #[test]
    fn confirmations_numbers_and_urls() {
        let confirm = Elicitation::parse(
            json!(1),
            &json!({"message": "Delete?", "requestedSchema": {"type": "object", "properties": {"value": {"type": "boolean"}}, "required": ["value"]}}),
        )
        .unwrap();
        assert_eq!(
            confirm.single_confirmation().map(|field| (
                field.key.as_str(),
                field.required,
                &field.input
            )),
            Some(("value", true, &FieldInput::Boolean { default: None }))
        );
        assert_eq!(
            Value::Object(
                confirm
                    .content(&[FieldValue::Boolean(Some(false))], &[])
                    .unwrap()
            ),
            json!({"value": false})
        );

        let number = Elicitation::parse(
            json!(2),
            &json!({"message": "", "requestedSchema": {"properties": {"count": {"type": "integer", "title": "Count", "minimum": 1, "maximum": 5, "default": 2}}}}),
        )
        .unwrap();
        assert_eq!(number.initial_values(), [FieldValue::Text("2".into())]);
        assert_eq!(
            Value::Object(
                number
                    .content(&[FieldValue::Text("3".into())], &[])
                    .unwrap()
            ),
            json!({"count": 3})
        );
        assert_eq!(
            number.content(&[FieldValue::Text("9".into())], &[]),
            Err("Count is out of range".to_string())
        );
        assert_eq!(
            number.content(&[FieldValue::Text("2.5".into())], &[]),
            Err("Count needs a whole number".to_string())
        );
        assert_eq!(
            number.content(&[FieldValue::Text("many".into())], &[]),
            Err("Count needs a number".to_string())
        );

        let url = Elicitation::parse(
            json!(3),
            &json!({"mode": "url", "message": "Sign in", "url": "https://example.com/login", "elicitationId": "e"}),
        )
        .unwrap();
        assert_eq!(
            url.kind,
            ElicitationKind::Url {
                url: "https://example.com/login".into(),
                elicitation_id: Some("e".into()),
            }
        );
        assert_eq!(
            ElicitationResponse::Opened.to_json(),
            json!({"action": "accept"})
        );
    }

    #[test]
    fn forms_flint_cannot_show_are_refused() {
        assert!(Elicitation::parse(json!(1), &json!({"message": "x"})).is_err());
        assert!(
            Elicitation::parse(
                json!(1),
                &json!({"requestedSchema": {"properties": {"blob": {"type": "object"}}}})
            )
            .is_err()
        );
        assert!(
            Elicitation::parse(json!(1), &json!({"requestedSchema": {"properties": {}}})).is_err()
        );
        assert!(Elicitation::parse(json!(1), &json!({"mode": "url", "message": "x"})).is_err());
        assert_eq!(
            ElicitationResponse::Decline.to_json(),
            json!({"action": "decline"})
        );
    }

    fn form(properties: Value) -> Elicitation {
        Elicitation::parse(
            json!(1),
            &json!({"message": "m", "requestedSchema": {"type": "object", "properties": properties}}),
        )
        .unwrap()
    }

    fn form_requiring(properties: Value, required: Value) -> Elicitation {
        Elicitation::parse(
            json!(1),
            &json!({"requestedSchema": {"properties": properties, "required": required}}),
        )
        .unwrap()
    }

    fn refusal(params: Value) -> String {
        Elicitation::parse(json!(1), &params).unwrap_err()
    }

    fn answer(form: &Elicitation, values: &[FieldValue]) -> Result<Value, String> {
        form.content(values, &[]).map(Value::Object)
    }

    fn option_values(field: &ElicitationField) -> Vec<String> {
        match &field.input {
            FieldInput::Choice { options, .. } | FieldInput::MultiChoice { options, .. } => {
                options.iter().map(|option| option.value.clone()).collect()
            }
            other => panic!("not a choice: {other:?}"),
        }
    }

    #[test]
    fn the_request_id_session_and_tool_call_are_kept() {
        let form = Elicitation::parse(
            json!({"nested": "id"}),
            &json!({"sessionId": "s1", "toolCallId": "t1", "requestedSchema": {"properties": {"a": {"type": "boolean"}}}}),
        )
        .unwrap();
        assert_eq!(form.request_id, json!({"nested": "id"}));
        assert_eq!(form.session_id.as_deref(), Some("s1"));
        assert_eq!(form.tool_call_id.as_deref(), Some("t1"));
    }

    #[test]
    fn ids_that_are_not_text_are_left_out() {
        let form = Elicitation::parse(
            json!(1),
            &json!({"sessionId": 5, "toolCallId": null, "requestedSchema": {"properties": {"a": {"type": "boolean"}}}}),
        )
        .unwrap();
        assert_eq!(form.session_id, None);
        assert_eq!(form.tool_call_id, None);
    }

    #[test]
    fn the_message_is_trimmed_and_may_be_missing() {
        let trimmed = Elicitation::parse(
            json!(1),
            &json!({"message": "  Pick one \n", "requestedSchema": {"properties": {"a": {"type": "boolean"}}}}),
        )
        .unwrap();
        assert_eq!(trimmed.message.as_ref(), "Pick one");
        let missing = form(json!({"a": {"type": "boolean"}}));
        assert_eq!(missing.message.as_ref(), "m");
        let none = Elicitation::parse(
            json!(1),
            &json!({"requestedSchema": {"properties": {"a": {"type": "boolean"}}}}),
        )
        .unwrap();
        assert_eq!(none.message.as_ref(), "");
    }

    #[test]
    fn a_form_is_the_default_mode() {
        let form = Elicitation::parse(
            json!(1),
            &json!({"requestedSchema": {"properties": {"a": {"type": "boolean"}}}}),
        )
        .unwrap();
        assert!(matches!(form.kind, ElicitationKind::Form(_)));
    }

    #[test]
    fn modes_flint_does_not_know_are_refused() {
        assert_eq!(
            refusal(json!({"mode": "oauth", "requestedSchema": {"properties": {}}})),
            "Flint cannot show a oauth elicitation"
        );
        assert_eq!(
            refusal(json!({"mode": "", "requestedSchema": {"properties": {}}})),
            "Flint cannot show a  elicitation"
        );
    }

    #[test]
    fn a_url_elicitation_needs_a_url() {
        assert_eq!(
            refusal(json!({"mode": "url"})),
            "the elicitation has no url"
        );
        assert_eq!(
            refusal(json!({"mode": "url", "url": "   "})),
            "the elicitation has no url"
        );
        assert_eq!(
            refusal(json!({"mode": "url", "url": 42})),
            "the elicitation has no url"
        );
    }

    #[test]
    fn a_url_is_trimmed_and_its_id_is_optional() {
        let url = Elicitation::parse(
            json!(1),
            &json!({"mode": "url", "url": "  https://example.com/a b  "}),
        )
        .unwrap();
        assert_eq!(
            url.kind,
            ElicitationKind::Url {
                url: "https://example.com/a b".into(),
                elicitation_id: None,
            }
        );
        assert!(url.fields().is_empty());
        assert!(url.initial_values().is_empty());
        assert!(url.single_pick().is_none());
        assert!(url.single_confirmation().is_none());
        assert_eq!(url.content(&[], &[]), Ok(Map::new()));
    }

    #[test]
    fn a_form_without_a_schema_or_properties_is_refused() {
        assert_eq!(
            refusal(json!({"mode": "form"})),
            "the elicitation has no requestedSchema"
        );
        assert_eq!(
            refusal(json!({"requestedSchema": {}})),
            "the form has no properties"
        );
        assert_eq!(
            refusal(json!({"requestedSchema": {"properties": []}})),
            "the form has no properties"
        );
        assert_eq!(
            refusal(json!({"requestedSchema": {"properties": {}}})),
            "the form asks nothing"
        );
    }

    #[test]
    fn untyped_and_object_fields_are_refused_by_name() {
        assert_eq!(
            refusal(json!({"requestedSchema": {"properties": {"blob": {"title": "Blob"}}}})),
            "Flint cannot show the untyped field blob"
        );
        assert_eq!(
            refusal(json!({"requestedSchema": {"properties": {"blob": {"type": "object"}}}})),
            "Flint cannot show the object field blob"
        );
        assert_eq!(
            refusal(
                json!({"requestedSchema": {"properties": {"ok": {"type": "boolean"}, "bad": {"type": "null"}}}})
            ),
            "Flint cannot show the null field bad"
        );
    }

    #[test]
    fn a_list_without_options_is_refused() {
        assert_eq!(
            refusal(json!({"requestedSchema": {"properties": {"tags": {"type": "array"}}}})),
            "the list tags offers no options"
        );
        assert_eq!(
            refusal(
                json!({"requestedSchema": {"properties": {"tags": {"type": "array", "items": {"type": "string"}}}}})
            ),
            "the list tags offers no options"
        );
        assert_eq!(
            refusal(
                json!({"requestedSchema": {"properties": {"tags": {"type": "array", "items": {"enum": []}}}}})
            ),
            "the list tags offers no options"
        );
    }

    #[test]
    fn fields_keep_the_schemas_order() {
        let form = form(
            json!({"zeta": {"type": "boolean"}, "alpha": {"type": "boolean"}, "mid": {"type": "string"}}),
        );
        assert_eq!(
            form.fields()
                .iter()
                .map(|field| field.key.as_str())
                .collect::<Vec<_>>(),
            ["zeta", "alpha", "mid"]
        );
    }

    #[test]
    fn titles_fall_back_to_the_key_and_are_trimmed() {
        let form = form(json!({
            "named": {"type": "boolean", "title": "  Named  "},
            "blank": {"type": "boolean", "title": "   "},
            "untitled": {"type": "boolean"},
            "numeric": {"type": "boolean", "title": 3}
        }));
        assert_eq!(
            form.fields()
                .iter()
                .map(|field| field.title.as_ref())
                .collect::<Vec<_>>(),
            ["Named", "blank", "untitled", "numeric"]
        );
    }

    #[test]
    fn descriptions_are_trimmed_and_blank_ones_dropped() {
        let form = form(json!({
            "a": {"type": "boolean", "description": " Why "},
            "b": {"type": "boolean", "description": ""},
            "c": {"type": "boolean"}
        }));
        assert_eq!(
            form.fields()
                .iter()
                .map(|field| field.description.as_deref())
                .collect::<Vec<_>>(),
            [Some("Why"), None, None]
        );
    }

    #[test]
    fn only_listed_fields_are_required() {
        let form = form_requiring(
            json!({"a": {"type": "boolean"}, "b": {"type": "boolean"}}),
            json!(["b", "not-a-field", 7]),
        );
        assert_eq!(
            form.fields()
                .iter()
                .map(|field| field.required)
                .collect::<Vec<_>>(),
            [false, true]
        );
        let not_a_list = form_requiring(json!({"a": {"type": "boolean"}}), json!("a"));
        assert!(!not_a_list.fields()[0].required);
    }

    #[test]
    fn enum_options_take_their_names_when_given() {
        let form = form(
            json!({"size": {"type": "string", "enum": ["s", "m", "l"], "enumNames": ["Small", "Medium"]}}),
        );
        let FieldInput::Choice { options, default } = &form.fields()[0].input else {
            panic!("expected a choice");
        };
        assert_eq!(
            options
                .iter()
                .map(|option| option.title.as_ref())
                .collect::<Vec<_>>(),
            ["Small", "Medium", "l"]
        );
        assert!(
            options
                .iter()
                .all(|option| option.description.is_none() && option.preview.is_none())
        );
        assert_eq!(*default, None);
    }

    #[test]
    fn enum_values_that_are_not_text_are_skipped() {
        let form = form(json!({"pick": {"type": "string", "enum": [1, "one", null, "two", true]}}));
        assert_eq!(option_values(&form.fields()[0]), ["one", "two"]);
    }

    #[test]
    fn an_enum_of_no_text_values_is_a_text_field() {
        let form = form(json!({"pick": {"type": "string", "enum": [1, 2]}}));
        assert!(matches!(form.fields()[0].input, FieldInput::Text { .. }));
    }

    #[test]
    fn one_of_wins_over_any_of_and_enum() {
        let form = form(json!({"pick": {
            "type": "string",
            "oneOf": [{"const": "a", "title": "A"}],
            "anyOf": [{"const": "b", "title": "B"}],
            "enum": ["c"]
        }}));
        assert_eq!(option_values(&form.fields()[0]), ["a"]);
    }

    #[test]
    fn titled_options_without_text_constants_are_skipped() {
        let form = form(json!({"pick": {"type": "string", "oneOf": [
            {"title": "No const"},
            {"const": 3, "title": "Number"},
            {"const": "kept", "title": "  "},
            {"const": "named", "title": "Named", "description": "  "}
        ]}}));
        let FieldInput::Choice { options, .. } = &form.fields()[0].input else {
            panic!("expected a choice");
        };
        assert_eq!(
            options
                .iter()
                .map(|option| (
                    option.value.as_str(),
                    option.title.as_ref(),
                    option.description.is_some()
                ))
                .collect::<Vec<_>>(),
            [("kept", "kept", false), ("named", "Named", false)]
        );
    }

    #[test]
    fn titled_options_that_offer_nothing_make_a_text_field() {
        let form = form(
            json!({"pick": {"type": "string", "oneOf": [{"title": "No const"}], "enum": ["x"]}}),
        );
        assert!(matches!(form.fields()[0].input, FieldInput::Text { .. }));
    }

    #[test]
    fn option_descriptions_are_trimmed_and_blank_previews_dropped() {
        let form = form(json!({"pick": {"type": "string", "anyOf": [
            {"const": "a", "description": "  first  ", "_meta": {"_claude/askUserQuestionOption": {"preview": "  "}}},
            {"const": "b", "_meta": {"_claude/askUserQuestionOption": {"preview": " keep "}}},
            {"const": "c", "_meta": {"other": {"preview": "ignored"}}}
        ]}}));
        let FieldInput::Choice { options, .. } = &form.fields()[0].input else {
            panic!("expected a choice");
        };
        assert_eq!(options[0].description.as_deref(), Some("first"));
        assert_eq!(options[0].preview, None);
        assert_eq!(
            options[1].preview.as_deref(),
            Some(" keep "),
            "a preview keeps its layout"
        );
        assert_eq!(options[2].preview, None);
    }

    #[test]
    fn a_choice_default_must_be_one_of_its_options() {
        let kept = form(json!({"pick": {"type": "string", "enum": ["a", "b"], "default": "b"}}));
        assert_eq!(
            kept.initial_values(),
            [FieldValue::Choice(Some("b".into()))]
        );
        let unknown = form(json!({"pick": {"type": "string", "enum": ["a", "b"], "default": "z"}}));
        assert_eq!(unknown.initial_values(), [FieldValue::Choice(None)]);
        let not_text = form(json!({"pick": {"type": "string", "enum": ["a"], "default": 1}}));
        assert_eq!(not_text.initial_values(), [FieldValue::Choice(None)]);
    }

    #[test]
    fn multi_choice_defaults_keep_only_known_options() {
        let form = form(
            json!({"tags": {"type": "array", "items": {"enum": ["a", "b", "c"]}, "default": ["c", "zz", 1, "a"]}}),
        );
        assert_eq!(
            form.initial_values(),
            [FieldValue::MultiChoice(vec!["c".into(), "a".into()])]
        );
        let not_a_list = Elicitation::parse(
            json!(1),
            &json!({"requestedSchema": {"properties": {"tags": {"type": "array", "items": {"enum": ["a"]}, "default": "a"}}}}),
        )
        .unwrap();
        assert_eq!(
            not_a_list.initial_values(),
            [FieldValue::MultiChoice(Vec::new())]
        );
    }

    #[test]
    fn boolean_defaults_are_read_only_from_booleans() {
        let form = form(
            json!({"a": {"type": "boolean", "default": true}, "b": {"type": "boolean", "default": "true"}, "c": {"type": "boolean"}}),
        );
        assert_eq!(
            form.initial_values(),
            [
                FieldValue::Boolean(Some(true)),
                FieldValue::Boolean(None),
                FieldValue::Boolean(None)
            ]
        );
    }

    #[test]
    fn text_fields_read_their_default_and_limits() {
        let form = form(
            json!({"name": {"type": "string", "default": "Ann", "minLength": 2, "maxLength": 5}}),
        );
        assert_eq!(
            form.fields()[0].input,
            FieldInput::Text {
                default: Some("Ann".into()),
                min_length: Some(2),
                max_length: Some(5)
            }
        );
        assert_eq!(form.initial_values(), [FieldValue::Text("Ann".into())]);
    }

    #[test]
    fn negative_or_fractional_text_limits_are_ignored() {
        let form = form(json!({"name": {"type": "string", "minLength": -1, "maxLength": 2.5}}));
        assert_eq!(
            form.fields()[0].input,
            FieldInput::Text {
                default: None,
                min_length: None,
                max_length: None
            }
        );
    }

    #[test]
    fn number_fields_read_their_bounds_and_kind() {
        let form = form(json!({
            "ratio": {"type": "number", "minimum": 0.5, "maximum": 1.5, "default": 0.75},
            "count": {"type": "integer"}
        }));
        assert_eq!(
            form.fields()[0].input,
            FieldInput::Number {
                default: Some(0.75),
                minimum: Some(0.5),
                maximum: Some(1.5),
                integer: false
            }
        );
        assert_eq!(
            form.fields()[1].input,
            FieldInput::Number {
                default: None,
                minimum: None,
                maximum: None,
                integer: true
            }
        );
        assert_eq!(
            form.initial_values(),
            [
                FieldValue::Text("0.75".into()),
                FieldValue::Text(String::new())
            ]
        );
    }

    #[test]
    fn numbers_start_as_the_text_people_type() {
        let cases = [
            (0., "0"),
            (-3., "-3"),
            (2.5, "2.5"),
            (-0.125, "-0.125"),
            (1e14, "100000000000000"),
            (1e15, "1000000000000000"),
            (1e20, "100000000000000000000"),
            (-0., "0"),
        ];
        for (number, text) in cases {
            assert_eq!(format_number(number), text, "{number}");
        }
    }

    #[test]
    fn an_other_property_only_joins_a_text_field() {
        let form = form(json!({
            "pick": {"type": "string", "enum": ["a", "b"]},
            "pick__other": {"type": "boolean"}
        }));
        assert_eq!(form.fields().len(), 2);
        assert_eq!(form.fields()[0].other_key, None);
    }

    #[test]
    fn an_other_property_does_not_join_a_text_or_boolean_question() {
        let form = form(json!({
            "name": {"type": "string"},
            "name__other": {"type": "string"},
            "flag": {"type": "boolean"},
            "flag__other": {"type": "string"}
        }));
        assert_eq!(
            form.fields()
                .iter()
                .map(|field| (field.key.as_str(), field.other_key.is_some()))
                .collect::<Vec<_>>(),
            [
                ("name", false),
                ("flag", false),
                ("name__other", false),
                ("flag__other", false)
            ],
            "typed answers that belong to nothing are asked after the rest"
        );
    }

    #[test]
    fn a_choice_takes_only_one_typed_answer() {
        let form = form(json!({
            "pick": {"type": "string", "enum": ["a"]},
            "pick__other": {"type": "string"},
            "custom": {"type": "string", "_meta": {"_askUserQuestionCustomAnswer": {"questionId": "pick"}}}
        }));
        assert_eq!(form.fields()[0].other_key.as_deref(), Some("pick__other"));
        assert_eq!(form.fields().len(), 2);
        assert_eq!(form.fields()[1].key, "custom");
    }

    #[test]
    fn a_bare_other_suffix_names_no_choice() {
        let form = form(json!({"__other": {"type": "string"}}));
        assert_eq!(form.fields()[0].key, "__other");
        assert_eq!(form.fields()[0].other_key, None);
    }

    #[test]
    fn a_custom_answer_for_an_unknown_question_stays_a_question() {
        let form = form(json!({
            "pick": {"type": "string", "enum": ["a"]},
            "custom": {"type": "string", "_meta": {"_askUserQuestionCustomAnswer": {"questionId": "nope"}}}
        }));
        assert_eq!(form.fields().len(), 2);
        assert_eq!(form.fields()[0].other_key, None);
    }

    #[test]
    fn a_custom_answer_names_its_question_over_its_suffix() {
        let form = form(json!({
            "first": {"type": "string", "enum": ["a"]},
            "second": {"type": "string", "enum": ["b"]},
            "first__other": {"type": "string", "_meta": {"_askUserQuestionCustomAnswer": {"questionId": "second"}}}
        }));
        assert_eq!(form.fields()[0].other_key, None);
        assert_eq!(form.fields()[1].other_key.as_deref(), Some("first__other"));
    }

    #[test]
    fn a_multi_choice_takes_a_typed_answer_too() {
        let form = form(json!({
            "tags": {"type": "array", "items": {"enum": ["a"]}},
            "tags__other": {"type": "string"}
        }));
        assert_eq!(form.fields().len(), 1);
        assert_eq!(form.fields()[0].other_key.as_deref(), Some("tags__other"));
    }

    #[test]
    fn a_single_pick_is_one_choice_without_a_typed_answer() {
        let pick = form(json!({"value": {"type": "string", "enum": ["a", "b"]}}));
        assert_eq!(
            pick.single_pick().map(|(_, options)| options.len()),
            Some(2)
        );
        let with_other = form(
            json!({"value": {"type": "string", "enum": ["a"]}, "value__other": {"type": "string"}}),
        );
        assert!(with_other.single_pick().is_none());
        let two = form(
            json!({"a": {"type": "string", "enum": ["x"]}, "b": {"type": "string", "enum": ["y"]}}),
        );
        assert!(two.single_pick().is_none());
        let multi = form(json!({"tags": {"type": "array", "items": {"enum": ["a"]}}}));
        assert!(multi.single_pick().is_none());
        let text = form(json!({"name": {"type": "string"}}));
        assert!(text.single_pick().is_none());
    }

    #[test]
    fn a_single_confirmation_is_one_boolean() {
        assert!(
            form(json!({"ok": {"type": "boolean"}}))
                .single_confirmation()
                .is_some()
        );
        assert!(
            form(json!({"ok": {"type": "boolean"}, "also": {"type": "boolean"}}))
                .single_confirmation()
                .is_none()
        );
        assert!(
            form(json!({"name": {"type": "string"}}))
                .single_confirmation()
                .is_none()
        );
    }

    #[test]
    fn responses_carry_the_action_agents_expect() {
        let mut content = Map::new();
        content.insert("a".into(), json!(1));
        assert_eq!(
            ElicitationResponse::Accept(content).to_json(),
            json!({"action": "accept", "content": {"a": 1}})
        );
        assert_eq!(
            ElicitationResponse::Accept(Map::new()).to_json(),
            json!({"action": "accept", "content": {}})
        );
        assert_eq!(
            ElicitationResponse::Cancel.to_json(),
            json!({"action": "cancel"})
        );
        assert_eq!(
            ElicitationResponse::Decline.to_json(),
            json!({"action": "decline"})
        );
    }

    #[test]
    fn unanswered_optional_fields_are_left_out() {
        let form = form(json!({
            "pick": {"type": "string", "enum": ["a"]},
            "flag": {"type": "boolean"},
            "name": {"type": "string"},
            "count": {"type": "integer"}
        }));
        assert_eq!(
            answer(
                &form,
                &[
                    FieldValue::Choice(None),
                    FieldValue::Boolean(None),
                    FieldValue::Text(String::new()),
                    FieldValue::Text("   ".into()),
                ]
            ),
            Ok(json!({}))
        );
        assert_eq!(answer(&form, &[]), Ok(json!({})), "no values at all");
    }

    #[test]
    fn required_fields_need_an_answer_of_their_own_kind() {
        let form = form_requiring(
            json!({"flag": {"type": "boolean", "title": "Flag"}}),
            json!(["flag"]),
        );
        assert_eq!(answer(&form, &[]), Err("Flag needs an answer".to_string()));
        assert_eq!(
            answer(&form, &[FieldValue::Text("true".into())]),
            Err("Flag needs an answer".to_string()),
            "a value of another kind is no answer"
        );
        assert_eq!(
            answer(&form, &[FieldValue::Boolean(Some(true))]),
            Ok(json!({"flag": true}))
        );
    }

    #[test]
    fn a_required_multi_choice_needs_a_pick_or_a_typed_answer() {
        let form = form_requiring(
            json!({"tags": {"type": "array", "title": "Tags", "items": {"enum": ["a", "b"]}}, "tags__other": {"type": "string"}}),
            json!(["tags"]),
        );
        assert_eq!(
            form.content(&[FieldValue::MultiChoice(Vec::new())], &[String::new()]),
            Err("Tags needs an answer".to_string())
        );
        assert_eq!(
            form.content(&[FieldValue::MultiChoice(Vec::new())], &["  mine  ".into()])
                .map(Value::Object),
            Ok(json!({"tags__other": "mine"}))
        );
        assert_eq!(
            answer(
                &form,
                &[FieldValue::MultiChoice(vec!["b".into(), "a".into()])]
            ),
            Ok(json!({"tags": ["b", "a"]}))
        );
    }

    #[test]
    fn typed_answers_are_only_sent_for_choices_that_offer_them() {
        let form = form(json!({"name": {"type": "string"}}));
        assert_eq!(
            form.content(&[FieldValue::Text("Ann".into())], &["stray".into()])
                .map(Value::Object),
            Ok(json!({"name": "Ann"}))
        );
    }

    #[test]
    fn a_blank_typed_answer_is_no_answer() {
        let form = form_requiring(
            json!({"pick": {"type": "string", "title": "Pick", "enum": ["a"]}, "pick__other": {"type": "string"}}),
            json!(["pick"]),
        );
        assert_eq!(
            form.content(&[FieldValue::Choice(None)], &["   ".into()]),
            Err("Pick needs an answer".to_string())
        );
    }

    #[test]
    fn a_choice_and_its_typed_answer_are_both_sent() {
        let form = form(
            json!({"pick": {"type": "string", "enum": ["a"]}, "pick__other": {"type": "string"}}),
        );
        assert_eq!(
            form.content(&[FieldValue::Choice(Some("a".into()))], &["more".into()])
                .map(Value::Object),
            Ok(json!({"pick__other": "more", "pick": "a"}))
        );
    }

    #[test]
    fn text_lengths_count_characters_not_bytes() {
        let form = form(
            json!({"name": {"type": "string", "title": "Name", "minLength": 2, "maxLength": 3}}),
        );
        assert_eq!(
            answer(&form, &[FieldValue::Text("ёж".into())]),
            Ok(json!({"name": "ёж"}))
        );
        assert_eq!(
            answer(&form, &[FieldValue::Text("🦀🦀🦀".into())]),
            Ok(json!({"name": "🦀🦀🦀"}))
        );
        assert_eq!(
            answer(&form, &[FieldValue::Text("я".into())]),
            Err("Name needs at least 2 characters".to_string())
        );
        assert_eq!(
            answer(&form, &[FieldValue::Text("abcd".into())]),
            Err("Name takes at most 3 characters".to_string())
        );
    }

    #[test]
    fn text_length_limits_are_inclusive() {
        let form = form(json!({"code": {"type": "string", "minLength": 4, "maxLength": 4}}));
        assert_eq!(
            answer(&form, &[FieldValue::Text("1234".into())]),
            Ok(json!({"code": "1234"}))
        );
        assert!(answer(&form, &[FieldValue::Text("123".into())]).is_err());
        assert!(answer(&form, &[FieldValue::Text("12345".into())]).is_err());
    }

    #[test]
    fn an_empty_text_skips_its_length_limits() {
        let form = form(json!({"code": {"type": "string", "minLength": 4}}));
        assert_eq!(
            answer(&form, &[FieldValue::Text(String::new())]),
            Ok(json!({}))
        );
    }

    #[test]
    fn a_very_long_text_is_sent_whole() {
        let long = "x".repeat(100_000);
        let form = form(json!({"body": {"type": "string"}}));
        assert_eq!(
            answer(&form, &[FieldValue::Text(long.clone())]),
            Ok(json!({"body": long}))
        );
    }

    #[test]
    fn numbers_are_trimmed_and_read_as_numbers() {
        let form = form(json!({"ratio": {"type": "number"}}));
        assert_eq!(
            answer(&form, &[FieldValue::Text(" 2.5 ".into())]),
            Ok(json!({"ratio": 2.5}))
        );
        assert_eq!(
            answer(&form, &[FieldValue::Text("-1e3".into())]),
            Ok(json!({"ratio": -1000.0}))
        );
        assert_eq!(
            answer(&form, &[FieldValue::Text("3".into())]),
            Ok(json!({"ratio": 3.0}))
        );
    }

    #[test]
    fn numbers_that_are_not_finite_are_refused() {
        let form = form(json!({"ratio": {"type": "number", "title": "Ratio"}}));
        for text in ["NaN", "inf", "-infinity", "1e999", "1,5", "0x10", "½"] {
            assert_eq!(
                answer(&form, &[FieldValue::Text(text.into())]),
                Err("Ratio needs a number".to_string()),
                "{text}"
            );
        }
    }

    #[test]
    fn number_bounds_are_inclusive() {
        let form =
            form(json!({"n": {"type": "number", "title": "N", "minimum": -1, "maximum": 1}}));
        assert_eq!(
            answer(&form, &[FieldValue::Text("-1".into())]),
            Ok(json!({"n": -1.0}))
        );
        assert_eq!(
            answer(&form, &[FieldValue::Text("1".into())]),
            Ok(json!({"n": 1.0}))
        );
        assert_eq!(
            answer(&form, &[FieldValue::Text("-1.01".into())]),
            Err("N is out of range".to_string())
        );
        assert_eq!(
            answer(&form, &[FieldValue::Text("1.0001".into())]),
            Err("N is out of range".to_string())
        );
    }

    #[test]
    fn integers_are_sent_as_integers() {
        let form = form(json!({"count": {"type": "integer"}}));
        assert_eq!(
            answer(&form, &[FieldValue::Text("7".into())]),
            Ok(json!({"count": 7}))
        );
        assert_eq!(
            answer(&form, &[FieldValue::Text("7.0".into())]),
            Ok(json!({"count": 7}))
        );
        assert_eq!(
            answer(&form, &[FieldValue::Text("-0".into())]),
            Ok(json!({"count": 0}))
        );
        assert_eq!(
            answer(&form, &[FieldValue::Text("1e3".into())]),
            Ok(json!({"count": 1000}))
        );
    }

    #[test]
    fn an_integer_too_large_for_64_bits_keeps_its_value() {
        let form = form(json!({"count": {"type": "integer"}}));
        assert_eq!(
            answer(&form, &[FieldValue::Text("1e20".into())]),
            Ok(json!({"count": 1e20}))
        );
        assert_eq!(
            answer(&form, &[FieldValue::Text("-1e20".into())]),
            Ok(json!({"count": -1e20}))
        );
    }

    #[test]
    fn a_number_field_reads_only_text_values() {
        let form = form_requiring(json!({"n": {"type": "number", "title": "N"}}), json!(["n"]));
        assert_eq!(
            answer(&form, &[FieldValue::Boolean(Some(true))]),
            Err("N needs an answer".to_string())
        );
    }

    #[test]
    fn the_first_problem_is_reported_in_field_order() {
        let form = form_requiring(
            json!({"a": {"type": "string", "title": "A", "minLength": 3}, "b": {"type": "boolean", "title": "B"}}),
            json!(["b"]),
        );
        assert_eq!(
            answer(
                &form,
                &[FieldValue::Text("x".into()), FieldValue::Boolean(None)]
            ),
            Err("A needs at least 3 characters".to_string())
        );
    }

    #[test]
    fn unicode_keys_and_values_travel_unchanged() {
        let form =
            form(json!({"Какой цвет?": {"type": "string", "enum": ["красный 🔴", "синий"]}}));
        assert_eq!(form.fields()[0].title.as_ref(), "Какой цвет?");
        assert_eq!(
            answer(&form, &[FieldValue::Choice(Some("красный 🔴".into()))]),
            Ok(json!({"Какой цвет?": "красный 🔴"}))
        );
    }

    #[test]
    fn a_choice_sends_whatever_value_it_holds() {
        let form = form(json!({"pick": {"type": "string", "enum": ["a"]}}));
        assert_eq!(
            answer(&form, &[FieldValue::Choice(Some("not offered".into()))]),
            Ok(json!({"pick": "not offered"}))
        );
    }

    #[test]
    fn many_fields_are_read() {
        let properties = (0..200)
            .map(|index| (format!("field{index:03}"), json!({"type": "boolean"})))
            .collect::<Map<_, _>>();
        let form = form(Value::Object(properties));
        assert_eq!(form.fields().len(), 200);
        assert_eq!(form.fields()[199].key, "field199");
    }

    macro_rules! el_ext_refusal {
        ($name:ident, $params:expr, $expected:expr) => {
            #[test]
            fn $name() {
                assert_eq!(refusal($params), $expected);
            }
        };
    }

    el_ext_refusal!(
        el_ext_refuse_unknown_mode,
        json!({"mode": "device"}),
        "Flint cannot show a device elicitation"
    );
    el_ext_refusal!(
        el_ext_refuse_upper_mode,
        json!({"mode": "FORM"}),
        "Flint cannot show a FORM elicitation"
    );
    el_ext_refusal!(
        el_ext_refuse_missing_schema,
        json!({"mode": "form"}),
        "the elicitation has no requestedSchema"
    );
    el_ext_refusal!(
        el_ext_refuse_empty_schema,
        json!({"requestedSchema": {}}),
        "the form has no properties"
    );
    el_ext_refusal!(
        el_ext_refuse_empty_properties,
        json!({"requestedSchema": {"properties": {}}}),
        "the form asks nothing"
    );
    el_ext_refusal!(
        el_ext_refuse_untyped_field,
        json!({"requestedSchema": {"properties": {"x": {}}}}),
        "Flint cannot show the untyped field x"
    );
    el_ext_refusal!(
        el_ext_refuse_object_field,
        json!({"requestedSchema": {"properties": {"x": {"type": "object"}}}}),
        "Flint cannot show the object field x"
    );
    el_ext_refusal!(
        el_ext_refuse_null_field,
        json!({"requestedSchema": {"properties": {"x": {"type": "null"}}}}),
        "Flint cannot show the null field x"
    );
    el_ext_refusal!(
        el_ext_refuse_array_without_items,
        json!({"requestedSchema": {"properties": {"x": {"type": "array"}}}}),
        "the list x offers no options"
    );
    el_ext_refusal!(
        el_ext_refuse_array_without_options,
        json!({"requestedSchema": {"properties": {"x": {"type": "array", "items": {"type": "string"}}}}}),
        "the list x offers no options"
    );
    el_ext_refusal!(
        el_ext_refuse_array_empty_options,
        json!({"requestedSchema": {"properties": {"x": {"type": "array", "items": {"enum": []}}}}}),
        "the list x offers no options"
    );
    el_ext_refusal!(
        el_ext_refuse_url_without_url,
        json!({"mode": "url", "message": "sign in"}),
        "the elicitation has no url"
    );
    el_ext_refusal!(
        el_ext_refuse_url_numeric,
        json!({"mode": "url", "url": 42}),
        "the elicitation has no url"
    );
    el_ext_refusal!(
        el_ext_refuse_url_blank,
        json!({"mode": "url", "url": "   "}),
        "the elicitation has no url"
    );
    el_ext_refusal!(
        el_ext_refuse_null_params,
        Value::Null,
        "the elicitation has no requestedSchema"
    );
    el_ext_refusal!(
        el_ext_refuse_array_params,
        json!([]),
        "the elicitation has no requestedSchema"
    );
    el_ext_refusal!(
        el_ext_refuse_blank_url_first_bad_list,
        json!({"requestedSchema": {"properties": {"b": {"type": "array", "items": {"enum": []}}, "a": {"type": "boolean"}}}}),
        "the list b offers no options"
    );

    macro_rules! el_ext_number_format {
        ($name:ident, $number:expr, $expected:expr) => {
            #[test]
            fn $name() {
                assert_eq!(format_number($number), $expected);
            }
        };
    }

    el_ext_number_format!(el_ext_format_zero, 0.0, "0");
    el_ext_number_format!(el_ext_format_negative_zero, -0.0, "0");
    el_ext_number_format!(el_ext_format_negative_integer, -3.0, "-3");
    el_ext_number_format!(el_ext_format_positive_integer, 42.0, "42");
    el_ext_number_format!(el_ext_format_fraction, 0.5, "0.5");
    el_ext_number_format!(el_ext_format_negative_fraction, -0.125, "-0.125");
    el_ext_number_format!(el_ext_format_small_fraction, 0.001, "0.001");
    el_ext_number_format!(el_ext_format_large_integer, 1e14, "100000000000000");
    el_ext_number_format!(el_ext_format_boundary_integer, 1e15, "1000000000000000");
    el_ext_number_format!(el_ext_format_huge, 1e20, "100000000000000000000");

    macro_rules! el_ext_response {
        ($name:ident, $response:expr, $expected:expr) => {
            #[test]
            fn $name() {
                assert_eq!(($response).to_json(), $expected);
            }
        };
    }

    el_ext_response!(
        el_ext_response_opened,
        ElicitationResponse::Opened,
        json!({"action": "accept"})
    );
    el_ext_response!(
        el_ext_response_decline,
        ElicitationResponse::Decline,
        json!({"action": "decline"})
    );
    el_ext_response!(
        el_ext_response_cancel,
        ElicitationResponse::Cancel,
        json!({"action": "cancel"})
    );
    el_ext_response!(
        el_ext_response_accept_empty,
        ElicitationResponse::Accept(Map::new()),
        json!({"action": "accept", "content": {}})
    );

    #[test]
    fn el_ext_response_accept_keeps_value_types() {
        let mut content = Map::new();
        content.insert("text".into(), json!("hi"));
        content.insert("number".into(), json!(2.5));
        content.insert("flag".into(), json!(false));
        content.insert("list".into(), json!(["a", "b"]));
        content.insert("nothing".into(), Value::Null);
        assert_eq!(
            ElicitationResponse::Accept(content).to_json(),
            json!({
                "action": "accept",
                "content": {"text": "hi", "number": 2.5, "flag": false, "list": ["a", "b"], "nothing": null}
            })
        );
    }

    #[test]
    fn el_ext_non_string_mode_defaults_to_form() {
        let parsed = Elicitation::parse(
            json!(1),
            &json!({"mode": 5, "requestedSchema": {"properties": {"a": {"type": "boolean"}}}}),
        )
        .unwrap();
        assert!(matches!(parsed.kind, ElicitationKind::Form(_)));
        assert_eq!(parsed.fields().len(), 1);
    }

    #[test]
    fn el_ext_url_mode_ignores_requested_schema() {
        let parsed = Elicitation::parse(
            json!(1),
            &json!({
                "mode": "url",
                "message": " Sign in ",
                "url": " https://example.com/login ",
                "requestedSchema": {"properties": {"bad": {"type": "object"}}},
            }),
        )
        .unwrap();
        assert_eq!(
            parsed.kind,
            ElicitationKind::Url {
                url: "https://example.com/login".into(),
                elicitation_id: None,
            }
        );
        assert_eq!(parsed.message.as_ref(), "Sign in");
        assert!(parsed.fields().is_empty());
    }

    #[test]
    fn el_ext_url_keeps_session_and_tool_call_ids() {
        let parsed = Elicitation::parse(
            json!("req"),
            &json!({
                "mode": "url",
                "url": "https://example.com",
                "sessionId": "session-7",
                "toolCallId": "tool-9",
                "elicitationId": "elicit-1",
            }),
        )
        .unwrap();
        assert_eq!(parsed.request_id, json!("req"));
        assert_eq!(parsed.session_id.as_deref(), Some("session-7"));
        assert_eq!(parsed.tool_call_id.as_deref(), Some("tool-9"));
        assert!(
            matches!(&parsed.kind, ElicitationKind::Url { elicitation_id: Some(id), .. } if id.as_ref() == "elicit-1")
        );
    }

    #[test]
    fn el_ext_url_ignores_non_string_ids() {
        let parsed = Elicitation::parse(
            json!(1),
            &json!({
                "mode": "url",
                "url": "https://example.com",
                "sessionId": 4,
                "toolCallId": false,
                "elicitationId": 9,
            }),
        )
        .unwrap();
        assert_eq!(parsed.session_id, None);
        assert_eq!(parsed.tool_call_id, None);
        assert_eq!(
            parsed.kind,
            ElicitationKind::Url {
                url: "https://example.com".into(),
                elicitation_id: None,
            }
        );
    }

    #[test]
    fn el_ext_string_enum_with_empty_options_is_text() {
        let parsed = form(json!({"x": {"type": "string", "enum": []}}));
        assert!(matches!(parsed.fields()[0].input, FieldInput::Text { .. }));
    }

    #[test]
    fn el_ext_empty_one_of_does_not_fall_back_to_enum() {
        let parsed = form(json!({"x": {"type": "string", "oneOf": [], "enum": ["a"]}}));
        assert!(matches!(parsed.fields()[0].input, FieldInput::Text { .. }));
    }

    #[test]
    fn el_ext_one_of_skips_non_objects_and_non_string_consts() {
        let parsed = form(json!({"x": {"type": "string", "oneOf": [
            null, 4, "text", [], {},
            {"const": "ok", "title": "OK"}
        ]}}));
        let FieldInput::Choice { options, .. } = &parsed.fields()[0].input else {
            panic!("expected a choice");
        };
        assert_eq!(options.len(), 1);
        assert_eq!(options[0].value, "ok");
        assert_eq!(options[0].title.as_ref(), "OK");
    }

    #[test]
    fn el_ext_enum_names_ignore_non_string_titles() {
        let parsed = form(
            json!({"x": {"type": "string", "enum": ["a", "b", "c"], "enumNames": [1, null, "Cee"]}}),
        );
        let FieldInput::Choice { options, .. } = &parsed.fields()[0].input else {
            panic!("expected a choice");
        };
        assert_eq!(
            options
                .iter()
                .map(|option| option.title.as_ref())
                .collect::<Vec<_>>(),
            ["a", "b", "Cee"]
        );
    }

    #[test]
    fn el_ext_enum_names_non_array_is_ignored() {
        let parsed = form(json!({"x": {"type": "string", "enum": ["a", "b"], "enumNames": "A,B"}}));
        let FieldInput::Choice { options, .. } = &parsed.fields()[0].input else {
            panic!("expected a choice");
        };
        assert_eq!(
            options
                .iter()
                .map(|option| option.title.as_ref())
                .collect::<Vec<_>>(),
            ["a", "b"]
        );
    }

    #[test]
    fn el_ext_enum_allows_empty_string_value() {
        let parsed = form(json!({"x": {"type": "string", "enum": [""]}}));
        let FieldInput::Choice { options, .. } = &parsed.fields()[0].input else {
            panic!("expected a choice");
        };
        assert_eq!(options[0].value, "");
        assert_eq!(options[0].title.as_ref(), "");
    }

    #[test]
    fn el_ext_duplicate_enum_values_are_kept() {
        let parsed = form(json!({"x": {"type": "string", "enum": ["a", "b", "a"]}}));
        assert_eq!(option_values(&parsed.fields()[0]), ["a", "b", "a"]);
    }

    #[test]
    fn el_ext_array_items_one_of_offers_titles() {
        let parsed = form(json!({"tags": {"type": "array", "items": {"oneOf": [
            {"const": "a", "title": "Alpha"},
            {"const": "b", "title": "Beta"}
        ]}}}));
        let FieldInput::MultiChoice { options, .. } = &parsed.fields()[0].input else {
            panic!("expected a multi choice");
        };
        assert_eq!(
            options
                .iter()
                .map(|option| option.title.as_ref())
                .collect::<Vec<_>>(),
            ["Alpha", "Beta"]
        );
    }

    #[test]
    fn el_ext_custom_answer_meta_without_string_question_id_falls_back_to_suffix() {
        let parsed = form(json!({
            "pick": {"type": "string", "enum": ["a"]},
            "pick__other": {"type": "string", "_meta": {"_askUserQuestionCustomAnswer": {"questionId": 7}}}
        }));
        assert_eq!(parsed.fields().len(), 1);
        assert_eq!(parsed.fields()[0].other_key.as_deref(), Some("pick__other"));
    }

    #[test]
    fn el_ext_option_preview_meta_must_hold_a_string_preview() {
        let parsed = form(json!({"x": {"type": "string", "oneOf": [
            {"const": "a", "_meta": {"_claude/askUserQuestionOption": {"preview": 7}}},
            {"const": "b", "_meta": {"_claude/askUserQuestionOption": "not an object"}},
            {"const": "c", "_meta": "not an object"}
        ]}}));
        let FieldInput::Choice { options, .. } = &parsed.fields()[0].input else {
            panic!("expected a choice");
        };
        assert!(options.iter().all(|option| option.preview.is_none()));
    }

    #[test]
    fn el_ext_required_entries_ignore_duplicates_and_non_strings() {
        let parsed = form_requiring(
            json!({"a": {"type": "boolean"}, "b": {"type": "boolean"}}),
            json!(["a", "a", 4, null, "b"]),
        );
        assert!(parsed.fields()[0].required);
        assert!(parsed.fields()[1].required);
    }

    #[test]
    fn el_ext_missing_required_key_marks_nothing_required() {
        let parsed = form(json!({"a": {"type": "boolean"}}));
        assert!(!parsed.fields()[0].required);
    }

    #[test]
    fn el_ext_number_default_ignores_non_number_values() {
        let parsed = form(json!({"n": {"type": "number", "default": "5"}}));
        assert_eq!(parsed.initial_values(), [FieldValue::Text(String::new())]);
    }

    #[test]
    fn el_ext_initial_values_cover_all_kinds() {
        let parsed = form(json!({
            "pick": {"type": "string", "enum": ["a", "b"], "default": "b"},
            "tags": {"type": "array", "items": {"enum": ["x", "y"]}, "default": ["y"]},
            "flag": {"type": "boolean", "default": false},
            "name": {"type": "string", "default": "Ann"},
            "ratio": {"type": "number", "default": 2.5},
            "count": {"type": "integer", "default": 3}
        }));
        assert_eq!(
            parsed.initial_values(),
            [
                FieldValue::Choice(Some("b".into())),
                FieldValue::MultiChoice(vec!["y".into()]),
                FieldValue::Boolean(Some(false)),
                FieldValue::Text("Ann".into()),
                FieldValue::Text("2.5".into()),
                FieldValue::Text("3".into()),
            ]
        );
    }

    #[test]
    fn el_ext_optional_empty_multi_choice_is_sent_as_empty_list() {
        let parsed = form(json!({"tags": {"type": "array", "items": {"enum": ["a"]}}}));
        assert_eq!(
            answer(&parsed, &[FieldValue::MultiChoice(Vec::new())]),
            Ok(json!({"tags": []}))
        );
    }

    #[test]
    fn el_ext_optional_text_keeps_spaces() {
        let parsed = form(json!({"name": {"type": "string"}}));
        assert_eq!(
            answer(&parsed, &[FieldValue::Text("   ".into())]),
            Ok(json!({"name": "   "}))
        );
    }

    #[test]
    fn el_ext_required_text_spaces_count_as_an_answer() {
        let parsed = form_requiring(
            json!({"name": {"type": "string", "title": "Name", "minLength": 2}}),
            json!(["name"]),
        );
        assert_eq!(
            answer(&parsed, &[FieldValue::Text("   ".into())]),
            Ok(json!({"name": "   "}))
        );
    }

    #[test]
    fn el_ext_required_empty_text_skips_limits_and_needs_answer() {
        let parsed = form_requiring(
            json!({"name": {"type": "string", "title": "Name", "minLength": 2}}),
            json!(["name"]),
        );
        assert_eq!(
            answer(&parsed, &[FieldValue::Text(String::new())]),
            Err("Name needs an answer".to_string())
        );
    }

    #[test]
    fn el_ext_required_empty_number_needs_answer() {
        let parsed = form_requiring(json!({"n": {"type": "number", "title": "N"}}), json!(["n"]));
        assert_eq!(
            answer(&parsed, &[FieldValue::Text("   ".into())]),
            Err("N needs an answer".to_string())
        );
    }

    #[test]
    fn el_ext_required_choice_empty_string_is_an_answer() {
        let parsed = form_requiring(
            json!({"pick": {"type": "string", "enum": ["", "a"]}}),
            json!(["pick"]),
        );
        assert_eq!(
            answer(&parsed, &[FieldValue::Choice(Some(String::new()))]),
            Ok(json!({"pick": ""}))
        );
    }

    #[test]
    fn el_ext_required_boolean_false_is_an_answer() {
        let parsed = form_requiring(
            json!({"flag": {"type": "boolean", "title": "Flag"}}),
            json!(["flag"]),
        );
        assert_eq!(
            answer(&parsed, &[FieldValue::Boolean(Some(false))]),
            Ok(json!({"flag": false}))
        );
    }

    #[test]
    fn el_ext_required_choice_accepts_typed_answer_instead() {
        let parsed = form_requiring(
            json!({
                "pick": {"type": "string", "title": "Pick", "enum": ["a"]},
                "pick__other": {"type": "string"}
            }),
            json!(["pick"]),
        );
        assert_eq!(
            parsed
                .content(&[FieldValue::Choice(None)], &["  mine ".into()])
                .map(Value::Object),
            Ok(json!({"pick__other": "mine"}))
        );
    }

    #[test]
    fn el_ext_integer_bounds_are_inclusive() {
        let parsed =
            form(json!({"n": {"type": "integer", "title": "N", "minimum": -2, "maximum": 2}}));
        assert_eq!(
            answer(&parsed, &[FieldValue::Text("-2".into())]),
            Ok(json!({"n": -2}))
        );
        assert_eq!(
            answer(&parsed, &[FieldValue::Text("2".into())]),
            Ok(json!({"n": 2}))
        );
        assert_eq!(
            answer(&parsed, &[FieldValue::Text("-3".into())]),
            Err("N is out of range".to_string())
        );
        assert_eq!(
            answer(&parsed, &[FieldValue::Text("3".into())]),
            Err("N is out of range".to_string())
        );
    }

    #[test]
    fn el_ext_integer_negative_fraction_is_refused() {
        let parsed = form(json!({"n": {"type": "integer", "title": "N"}}));
        assert_eq!(
            answer(&parsed, &[FieldValue::Text("-1.5".into())]),
            Err("N needs a whole number".to_string())
        );
    }

    #[test]
    fn el_ext_number_non_finite_spellings_are_refused() {
        let parsed = form(json!({"n": {"type": "number", "title": "N"}}));
        for text in ["+inf", "-INF", "Infinity", "1e309", "−1"] {
            assert_eq!(
                answer(&parsed, &[FieldValue::Text(text.into())]),
                Err("N needs a number".to_string()),
                "{text}"
            );
        }
    }

    #[test]
    fn el_ext_more_values_than_fields_are_ignored() {
        let parsed = form(json!({"a": {"type": "boolean"}}));
        assert_eq!(
            answer(
                &parsed,
                &[
                    FieldValue::Boolean(Some(true)),
                    FieldValue::Text("extra".into()),
                    FieldValue::Boolean(Some(false))
                ]
            ),
            Ok(json!({"a": true}))
        );
    }

    #[test]
    fn el_ext_fewer_values_than_fields_leave_optional_fields_out() {
        let parsed = form(json!({
            "a": {"type": "boolean"},
            "b": {"type": "boolean"}
        }));
        assert_eq!(
            answer(&parsed, &[FieldValue::Boolean(Some(true))]),
            Ok(json!({"a": true}))
        );
    }

    #[test]
    fn el_ext_fewer_values_than_fields_still_checks_later_required() {
        let parsed = form_requiring(
            json!({
                "a": {"type": "boolean", "title": "A"},
                "b": {"type": "boolean", "title": "B"}
            }),
            json!(["b"]),
        );
        assert_eq!(
            answer(&parsed, &[FieldValue::Boolean(Some(true))]),
            Err("B needs an answer".to_string())
        );
    }

    #[test]
    fn el_ext_extra_typed_answers_do_not_panic() {
        let parsed = form(json!({"name": {"type": "string"}}));
        assert_eq!(
            parsed
                .content(
                    &[FieldValue::Text("Ann".into())],
                    &["a".into(), "b".into(), "c".into()]
                )
                .map(Value::Object),
            Ok(json!({"name": "Ann"}))
        );
    }

    #[test]
    fn el_ext_second_field_error_is_reported_when_first_is_valid() {
        let parsed = form_requiring(
            json!({
                "a": {"type": "string", "title": "A", "minLength": 2},
                "b": {"type": "string", "title": "B", "maxLength": 2}
            }),
            json!(["b"]),
        );
        assert_eq!(
            answer(
                &parsed,
                &[
                    FieldValue::Text("ok".into()),
                    FieldValue::Text("long".into())
                ]
            ),
            Err("B takes at most 2 characters".to_string())
        );
    }

    #[test]
    fn el_ext_combining_characters_count_as_separate_chars() {
        let parsed = form(json!({"name": {"type": "string", "title": "Name", "minLength": 2}}));
        assert_eq!(
            answer(&parsed, &[FieldValue::Text("e\u{301}".into())]),
            Ok(json!({"name": "e\u{301}"}))
        );
    }

    #[test]
    fn el_ext_single_confirmation_keeps_default_and_optionality() {
        let parsed = form(json!({"ok": {"type": "boolean", "default": true}}));
        let field = parsed.single_confirmation().unwrap();
        assert_eq!(field.key, "ok");
        assert!(!field.required);
        assert_eq!(
            field.input,
            FieldInput::Boolean {
                default: Some(true)
            }
        );
    }

    #[test]
    fn el_ext_single_pick_returns_options_with_details() {
        let parsed = form(json!({"value": {"type": "string", "oneOf": [
            {"const": "a", "title": "A", "description": "first"},
            {"const": "b", "title": "B"}
        ]}}));
        let (field, options) = parsed.single_pick().unwrap();
        assert_eq!(field.key, "value");
        assert_eq!(options.len(), 2);
        assert_eq!(options[0].description.as_deref(), Some("first"));
        assert_eq!(options[1].description, None);
    }

    #[test]
    fn el_ext_single_pick_with_default_is_still_single_pick() {
        let parsed = form(json!({"value": {"type": "string", "enum": ["x", "y"], "default": "y"}}));
        let (field, options) = parsed.single_pick().unwrap();
        assert_eq!(field.key, "value");
        assert_eq!(options.len(), 2);
        assert_eq!(
            parsed.initial_values(),
            [FieldValue::Choice(Some("y".into()))]
        );
    }

    #[test]
    fn el_ext_single_pick_with_multi_choice_is_none() {
        let parsed = form(json!({"value": {"type": "array", "items": {"enum": ["x"]}}}));
        assert!(parsed.single_pick().is_none());
    }

    #[test]
    fn el_ext_single_confirmation_with_choice_is_none() {
        let parsed = form(json!({"value": {"type": "string", "enum": ["yes", "no"]}}));
        assert!(parsed.single_confirmation().is_none());
    }

    #[test]
    fn el_ext_unicode_field_key_and_required() {
        let parsed = form_requiring(
            json!({"цвет": {"type": "string", "title": "Какой цвет?"}}),
            json!(["цвет"]),
        );
        assert_eq!(parsed.fields()[0].key, "цвет");
        assert!(parsed.fields()[0].required);
        assert_eq!(
            answer(&parsed, &[FieldValue::Text("синий".into())]),
            Ok(json!({"цвет": "синий"}))
        );
    }

    #[test]
    fn el_ext_numeric_meta_answer_ignored_and_suffix_wins() {
        let parsed = form(json!({
            "pick": {"type": "string", "enum": ["a"]},
            "pick__other": {"type": "string", "_meta": {"_askUserQuestionCustomAnswer": 7}}
        }));
        assert_eq!(parsed.fields()[0].other_key.as_deref(), Some("pick__other"));
    }

    #[test]
    fn el_ext_form_request_id_can_be_an_array() {
        let parsed = Elicitation::parse(
            json!(["a", 1]),
            &json!({"requestedSchema": {"properties": {"ok": {"type": "boolean"}}}}),
        )
        .unwrap();
        assert_eq!(parsed.request_id, json!(["a", 1]));
    }

    #[test]
    fn el_ext_empty_text_optional_is_omitted_even_with_limits() {
        let parsed = form(json!({"name": {"type": "string", "minLength": 5, "maxLength": 10}}));
        assert_eq!(
            answer(&parsed, &[FieldValue::Text(String::new())]),
            Ok(json!({}))
        );
    }

    #[test]
    fn el_ext_number_whitespace_only_is_omitted_when_optional() {
        let parsed = form(json!({"n": {"type": "number"}}));
        assert_eq!(
            answer(&parsed, &[FieldValue::Text("\t \n".into())]),
            Ok(json!({}))
        );
    }

    #[test]
    fn el_ext_number_with_default_round_trips_initial_value() {
        let parsed = form(json!({"ratio": {"type": "number", "default": 0.75}}));
        let values = parsed.initial_values();
        assert_eq!(values, [FieldValue::Text("0.75".into())]);
        assert_eq!(answer(&parsed, &values), Ok(json!({"ratio": 0.75})));
    }

    #[test]
    fn el_ext_optional_choice_none_is_omitted() {
        let parsed = form(json!({"pick": {"type": "string", "enum": ["a", "b"]}}));
        assert_eq!(answer(&parsed, &[FieldValue::Choice(None)]), Ok(json!({})));
    }

    #[test]
    fn el_ext_url_content_is_always_empty_map() {
        let parsed = Elicitation::parse(
            json!(1),
            &json!({"mode": "url", "url": "https://example.com"}),
        )
        .unwrap();
        assert_eq!(parsed.content(&[], &[]), Ok(Map::new()));
        assert_eq!(
            parsed.content(&[FieldValue::Text("x".into())], &["y".into()]),
            Ok(Map::new())
        );
    }

    #[test]
    fn el_ext_fields_keep_other_property_order_after_owners() {
        let parsed = form(json!({
            "pick": {"type": "string", "enum": ["a"]},
            "pick__other": {"type": "string", "title": "Own"},
            "unrelated__other": {"type": "string", "title": "Loose"},
            "flag": {"type": "boolean"}
        }));
        assert_eq!(
            parsed
                .fields()
                .iter()
                .map(|field| field.key.as_str())
                .collect::<Vec<_>>(),
            ["pick", "flag", "unrelated__other"]
        );
        assert_eq!(parsed.fields()[0].other_key.as_deref(), Some("pick__other"));
        assert_eq!(parsed.fields()[2].title.as_ref(), "Loose");
    }

    #[test]
    fn codexs_note_answers_its_question_instead_of_or_beside_a_choice() {
        let params = json!({
            "toolCallId": "exec-1",
            "mode": "form",
            "message": "Codex needs your input to continue.",
            "requestedSchema": {"type": "object", "properties": {
                "color": {"title": "Which color?", "type": "string",
                    "_meta": {"codex": {"isOther": true, "isSecret": false}},
                    "oneOf": [
                        {"const": "Red", "title": "Red"},
                        {"const": "None of the above", "title": "None of the above"}
                    ]},
                "color_note": {"type": "string", "title": "Additional answer or note",
                    "_meta": {"codex": {"questionId": "color", "role": "user_note",
                        "isSecret": false}}}
            }, "required": ["color"]}
        });
        let form = Elicitation::parse(json!("r1"), &params).unwrap();
        let fields = form.fields();
        assert_eq!(fields.len(), 1);
        assert_eq!(fields[0].other_key.as_deref(), Some("color_note"));
        let note_alone = form
            .content(&[FieldValue::Choice(None)], &["Blue".into()])
            .unwrap();
        assert_eq!(Value::Object(note_alone), json!({"color_note": "Blue"}));
        let both = form
            .content(&[FieldValue::Choice(Some("Red".into()))], &["dark".into()])
            .unwrap();
        assert_eq!(
            Value::Object(both),
            json!({"color": "Red", "color_note": "dark"})
        );
    }
}
