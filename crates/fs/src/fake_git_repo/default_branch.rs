use super::{FakeGitRepositoryState, SharedString};

pub(super) fn default_branch(
    state: &FakeGitRepositoryState,
    include_remote_name: bool,
) -> Option<SharedString> {
    const REMOTES: [&str; 2] = ["upstream", "origin"];
    const BRANCH_NAMES: [&str; 2] = ["main", "master"];

    let short_name = |remote: &str, branch: &str| -> SharedString {
        if include_remote_name {
            format!("{remote}/{branch}").into()
        } else {
            branch.to_string().into()
        }
    };
    for remote in REMOTES {
        let prefix = format!("refs/remotes/{remote}/");
        if let Some(branch) = state
            .refs
            .get(&format!("{prefix}HEAD"))
            .and_then(|target| target.strip_prefix(&prefix))
        {
            return Some(short_name(remote, branch));
        }
    }
    if state.branches.is_empty() {
        return Some(short_name("origin", "main"));
    }
    let has_ref = |full_name: String, stored_name: String| {
        state.branches.contains(&full_name)
            || state.branches.contains(&stored_name)
            || state.refs.contains_key(&full_name)
    };
    for remote in REMOTES {
        for branch in BRANCH_NAMES {
            if has_ref(
                format!("refs/remotes/{remote}/{branch}"),
                format!("{remote}/{branch}"),
            ) {
                return Some(short_name(remote, branch));
            }
        }
    }
    BRANCH_NAMES
        .into_iter()
        .find(|branch| has_ref(format!("refs/heads/{branch}"), branch.to_string()))
        .map(SharedString::from)
}

pub(super) fn for_remote(
    state: &FakeGitRepositoryState,
    remote_name: &str,
) -> Option<SharedString> {
    let prefix = format!("refs/remotes/{remote_name}/");
    if let Some(branch) = state
        .refs
        .get(&format!("{prefix}HEAD"))
        .and_then(|target| target.strip_prefix(&prefix))
    {
        return Some(SharedString::from(branch.to_string()));
    }
    ["main", "master"].into_iter().find_map(|branch| {
        let full_name = format!("{prefix}{branch}");
        let stored_name = format!("{remote_name}/{branch}");
        (state.branches.contains(&full_name)
            || state.branches.contains(&stored_name)
            || state.refs.contains_key(&full_name))
        .then(|| SharedString::from(branch.to_string()))
    })
}
