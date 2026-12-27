//! How a file is mentioned in a message.

use super::*;

pub(super) fn mentioned_path<'a>(path: &'a Path, directory: Option<&Path>) -> Cow<'a, str> {
    directory
        .and_then(|directory| path.strip_prefix(directory).ok())
        .filter(|relative| !relative.as_os_str().is_empty())
        .unwrap_or(path)
        .to_string_lossy()
}

pub(super) fn mention_needs_space(preceding: &str, written: &str) -> bool {
    written.starts_with('@')
        && preceding
            .chars()
            .next_back()
            .is_some_and(|character| !character.is_whitespace())
}
