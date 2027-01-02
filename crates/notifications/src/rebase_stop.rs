const EMPTY_COMMIT_INDICATORS: [&str; 2] = [
    "No changes - did you forget to use 'git add'?",
    "The previous cherry-pick is now empty",
];
const STOPPED_FOR_EDITING_INDICATOR: &str = "You can amend the commit now";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RebaseStop {
    NothingToCommit,
    StoppedForEditing,
    Other,
}

fn contains_ignore_case(haystack: &str, needle: &str) -> bool {
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

pub fn classify_rebase_stop(output: &str) -> RebaseStop {
    if EMPTY_COMMIT_INDICATORS
        .iter()
        .any(|indicator| contains_ignore_case(output, indicator))
    {
        RebaseStop::NothingToCommit
    } else if contains_ignore_case(output, STOPPED_FOR_EDITING_INDICATOR) {
        RebaseStop::StoppedForEditing
    } else {
        RebaseStop::Other
    }
}
