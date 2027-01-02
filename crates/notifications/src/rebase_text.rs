const SHORT_SHA_LENGTH: usize = 8;
const STASHED_BEFORE_REBASE_NOTE: &str = "Local changes were stashed before rebase.";

pub fn applied_commits_message(commits: &[(String, String)]) -> String {
    commits
        .iter()
        .map(|(sha, subject)| {
            let short_sha = sha.get(..SHORT_SHA_LENGTH).unwrap_or(sha);
            format!("{short_sha} {subject}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn rebase_success_message(branch: Option<&str>, onto: Option<&str>) -> String {
    match (branch, onto) {
        (Some(branch), Some(onto)) => format!("Rebased {branch} on {onto}"),
        (Some(branch), None) => format!("Rebased {branch}"),
        (None, _) => "Rebase completed".to_string(),
    }
}

pub fn rebase_conflict_message(stashed: bool) -> String {
    if stashed {
        String::from(STASHED_BEFORE_REBASE_NOTE)
    } else {
        String::new()
    }
}
