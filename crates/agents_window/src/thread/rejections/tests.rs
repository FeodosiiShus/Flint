use super::rejected_model;

#[test]
fn a_rejection_names_the_bare_model_id() {
    assert_eq!(
        rejected_model("Model deepseek-v4-flash isn't included in OpenCode Go").as_deref(),
        Some("deepseek-v4-flash")
    );
    assert_eq!(
        rejected_model("HTTP 400: Model beam-free isn't included in OpenCode Go.").as_deref(),
        Some("beam-free")
    );
    assert_eq!(
        rejected_model("session/prompt failed: Model deepseek-v4.1-flash-1214 isn't included")
            .as_deref(),
        Some("deepseek-v4.1-flash-1214")
    );
    // A model with a cyrillic name and an emoji is read whole, as text is handled elsewhere.
    assert_eq!(
        rejected_model("Модель не включена: Model поиск-🚀 isn't included").as_deref(),
        Some("поиск-🚀")
    );
}

#[test]
fn an_error_without_a_rejection_names_no_model() {
    assert_eq!(rejected_model("Model deepseek-v4-flash timed out"), None);
    assert_eq!(
        rejected_model("Model deepseek-v4-flash is rate limited"),
        None
    );
    assert_eq!(rejected_model("Model beam-free isn't ready"), None);
    assert_eq!(rejected_model("Connection closed"), None);
    assert_eq!(rejected_model("Model"), None);
    assert_eq!(rejected_model("Model "), None);
    assert_eq!(rejected_model("Model isn't included"), None);
    assert_eq!(rejected_model("The model x isn't picked"), None);
}
