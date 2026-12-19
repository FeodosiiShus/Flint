//! Forms an agent asks the user to fill in through `elicitation/create`.
//!
//! omp sends one for its `ask` tool (an HTML form turned into a schema), for
//! plan approval (one `value` to pick from "Approve and execute" and "Refine
//! plan"), and for extension dialogs (select, confirm, input, editor). A
//! choice that takes a typed answer too comes with a `<key>__other` text
//! property beside it, which is shown inside the choice instead of as a
//! question of its own. Claude Code's AskUserQuestion does the same with a
//! `<question>_custom` property that names its question in `_meta`, and
//! gives its options a preview there.

use std::time::Instant;

use gpui::{Context, SharedString};
use serde_json::{Map, Value};
use util::ResultExt as _;

use super::{AgentThread, ThreadEvent, ThreadStatus};

/// The property omp puts beside a choice for an answer of the user's own.
const OTHER_SUFFIX: &str = "__other";
/// Where Claude Code's free-text answer names the question it belongs to.
const CUSTOM_ANSWER_META: &str = "_askUserQuestionCustomAnswer";
/// Where Claude Code puts an option's preview.
const OPTION_META: &str = "_claude/askUserQuestionOption";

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
            return Ok(Self {
                request_id,
                message: message.into(),
                kind: ElicitationKind::Url {
                    url: url.trim().to_string().into(),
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
                        Some(if *integer {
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
                .or_else(|| key.strip_suffix(OTHER_SUFFIX))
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
            Ok(elicitation) => {
                self.elicitations.push(elicitation);
                self.status = ThreadStatus::NeedsApproval;
                cx.emit(ThreadEvent::StatusChanged);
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
        if let Some(connection) = &self.connection {
            connection
                .respond(elicitation.request_id, response.to_json())
                .log_err();
        }
        self.resume_after_answer(cx);
        cx.notify();
    }

    /// Takes the status back to working once nothing waits on the user.
    pub(super) fn resume_after_answer(&mut self, cx: &mut Context<Self>) {
        if self.permissions.is_empty()
            && self.elicitations.is_empty()
            && self.status == ThreadStatus::NeedsApproval
        {
            self.status = ThreadStatus::Working {
                since: Instant::now(),
            };
            cx.emit(ThreadEvent::StatusChanged);
        }
    }

    /// Answers every open form as cancelled, as when the turn stops.
    pub(super) fn cancel_elicitations(&mut self) {
        for elicitation in self.elicitations.drain(..) {
            if let Some(connection) = &self.connection {
                connection
                    .respond(
                        elicitation.request_id,
                        ElicitationResponse::Cancel.to_json(),
                    )
                    .log_err();
            }
        }
    }

    /// `elicitation/complete`: the page a url elicitation opened is done, so
    /// its card goes away.
    pub(super) fn complete_elicitation(&mut self, params: &Value, cx: &mut Context<Self>) {
        let Some(id) = params.get("elicitationId").and_then(Value::as_str) else {
            return;
        };
        self.elicitations.retain(|elicitation| {
            !matches!(
                &elicitation.kind,
                ElicitationKind::Url { elicitation_id: Some(elicitation_id), .. }
                    if elicitation_id.as_ref() == id
            )
        });
        self.resume_after_answer(cx);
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
        assert!(confirm.single_confirmation().is_some());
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
}
