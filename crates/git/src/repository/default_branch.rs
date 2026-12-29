use super::*;

pub(super) async fn default_branch(
    git: GitBinary,
    include_remote_name: bool,
) -> Result<Option<SharedString>> {
    let configured_branch = git
        .run(&["config", "init.defaultBranch"])
        .await
        .ok()
        .filter(|branch| !branch.is_empty());
    let branch_names = configured_branch
        .as_deref()
        .into_iter()
        .chain(["main", "master"])
        .collect::<Vec<_>>();
    let head_refs =
        DEFAULT_BRANCH_REMOTES.map(|remote| (remote, format!("refs/remotes/{remote}/HEAD")));
    let remote_refs = DEFAULT_BRANCH_REMOTES
        .iter()
        .flat_map(|remote| {
            branch_names
                .iter()
                .map(move |branch| (*remote, format!("refs/remotes/{remote}/{branch}")))
        })
        .collect::<Vec<_>>();
    let local_refs = branch_names
        .iter()
        .map(|branch| format!("refs/heads/{branch}"))
        .collect::<Vec<_>>();
    let mut args = vec!["for-each-ref", "--format=%(refname)\t%(symref)"];
    args.extend(
        head_refs
            .iter()
            .chain(&remote_refs)
            .map(|(_, ref_name)| ref_name.as_str()),
    );
    args.extend(local_refs.iter().map(String::as_str));
    let output = git.run(&args).await.unwrap_or_default();
    let refs: HashMap<&str, &str> = output
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .collect();
    let short_name = |remote: &str, ref_name: &str| -> Option<SharedString> {
        let name = ref_name.strip_prefix("refs/remotes/")?;
        let name = if include_remote_name {
            name
        } else {
            name.strip_prefix(remote)?.strip_prefix('/')?
        };
        Some(name.to_string().into())
    };

    let head_target = head_refs
        .iter()
        .find_map(|(remote, head_ref)| short_name(remote, refs.get(head_ref.as_str())?));
    let remote_branch = || {
        remote_refs
            .iter()
            .filter(|(_, ref_name)| refs.contains_key(ref_name.as_str()))
            .find_map(|(remote, ref_name)| short_name(remote, ref_name))
    };
    let local_branch = || {
        local_refs
            .iter()
            .zip(&branch_names)
            .find(|(ref_name, _)| refs.contains_key(ref_name.as_str()))
            .map(|(_, branch)| SharedString::from(branch.to_string()))
    };

    Ok(head_target.or_else(remote_branch).or_else(local_branch))
}

pub(super) async fn default_branch_for_remote(
    git: GitBinary,
    remote: &str,
) -> Result<Option<SharedString>> {
    let configured_branch = git
        .run(&["config", "init.defaultBranch"])
        .await
        .ok()
        .filter(|branch| !branch.is_empty());
    let branch_names = configured_branch
        .as_deref()
        .into_iter()
        .chain(["main", "master"])
        .collect::<Vec<_>>();
    let prefix = format!("refs/remotes/{remote}/");
    let head_ref = format!("{prefix}HEAD");
    let remote_refs = branch_names
        .iter()
        .map(|branch| format!("{prefix}{branch}"))
        .collect::<Vec<_>>();
    let mut args = vec![
        "for-each-ref",
        "--format=%(refname)\t%(symref)",
        head_ref.as_str(),
    ];
    args.extend(remote_refs.iter().map(String::as_str));
    let output = git.run(&args).await.unwrap_or_default();
    let refs: HashMap<&str, &str> = output
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .collect();
    let short_name = |ref_name: &str| -> Option<SharedString> {
        ref_name
            .strip_prefix(&prefix)
            .map(|branch| SharedString::from(branch.to_string()))
    };
    let head_target = refs
        .get(head_ref.as_str())
        .and_then(|target| short_name(target));
    let remote_branch = remote_refs
        .iter()
        .find(|ref_name| refs.contains_key(ref_name.as_str()))
        .and_then(|ref_name| short_name(ref_name));
    Ok(head_target.or(remote_branch))
}
