//! An answer is text, so the files that come with it are named below what was typed.

use std::path::PathBuf;

/// `text`, then each of `paths` on a line of its own.
pub(crate) fn with_paths(text: &str, paths: &[PathBuf]) -> String {
    let text = if paths.is_empty() {
        text
    } else {
        text.trim_end()
    };
    let mut lines = Vec::new();
    if !text.is_empty() {
        lines.push(text.to_string());
    }
    lines.extend(paths.iter().map(|path| path.to_string_lossy().into_owned()));
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::with_paths;
    use std::path::PathBuf;

    #[test]
    fn paths_stand_below_the_text() {
        let paths = [PathBuf::from("/a b/notes.txt"), PathBuf::from("/log.zip")];
        assert_eq!(with_paths("see ", &paths), "see\n/a b/notes.txt\n/log.zip");
    }

    #[test]
    fn paths_alone_are_an_answer() {
        assert_eq!(with_paths("", &[PathBuf::from("/log.zip")]), "/log.zip");
    }

    #[test]
    fn text_without_files_is_left_as_typed() {
        assert_eq!(with_paths(" as typed ", &[]), " as typed ");
    }
}
