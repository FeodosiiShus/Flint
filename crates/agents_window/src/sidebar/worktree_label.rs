use gpui::SharedString;

/// A worktree's folder is named after its branch, and a row has no room to say that twice.
pub(super) fn folder_beside_branch(
    folder: &SharedString,
    branch: Option<&str>,
) -> Option<SharedString> {
    let names_the_branch = branch.is_some_and(|branch| folder.as_ref() == branch.replace('/', "_"));
    (!names_the_branch).then(|| folder.clone())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_folder_named_after_its_branch_is_not_said_twice() {
        let folder = "feature_login".into();
        assert_eq!(
            super::folder_beside_branch(&folder, Some("feature/login")),
            None
        );
        assert_eq!(
            super::folder_beside_branch(&folder, Some("main")),
            Some(folder.clone())
        );
        assert_eq!(
            super::folder_beside_branch(&folder, None),
            Some(folder.clone())
        );
    }
}
