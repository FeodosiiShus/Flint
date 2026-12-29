use super::*;

#[test]
fn a_file_without_compared_lines_says_why() {
    for (lines, new_text, state, note) in [
        (vec![], "", DiffState::Ready, Some("Empty file")),
        (vec![], "", DiffState::Pending, Some("Comparing…")),
        (
            vec![],
            "text",
            DiffState::TooLarge,
            Some("Too large to compare line by line"),
        ),
        (
            vec![DiffLine::Hunk("Binary file".to_string())],
            "",
            DiffState::Ready,
            Some("Binary file"),
        ),
        (
            vec![DiffLine::Hunk("@@ -1 +1 @@".to_string())],
            "text",
            DiffState::Ready,
            None,
        ),
    ] {
        let change = ChangedFile {
            diff: Arc::new(FileDiff {
                path: PathBuf::from("file"),
                old_text: None,
                new_text: new_text.to_string(),
            }),
            lines: lines.into(),
            added: 0,
            removed: 0,
            version: 1,
            state,
            renamed_from: None,
        };
        assert_eq!(note_of(&change).as_deref(), note, "{new_text:?}");
    }
}
