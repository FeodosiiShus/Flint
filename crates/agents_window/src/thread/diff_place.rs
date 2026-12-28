//! Where the texts of a diff lie in their file.

use super::*;

/// Known from the moment the lines of a diff are worked out, so drawing it never has to search
/// the text for them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SourcePlace {
    /// The lines of the file before the text, which the hunk headers count.
    pub(crate) lines_before: usize,
    /// The lines of the text that unchanged ones are read from.
    pub(crate) line_count: usize,
}

impl SourcePlace {
    /// `None` if the hunks have no line numbers.
    pub(crate) fn of(file: &FileDiff, lines_before: Option<usize>) -> Option<Self> {
        let source = match file.new_text.is_empty() {
            false => file.new_text.as_str(),
            true => file.old_text.as_deref().unwrap_or_default(),
        };
        lines_before.map(|lines_before| Self {
            lines_before,
            line_count: source.lines().count(),
        })
    }

    /// The place once the headers of `computed` are replaced by those of `stored`.
    pub(super) fn moved(self, computed: &[DiffLine], stored: &[DiffLine]) -> Option<Self> {
        let first = |lines: &[DiffLine]| {
            let header = lines
                .iter()
                .position(|line| matches!(line, DiffLine::Hunk(_)))?;
            Some(hunk_place(lines.get(header..)?).1)
        };
        let lines_before = (self.lines_before + first(stored)?).checked_sub(first(computed)?)?;
        Some(Self {
            lines_before,
            ..self
        })
    }
}

fn lines_before_excerpt(text: &str, old_text: &str, new_text: &str) -> Option<usize> {
    let written = only_place(text, new_text)
        .filter(|_| !text.contains(old_text) || new_text.contains(old_text));
    let place = written.or_else(|| {
        only_place(text, old_text)
            .filter(|_| !text.contains(new_text) || old_text.contains(new_text))
    })?;
    Some(text.get(..place)?.matches('\n').count())
}

async fn lines_before_in_file(
    fs: Option<&dyn Fs>,
    path: &Path,
    old_text: &str,
    new_text: &str,
) -> Option<usize> {
    let fs = fs?;
    let metadata = fs.metadata(path).await.log_err()??;
    if metadata.is_dir || metadata.len > MAX_DIFF_BYTES as u64 {
        return None;
    }
    let text = fs.load(path).await.log_err()?;
    lines_before_excerpt(&text, old_text, new_text).or_else(|| {
        lines_before_excerpt(
            &as_claude_shows(&text),
            &as_claude_shows(old_text),
            &as_claude_shows(new_text),
        )
    })
}

pub(super) async fn placed_diffs(
    files: Vec<(Arc<FileDiff>, Option<u32>)>,
    excerpt_source: Option<(Option<Arc<dyn Fs>>, PathBuf)>,
) -> Vec<ComputedDiff> {
    let mut diffs = Vec::with_capacity(files.len());
    for (file, line) in files {
        let lines_before = match (&excerpt_source, file.old_text.as_deref()) {
            (Some((fs, directory)), Some(old_text)) if !old_text.is_empty() => {
                let path = directory.join(&file.path);
                lines_before_in_file(fs.as_deref(), &path, old_text, &file.new_text)
                    .await
                    .or_else(|| usize::try_from(line?.saturating_sub(1)).ok())
            }
            _ => Some(0),
        };
        diffs.push(ComputedDiff::placed(file, lines_before));
    }
    diffs
}
