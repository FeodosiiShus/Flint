use git::repository::{Branch, split_remote_branch};
use gpui::SharedString;

/// The remotes that have branches in `branches`, in their order.
pub fn remote_names(branches: &[Branch]) -> Vec<SharedString> {
    let mut names: Vec<SharedString> = Vec::new();
    for branch in branches {
        if let Some(remote) = branch.remote_name()
            && !names.iter().any(|known| known.as_ref() == remote)
        {
            names.push(SharedString::from(remote.to_string()));
        }
    }
    names
}

pub fn is_branch_of_known_remote(name: &str, remotes: &[SharedString]) -> bool {
    split_remote_branch(name, remotes)
        .is_some_and(|(remote, _)| remotes.iter().any(|known| known.as_ref() == remote))
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum RefKind {
    Local,
    Remote,
    Tag,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct RefTarget {
    pub kind: RefKind,
    pub name: SharedString,
}

impl RefTarget {
    pub fn local(name: impl Into<SharedString>) -> Self {
        Self {
            kind: RefKind::Local,
            name: name.into(),
        }
    }

    pub fn remote(name: impl Into<SharedString>) -> Self {
        Self {
            kind: RefKind::Remote,
            name: name.into(),
        }
    }

    pub fn tag(name: impl Into<SharedString>) -> Self {
        Self {
            kind: RefKind::Tag,
            name: name.into(),
        }
    }

    pub fn is_branch(&self) -> bool {
        matches!(self.kind, RefKind::Local | RefKind::Remote)
    }

    pub fn remote_name(&self, remotes: &[SharedString]) -> Option<&str> {
        match self.kind {
            RefKind::Remote => split_remote_branch(&self.name, remotes).map(|(remote, _)| remote),
            RefKind::Local | RefKind::Tag => None,
        }
    }

    pub fn name_without_remote(&self, remotes: &[SharedString]) -> &str {
        match self.kind {
            RefKind::Remote => split_remote_branch(&self.name, remotes)
                .map(|(_, branch)| branch)
                .unwrap_or(&*self.name),
            RefKind::Local | RefKind::Tag => &self.name,
        }
    }

    pub fn full_ref_name(&self) -> String {
        match self.kind {
            RefKind::Local => format!("refs/heads/{}", self.name),
            RefKind::Remote => format!("refs/remotes/{}", self.name),
            RefKind::Tag => format!("refs/tags/{}", self.name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_target_splits_remote_and_branch_at_the_first_slash() {
        let target = RefTarget::remote("origin/feature/login");
        assert_eq!(target.remote_name(&[]), Some("origin"));
        assert_eq!(target.name_without_remote(&[]), "feature/login");
        assert_eq!(target.full_ref_name(), "refs/remotes/origin/feature/login");
    }

    #[test]
    fn remote_target_splits_after_a_configured_remote_with_a_slash() {
        let remotes = [SharedString::new_static("my/fork")];
        let target = RefTarget::remote("my/fork/feature/login");
        assert_eq!(target.remote_name(&remotes), Some("my/fork"));
        assert_eq!(target.name_without_remote(&remotes), "feature/login");
    }

    #[test]
    fn local_and_tag_targets_keep_their_whole_name() {
        let local = RefTarget::local("feature/login");
        assert_eq!(local.remote_name(&[]), None);
        assert_eq!(local.name_without_remote(&[]), "feature/login");
        assert_eq!(local.full_ref_name(), "refs/heads/feature/login");

        let tag = RefTarget::tag("v1.0.0");
        assert_eq!(tag.remote_name(&[]), None);
        assert_eq!(tag.name_without_remote(&[]), "v1.0.0");
        assert_eq!(tag.full_ref_name(), "refs/tags/v1.0.0");
        assert!(!tag.is_branch());
    }

    #[test]
    fn a_remote_target_without_a_slash_is_all_branch_and_no_remote() {
        let target = RefTarget::remote("origin");
        assert_eq!(target.remote_name(&[]), None);
        assert_eq!(target.name_without_remote(&[]), "origin");
        assert!(target.is_branch());
        let empty_branch = RefTarget::remote("origin/");
        assert_eq!(empty_branch.remote_name(&[]), Some("origin"));
        assert_eq!(empty_branch.name_without_remote(&[]), "");
    }

    #[test]
    fn targets_keep_unicode_and_long_names_whole() {
        let long = format!("team/{}", "x".repeat(500));
        for (target, full_ref) in [
            (
                RefTarget::local("ветка/🚀"),
                "refs/heads/ветка/🚀".to_string(),
            ),
            (
                RefTarget::remote("оригин/ветка"),
                "refs/remotes/оригин/ветка".to_string(),
            ),
            (RefTarget::tag("релиз-1"), "refs/tags/релиз-1".to_string()),
            (RefTarget::local(long.clone()), format!("refs/heads/{long}")),
        ] {
            assert_eq!(target.full_ref_name(), full_ref);
        }
        assert_eq!(
            RefTarget::remote("оригин/ветка").remote_name(&[]),
            Some("оригин")
        );
    }

    #[test]
    fn targets_of_one_name_differ_by_kind() {
        let local = RefTarget::local("x");
        let remote = RefTarget::remote("x");
        let tag = RefTarget::tag("x");
        assert_ne!(local, remote);
        assert_ne!(local, tag);
        assert_ne!(remote, tag);
        assert!(local.is_branch() && remote.is_branch() && !tag.is_branch());
    }
}
