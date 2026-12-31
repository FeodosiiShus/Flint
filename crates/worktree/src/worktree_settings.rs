use std::{path::Path, sync::Arc};

use collections::HashMap;
use gpui::{App, Global};
use settings::{RegisterSetting, ScanSymlinksSetting, Settings, SettingsLocation};
use util::{
    paths::{PathMatcher, PathStyle},
    rel_path::RelPath,
};

#[derive(Clone, PartialEq, Eq, RegisterSetting)]
pub struct WorktreeSettings {
    /// Whether to prevent this project from being shared in public channels.
    pub prevent_sharing_in_public_channels: bool,
    pub file_scan_exclusions: PathMatcher,
    pub file_scan_inclusions: PathMatcher,
    pub excluded_directories: PathMatcher,
    /// This field contains all ancestors of the `file_scan_inclusions`. It's used to
    /// determine whether to terminate worktree scanning for a given dir.
    pub parent_dir_scan_inclusions: PathMatcher,
    pub scan_symlinks: ScanSymlinksSetting,
    pub file_scan_depth: Option<u32>,
    pub private_files: PathMatcher,
    pub hidden_files: PathMatcher,
    pub read_only_files: PathMatcher,
}

/// The directories excluded with "Mark Directory As > Excluded", by worktree root. Flint keeps
/// them in its own data instead of the project's files, so marking a directory never adds a
/// settings file to the repository.
#[derive(Default)]
pub struct IdeExcludedDirectories(HashMap<Arc<Path>, Vec<String>>);

impl Global for IdeExcludedDirectories {}

impl IdeExcludedDirectories {
    pub fn for_worktree(&self, root: &Path) -> &[String] {
        self.0.get(root).map_or(&[], Vec::as_slice)
    }

    pub fn set_for_worktree(&mut self, root: Arc<Path>, directories: Vec<String>) {
        if directories.is_empty() {
            self.0.remove(&root);
        } else {
            self.0.insert(root, directories);
        }
    }
}

impl WorktreeSettings {
    /// The settings of the local worktree rooted at `root`, with its IDE-excluded directories.
    pub fn for_local_worktree(location: SettingsLocation, root: &Path, cx: &App) -> Self {
        let settings = Self::get(Some(location), cx).clone();
        match cx.try_global::<IdeExcludedDirectories>() {
            Some(excluded) if !excluded.for_worktree(root).is_empty() => {
                settings.with_excluded_directories(excluded.for_worktree(root))
            }
            _ => settings,
        }
    }

    pub fn with_excluded_directories(mut self, directories: &[String]) -> Self {
        let directories = self
            .excluded_directories
            .sources()
            .map(str::to_string)
            .chain(directories.iter().cloned())
            .collect();
        self.excluded_directories = valid_path_matchers(directories, "excluded_directories");
        self
    }

    pub fn is_path_private(&self, path: &RelPath) -> bool {
        path.ancestors()
            .any(|ancestor| self.private_files.is_match(ancestor))
    }

    /// Whether the worktree skips `path` entirely: it matches `file_scan_exclusions`, or it lies
    /// inside one of the `excluded_directories`.
    pub fn is_path_excluded(&self, path: &RelPath) -> bool {
        path.ancestors()
            .any(|ancestor| self.file_scan_exclusions.is_match(ancestor))
            || self.is_path_in_excluded_directory(path)
    }

    /// [`Self::is_path_excluded`] for a child of a directory that is itself not excluded, as the
    /// scanner finds children: the directories above the child were checked already, so only
    /// the child's own path can exclude it. Checking each ancestor again matched every file of a
    /// deep tree against the patterns once per directory above it.
    pub fn is_child_of_included_directory_excluded(&self, child_path: &RelPath) -> bool {
        self.file_scan_exclusions.is_match(child_path)
    }

    /// Whether `path` lies inside one of the `excluded_directories`.
    pub fn is_path_in_excluded_directory(&self, path: &RelPath) -> bool {
        path.ancestors()
            .skip(1)
            .any(|ancestor| self.is_directory_excluded(ancestor))
    }

    /// Whether `path` is one of the `excluded_directories`, which stay in the tree without their
    /// contents.
    pub fn is_directory_excluded(&self, path: &RelPath) -> bool {
        // Checked for every scanned path, so skip the matcher's allocations when nothing is
        // excluded.
        !self.excluded_directories.is_empty()
            && !path.is_empty()
            && self.excluded_directories.is_match(path)
    }

    pub fn is_path_always_included(&self, path: &RelPath, is_dir: bool) -> bool {
        if is_dir {
            self.parent_dir_scan_inclusions.is_match(path)
        } else {
            self.file_scan_inclusions.is_match(path)
        }
    }

    pub fn is_path_hidden(&self, path: &RelPath) -> bool {
        path.ancestors()
            .any(|ancestor| self.hidden_files.is_match(ancestor))
    }

    pub fn is_path_read_only(&self, path: &RelPath) -> bool {
        self.read_only_files.is_match(path)
    }

    pub fn is_std_path_read_only(&self, path: &Path) -> bool {
        self.read_only_files.is_match_std_path(path)
    }
}

impl Settings for WorktreeSettings {
    fn from_settings(content: &settings::SettingsContent) -> Self {
        let worktree = content.project.worktree.clone();
        let file_scan_exclusions = worktree
            .file_scan_exclusions
            .expect("set in default.json")
            .0;
        let file_scan_inclusions = worktree
            .file_scan_inclusions
            .expect("set in default.json")
            .0;
        let excluded_directories = worktree.excluded_directories.unwrap_or_default().0;
        let private_files = worktree.private_files.expect("set in default.json").0;
        let hidden_files = worktree.hidden_files.expect("set in default.json").0;
        let read_only_files = worktree.read_only_files.unwrap_or_default().0;
        let scan_symlinks = worktree.scan_symlinks.expect("set in default.json");
        let (file_scan_inclusions, parent_dir_scan_inclusions) =
            file_scan_inclusion_matchers(file_scan_inclusions);

        Self {
            prevent_sharing_in_public_channels: worktree.prevent_sharing_in_public_channels,
            file_scan_exclusions: valid_path_matchers(file_scan_exclusions, "file_scan_exclusions"),
            excluded_directories: valid_path_matchers(excluded_directories, "excluded_directories"),
            parent_dir_scan_inclusions,
            file_scan_inclusions,
            private_files: valid_path_matchers(private_files, "private_files"),
            hidden_files: valid_path_matchers(hidden_files, "hidden_files"),
            read_only_files: valid_path_matchers(read_only_files, "read_only_files"),
            scan_symlinks,
            file_scan_depth: worktree.file_scan_depth.filter(|depth| *depth > 0),
        }
    }
}

fn valid_path_matchers(mut values: Vec<String>, context: &'static str) -> PathMatcher {
    values.sort();
    PathMatcher::new_lenient(values, PathStyle::local(), |error| {
        log::error!("Failed to compile patterns in `{context}`: {error}");
    })
}

fn file_scan_inclusion_matchers(mut values: Vec<String>) -> (PathMatcher, PathMatcher) {
    values.sort();
    let mut errors = Vec::new();
    let inclusions = PathMatcher::new_lenient(&values, PathStyle::local(), |error| {
        errors.push(error);
    });
    let parent_inclusions = values
        .iter()
        .filter(|pattern| {
            !errors.iter().any(|error| {
                error
                    .glob()
                    .is_none_or(|invalid| invalid == pattern.as_str())
            })
        })
        .flat_map(|pattern| inclusion_parent_patterns(pattern, PathStyle::local()))
        .collect();
    for error in errors {
        log::error!("Failed to compile patterns in `file_scan_inclusions`: {error}");
    }
    (
        inclusions,
        valid_path_matchers(parent_inclusions, "file_scan_inclusions"),
    )
}

fn inclusion_parent_patterns(pattern: &str, path_style: PathStyle) -> Vec<String> {
    let mut parents = Vec::new();
    let mut open_braces = 0_usize;
    let mut class_start = None;
    let mut escaped = false;
    for (index, character) in pattern.char_indices() {
        let is_separator = path_style.separators_ch().contains(&character);
        let mut split_index = index;
        if class_start.is_none() {
            if escaped {
                escaped = false;
                if !is_separator {
                    continue;
                }
                split_index -= 1;
            } else if character == '\\' && path_style.is_posix() {
                escaped = true;
                continue;
            }
        }
        if let Some(start) = class_start {
            let first_content = start
                + 1
                + usize::from(matches!(
                    pattern.as_bytes().get(start + 1),
                    Some(b'!' | b'^')
                ));
            if character == ']' && index > first_content {
                class_start = None;
            }
        } else {
            match character {
                '[' => class_start = Some(index),
                '{' => open_braces += 1,
                '}' => open_braces = open_braces.saturating_sub(1),
                _ => {}
            }
        }
        if is_separator {
            let closing_braces = "}".repeat(open_braces);
            // `start` and `split_index` come from `char_indices`, so they are
            // on character boundaries; the `get` only guards that invariant,
            // and a miss is logged rather than silently dropping the pattern.
            let (end, star) = if let Some(start) = class_start {
                (start, "*")
            } else {
                (split_index, "")
            };
            if class_start.is_some() || open_braces > 0 || split_index > 0 {
                match pattern.get(..end) {
                    Some(prefix) => parents.push(format!("{prefix}{star}{closing_braces}")),
                    None => log::error!(
                        "pattern {pattern:?} has no parent at byte {end}: not a char boundary"
                    ),
                }
            }
        }
    }
    parents.sort();
    parents.dedup();
    parents
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inclusion_parents_keep_cyrillic_and_emoji_boundaries() {
        // Patterns from a project's settings: multibyte characters before a
        // separator, inside a brace group, inside a character class, and
        // escaped. Slicing by the separator index must stay on boundaries.
        assert_eq!(
            inclusion_parent_patterns("файл/🔥.rs", PathStyle::Unix),
            vec!["файл".to_string()]
        );
        assert_eq!(
            inclusion_parent_patterns("{файл,🔥}/a.rs", PathStyle::Unix),
            vec!["{файл,🔥}".to_string()]
        );
        assert_eq!(
            inclusion_parent_patterns("[ф🔥]/a.rs", PathStyle::Unix),
            vec!["[ф🔥]".to_string()]
        );
        // An unclosed class at a separator: the parent is the text before
        // the class with a wildcard, never a slice through a multibyte letter.
        assert_eq!(
            inclusion_parent_patterns("[ф🔥/a.rs", PathStyle::Unix),
            vec!["*".to_string()]
        );
        assert_eq!(
            inclusion_parent_patterns("a\\/b/c.rs", PathStyle::Unix),
            vec!["a".to_string(), "a\\/b".to_string()]
        );
    }
}
