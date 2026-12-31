use std::any::{Any, type_name};
use std::sync::Arc;

use util::rel_path::RelPath;

use crate::settings_store::{AnySettingValue, SettingValue, Settings, SettingsLocation};
use crate::{SettingsContent, WorktreeId};

impl<T: Settings> AnySettingValue for SettingValue<T> {
    fn from_settings(&self, s: &SettingsContent) -> Box<dyn Any> {
        Box::new(T::from_settings(s)) as _
    }

    fn setting_type_name(&self) -> &'static str {
        type_name::<T>()
    }

    fn all_local_values(&self) -> Vec<(WorktreeId, Arc<RelPath>, &dyn Any)> {
        self.local_values
            .iter()
            .map(|(id, path, value)| (*id, path.clone(), value as _))
            .collect()
    }

    fn value_for_path_or_global(&self, path: Option<SettingsLocation>) -> Option<&dyn Any> {
        if let Some(SettingsLocation { worktree_id, path }) = path {
            for (settings_root_id, settings_path, value) in self.local_values.iter().rev() {
                if worktree_id == *settings_root_id && path.starts_with(settings_path) {
                    return Some(value);
                }
            }
        }

        self.global_value.as_ref().map(|value| value as &dyn Any)
    }

    fn set_global_value(&mut self, value: Box<dyn Any>) {
        match value.downcast::<T>() {
            Ok(value) => self.global_value = Some(*value),
            Err(_) => log::error!("wrong value type for setting {}", self.setting_type_name()),
        }
    }

    fn set_local_value(&mut self, root_id: WorktreeId, path: Arc<RelPath>, value: Box<dyn Any>) {
        let Ok(value) = value.downcast::<T>() else {
            log::error!("wrong value type for setting {}", self.setting_type_name());
            return;
        };
        let value = *value;
        match self
            .local_values
            .binary_search_by_key(&(root_id, &path), |e| (e.0, &e.1))
        {
            Ok(ix) => {
                if let Some(existing) = self.local_values.get_mut(ix) {
                    existing.2 = value
                }
            }
            Err(ix) => self.local_values.insert(ix, (root_id, path, value)),
        }
    }

    fn clear_local_values(&mut self, root_id: WorktreeId) {
        self.local_values
            .retain(|(worktree_id, _, _)| *worktree_id != root_id);
    }

    fn clear_local_values_at(&mut self, root_id: WorktreeId, path: &RelPath) {
        self.local_values.retain(|(worktree_id, settings_path, _)| {
            *worktree_id != root_id || settings_path.as_ref() != path
        });
    }
}
