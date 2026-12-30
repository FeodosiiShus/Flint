//! The one engine of the app. It loads, learns and saves in the background: the main thread
//! only asks it for words, and only when it is free.

use std::{path::PathBuf, sync::Arc, time::Duration};

use gpui::{App, AppContext as _, BorrowAppContext as _, Global, Task, TaskExt as _};
use parking_lot::Mutex;
use predictive_text::{Predictor, SpellChecker, Suggestion};
use settings::Settings as _;
use util::ResultExt as _;
use workspace::WorkspaceSettings;

use super::ClearLearnedWords;
use crate::{thread::transcript_tail::TranscriptTail, thread_store::ThreadStore};

const SNAPSHOT: &str = "predictive_typing/words.snapshot";
/// How long after the last sent prompt what was learned is written to disk.
const SAVE_DELAY: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Loaded {
    path: Option<PathBuf>,
    spell: Option<Arc<dyn SpellChecker>>,
    predictor: Option<Predictor>,
}

impl Loaded {
    fn predictor(&mut self) -> Option<&mut Predictor> {
        if self.predictor.is_none() {
            self.predictor = Predictor::open(self.path.clone(), self.spell.clone()).log_err();
        }
        self.predictor.as_mut()
    }
}

#[derive(Clone, Default)]
pub(super) struct Engine(Arc<Mutex<Loaded>>);

struct GlobalEngine {
    engine: Engine,
    history_read: bool,
    save: Task<()>,
}

impl Global for GlobalEngine {}

/// Without this the words are kept in memory only, as in tests.
pub(crate) fn init(cx: &mut App) {
    let engine = Engine(Arc::new(Mutex::new(Loaded {
        path: Some(paths::data_dir().join(SNAPSHOT)),
        spell: predictive_text::system_spell_checker(),
        predictor: None,
    })));
    set_engine(engine, cx);
    cx.on_action(|_: &ClearLearnedWords, cx| {
        let engine = engine_of(cx);
        cx.background_spawn(async move {
            if let Some(predictor) = engine.0.lock().predictor() {
                predictor.clear().log_err();
            }
        })
        .detach();
    });
    cx.on_app_quit(|cx| {
        let engine = engine_of(cx);
        cx.background_spawn(async move { engine.save() })
    })
    .detach();
}

#[cfg(test)]
pub(crate) fn use_spell_checker(spell: Arc<dyn SpellChecker>, cx: &mut App) {
    engine_of(cx).set_spell_checker(spell);
}

fn set_engine(engine: Engine, cx: &mut App) {
    cx.set_global(GlobalEngine {
        engine,
        history_read: false,
        save: Task::ready(()),
    });
}

pub(super) fn engine_of(cx: &mut App) -> Engine {
    if !cx.has_global::<GlobalEngine>() {
        set_engine(Engine::default(), cx);
    }
    cx.global::<GlobalEngine>().engine.clone()
}

pub(super) fn is_enabled(cx: &App) -> bool {
    // Threads are tested without settings, where nothing is to be learned.
    WorkspaceSettings::try_get(cx).is_some_and(|settings| settings.agents_window_predictive_typing)
}

impl Engine {
    pub(super) fn suggest(&self, before: &str, after: &str) -> Vec<Suggestion> {
        match self.0.lock().predictor() {
            Some(predictor) => predictor.suggest(before, after),
            None => Vec::new(),
        }
    }

    /// For the main thread, which never waits: nothing while the engine loads or learns.
    pub(super) fn suggest_at_once(
        &self,
        before: &str,
        after: &str,
    ) -> Option<(Vec<Suggestion>, bool)> {
        let mut loaded = self.0.try_lock()?;
        Some(loaded.predictor.as_mut()?.suggest_at_once(before, after))
    }

    #[cfg(test)]
    fn set_spell_checker(&self, spell: Arc<dyn SpellChecker>) {
        self.0.lock().spell = Some(spell);
    }

    pub(super) fn forget(&self, word: &str) {
        if let Some(predictor) = self.0.lock().predictor() {
            predictor.forget(word);
        }
        self.save();
    }

    fn save(&self) {
        if let Some(predictor) = self.0.lock().predictor.as_mut() {
            predictor.save().log_err();
        }
    }
}

/// Learns from a prompt that is being sent, whichever agent gets it.
pub(crate) fn learn(prompt: &str, cx: &mut App) {
    if !is_enabled(cx) {
        return;
    }
    let engine = engine_of(cx);
    let prompt = prompt.to_owned();
    let learned = cx.background_spawn({
        let engine = engine.clone();
        async move {
            if let Some(predictor) = engine.0.lock().predictor() {
                predictor.learn(&prompt);
            }
        }
    });
    let save = cx.spawn(async move |cx| {
        learned.await;
        cx.background_executor().timer(SAVE_DELAY).await;
        cx.background_spawn(async move { engine.save() }).await;
    });
    cx.update_global::<GlobalEngine, _>(|global, _| global.save = save);
}

/// The first time, when nothing has been learned: learns the prompts of the stored sessions.
pub(super) fn learn_stored_history(cx: &mut App) {
    let engine = engine_of(cx);
    if !is_enabled(cx) || cx.global::<GlobalEngine>().history_read {
        return;
    }
    cx.update_global::<GlobalEngine, _>(|global, _| global.history_read = true);
    let stored = ThreadStore::global(cx).read(cx).transcripts(cx);
    cx.background_spawn(async move {
        let is_new = engine
            .0
            .lock()
            .predictor()
            .is_some_and(|predictor| predictor.is_empty());
        if !is_new {
            return anyhow::Ok(());
        }
        for (_, tail) in stored.await? {
            let Some(tail) = TranscriptTail::decode(&tail).log_err() else {
                continue;
            };
            // Locked for each conversation, so that typing is not kept waiting.
            if let Some(predictor) = engine.0.lock().predictor() {
                for prompt in tail.prompts() {
                    predictor.learn(prompt);
                }
            }
        }
        engine.save();
        anyhow::Ok(())
    })
    .detach_and_log_err(cx);
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    /// Answers only when it is told to.
    struct SlowSpellChecker {
        asked: mpsc::Sender<()>,
        answer: Mutex<mpsc::Receiver<()>>,
    }

    impl SpellChecker for SlowSpellChecker {
        fn correction(&self, _: &str, _: &str) -> Option<String> {
            self.asked.send(()).expect("the test waits");
            self.answer.lock().recv().expect("the test answers");
            None
        }

        fn completions(&self, _: &str, _: &str) -> Vec<String> {
            Vec::new()
        }
    }

    #[test]
    fn a_slow_spell_checker_does_not_hold_back_the_next_offer() {
        let (asked, was_asked) = mpsc::channel();
        let (answer, answered) = mpsc::channel();
        let engine = Engine::default();
        engine.set_spell_checker(Arc::new(SlowSpellChecker {
            asked,
            answer: Mutex::new(answered),
        }));
        if let Some(predictor) = engine.0.lock().predictor() {
            predictor.learn("please refactor the parser");
            predictor.learn("please refactor the parser");
        }

        let slow = std::thread::spawn({
            let engine = engine.clone();
            move || engine.suggest("we recieve ", "")
        });
        was_asked.recv().expect("the spell checker is asked");
        let offered = engine.suggest_at_once("please refa", "");
        answer.send(()).expect("the spell checker waits");
        slow.join().expect("the slow question ends");

        let first = offered.and_then(|(offers, _)| offers.into_iter().next());
        assert_eq!(first.map(|offer| offer.insert).as_deref(), Some("ctor"));
    }
}
