//! The name of the worktree root folder as a relative path.

use std::{path::Path, sync::Arc};

use util::rel_path::RelPath;

/// A folder name from the file system can be missing (the root itself, `/`)
/// or not valid UTF-8; both keep the empty name the snapshot already falls
/// back to, and a name that is not a single relative component is logged
/// instead of panicking.
pub(crate) fn root_name_from_abs_path(abs_path: &Path) -> Arc<RelPath> {
    abs_path
        .file_name()
        .and_then(|f| f.to_str())
        .map_or_else(RelPath::empty_arc, |f| {
            RelPath::from_unix_str(f).map_or_else(
                |error| {
                    log::warn!("worktree root name {f:?} is not a valid relative path: {error}");
                    RelPath::empty_arc()
                },
                Into::into,
            )
        })
}

#[cfg(test)]
mod root_name_tests {
    use super::*;

    #[test]
    fn root_without_a_name_gets_the_empty_name() {
        assert_eq!(
            root_name_from_abs_path(Path::new("/")),
            RelPath::empty_arc()
        );
        assert_eq!(
            root_name_from_abs_path(Path::new("/work/проект")),
            Arc::from(RelPath::from_unix_str("проект").expect("test path"))
        );
    }
}
