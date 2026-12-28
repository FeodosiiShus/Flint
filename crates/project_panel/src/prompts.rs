use crate::ProjectPanel;

pub(crate) struct RemovalPrompt {
    pub(crate) message: String,
    pub(crate) detail: Option<String>,
    pub(crate) detail_has_code_block: bool,
    pub(crate) confirmation_label: &'static str,
}

impl RemovalPrompt {
    pub(crate) fn shown_detail(&self, cx: &gpui::App) -> Option<String> {
        let detail = self.detail.as_deref()?;
        if !self.detail_has_code_block {
            return Some(detail.to_string());
        }
        let (code, after) = detail
            .split_once("\n\n")
            .map_or((detail, None), |(code, after)| (code, Some(after)));
        Some(workspace::prompt_detail::code_block(
            "text", code, after, cx,
        ))
    }
}

pub(crate) enum RemovalKind {
    Trash,
    Delete,
}

impl ProjectPanel {
    /// Builds the confirmation prompt shared by direct removal and undo/redo.
    ///
    /// The `names` slice must contain every path being removed, and this
    /// function will apply display truncation. The
    /// `dirty_buffers` parameter should be the number of those paths that have
    /// unsaved changes.
    pub(crate) fn build_removal_prompt<S>(
        kind: RemovalKind,
        names: &[S],
        dirty_buffers: usize,
    ) -> RemovalPrompt
    where
        S: AsRef<str>,
    {
        let (message_start, confirmation_label, closing_sentence) = match kind {
            RemovalKind::Trash => ("Do you want to trash", "Trash", None),
            RemovalKind::Delete => (
                "Are you sure you want to permanently delete",
                "Delete",
                Some("This cannot be undone."),
            ),
        };

        let message = match names {
            [name] => format!("{message_start} “{}”?", name.as_ref()),
            _ => format!("{message_start} the following {} files?", names.len()),
        };

        let mut detail_sections = Vec::new();
        if names.len() > 1 {
            const CUTOFF_POINT: usize = 10;
            let mut listed_names = names
                .iter()
                .take(CUTOFF_POINT)
                .map(|name| name.as_ref().to_string())
                .collect::<Vec<_>>();
            let omitted_count = names.len().saturating_sub(CUTOFF_POINT);
            if omitted_count == 1 {
                listed_names.push(".. 1 file not shown".into());
            } else if omitted_count > 1 {
                listed_names.push(format!(".. {omitted_count} files not shown"));
            }
            detail_sections.push(listed_names.join("\n"));
        }
        if let Some(sentence) = closing_sentence {
            detail_sections.push(sentence.to_string());
        }
        match dirty_buffers {
            0 => {}
            1 if names.len() == 1 => {
                detail_sections.push("It has unsaved changes, which will be lost.".into());
            }
            1 => {
                detail_sections.push("1 of these has unsaved changes, which will be lost.".into());
            }
            dirty_buffers => {
                detail_sections.push(format!(
                    "{dirty_buffers} of these have unsaved changes, which will be lost."
                ));
            }
        }

        RemovalPrompt {
            message,
            detail: (!detail_sections.is_empty()).then(|| detail_sections.join("\n\n")),
            detail_has_code_block: names.len() > 1,
            confirmation_label,
        }
    }
}
