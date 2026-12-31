//! Models a provider refused as not included in the plan: dropped from the
//! stored catalog so later probes and sessions do not offer them again.

use std::path::PathBuf;

use chrono::Utc;
use gpui::{Context, SharedString};

use super::{AgentsWindow, forget, model_key};
use crate::{harness::Harness, thread::ThreadOption, thread_store::ModelCatalog};

impl AgentsWindow {
    /// Records `refused` with the catalog of `harness` and drops them from it
    /// and the remembered choice. Without a stored catalog only the
    /// remembered choice and the in-memory entry are forgotten: the next
    /// probe will be kept out of the refused models by then.
    pub(crate) fn refuse_models(
        &mut self,
        harness: Harness,
        refused: &[SharedString],
        cx: &mut Context<Self>,
    ) {
        if refused.is_empty() {
            return;
        }
        let known = self
            .store
            .read(cx)
            .model_catalog(harness)
            .map(|catalog| catalog.rejected.clone())
            .unwrap_or_default();
        let mut rejected = known.clone();
        for model in refused {
            if !rejected.contains(model) {
                rejected.push(model.clone());
            }
        }
        if let Some(catalog) = self.store.read(cx).model_catalog(harness).cloned() {
            let mut catalog = catalog;
            catalog.rejected = rejected.clone();
            catalog.models = without_refused_models(catalog.models, &rejected);
            catalog.efforts.retain(|model, _| !rejected.contains(model));
            self.store
                .update(cx, |store, _| store.save_model_catalog(harness, catalog));
        } else {
            self.store.update(cx, |store, _| {
                store.save_model_catalog(harness, empty_catalog(harness, rejected.clone()))
            });
        }
        self.forget_refused(harness, &rejected, cx);
    }

    fn forget_refused(
        &mut self,
        harness: Harness,
        rejected: &[SharedString],
        cx: &mut Context<Self>,
    ) {
        let forgotten = self
            .remembered_models
            .get(&harness)
            .is_some_and(|model| rejected.contains(model))
            && self.remembered_models.remove(&harness).is_some();
        if forgotten {
            forget(model_key(harness), cx);
            self.forget_model_label(harness, cx);
        }
        if let Some(models) = self.model_catalogs.get_mut(&harness) {
            *models = without_refused_models(models.clone(), rejected);
        }
        cx.notify();
    }
}

/// A catalog with nowhere to record a refusal yet: an empty one, which the
/// next probe replaces, keeping `rejected` aside from the agent's answer.
pub(crate) fn empty_catalog(harness: Harness, rejected: Vec<SharedString>) -> ModelCatalog {
    let _ = harness;
    ModelCatalog {
        models: ThreadOption {
            id: "model".into(),
            name: "Model".into(),
            category: crate::thread::OptionCategory::Model,
            current: SharedString::default(),
            choices: Vec::new(),
            source: crate::thread::OptionSource::ConfigOption,
        },
        efforts: Default::default(),
        rejected,
        agent_version: String::new(),
        directory: PathBuf::new(),
        fetched_at: Utc::now(),
    }
}

/// Drops `rejected` from `models`, moving `current` to a remaining choice
/// when it was one of them.
pub(crate) fn without_refused_models(
    mut models: ThreadOption,
    rejected: &[SharedString],
) -> ThreadOption {
    models
        .choices
        .retain(|choice| !rejected.contains(&choice.value));
    if rejected.contains(&models.current)
        && let Some(choice) = models.choices.first()
    {
        models.current = choice.value.clone();
    }
    models
}

/// Drops the models `catalog` has refused from a probe answer the agent
/// still lists them in.
pub(crate) fn without_refused(models: &mut ThreadOption, catalog: &ModelCatalog) {
    let filtered = without_refused_models(models.clone(), &catalog.rejected);
    *models = filtered;
}
