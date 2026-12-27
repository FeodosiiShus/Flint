use editor::Editor;
use gpui::Entity;
use ui_input::InputField;

pub(crate) fn input_field_editor(input: &InputField) -> Entity<Editor> {
    input
        .editor()
        .as_any()
        .downcast_ref::<Entity<Editor>>()
        .expect("an InputField wraps an Editor")
        .clone()
}
