use settings::{RootUserSettings as _, Settings as _, SettingsContent};
use util::rel_path::{RelPath, rel_path};
use worktree::*;

use super::worktree_settings_tests::{assert_file_pattern_settings, settings_with_patterns};

#[test]
fn test_invalid_file_scan_exclusions() {
    assert_file_pattern_settings("file_scan_exclusions");
}

#[test]
fn test_excluded_directories_keep_the_directory_and_exclude_its_contents() {
    let settings = settings_with_patterns("excluded_directories", &["...", "web/node_modules"]);

    assert!(settings.is_directory_excluded(rel_path("web/node_modules")));
    assert!(
        !settings.is_path_excluded(rel_path("web/node_modules")),
        "the excluded directory itself stays in the tree"
    );
    for path in ["web/node_modules/react", "web/node_modules/react/index.js"] {
        assert!(
            settings.is_path_excluded(rel_path(path)),
            "{path} lies inside an excluded directory"
        );
    }
    for path in ["web", "web/src/index.ts", "node_modules_backup/file.txt"] {
        assert!(
            !settings.is_path_excluded(rel_path(path))
                && !settings.is_directory_excluded(rel_path(path)),
            "{path} is outside the excluded directory"
        );
    }
    assert!(
        settings.is_directory_excluded(rel_path(".git")),
        "\"...\" keeps the inherited excluded directories"
    );
    assert!(
        !settings.is_directory_excluded(RelPath::empty()),
        "the worktree root is never an excluded directory"
    );
}

#[test]
fn test_node_modules_is_excluded_by_default() {
    let content = SettingsContent::parse_json_with_comments(&settings::default_settings())
        .expect("default settings");
    let settings = WorktreeSettings::from_settings(&content);

    assert!(settings.is_directory_excluded(rel_path("node_modules")));
    assert!(
        settings.is_directory_excluded(rel_path("packages/web/node_modules")),
        "a workspace package's dependencies are excluded too"
    );
    assert!(settings.is_path_excluded(rel_path("node_modules/react/index.js")));
    assert!(!settings.is_directory_excluded(rel_path("src")));
    assert!(!settings.is_path_excluded(rel_path("src/index.ts")));
}

#[test]
fn test_children_of_scanned_directories_are_excluded_by_their_own_path_alone() {
    let content = SettingsContent::parse_json_with_comments(&settings::default_settings())
        .expect("default settings");
    let mut settings = WorktreeSettings::from_settings(&content);
    settings = settings.with_excluded_directories(&["packages/*/dist".to_string()]);
    let paths = [
        "src/index.ts",
        "src/.DS_Store",
        "packages/web/src/app.tsx",
        "packages/web/dist",
        "packages/web/node_modules",
        "packages/web/node_modules/react/index.js",
        "packages/web/dist/bundle.js",
        "packages/web/.git",
        "packages/web/.git/HEAD",
        "deep/a/b/c/d/e/f/g/file.rs",
    ];
    let mut checked = 0;
    for path in paths {
        let path = rel_path(path);
        // The scanner only reads directories that are neither skipped nor excluded.
        let parent_is_scanned = path.ancestors().skip(1).all(|ancestor| {
            !settings.is_path_excluded(ancestor) && !settings.is_directory_excluded(ancestor)
        });
        if !parent_is_scanned {
            continue;
        }
        checked += 1;
        assert_eq!(
            settings.is_child_of_included_directory_excluded(path),
            settings.is_path_excluded(path),
            "{path:?}"
        );
    }
    assert_eq!(checked, 7);
    assert!(settings.is_child_of_included_directory_excluded(rel_path("src/.DS_Store")));
    assert!(settings.is_child_of_included_directory_excluded(rel_path("packages/web/.git")));
    assert!(!settings.is_child_of_included_directory_excluded(rel_path("packages/web/dist")));
}
