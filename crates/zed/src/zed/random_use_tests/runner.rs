use std::{
    any::Any,
    collections::BTreeSet,
    panic::{self, AssertUnwindSafe},
    time::{Duration, Instant},
};

use fs::{Fs as _, RemoveOptions};
use gpui::{TestAppContext, TestDispatcher};
use workspace::{OpenOptions, open_paths};

use super::{
    ClosingKind, Move, OtherPrograms, RESTARTS_WITHOUT_LOSS, Reason, STEPS_PER_RUN, STORED_AFTER,
    Step, Stored, TIME_TO_LOOK_FOR_MORE_FAILURES, TIME_TO_SHORTEN, Tally, Usage,
    answers_that_change_nothing, marks, random_moves, workspace_windows,
};

impl<'a> Usage<'a> {
    /// Files and the database stay as they are at this moment. Whatever the ended app would still
    /// do is thrown away.
    pub(super) async fn end_and_launch(&mut self, crashed: bool) -> Result<(), String> {
        self.quitting = None;
        // A project that was about to close may already have left the session. Its text is stored
        // and comes back with the project.
        let closing_projects = self
            .closing
            .take()
            .filter(|closing| closing.kind != ClosingKind::Tabs)
            .map(|closing| {
                self.tabs()
                    .into_iter()
                    .filter(|tab| closing.items.contains(&tab.item) && !tab.roots.is_empty())
                    .map(|tab| (tab.roots, marks(&tab.text)))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for tab in &mut self.last_tabs {
            tab.roots.clear();
        }
        let ended_at = self.now();
        let files = self.files();
        let database = db::AppDatabase::test_new();
        let source = self.cx.read(|cx| db::AppDatabase::global(cx).clone());
        database
            .0
            .write(move |destination| source.backup_main(destination))
            .await
            .map_err(|error| format!("copying the database: {error:#}"))?;

        let fs = self.app_state.fs.as_fake();
        fs.clear_buffered_events();
        while self.asks() {
            if self.cx.did_prompt_for_new_path() {
                self.cx.simulate_new_path_selection(|_| None);
            } else {
                self.answer_prompt(answers_that_change_nothing);
            }
        }
        for window in workspace_windows(self.cx) {
            window
                .update(self.cx, |_, window, _| window.remove_window())
                .ok();
        }
        self.cx.run_until_parked();
        while self.asks() {
            if self.cx.did_prompt_for_new_path() {
                self.cx.simulate_new_path_selection(|_| None);
            } else {
                self.answer_prompt(answers_that_change_nothing);
            }
            self.cx.run_until_parked();
        }
        let files_after = self.files();
        for path in files_after.keys() {
            if !files.contains_key(path) {
                fs.remove_file(path, RemoveOptions::default())
                    .await
                    .map_err(|error| error.to_string())?;
            }
        }
        for (path, text) in &files {
            if files_after.get(path) != Some(text) {
                if let Some(folder) = path.parent() {
                    self.app_state
                        .fs
                        .create_dir(folder)
                        .await
                        .map_err(|error| error.to_string())?;
                }
                fs.insert_file(path, text.clone().into_bytes()).await;
            }
        }
        fs.unpause_events_and_flush();
        self.file_events_are_delayed = false;

        self.cx.update(|cx| {
            cx.set_global(database);
            self.app_state.session.update(cx, |app_session, _| {
                let last_session = app_session.id().to_string();
                app_session.replace_session_for_test(session::Session::test_with_old_session(
                    last_session,
                ));
            });
        });
        crate::restore_or_create_workspace(self.app_state.clone(), &mut self.cx.to_async())
            .await
            .map_err(|error| format!("restoring the windows: {error:#}"))?;
        self.cx.run_until_parked();

        let seen = self.seen_marks();
        let on_disk = self.marks_on_disk();
        self.tally.restored += self
            .alive
            .keys()
            .filter(|mark| seen.contains(*mark) && !on_disk.contains(*mark))
            .count();
        for stored in self.stored.values_mut() {
            stored.returns_at_launch = false;
        }
        if crashed {
            let not_stored_yet = self
                .alive
                .iter()
                .filter(|(mark, typed_at)| {
                    !seen.contains(*mark)
                        && !self.stored.contains_key(*mark)
                        && ended_at.duration_since(**typed_at) < STORED_AFTER
                })
                .map(|(mark, _)| mark.clone())
                .collect::<Vec<_>>();
            self.give_up(Reason::TypedJustBeforeCrash, not_stored_yet);
        }
        for (roots, marks) in closing_projects {
            for mark in marks.difference(&seen) {
                if self.alive.contains_key(mark) {
                    self.stored.entry(mark.clone()).or_insert_with(|| Stored {
                        roots: roots.clone(),
                        returns_at_launch: false,
                    });
                }
            }
        }
        for mark in &seen {
            self.stored.remove(mark);
        }
        self.stored.retain(|_, stored| !stored.roots.is_empty());
        Ok(())
    }

    /// Everything that is alive has to outlive some restarts, and what was stored with a closed
    /// project has to come back with it.
    async fn finish(&mut self) -> Result<(), String> {
        self.log.push("the end".into());
        while self.asks() {
            if self.cx.did_prompt_for_new_path() {
                self.cx.simulate_new_path_selection(|_| None);
            } else {
                self.answer_prompt(answers_that_change_nothing);
            }
            self.settle(None).await?;
        }
        self.app_state.fs.as_fake().unpause_events_and_flush();
        self.file_events_are_delayed = false;
        for _ in 0..RESTARTS_WITHOUT_LOSS {
            self.cx.executor().advance_clock(STORED_AFTER);
            self.settle(None).await?;
            self.cx.executor().advance_clock(STORED_AFTER);
            self.settle(None).await?;
            self.check(false)?;
            self.log.push("the last restarts".into());
            self.end_and_launch(true).await?;
            self.check(false)?;
        }
        let closed_projects = self
            .stored
            .values()
            .map(|stored| stored.roots.clone())
            .collect::<BTreeSet<_>>();
        for roots in closed_projects {
            self.log.push(format!("open {roots:?} again"));
            let app_state = self.app_state.clone();
            self.cx
                .update(|cx| open_paths(&roots, app_state, OpenOptions::default(), cx))
                .await
                .map_err(|error| format!("opening {roots:?} again: {error:#}"))?;
            self.settle(None).await?;
        }
        self.cx.executor().advance_clock(Duration::from_secs(1));
        self.settle(None).await?;
        self.check(true)?;
        self.tally.alive_at_the_end = self.alive.len();
        Ok(())
    }
}

struct Failure {
    message: String,
    log: Vec<String>,
}

fn panic_message(payload: Box<dyn Any + Send>) -> String {
    match payload.downcast::<String>() {
        Ok(message) => *message,
        Err(payload) => payload
            .downcast_ref::<&str>()
            .map_or_else(|| "a panic".to_string(), |message| message.to_string()),
    }
}

fn panic_summary(payload: Box<dyn Any + Send>) -> String {
    let message = panic_message(payload);
    let message = message.split("Stack backtrace").next().unwrap_or_default();
    format!("panicked: {}", message.trim_end())
}

fn replay(seed: u64, moves: &[Move]) -> Result<(Tally, Vec<String>), Failure> {
    let log = std::sync::Mutex::new(Vec::new());
    let dispatcher = TestDispatcher::new(seed);
    let mut cx = TestAppContext::build(dispatcher.clone(), None);
    let executor = cx.foreground_executor().clone();
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        executor.block_test(async {
            let mut usage = Usage::start(seed, &mut cx).await;
            let result: Result<Tally, String> = async {
                for Move {
                    step,
                    choice,
                    ticks,
                } in moves
                {
                    usage.perform(*step, *choice).await?;
                    usage.settle(*ticks).await?;
                    let waited = matches!(step, Step::Wait(milliseconds) if *milliseconds >= 600);
                    usage.check(waited && ticks.is_none())?;
                    *log.lock().expect("no other thread logs") = usage.log.clone();
                }
                usage.finish().await?;
                Ok(usage.tally.clone())
            }
            .await;
            *log.lock().expect("no other thread logs") = usage.log.clone();
            result
        })
    }));
    let cleanup = panic::catch_unwind(AssertUnwindSafe(|| {
        cx.run_until_parked();
        cx.update(|cx| {
            cx.background_executor().forbid_parking();
            cx.quit();
        });
        cx.run_until_parked();
    }));
    drop(cx);
    dispatcher.drain_tasks();
    let log = log.into_inner().unwrap_or_default();
    let cleanup_message = match cleanup {
        Ok(()) => None,
        Err(payload) => Some(format!("cleanup {}", panic_summary(payload))),
    };
    let message = match result {
        Ok(Ok(tally)) => match cleanup_message {
            None => return Ok((tally, log)),
            Some(cleanup_message) => cleanup_message,
        },
        Ok(Err(mut message)) => {
            if let Some(cleanup_message) = cleanup_message {
                message.push_str(&format!("\n{cleanup_message}"));
            }
            message
        }
        Err(payload) => {
            let mut message = panic_summary(payload);
            if let Some(cleanup_message) = cleanup_message {
                message.push_str(&format!("\n{cleanup_message}"));
            }
            message
        }
    };
    Err(Failure { message, log })
}

/// Leaves out steps as long as the app still fails.
fn shorten(seed: u64, mut moves: Vec<Move>, mut failure: Failure) -> (Vec<Move>, Failure) {
    let started = Instant::now();
    let mut size = moves.len().div_ceil(2);
    while size > 0 {
        let mut start = 0;
        while start < moves.len() {
            if started.elapsed() > TIME_TO_SHORTEN {
                return (moves, failure);
            }
            let mut fewer = moves.clone();
            fewer.drain(start..(start + size).min(moves.len()));
            match replay(seed, &fewer) {
                Err(shorter) => {
                    moves = fewer;
                    failure = shorter;
                }
                Ok(_) => start += size,
            }
        }
        size /= 2;
    }
    (moves, failure)
}

fn use_at_random(seed: u64, other_programs: OtherPrograms) -> Result<Tally, String> {
    let moves = random_moves(seed, STEPS_PER_RUN, other_programs);
    let failure = match replay(seed, &moves) {
        Ok((tally, log)) => {
            eprintln!("{}", log.join("\n"));
            return Ok(tally);
        }
        Err(failure) => failure,
    };
    let first_message = failure.message.clone();
    let (moves, failure) = shorten(seed, moves, failure);
    Err(format!(
        "seed {seed}: {}\nWithout shortening: {first_message}\n\nWhat happened:\n{}\n\nSteps:\n{}",
        failure.message,
        failure.log.join("\n"),
        moves
            .iter()
            .map(|step| format!("{step:?},"))
            .collect::<Vec<_>>()
            .join("\n"),
    ))
}

pub(super) fn use_with_seeds(count: u64, other_programs: OtherPrograms) {
    let (seeds, _) = gpui::calculate_seeds(count, &[]);
    use_with(seeds, other_programs);
}

fn use_with(seeds: impl IntoIterator<Item = u64>, other_programs: OtherPrograms) {
    let started = Instant::now();
    let mut tally = Tally::default();
    let mut failures = Vec::new();
    let mut finished = 0;
    for seed in seeds {
        match use_at_random(seed, other_programs) {
            Ok(seed_tally) => tally.add(seed_tally),
            Err(failure) => failures.push(failure),
        }
        finished += 1;
        if !failures.is_empty() && started.elapsed() > TIME_TO_LOOK_FOR_MORE_FAILURES {
            break;
        }
    }
    assert!(finished > 0, "no seed was run");
    let summary = format!("{finished} seeds in {:?}: {tally:#?}", started.elapsed());
    eprintln!("{summary}");
    assert!(
        failures.is_empty(),
        "{}\n\n{summary}",
        failures.join("\n\n--------\n\n")
    );
}
