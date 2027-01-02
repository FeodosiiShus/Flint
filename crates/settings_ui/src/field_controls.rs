use super::*;
use crate::components::{
    EnumVariantDropdown, NumberField, NumberFieldMode, NumberFieldType, SettingsInputField,
    font_picker, icon_theme_picker, theme_picker,
};
use ui::Switch;
use util::ResultExt as _;

pub(super) struct FieldRenderContext<'a, T: 'static> {
    pub(super) field: SettingField<T>,
    pub(super) file: SettingsUiFile,
    pub(super) metadata: Option<&'a SettingsFieldMetadata>,
    pub(super) title: &'static str,
    pub(super) description: &'static str,
}

pub(super) fn render_text_field<T: From<String> + Into<String> + AsRef<str> + Clone + 'static>(
    context: FieldRenderContext<T>,
    _window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (_, initial_text) = SettingsStore::global(cx)
        .get_value_from_file(context.file.to_settings(), context.field.pick);
    let initial_text = initial_text
        .filter(|text| !text.as_ref().is_empty())
        .map(|text| text.as_ref().to_string());

    // The JSON path uniquely identifies the setting this field edits, making
    // it a stable, collision-free element ID within the page.
    SettingsInputField::new(context.field.json_path.unwrap_or("settings-text-field"))
        .tab_index(0)
        .aria_label(context.title)
        .when(!context.description.is_empty(), |editor| {
            editor.aria_description(context.description)
        })
        .when_some(initial_text, |editor, text| editor.with_initial_text(text))
        .when_some(
            context.metadata.and_then(|metadata| metadata.placeholder),
            |editor, placeholder| editor.with_placeholder(placeholder),
        )
        .on_confirm({
            move |new_text, window, cx| {
                update_settings_file(context.file.clone(), window, cx, move |settings, app| {
                    (context.field.write)(settings, new_text.map(Into::into), app);
                })
                .log_err(); // todo(settings_ui) don't log err
            }
        })
        .into_any_element()
}

pub(super) fn render_checkbox<B: Into<bool> + From<bool> + Copy + 'static>(
    context: FieldRenderContext<B>,
    _window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (_, value) = SettingsStore::global(cx)
        .get_value_from_file(context.file.to_settings(), context.field.pick);
    let is_checked: bool = value.copied().unwrap_or(false.into()).into();
    let toggle_state = if is_checked {
        ToggleState::Selected
    } else {
        ToggleState::Unselected
    };

    div()
        .mr(px(-3.))
        .child(
            Switch::new("toggle_button", toggle_state)
                .tab_index(0isize)
                .aria_label(context.title)
                .when(!context.description.is_empty(), |this| {
                    this.aria_description(context.description)
                })
                .on_click(move |state, window, cx| {
                    let new_value = *state == ToggleState::Selected;
                    update_settings_file(context.file.clone(), window, cx, move |settings, app| {
                        (context.field.write)(settings, Some(new_value.into()), app);
                    })
                    .log_err(); // todo(settings_ui) don't log err
                }),
        )
        .into_any_element()
}

pub(super) fn render_editable_number_field<T: NumberFieldType + Send + Sync>(
    context: FieldRenderContext<T>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (_, value) = SettingsStore::global(cx)
        .get_value_from_file(context.file.to_settings(), context.field.pick);
    let value = value.copied();
    let default_value =
        (context.field.pick)(SettingsStore::global(cx).raw_default_settings()).copied();

    let id = context
        .field
        .json_path
        .map(|p| format!("numeric_stepper_{}", p))
        .unwrap_or_else(|| "numeric_stepper".to_string());

    NumberField::new(id, value, window, cx)
        .placeholder("Default")
        .start_value(default_value.unwrap_or_else(T::min_value))
        .mode(NumberFieldMode::Edit, cx)
        .tab_index(0_isize)
        .aria_label(context.title)
        .when(!context.description.is_empty(), |this| {
            this.aria_description(context.description)
        })
        .on_change({
            move |value, window, cx| {
                let value = *value;
                update_settings_file(context.file.clone(), window, cx, move |settings, app| {
                    (context.field.write)(settings, Some(value), app);
                })
                .log_err(); // todo(settings_ui) don't log err
            }
        })
        .into_any_element()
}

pub(super) fn render_dropdown<T>(
    context: FieldRenderContext<T>,
    _window: &mut Window,
    cx: &mut App,
) -> AnyElement
where
    T: strum::VariantArray + strum::VariantNames + Copy + PartialEq + Send + Sync + 'static,
{
    let variants = <T as strum::VariantArray>::VARIANTS;
    let should_do_titlecase = context
        .metadata
        .and_then(|metadata| metadata.should_do_titlecase)
        .unwrap_or(true);

    let (_, current_value) = SettingsStore::global(cx)
        .get_value_from_file(context.file.to_settings(), context.field.pick);
    let Some(default_value) = variants.first().copied() else {
        log::error!("dropdown setting `{}` has no variants", context.title);
        return div().into_any_element();
    };
    let current_value = current_value.copied().unwrap_or(default_value);

    EnumVariantDropdown::new("dropdown", current_value, {
        move |value, window, cx| {
            if value == current_value {
                return;
            }
            update_settings_file(context.file.clone(), window, cx, move |settings, app| {
                (context.field.write)(settings, Some(value), app);
            })
            .log_err(); // todo(settings_ui) don't log err
        }
    })
    .aria_label(context.title)
    .when(!context.description.is_empty(), |this| {
        this.aria_description(context.description)
    })
    .tab_index(0)
    .title_case(should_do_titlecase)
    .into_any_element()
}

pub(super) struct ScopeTrigger {
    pub(super) button: ButtonLike,
    pub(super) max_width: Pixels,
}

impl IntoElement for ScopeTrigger {
    type Element = AnyElement;

    fn into_element(self) -> Self::Element {
        h_flex()
            .max_w(self.max_width)
            .min_w_0()
            .flex_none()
            .child(self.button)
            .into_any_element()
    }
}

impl Toggleable for ScopeTrigger {
    fn toggle_state(mut self, selected: bool) -> Self {
        self.button = self.button.toggle_state(selected);
        self
    }
}

impl Clickable for ScopeTrigger {
    fn on_click(
        mut self,
        handler: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.button = self.button.on_click(handler);
        self
    }

    fn cursor_style(mut self, cursor_style: gpui::CursorStyle) -> Self {
        self.button = self.button.cursor_style(cursor_style);
        self
    }
}

pub(super) fn render_picker_trigger<M: gpui::ManagedView>(
    id: &'static str,
    label: SharedString,
    title: &'static str,
    description: &'static str,
    handle: &PopoverMenuHandle<M>,
) -> ButtonLike {
    let show_handle = handle.clone();
    let hide_handle = handle.clone();
    ui::dropdown_trigger(id, label)
        .aria_role(Role::ComboBox)
        .aria_label(title)
        .aria_expanded(handle.is_deployed())
        .when(!description.is_empty(), |this| {
            this.aria_description(description)
        })
        .on_a11y_action(gpui::accesskit::Action::Expand, move |_, window, cx| {
            show_handle.show(window, cx);
        })
        .on_a11y_action(gpui::accesskit::Action::Collapse, move |_, _, cx| {
            hide_handle.hide(cx);
        })
        .tab_index(0isize)
}

pub(super) fn render_font_picker(
    context: FieldRenderContext<settings::FontFamilyName>,
    _window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let current_value = SettingsStore::global(cx)
        .get_value_from_file(context.file.to_settings(), context.field.pick)
        .1
        .cloned()
        .map_or_else(|| SharedString::default(), |value| value.into_gpui());

    let handle = PopoverMenuHandle::default();
    PopoverMenu::new("font-picker")
        .trigger(render_picker_trigger(
            "font_family_picker_trigger",
            current_value.clone(),
            context.title,
            context.description,
            &handle,
        ))
        .menu(move |window, cx| {
            let file = context.file.clone();
            let current_value = current_value.clone();

            Some(cx.new(move |cx| {
                font_picker(
                    current_value,
                    move |font_name, window, cx| {
                        update_settings_file(file.clone(), window, cx, move |settings, app| {
                            (context.field.write)(
                                settings,
                                Some(font_name.to_string().into()),
                                app,
                            );
                        })
                        .log_err(); // todo(settings_ui) don't log err
                    },
                    window,
                    cx,
                )
            }))
        })
        .anchor(Anchor::TopLeft)
        .attach(Anchor::BottomLeft)
        .with_handle(handle)
        .into_any_element()
}

pub(super) fn render_theme_picker(
    context: FieldRenderContext<settings::ThemeName>,
    _window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (_, value) = SettingsStore::global(cx)
        .get_value_from_file(context.file.to_settings(), context.field.pick);
    let current_value = value
        .cloned()
        .map(|theme_name| theme_name.0.into())
        .unwrap_or_else(|| cx.theme().name.clone());

    let handle = PopoverMenuHandle::default();
    PopoverMenu::new("theme-picker")
        .trigger(render_picker_trigger(
            "theme_picker_trigger",
            current_value.clone(),
            context.title,
            context.description,
            &handle,
        ))
        .menu(move |window, cx| {
            Some(cx.new(|cx| {
                let file = context.file.clone();
                let current_value = current_value.clone();
                theme_picker(
                    current_value,
                    move |theme_name, window, cx| {
                        update_settings_file(file.clone(), window, cx, move |settings, app| {
                            (context.field.write)(
                                settings,
                                Some(settings::ThemeName(theme_name.into())),
                                app,
                            );
                        })
                        .log_err(); // todo(settings_ui) don't log err
                    },
                    window,
                    cx,
                )
            }))
        })
        .anchor(Anchor::TopLeft)
        .attach(Anchor::BottomLeft)
        .with_handle(handle)
        .into_any_element()
}

pub(super) fn render_icon_theme_picker(
    context: FieldRenderContext<settings::IconThemeName>,
    _window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (_, value) = SettingsStore::global(cx)
        .get_value_from_file(context.file.to_settings(), context.field.pick);
    let current_value = value
        .cloned()
        .map(|theme_name| theme_name.0.into())
        .unwrap_or_else(|| theme::GlobalTheme::icon_theme(cx).name.clone());

    let handle = PopoverMenuHandle::default();
    PopoverMenu::new("icon-theme-picker")
        .trigger(render_picker_trigger(
            "icon_theme_picker_trigger",
            current_value.clone(),
            context.title,
            context.description,
            &handle,
        ))
        .menu(move |window, cx| {
            Some(cx.new(|cx| {
                let file = context.file.clone();
                let current_value = current_value.clone();
                icon_theme_picker(
                    current_value,
                    move |theme_name, window, cx| {
                        update_settings_file(file.clone(), window, cx, move |settings, app| {
                            (context.field.write)(
                                settings,
                                Some(settings::IconThemeName(theme_name.into())),
                                app,
                            );
                        })
                        .log_err(); // todo(settings_ui) don't log err
                    },
                    window,
                    cx,
                )
            }))
        })
        .anchor(Anchor::TopLeft)
        .attach(Anchor::BottomLeft)
        .with_handle(handle)
        .into_any_element()
}
