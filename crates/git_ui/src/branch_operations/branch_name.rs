use collections::HashSet;
use git::repository::Branch;
use gpui::SharedString;

use crate::branch_refs::RefTarget;

const HEAD_KEYWORD: &str = "HEAD";
const NAME_REPLACEMENT: char = '-';
const INVALID_NAME_CHARACTERS: [char; 8] = ['~', ':', '^', '?', '*', '"', '[', '\\'];
const LOCK_SUFFIX: &str = ".lock";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExistingBranches {
    pub(crate) local: HashSet<String>,
    pub(crate) remote: HashSet<String>,
}

impl ExistingBranches {
    pub fn new(branches: &[Branch]) -> Self {
        let mut existing = Self::default();
        for branch in branches {
            let name = branch.name().to_string();
            if branch.is_remote() {
                existing.remote.insert(name);
            } else {
                existing.local.insert(name);
            }
        }
        existing
    }

    pub fn has_local(&self, name: &str) -> bool {
        self.local.contains(name)
    }

    fn has_remote(&self, name: &str) -> bool {
        self.remote.contains(name)
    }

    fn has_local_branch_inside(&self, directory: &str) -> bool {
        let prefix = format!("{directory}/");
        self.local.iter().any(|name| name.starts_with(&prefix))
    }

    fn local_branch_containing<'a>(&self, name: &'a str) -> Option<&'a str> {
        // The ancestors are the prefixes ending at each slash; `split_once` on the remainder
        // at each step gives the next one without indexing the string.
        fn ancestors<'a>(name: &'a str) -> impl Iterator<Item = &'a str> {
            let mut rest = name;
            std::iter::from_fn(move || {
                let (_, remainder) = rest.split_once('/')?;
                let ancestor = name.get(..name.len() - remainder.len() - 1)?;
                rest = remainder;
                Some(ancestor)
            })
        }
        ancestors(name).find(|ancestor| self.local.contains(*ancestor))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BranchNameProblem {
    Empty,
    ReservedHead,
    LockSuffix,
    ConflictsWithRemoteBranch,
    ConflictsWithBranchDirectory,
    ConflictsWithBranchAsDirectory { branch: String },
    AlreadyExists,
}

impl BranchNameProblem {
    pub fn message(&self, name: &str) -> String {
        match self {
            BranchNameProblem::Empty => "Specify name for the new branch".to_string(),
            BranchNameProblem::ReservedHead => "HEAD is a reserved keyword".to_string(),
            BranchNameProblem::LockSuffix => {
                format!("Branch name {name} has a part that ends with {LOCK_SUFFIX}")
            }
            BranchNameProblem::ConflictsWithRemoteBranch => {
                format!("Branch name {name} conflicts with remote branch with the same name")
            }
            BranchNameProblem::ConflictsWithBranchDirectory => {
                format!(
                    "Branch name {name} conflicts with local branch directory with the same name"
                )
            }
            BranchNameProblem::ConflictsWithBranchAsDirectory { branch } => {
                format!("Branch name {name} conflicts with local branch {branch}")
            }
            BranchNameProblem::AlreadyExists => {
                format!(
                    "Branch name {name} already exists. Change the name or overwrite existing \
                     branch"
                )
            }
        }
    }
}

pub fn initial_branch_name(start: &RefTarget, remotes: &[SharedString]) -> String {
    start.name_without_remote(remotes).to_string()
}

/// Cleans a typed branch name and also works out where a caret ends up in the cleaned text.
///
/// The caret has to be worked out over the whole text, not over the text before it alone: a
/// character after the caret can remove one before it (`@{` removes the `@`, `./` removes the
/// `.`), and dropped characters in between do not stop that.
pub(crate) fn clean_up_branch_name_on_typing_with_caret(
    input: &str,
    caret: usize,
) -> (String, usize) {
    let caret = input.floor_char_boundary(caret);
    let mut output = String::with_capacity(input.len());
    // The offset just past each input character whose output character is still in `output`.
    let mut survivors: Vec<(usize, char)> = Vec::new();
    for (index, input_character) in input.char_indices() {
        let input_character_end = index + input_character.len_utf8();
        let character = if input_character.is_whitespace() || input_character.is_control() {
            NAME_REPLACEMENT
        } else {
            input_character
        };
        if INVALID_NAME_CHARACTERS.contains(&character) {
            continue;
        }
        match (output.chars().last(), character) {
            (None, '.' | '-' | '/') => continue,
            // IntelliJ drops the dot before a slash (`\.(?=/)`) and keeps the slash.
            (Some('.'), '/') => {
                output.pop();
                survivors.pop();
                if output.is_empty() || output.ends_with('/') {
                    continue;
                }
            }
            (Some('.'), '.') | (Some('/'), '/' | '.') => continue,
            (Some('@'), '{') => {
                output.pop();
                survivors.pop();
                continue;
            }
            _ => {}
        }
        output.push(character);
        survivors.push((input_character_end, character));
    }
    let caret = survivors
        .iter()
        .filter(|survivor| survivor.0 <= caret)
        .map(|survivor| survivor.1.len_utf8())
        .sum();
    (output, caret)
}

pub fn clean_up_branch_name_on_typing(input: &str) -> String {
    clean_up_branch_name_on_typing_with_caret(input, 0).0
}

/// Where the caret goes after cleaning up typed text: IntelliJ cleans the text before the caret
/// on its own and puts the caret at the end of it, so editing inside a name keeps the caret there.
pub fn caret_after_clean_up(typed: &str, caret: usize) -> usize {
    clean_up_branch_name_on_typing_with_caret(typed, caret).1
}

pub fn clean_up_branch_name_on_apply(name: &str) -> String {
    let mut cleaned = name.trim().to_string();
    loop {
        let without_separators =
            cleaned.trim_end_matches(|character: char| character == '.' || character == '/');
        let without_lock = without_separators
            .strip_suffix(LOCK_SUFFIX)
            .unwrap_or(without_separators);
        if without_lock.len() == cleaned.len() {
            return cleaned;
        }
        cleaned = without_lock.to_string();
    }
}

/// Git refuses a ref with any part ending in `.lock`, not only the last one.
pub(crate) fn has_lock_suffix(name: &str) -> bool {
    name.split('/').any(|part| part.ends_with(LOCK_SUFFIX))
}

pub fn validate_branch_name(
    name: &str,
    existing: &ExistingBranches,
    overwrite: bool,
) -> Option<BranchNameProblem> {
    if name.is_empty() {
        return Some(BranchNameProblem::Empty);
    }
    if name.eq_ignore_ascii_case(HEAD_KEYWORD) {
        return Some(BranchNameProblem::ReservedHead);
    }
    if has_lock_suffix(name) {
        return Some(BranchNameProblem::LockSuffix);
    }
    if existing.has_remote(name) {
        return Some(BranchNameProblem::ConflictsWithRemoteBranch);
    }
    if existing.has_local_branch_inside(name) {
        return Some(BranchNameProblem::ConflictsWithBranchDirectory);
    }
    if let Some(branch) = existing.local_branch_containing(name) {
        return Some(BranchNameProblem::ConflictsWithBranchAsDirectory {
            branch: branch.to_string(),
        });
    }
    if existing.has_local(name) && !overwrite {
        return Some(BranchNameProblem::AlreadyExists);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn existing(local: &[&str], remote: &[&str]) -> ExistingBranches {
        ExistingBranches {
            local: local.iter().map(|name| name.to_string()).collect(),
            remote: remote.iter().map(|name| name.to_string()).collect(),
        }
    }

    #[test]
    fn a_folder_ending_in_lock_is_refused() {
        assert!(validate_branch_name("a.lock/b", &existing(&["main"], &[]), false).is_some());
    }

    #[test]
    fn typing_replaces_whitespace_and_drops_characters_git_rejects() {
        assert_eq!(clean_up_branch_name_on_typing("feature x"), "feature-x");
        assert_eq!(clean_up_branch_name_on_typing("tab\tx"), "tab-x");
        assert_eq!(
            clean_up_branch_name_on_typing("a~b^c:d?e*f[g\"h\\i"),
            "abcdefghi"
        );
    }

    #[test]
    fn typing_drops_leading_separators_and_repeated_dots_and_slashes() {
        assert_eq!(clean_up_branch_name_on_typing(".hidden"), "hidden");
        assert_eq!(clean_up_branch_name_on_typing("-flag"), "flag");
        assert_eq!(clean_up_branch_name_on_typing("/root"), "root");
        assert_eq!(clean_up_branch_name_on_typing(" spaced"), "spaced");
        assert_eq!(clean_up_branch_name_on_typing("a..b"), "a.b");
        assert_eq!(clean_up_branch_name_on_typing("a//b"), "a/b");
        assert_eq!(clean_up_branch_name_on_typing("a/.b"), "a/b");
        assert_eq!(clean_up_branch_name_on_typing("a./b"), "a/b");
        assert_eq!(clean_up_branch_name_on_typing("release./x"), "release/x");
        assert_eq!(clean_up_branch_name_on_typing("a@{b"), "ab");
        assert_eq!(clean_up_branch_name_on_typing("a@{1}"), "a1}");
    }

    #[test]
    fn typing_keeps_valid_names_untouched() {
        for name in [
            "main",
            "feature/login",
            "release-1.2.3",
            "user/jane/fix_bug",
            "v1",
        ] {
            assert_eq!(clean_up_branch_name_on_typing(name), name);
        }
    }

    #[test]
    fn applying_strips_trailing_dots_slashes_and_lock_suffixes() {
        assert_eq!(clean_up_branch_name_on_apply("feature/"), "feature");
        assert_eq!(clean_up_branch_name_on_apply("feature."), "feature");
        assert_eq!(clean_up_branch_name_on_apply("topic.lock"), "topic");
        assert_eq!(clean_up_branch_name_on_apply("topic.lock."), "topic");
        assert_eq!(clean_up_branch_name_on_apply("topic.lock.lock"), "topic");
        assert_eq!(clean_up_branch_name_on_apply("  name  "), "name");
        assert_eq!(clean_up_branch_name_on_apply("."), "");
        assert_eq!(clean_up_branch_name_on_apply("./."), "");
        assert_eq!(clean_up_branch_name_on_apply(""), "");
        assert_eq!(clean_up_branch_name_on_apply("topic.lock/"), "topic");
    }

    #[test]
    fn empty_and_reserved_names_are_rejected_first() {
        let existing = existing(&[], &[]);
        assert_eq!(
            validate_branch_name("", &existing, false),
            Some(BranchNameProblem::Empty)
        );
        assert_eq!(
            validate_branch_name("HEAD", &existing, true),
            Some(BranchNameProblem::ReservedHead)
        );
        assert_eq!(
            validate_branch_name("head", &existing, false),
            Some(BranchNameProblem::ReservedHead)
        );
        assert_eq!(
            validate_branch_name("Head", &existing, false),
            Some(BranchNameProblem::ReservedHead)
        );
        assert_eq!(validate_branch_name("heads", &existing, false), None);
    }

    #[test]
    fn the_caret_stays_where_it_was_relative_to_the_cleaned_text() {
        assert_eq!(caret_after_clean_up("feature x", 8), 8);
        assert_eq!(caret_after_clean_up("ab//cd", 4), 3);
        assert_eq!(caret_after_clean_up("a..b.c", 3), 2);
        assert_eq!(caret_after_clean_up("feature x", 9), 9);
        assert_eq!(caret_after_clean_up("caf\u{e9} x", 6), 6);
        // A character after the caret can remove the one before it: the caret ends up
        // before both, in range and on a character boundary of the cleaned text.
        assert_eq!(caret_after_clean_up("a@{", 2), 1);
        assert_eq!(caret_after_clean_up("a@{b", 2), 1);
        assert_eq!(caret_after_clean_up("a@{\u{446}", 2), 1);
        assert_eq!(caret_after_clean_up("a@~{", 2), 1);
        assert_eq!(caret_after_clean_up("a./b", 2), 1);
        assert_eq!(caret_after_clean_up("a./b", 3), 2);
        assert_eq!(caret_after_clean_up("\u{446}@{", 3), 2);
        // A caret inside a character, or past the end, is put on the boundary before it.
        assert_eq!(caret_after_clean_up("a\u{446}", 2), 1);
        assert_eq!(caret_after_clean_up("a@", 99), 2);
    }

    #[test]
    fn names_equal_to_a_remote_branch_conflict_with_it() {
        let existing = existing(&["main"], &["origin/main"]);
        assert_eq!(
            validate_branch_name("origin/main", &existing, false),
            Some(BranchNameProblem::ConflictsWithRemoteBranch)
        );
    }

    #[test]
    fn a_name_that_is_a_directory_of_existing_branches_conflicts() {
        let existing = existing(&["feature/login"], &[]);
        assert_eq!(
            validate_branch_name("feature", &existing, false),
            Some(BranchNameProblem::ConflictsWithBranchDirectory)
        );
        assert_eq!(validate_branch_name("feat", &existing, false), None);
    }

    #[test]
    fn a_name_nested_below_an_existing_branch_conflicts_with_that_branch() {
        let existing = existing(&["main", "feature/login"], &[]);
        assert_eq!(
            validate_branch_name("main/fix", &existing, false),
            Some(BranchNameProblem::ConflictsWithBranchAsDirectory {
                branch: "main".to_string()
            })
        );
        assert_eq!(
            validate_branch_name("feature/login/retry", &existing, false),
            Some(BranchNameProblem::ConflictsWithBranchAsDirectory {
                branch: "feature/login".to_string()
            })
        );
        assert_eq!(
            validate_branch_name("feature/signup", &existing, false),
            None
        );
    }

    #[test]
    fn an_existing_local_name_is_only_accepted_when_overwriting() {
        let existing = existing(&["main"], &[]);
        assert_eq!(
            validate_branch_name("main", &existing, false),
            Some(BranchNameProblem::AlreadyExists)
        );
        assert_eq!(validate_branch_name("main", &existing, true), None);
        assert_eq!(validate_branch_name("other", &existing, false), None);
    }

    #[test]
    fn problem_messages_match_the_ide_wording() {
        assert_eq!(
            BranchNameProblem::Empty.message(""),
            "Specify name for the new branch"
        );
        assert_eq!(
            BranchNameProblem::ReservedHead.message("HEAD"),
            "HEAD is a reserved keyword"
        );
        assert_eq!(
            BranchNameProblem::ConflictsWithRemoteBranch.message("origin/main"),
            "Branch name origin/main conflicts with remote branch with the same name"
        );
        assert_eq!(
            BranchNameProblem::ConflictsWithBranchDirectory.message("feature"),
            "Branch name feature conflicts with local branch directory with the same name"
        );
        assert_eq!(
            BranchNameProblem::AlreadyExists.message("main"),
            "Branch name main already exists. Change the name or overwrite existing branch"
        );
    }

    #[test]
    fn initial_name_keeps_local_names_and_drops_the_remote_prefix() {
        assert_eq!(
            initial_branch_name(&RefTarget::local("feature/x"), &[]),
            "feature/x"
        );
        assert_eq!(
            initial_branch_name(&RefTarget::remote("origin/feature/x"), &[]),
            "feature/x"
        );
        assert_eq!(initial_branch_name(&RefTarget::tag("v1.0"), &[]), "v1.0");
    }
}
