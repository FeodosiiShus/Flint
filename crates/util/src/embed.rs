/// The checkout that produced this binary, resolved at runtime by walking up to
/// the first ancestor that contains a `.git` entry (a directory in a normal
/// clone, a file in a git worktree or submodule). Cargo and corgi both place
/// built binaries under `<repo>/target/<profile>/`, so the repository root is
/// always an ancestor of the executable.
///
/// Dev-only affordances use this instead of baking a build-time path into the
/// artifact: such a path points at the wrong checkout from any other worktree
/// and, under corgi, is rejected because artifacts must be checkout-independent
/// to be shared across worktrees.
///
/// The executable's launch path is tried first, then its canonical form, then
/// the working directory. In CI, `target/` (or the checkout root) can be a
/// symlink onto another volume, so canonicalizing the executable alone can walk
/// off the checkout and miss `.git`; the launch path and the test runner's cwd
/// (a crate dir under the checkout) stay inside it.
pub fn dev_repo_root() -> Option<&'static std::path::Path> {
    use std::path::PathBuf;
    static ROOT: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    ROOT.get_or_init(|| {
        let exe = std::env::current_exe().ok();
        let candidates = [
            exe.clone(),
            exe.and_then(|exe| exe.canonicalize().ok()),
            std::env::current_dir().ok(),
        ];
        candidates.into_iter().flatten().find_map(|start| {
            Some(
                start
                    .ancestors()
                    .find(|dir| dir.join(".git").exists())?
                    .to_path_buf(),
            )
        })
    })
    .as_deref()
}

/// Backs the dev arm of [`fs_embed!`]'s `iter`: every file under the root-relative
/// directory that passes the same rust_embed include/exclude globs the
/// release derive uses, so the dev and release file sets are identical. Reuses
/// rust_embed's own matcher rather than reimplementing glob semantics.
#[cfg(all(debug_assertions, not(feature = "debug-embed")))]
#[doc(hidden)]
pub fn __fs_embed_iter(
    root_relative: &str,
    includes: &[&str],
    excludes: &[&str],
) -> impl Iterator<Item = std::borrow::Cow<'static, str>> + 'static {
    fs_embed_file_names(root_relative, includes, excludes)
        .into_iter()
        .map(std::borrow::Cow::Owned)
}

#[cfg(all(debug_assertions, not(feature = "debug-embed")))]
fn fs_embed_file_names(root_relative: &str, includes: &[&str], excludes: &[&str]) -> Vec<String> {
    let Some(root) = dev_repo_root().map(|root| root.join(root_relative)) else {
        return Vec::new();
    };
    let matcher = rust_embed::utils::PathMatcher::new(includes, excludes);
    rust_embed::utils::get_files(root.to_string_lossy().into_owned(), matcher)
        .map(|entry| entry.rel_path)
        .collect()
}

/// Backs the dev arm of [`fs_embed!`]'s `get`: reads a single file from the
/// checkout, returning `None` when the include/exclude globs filter it out so
/// `get` matches release's embedded set exactly.
#[cfg(all(debug_assertions, not(feature = "debug-embed")))]
#[doc(hidden)]
pub fn __fs_embed_get(
    root_relative: &str,
    file_path: &str,
    includes: &[&str],
    excludes: &[&str],
) -> Option<rust_embed::EmbeddedFile> {
    let matcher = rust_embed::utils::PathMatcher::new(includes, excludes);
    if !matcher.is_path_included(file_path) {
        return None;
    }
    let root = dev_repo_root()
        .expect("dev asset loading requires running from within the checkout")
        .join(root_relative);
    rust_embed::utils::read_file_from_fs(&root.join(file_path)).ok()
}

#[cfg(feature = "debug-embed")]
#[doc(hidden)]
#[macro_export]
macro_rules! __fs_embed {
    (
        $vis:vis struct $name:ident,
        crate_relative = $crate_relative:literal,
        root_relative = $root_relative:literal
        $(, include = [$($include:literal),* $(,)?])?
        $(, exclude = [$($exclude:literal),* $(,)?])?
        $(,)?
    ) => {
        #[derive($crate::__rust_embed::RustEmbed)]
        #[crate_path = "::util::__rust_embed"]
        #[folder = $crate_relative]
        $($(#[include = $include])*)?
        $($(#[exclude = $exclude])*)?
        $vis struct $name;
    };
}

#[cfg(not(feature = "debug-embed"))]
#[doc(hidden)]
#[macro_export]
macro_rules! __fs_embed {
    (
        $vis:vis struct $name:ident,
        crate_relative = $crate_relative:literal,
        root_relative = $root_relative:literal
        $(, include = [$($include:literal),* $(,)?])?
        $(, exclude = [$($exclude:literal),* $(,)?])?
        $(,)?
    ) => {
        // `crate_path` points the derive's generated code at util's re-export so
        // the caller needs no direct `rust_embed` dependency.
        #[cfg(not(debug_assertions))]
        #[derive($crate::__rust_embed::RustEmbed)]
        #[crate_path = "::util::__rust_embed"]
        #[folder = $crate_relative]
        $($(#[include = $include])*)?
        $($(#[exclude = $exclude])*)?
        $vis struct $name;

        #[cfg(debug_assertions)]
        $vis struct $name;

        // Mirror the derive's public surface: inherent `get`/`iter` (callable
        // without the trait in scope) plus the trait impl (for generic bounds
        // like `util::asset_str` and `handlebars::register_embed_templates`), so
        // the two arms are interchangeable at call sites.
        #[cfg(debug_assertions)]
        impl $name {
            pub fn get(
                file_path: &str,
            ) -> ::core::option::Option<$crate::__rust_embed::EmbeddedFile> {
                $crate::embed::__fs_embed_get(
                    $root_relative,
                    file_path,
                    &[$($($include),*)?],
                    &[$($($exclude),*)?],
                )
            }

            pub fn iter(
            ) -> impl ::core::iter::Iterator<Item = ::std::borrow::Cow<'static, str>> + 'static
            {
                $crate::embed::__fs_embed_iter(
                    $root_relative,
                    &[$($($include),*)?],
                    &[$($($exclude),*)?],
                )
            }
        }

        #[cfg(debug_assertions)]
        impl $crate::__rust_embed::RustEmbed for $name {
            fn get(
                file_path: &str,
            ) -> ::core::option::Option<$crate::__rust_embed::EmbeddedFile> {
                <$name>::get(file_path)
            }

            fn iter(
            ) -> impl ::core::iter::Iterator<Item = ::std::borrow::Cow<'static, str>> + 'static
            {
                $crate::embed::__fs_embed_iter(
                    $root_relative,
                    &[$($($include),*)?],
                    &[$($($exclude),*)?],
                )
            }
        }
    };
}

/// A `rust_embed` asset source that embeds files in release builds. Dev builds
/// read from the checkout at runtime unless the `debug-embed` feature is enabled,
/// in which case they embed the files too.
///
/// It expands to one of these arms:
/// * Release (`not(debug_assertions)`): `#[derive(RustEmbed)]` embedding
///   `crate_relative` at build time, with the given `include`/`exclude` globs.
/// * Dev with `debug-embed`: the same compile-time embedding as release.
/// * Dev without `debug-embed`: a runtime filesystem source rooted at
///   `root_relative`; edits appear on the next launch without a rebuild.
///
/// Two paths are required because the arms resolve from different bases: the
/// derive reads `crate_relative` relative to the crate's `Cargo.toml`, while the
/// runtime dev arm resolves `root_relative` relative to the repository root via
/// [`dev_repo_root`]. Baking the build-time path into that arm would point at the
/// wrong checkout from another worktree and is rejected by corgi, whose sandbox
/// requires checkout-independent output.
///
/// ```ignore
/// util::fs_embed! {
///     pub struct Assets,
///     crate_relative = "../../assets",
///     root_relative = "assets",
///     include = ["fonts/**/*", "themes/**/*", "*.md"],
///     exclude = ["themes/src/*", "*.DS_Store"],
/// }
/// ```
#[macro_export]
macro_rules! fs_embed {
    ($($tokens:tt)*) => {
        $crate::__fs_embed!($($tokens)*);
    };
}

#[cfg(test)]
mod tests {
    #[test]
    fn test_fs_embed_iter_and_get() {
        let inherent_names: Vec<_> = FsEmbedTestAssets::iter().collect();
        assert!(
            inherent_names.iter().any(|name| name == "util.rs"),
            "iter should list files matching the include globs, got {inherent_names:?}"
        );
        assert!(
            !inherent_names.iter().any(|name| name.ends_with(".toml")),
            "iter should filter files excluded by the globs, got {inherent_names:?}"
        );

        let trait_names: Vec<_> =
            <FsEmbedTestAssets as crate::__rust_embed::RustEmbed>::iter().collect();
        assert_eq!(inherent_names, trait_names);

        let file = FsEmbedTestAssets::get("util.rs").expect("util.rs should be readable");
        assert!(
            std::str::from_utf8(&file.data)
                .expect("util.rs should be utf-8")
                .contains("fs_embed"),
            "get should read the real file contents"
        );
        assert!(
            FsEmbedTestAssets::get("Cargo.toml").is_none(),
            "get should filter files excluded by the globs"
        );
    }

    #[cfg(not(feature = "debug-embed"))]
    crate::fs_embed! {
        struct FsEmbedTestAssets,
        crate_relative = "src",
        root_relative = "crates/util/src",
        include = ["*.rs"],
        exclude = ["test/**/*"],
    }

    // A consuming workspace does not contain a git dependency's files at this
    // repository-relative path, so `debug-embed` must not consult it.
    #[cfg(feature = "debug-embed")]
    crate::fs_embed! {
        struct FsEmbedTestAssets,
        crate_relative = "src",
        root_relative = "this-path-must-not-be-read",
        include = ["*.rs"],
        exclude = ["test/**/*"],
    }
}
