use super::*;

/// Whether `harness`'s model `value` is one the provider refused: only omp
/// models are marked, so no other harness is filtered by an omp refusal.
fn refused(harness: Harness, cx: &App, value: &str) -> bool {
    harness == Harness::Omp && crate::thread::omp::unavailable::blocks_choice_in(cx, value, "")
}

impl AgentsWindow {
    pub(crate) fn start_model_option(
        &self,
        harness: Harness,
        catalog: Option<&ThreadOption>,
        cx: &App,
    ) -> ThreadOption {
        #[cfg(test)]
        self.model_lists_built.set(self.model_lists_built.get() + 1);
        let remembered = self.start_model(harness, catalog, cx);
        let names_its_default = catalog.is_some_and(|catalog| {
            catalog
                .choices
                .iter()
                .any(|choice| choice.value == super::super::AGENTS_DEFAULT_MODEL)
        });
        let mut choices = Vec::new();
        if !names_its_default {
            choices.push(OptionChoice {
                value: super::super::DEFAULT_MODEL_VALUE.into(),
                name: super::super::DEFAULT_MODEL_LABEL.into(),
                description: None,
                group: None,
            });
        }
        if let Some(catalog) = catalog {
            choices.extend(catalog.choices.iter().cloned());
        } else if let Some(remembered) = remembered
            && !remembered.is_empty()
            && !choices.iter().any(|choice| &choice.value == remembered)
        {
            choices.push(OptionChoice {
                value: SharedString::clone(remembered),
                name: SharedString::clone(
                    self.remembered_model_labels
                        .get(&harness)
                        .unwrap_or(remembered),
                ),
                description: None,
                group: None,
            });
        }
        let current = match remembered {
            Some(remembered) if !remembered.is_empty() => SharedString::clone(remembered),
            _ => catalog
                .filter(|catalog| {
                    super::super::lists_model(catalog, &catalog.current)
                        && !refused(harness, cx, &catalog.current)
                })
                .map(|catalog| catalog.current.clone())
                .unwrap_or_else(|| {
                    // The catalog's first working model, so the picker can
                    // start on one the user may actually choose.
                    let working = catalog.and_then(|catalog| {
                        catalog
                            .choices
                            .iter()
                            .find(|choice| !refused(harness, cx, &choice.value))
                    });
                    working.map_or_else(
                        || super::super::DEFAULT_MODEL_VALUE.into(),
                        |choice| choice.value.clone(),
                    )
                }),
        };
        ThreadOption {
            id: catalog
                .map(|catalog| catalog.id.clone())
                .unwrap_or_else(|| "model".into()),
            name: catalog
                .map(|catalog| catalog.name.clone())
                .unwrap_or_else(|| "Model".into()),
            category: OptionCategory::Model,
            current,
            choices,
            source: catalog
                .map(|catalog| catalog.source)
                .unwrap_or(crate::thread::OptionSource::ConfigOption),
        }
    }

    pub(crate) fn start_model_label(
        &self,
        harness: Harness,
        catalog: Option<&ThreadOption>,
        cx: &App,
    ) -> SharedString {
        let Some(catalog) = catalog else {
            let Some(remembered) = self.start_model(harness, None, cx) else {
                return super::super::DEFAULT_MODEL_LABEL.into();
            };
            return SharedString::clone(
                self.remembered_model_labels
                    .get(&harness)
                    .unwrap_or(remembered),
            );
        };
        let value = match self.start_model(harness, Some(catalog), cx) {
            Some(model) => model,
            // The catalog's own current is a start the user did not pick, and
            // may itself be the refused model a session is still on.
            None if !refused(harness, cx, &catalog.current) => &catalog.current,
            // A refused catalog current starts on the first working model,
            // as the picker does.
            None => match catalog
                .choices
                .iter()
                .find(|choice| !refused(harness, cx, &choice.value))
            {
                Some(choice) => &choice.value,
                None => return super::super::DEFAULT_MODEL_LABEL.into(),
            },
        };
        if !super::super::lists_model(catalog, value) {
            return super::super::DEFAULT_MODEL_LABEL.into();
        }
        model_button_label(&catalog.choices, value).text()
    }

    /// The model the user picked for `harness`. One the agent does not list any more is kept, as
    /// it may come back with another account, but the session starts with the agent's own.
    pub(crate) fn start_model(
        &self,
        harness: Harness,
        catalog: Option<&ThreadOption>,
        cx: &App,
    ) -> Option<&SharedString> {
        self.remembered_models.get(&harness).filter(|model| {
            (harness != Harness::Omp || crate::thread::omp::is_offered_model(model))
                && catalog.is_none_or(|catalog| super::super::lists_model(catalog, model))
                // The start page has no session of its own, so a model the
                // provider refused is never started with, remembered or not.
                && !refused(harness, cx, model)
        })
    }

    pub(crate) fn is_loading_models(&self, harness: Harness) -> bool {
        if self.model_catalogs.contains_key(&harness) {
            return false;
        }
        let will_be_probed = !self.probed_model_harnesses.contains(&harness)
            && self.selected_folder.is_some()
            && self.agent_command(harness).is_some();
        self.model_probes.contains_key(&harness) || will_be_probed
    }

    pub(crate) fn start_model_menu_builder(
        weak_this: WeakEntity<Self>,
        harness: Harness,
    ) -> Rc<dyn Fn(&mut Window, &mut App) -> Option<Entity<Picker<ModelPickerDelegate>>>> {
        Rc::new(move |window, cx| {
            let (option, current, is_loading, problem) = weak_this
                .read_with(cx, |this, cx| {
                    let option =
                        this.start_model_option(harness, this.model_catalogs.get(&harness), cx);
                    let current = option.current.clone();
                    let is_loading = this.is_loading_models(harness);
                    let problem = this.models_problem(harness);
                    (option, current, is_loading, problem)
                })
                .ok()?;
            let weak_this_for_pick = weak_this.clone();
            let on_pick: OnPick = Rc::new(move |value, _window, cx| {
                weak_this_for_pick
                    .update(cx, |this, cx| this.choose_start_model(harness, value, cx))
                    .ok();
            });
            let weak_this_for_retry = weak_this.clone();
            let problem = problem.map(|text| ModelsProblem {
                text,
                on_retry: Rc::new(move |cx| {
                    let weak_this = weak_this_for_retry.clone();
                    // Deferred because the list that is clicked is drawn anew.
                    cx.defer(move |cx| {
                        weak_this
                            .update(cx, |this, cx| this.retry_models(harness, cx))
                            .ok();
                    });
                }),
            });
            let rejected = (harness == Harness::Omp)
                .then(|| cx.try_global::<crate::thread::omp::unavailable::RejectedModels>())
                .flatten()
                .cloned();
            let delegate = ModelPickerDelegate::over(
                WeakEntity::new_invalid(),
                &option,
                Some(on_pick),
                current,
                rejected.as_ref(),
            )
            .loading(is_loading)
            .problem(problem);
            Some(cx.new(|cx| {
                Picker::list(delegate, window, cx)
                    .popover()
                    .initial_width(RelativeWidth::pixels(px(416.)))
                    .max_height(RelativeHeight::pixels(px(448.)))
            }))
        })
    }

    pub(crate) fn refresh_open_model_menu(&self, cx: &mut Context<Self>) {
        if !self.model_menu.is_deployed() {
            return;
        }
        let weak_this = cx.weak_entity();
        let window_handle = self.window_handle;
        let model_menu = self.model_menu.clone();
        let is_refreshing = self.is_model_menu_refreshing.clone();
        cx.defer(move |cx| {
            cx.update_window(window_handle, |_, window, cx| {
                let Ok(harness) = weak_this.read_with(cx, |this, _| this.selected_harness) else {
                    return;
                };
                let builder = AgentsWindow::start_model_menu_builder(weak_this.clone(), harness);
                is_refreshing.set(true);
                model_menu.refresh_menu(window, cx, builder);
                is_refreshing.set(false);
            })
            .log_err();
        });
    }

    pub(crate) fn forget_model_probe(&mut self, harness: Harness) {
        if !self.model_probes.contains_key(&harness) {
            self.probed_model_harnesses.remove(&harness);
        }
    }

    /// Whether the models of `harness` were listed by another version of it or longer ago than
    /// `max_age`.
    pub(crate) fn are_models_stale(&self, harness: Harness, max_age: Duration, cx: &App) -> bool {
        let Some(catalog) = self.store.read(cx).model_catalog(harness) else {
            return true;
        };
        let version = self.agent_versions.get(&harness);
        let age = chrono::Utc::now().signed_duration_since(catalog.fetched_at);
        version.is_some_and(|version| *version != catalog.agent_version)
            // A time to come is of a clock that was wrong.
            || age.to_std().map_or(true, |age| {
                let sign_in = self.sign_ins_changed_at.get(&harness);
                let is_changed = sign_in.is_some_and(|sign_in| *sign_in > catalog.fetched_at);
                let is_elsewhere = self
                    .selected_folder
                    .as_ref()
                    .is_some_and(|folder| *folder != catalog.directory);
                age > max_age || (is_changed || is_elsewhere) && age > super::super::CHANGED_MODELS_MAX_AGE
            })
    }

    /// Fetches the models and levels of the chosen agent while the start page shows, if they are
    /// missing or old, and the missing models of the others. What is shown stays until the agent
    /// answers.
    pub(crate) fn keep_models_fresh(&mut self, cx: &mut Context<Self>) {
        if !self.may_probe_unasked() {
            return;
        }
        let harness = self.selected_harness;
        if !self.has_failed_lately(harness, cx) && !self.model_menu.is_deployed() {
            self.fetch_models(harness, super::super::MODELS_MAX_AGE, cx);
        }
        self.fetch_effort_unasked(cx);
        self.list_models_of_other_agents(cx);
    }

    pub(crate) fn may_probe_unasked(&self) -> bool {
        self.is_window_active
            && self.active_session.is_none()
            && self.state_restored
            && !self.starting
    }
}
