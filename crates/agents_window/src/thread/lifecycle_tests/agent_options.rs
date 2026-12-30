use serde_json::{Value, json};

pub(super) fn option(id: &str, category: &str, current: &str, values: &[&str]) -> Value {
    json!({
        "id": id,
        "name": id,
        "category": category,
        "type": "select",
        "currentValue": current,
        "options": values
            .iter()
            .map(|value| json!({"value": value, "name": value}))
            .collect::<Vec<_>>(),
    })
}

pub(super) fn default_options() -> Value {
    json!([
        option("model", "model", "auto", &["auto", "opus", "haiku"]),
        option(
            "mode",
            "mode",
            "default",
            &[
                "default",
                "plan",
                "acceptEdits",
                "bypassPermissions",
                "agent"
            ],
        ),
        option(
            "effort",
            "thought_level",
            "default",
            &["default", "high", "xhigh"]
        ),
    ])
}
