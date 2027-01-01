use gpui::{EntityId, SharedString};

/// Why a commit failed, shown in the dialog until the next attempt starts.
#[derive(Clone)]
pub(super) struct CommitError {
    message: SharedString,
    output: Option<SharedString>,
}

impl CommitError {
    pub(super) fn message(&self) -> &SharedString {
        &self.message
    }

    pub(super) fn output(&self) -> SharedString {
        self.output.clone().unwrap_or_else(|| self.message.clone())
    }
}

/// A batch commit for one repository. The repository stays after answering,
/// so the closing dialog keeps its batch appearance until it is dropped; only
/// the sender goes away once it has answered.
struct BatchCommit {
    repository: EntityId,
    completion: Option<futures::channel::oneshot::Sender<anyhow::Result<()>>>,
}

/// How far the commit itself is. A batch answer exists only while the dialog
/// has not given it away, so a committing dialog cannot show an old error and
/// a failed one cannot look like it is still working.
enum CommitPhase {
    Idle {
        batch: Option<BatchCommit>,
    },
    Committing {
        batch: Option<BatchCommit>,
    },
    Failed {
        batch: Option<BatchCommit>,
        error: CommitError,
    },
}

/// The commit's state and, for a batch commit, the caller waiting on it.
pub(super) struct CommitProgress {
    phase: CommitPhase,
    dismissed: bool,
}

impl CommitProgress {
    pub(super) fn new() -> Self {
        Self {
            phase: CommitPhase::Idle { batch: None },
            dismissed: false,
        }
    }

    pub(super) fn is_committing(&self) -> bool {
        matches!(self.phase, CommitPhase::Committing { .. })
    }

    pub(super) fn is_batch(&self) -> bool {
        self.batch().is_some()
    }

    pub(super) fn error(&self) -> Option<&CommitError> {
        match &self.phase {
            CommitPhase::Failed { error, .. } => Some(error),
            CommitPhase::Idle { .. } | CommitPhase::Committing { .. } => None,
        }
    }

    pub(super) fn is_dismissed(&self) -> bool {
        self.dismissed
    }

    pub(super) fn mark_dismissed(&mut self) {
        self.dismissed = true;
    }

    pub(super) fn set_batch(
        &mut self,
        repository: EntityId,
        completion: futures::channel::oneshot::Sender<anyhow::Result<()>>,
    ) {
        let batch = match &mut self.phase {
            CommitPhase::Idle { batch }
            | CommitPhase::Committing { batch }
            | CommitPhase::Failed { batch, .. } => batch,
        };
        *batch = Some(BatchCommit {
            repository,
            completion: Some(completion),
        });
    }

    /// Starts (or retries) the commit. Any error from an earlier attempt is
    /// gone from the moment the new attempt starts.
    pub(super) fn begin_commit(&mut self) {
        let batch = self.take_batch();
        self.phase = CommitPhase::Committing { batch };
    }

    pub(super) fn fail(&mut self, message: SharedString, output: Option<SharedString>) {
        let batch = self.take_batch();
        self.phase = CommitPhase::Failed {
            batch,
            error: CommitError { message, output },
        };
    }

    /// Answers the batch caller, if any, exactly once and goes back to idle.
    /// The batch's repository is kept, so the dialog that is closing keeps its
    /// batch appearance until the entity is dropped.
    pub(super) fn answer_and_reset(&mut self, result: anyhow::Result<()>) {
        if let Some(completion) = self.batch_mut().and_then(|batch| batch.completion.take())
            && completion.send(result).is_err()
        {
            log::debug!("batch commit completion receiver was dropped");
        }
        let batch = self.take_batch();
        self.phase = CommitPhase::Idle { batch };
        self.dismissed = false;
    }

    /// Closing the dialog answers the batch by dropping its sender, unless a
    /// commit is still running and has to answer it itself. The batch's
    /// repository is kept, so the closing dialog keeps its batch appearance.
    pub(super) fn drop_batch_on_dismiss(&mut self) {
        if !self.is_committing()
            && let Some(batch) = self.batch_mut()
        {
            drop(batch.completion.take());
        }
    }

    pub(super) fn batch_repository(&self) -> Option<EntityId> {
        self.batch().map(|batch| batch.repository)
    }

    fn batch(&self) -> Option<&BatchCommit> {
        match &self.phase {
            CommitPhase::Idle { batch }
            | CommitPhase::Committing { batch }
            | CommitPhase::Failed { batch, .. } => batch.as_ref(),
        }
    }

    fn batch_mut(&mut self) -> Option<&mut BatchCommit> {
        match &mut self.phase {
            CommitPhase::Idle { batch }
            | CommitPhase::Committing { batch }
            | CommitPhase::Failed { batch, .. } => batch.as_mut(),
        }
    }

    fn take_batch(&mut self) -> Option<BatchCommit> {
        match &mut self.phase {
            CommitPhase::Idle { batch }
            | CommitPhase::Committing { batch }
            | CommitPhase::Failed { batch, .. } => batch.take(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::CommitProgress;
    use gpui::SharedString;

    #[test]
    fn an_idle_dialog_is_not_committing_and_has_no_error() {
        let progress = CommitProgress::new();
        assert!(!progress.is_committing());
        assert!(!progress.is_batch());
        assert!(progress.error().is_none());
        assert!(!progress.is_dismissed());
    }

    #[test]
    fn starting_a_commit_clears_the_previous_error() {
        let mut progress = CommitProgress::new();
        progress.begin_commit();
        assert!(progress.is_committing());
        assert!(progress.error().is_none());

        progress.fail("refused".into(), None);
        let error = progress.error().expect("the failure is shown");
        assert_eq!(error.message(), &SharedString::from("refused"));
        assert_eq!(error.output(), SharedString::from("refused"));
        assert!(!progress.is_committing());

        progress.begin_commit();
        assert!(progress.is_committing());
        assert!(progress.error().is_none(), "a retry shows no old error");
    }

    #[test]
    fn answering_resets_to_an_idle_dialog_without_an_error() {
        let mut progress = CommitProgress::new();
        progress.mark_dismissed();
        progress.begin_commit();
        progress.fail("refused".into(), Some("refused output".into()));
        let error = progress.error().expect("the failure is shown");
        assert_eq!(error.output(), SharedString::from("refused output"));

        progress.answer_and_reset(Ok(()));
        assert!(!progress.is_committing());
        assert!(progress.error().is_none());
        assert!(!progress.is_dismissed());
        assert!(!progress.is_batch());
    }

    #[test]
    fn a_batch_dialog_keeps_its_batch_appearance_after_answering() {
        let repository = gpui::EntityId::from(7);
        let (sender, mut receiver) = futures::channel::oneshot::channel::<anyhow::Result<()>>();
        let mut progress = CommitProgress::new();
        progress.set_batch(repository, sender);
        assert!(progress.is_batch());

        progress.answer_and_reset(Ok(()));
        assert!(
            progress.is_batch(),
            "the closing dialog still looks like a batch dialog"
        );
        assert_eq!(progress.batch_repository(), Some(repository));
        assert!(
            matches!(receiver.try_recv(), Ok(Some(Ok(())))),
            "the batch is answered with success"
        );
        // Answering again has no sender left to send on.
        progress.answer_and_reset(Ok(()));
        assert!(progress.is_batch());
        assert!(receiver.try_recv().is_err(), "answered exactly once");

        let (sender, mut receiver) = futures::channel::oneshot::channel::<anyhow::Result<()>>();
        let mut progress = CommitProgress::new();
        progress.set_batch(repository, sender);
        progress.drop_batch_on_dismiss();
        assert!(
            progress.is_batch(),
            "dismissing a batch dialog keeps its appearance"
        );
        assert!(
            matches!(
                receiver.try_recv(),
                Err(futures::channel::oneshot::Canceled)
            ),
            "dismissing drops the sender"
        );
    }

    #[test]
    fn dropping_the_batch_of_a_non_committing_dialog_is_harmless() {
        let mut progress = CommitProgress::new();
        progress.drop_batch_on_dismiss();
        progress.begin_commit();
        progress.drop_batch_on_dismiss();
        assert!(
            progress.is_committing(),
            "a running commit keeps its state until it answers"
        );
    }
}
