//! The form of Claude Code's AskUserQuestion.

use serde_json::{Value, json};

use super::{Elicitation, FieldInput, FieldValue};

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
