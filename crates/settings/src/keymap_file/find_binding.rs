use collections::{HashMap, IndexMap};
use gpui::{InvalidKeystrokeError, KeyBindingContextPredicate, KeybindingKeystroke, Keystroke};
use serde_json::Value;

use super::{KeybindUpdateTarget, KeymapFile, KeymapSection};

pub(super) fn find_binding<'a, 'b>(
    keymap: &'b KeymapFile,
    target: &KeybindUpdateTarget<'a>,
    target_action_value: &Value,
    keyboard_mapper: &dyn gpui::PlatformKeyboardMapper,
    deprecated_aliases: &HashMap<&'static str, &'static str>,
) -> Option<BindingLocation<'b>> {
    let target_context_parsed =
        KeyBindingContextPredicate::parse(target.context.unwrap_or("")).ok();
    for (index, section) in keymap.sections().enumerate() {
        let section_context_parsed = KeyBindingContextPredicate::parse(&section.context).ok();
        if section_context_parsed != target_context_parsed {
            continue;
        }

        if let Some(binding_location) = find_binding_in_entries(
            section.bindings.as_ref(),
            BindingKind::Binding,
            index,
            target,
            target_action_value,
            keyboard_mapper,
            deprecated_aliases,
            |action| &action.0,
        ) {
            return Some(binding_location);
        }

        if let Some(binding_location) = find_binding_in_entries(
            section.unbind.as_ref(),
            BindingKind::Unbind,
            index,
            target,
            target_action_value,
            keyboard_mapper,
            deprecated_aliases,
            |action| &action.0,
        ) {
            return Some(binding_location);
        }
    }
    None
}

fn find_binding_in_entries<'a, 'b, T>(
    entries: Option<&'b IndexMap<String, T>>,
    kind: BindingKind,
    index: usize,
    target: &KeybindUpdateTarget<'a>,
    target_action_value: &Value,
    keyboard_mapper: &dyn gpui::PlatformKeyboardMapper,
    deprecated_aliases: &HashMap<&'static str, &'static str>,
    action_value: impl Fn(&T) -> &Value,
) -> Option<BindingLocation<'b>> {
    let entries = entries?;
    for (keystrokes_str, action) in entries {
        let Ok(keystrokes) = keystrokes_str
            .split_whitespace()
            .map(|source| {
                let keystroke = Keystroke::parse(source)?;
                Ok(KeybindingKeystroke::new_with_mapper(
                    keystroke,
                    false,
                    keyboard_mapper,
                ))
            })
            .collect::<Result<Vec<_>, InvalidKeystrokeError>>()
        else {
            continue;
        };
        if keystrokes.len() != target.keystrokes.len()
            || !keystrokes
                .iter()
                .zip(target.keystrokes)
                .all(|(a, b)| a.inner().should_match(b))
        {
            continue;
        }
        if !action_value_matches_target(
            action_value(action),
            target_action_value,
            deprecated_aliases,
        ) {
            continue;
        }
        return Some(BindingLocation {
            index,
            kind,
            keystrokes_str,
        });
    }
    None
}

/// Compares a keymap file entry's action value against the target action
/// value. The target is built from a loaded binding's canonical action
/// name, while the file entry may still use a deprecated alias.
fn action_value_matches_target(
    action_value: &Value,
    target_action_value: &Value,
    deprecated_aliases: &HashMap<&'static str, &'static str>,
) -> bool {
    if action_value == target_action_value {
        return true;
    }
    let (name, arguments) = match action_value {
        Value::String(name) => (name.as_str(), None),
        Value::Array(items) => match items.as_slice() {
            [Value::String(name), arguments] => (name.as_str(), Some(arguments)),
            _ => return false,
        },
        _ => return false,
    };
    let Some(&preferred_name) = deprecated_aliases.get(name) else {
        return false;
    };
    match target_action_value {
        Value::String(target_name) => target_name == preferred_name && arguments.is_none(),
        Value::Array(items) => match items.as_slice() {
            [Value::String(target_name), target_arguments] => {
                target_name == preferred_name && arguments == Some(target_arguments)
            }
            _ => false,
        },
        _ => false,
    }
}

#[derive(Copy, Clone)]
pub(super) enum BindingKind {
    Binding,
    Unbind,
}

impl BindingKind {
    pub(super) fn key_path(self) -> &'static str {
        match self {
            Self::Binding => "bindings",
            Self::Unbind => "unbind",
        }
    }
}

pub(super) struct BindingLocation<'a> {
    pub(super) index: usize,
    pub(super) kind: BindingKind,
    pub(super) keystrokes_str: &'a str,
}

impl BindingLocation<'_> {
    pub(super) fn section<'keymap>(
        &self,
        keymap: &'keymap KeymapFile,
    ) -> Option<&'keymap KeymapSection> {
        let section = keymap.0.get(self.index);
        if section.is_none() {
            log::error!("binding {} is outside the keymap's sections", self.index);
        }
        section
    }

    pub(super) fn section_contains(&self, keymap: &KeymapFile, keystrokes: &str) -> bool {
        let Some(section) = self.section(keymap) else {
            return false;
        };
        match self.kind {
            BindingKind::Binding => section
                .bindings
                .as_ref()
                .is_some_and(|bindings| bindings.contains_key(keystrokes)),
            BindingKind::Unbind => section
                .unbind
                .as_ref()
                .is_some_and(|unbind| unbind.contains_key(keystrokes)),
        }
    }

    pub(super) fn is_only_entry_in_section(&self, keymap: &KeymapFile) -> bool {
        let Some(section) = self.section(keymap) else {
            return false;
        };
        let binding_count = section.bindings.as_ref().map_or(0, IndexMap::len);
        let unbind_count = section.unbind.as_ref().map_or(0, IndexMap::len);
        binding_count + unbind_count == 1
    }
}
