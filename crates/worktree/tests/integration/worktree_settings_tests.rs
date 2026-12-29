use serde_json::json;
use settings::{MergeFromTrait as _, RootUserSettings as _, Settings, SettingsContent};
use std::path::Path;
use util::{
    paths::{PathMatcher, PathStyle},
    rel_path::{RelPath, rel_path},
};
use worktree::*;

#[expect(clippy::unwrap_used, reason = "Has to return an error")]
fn make_settings_with_read_only(patterns: &[&str]) -> WorktreeSettings {
    WorktreeSettings {
        prevent_sharing_in_public_channels: false,
        file_scan_exclusions: PathMatcher::default(),
        file_scan_inclusions: PathMatcher::default(),
        excluded_directories: PathMatcher::default(),
        parent_dir_scan_inclusions: PathMatcher::default(),
        private_files: PathMatcher::default(),
        hidden_files: PathMatcher::default(),
        read_only_files: PathMatcher::new(
            patterns.iter().map(|s| s.to_string()),
            PathStyle::local(),
        )
        .unwrap(),
        scan_symlinks: Default::default(),
        file_scan_depth: None,
    }
}

fn settings_with_patterns(setting: &str, patterns: &[&str]) -> WorktreeSettings {
    zlog::init_test();
    let mut content = SettingsContent::parse_json_with_comments(&settings::default_settings())
        .expect("default settings");
    let inherited: SettingsContent =
        serde_json::from_value(json!({ setting: ["**/.git"] })).expect("inherited settings");
    content.merge_from(&inherited);
    let overrides: SettingsContent =
        serde_json::from_value(json!({ setting: patterns })).expect("override settings");
    content.merge_from(&overrides);
    WorktreeSettings::from_settings(&content)
}

fn assert_file_pattern_settings(setting: &str) {
    for (patterns, expected) in [
        (vec!["**/alpha/**", "zeta/**"], [false, true, true]),
        (vec!["**/alpha/**", "[", "zeta/**"], [false, true, true]),
        (vec!["..."], [true, false, false]),
        (vec!["...", "["], [true, false, false]),
        (
            vec!["**/alpha/**", "...", "[", "zeta/**"],
            [true, true, true],
        ),
        (vec!["[", "{"], [false, false, false]),
        (vec![], [false, false, false]),
    ] {
        let settings = settings_with_patterns(setting, &patterns);
        let matcher = match setting {
            "file_scan_exclusions" => &settings.file_scan_exclusions,
            "file_scan_inclusions" => &settings.file_scan_inclusions,
            "hidden_files" => &settings.hidden_files,
            "read_only_files" => &settings.read_only_files,
            _ => unreachable!(),
        };
        for (path, expected) in [".git", "alpha/file.txt", "zeta/file.txt"]
            .into_iter()
            .zip(expected)
        {
            assert_eq!(
                matcher.is_match(rel_path(path)),
                expected,
                "{setting}: {patterns:?} matching {path}"
            );
        }
        assert!(!matcher.is_match(rel_path("unmatched/file.txt")));
    }
}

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

#[test]
fn test_invalid_exclusion_addition_preserves_git() {
    let settings = settings_with_patterns("file_scan_exclusions", &["...", "["]);
    assert!(settings.is_path_excluded(rel_path(".git/config")));
    assert!(settings.is_path_excluded(rel_path("nested/.git/config")));
}

#[test]
fn test_invalid_file_scan_inclusions() {
    assert_file_pattern_settings("file_scan_inclusions");
}

#[test]
fn test_invalid_hidden_files() {
    assert_file_pattern_settings("hidden_files");
}

#[test]
fn test_invalid_read_only_files() {
    assert_file_pattern_settings("read_only_files");
}

#[test]
fn test_invalid_direct_inclusions_do_not_include_parents() {
    let settings =
        settings_with_patterns("file_scan_inclusions", &["ignored/[", "valid/nested/**"]);
    assert!(!settings.is_path_always_included(rel_path("ignored"), true));
    assert!(!settings.is_path_always_included(rel_path("ignored/file.txt"), false));
    assert!(settings.is_path_always_included(rel_path("valid"), true));
    assert!(settings.is_path_always_included(rel_path("valid/nested"), true));
    assert!(settings.is_path_always_included(rel_path("valid/nested/file.txt"), false));
}

#[test]
fn test_inclusions_preserve_brace_patterns() {
    for (pattern, files) in [
        (
            "ignored/{one/two,three}/file.rs",
            ["ignored/one/two/file.rs", "ignored/three/file.rs"],
        ),
        (
            "{one/two,three}/file.rs",
            ["one/two/file.rs", "three/file.rs"],
        ),
    ] {
        assert!(PathMatcher::new([pattern], PathStyle::local()).is_ok());
        let settings =
            settings_with_patterns("file_scan_inclusions", &[pattern, "valid/nested/**"]);
        for file in files {
            assert!(settings.is_path_always_included(rel_path(file), false));
            for parent in rel_path(file)
                .ancestors()
                .skip(1)
                .filter(|path| !path.is_empty())
            {
                assert!(
                    settings.is_path_always_included(parent, true),
                    "{pattern}: missing ancestor {parent:?}"
                );
            }
        }
        assert!(settings.is_path_always_included(rel_path("valid"), true));
        assert!(settings.is_path_always_included(rel_path("valid/nested/file.txt"), false));
        assert!(!settings.is_path_always_included(rel_path("unmatched/file.txt"), false));
        assert!(
            !settings.is_path_always_included(rel_path("unmatched"), true),
            "{pattern}: unexpected ancestor"
        );
    }
}

#[test]
fn test_inclusion_parents_close_nested_braces() {
    let settings = settings_with_patterns("file_scan_inclusions", &["{a/{b,c},d}/file.rs"]);
    for directory in ["a", "a/b", "a/c", "d"] {
        assert!(
            settings.is_path_always_included(rel_path(directory), true),
            "missing ancestor {directory}"
        );
    }
    for directory in ["b", "c", "unmatched"] {
        assert!(
            !settings.is_path_always_included(rel_path(directory), true),
            "unexpected ancestor {directory}"
        );
    }
    assert!(settings.is_path_always_included(rel_path("a/b/file.rs"), false));
    assert!(settings.is_path_always_included(rel_path("d/file.rs"), false));
}

#[test]
fn test_inclusion_parents_close_braces_around_character_classes() {
    let settings = settings_with_patterns("file_scan_inclusions", &["{a,[x/y]z}/file.rs"]);
    assert!(settings.is_path_always_included(rel_path("a"), true));
    assert!(settings.is_path_always_included(rel_path("xz"), true));
    assert!(settings.is_path_always_included(rel_path("a/file.rs"), false));
    assert!(settings.is_path_always_included(rel_path("xz/file.rs"), false));
}

#[test]
fn test_inclusion_parents_preserve_literal_braces() {
    let mut patterns = vec!["ignored/[{]one/file.rs"];
    if PathStyle::local().is_posix() {
        patterns.push(r"ignored/\{one/file.rs");
    }
    for pattern in patterns {
        let settings = settings_with_patterns("file_scan_inclusions", &[pattern]);
        assert!(settings.is_path_always_included(rel_path("ignored/{one/file.rs"), false));
        assert!(settings.is_path_always_included(rel_path("ignored/{one"), true));
        assert!(settings.is_path_always_included(rel_path("ignored"), true));
        assert!(!settings.is_path_always_included(rel_path("ignored/other/file.rs"), false));
    }
}

#[test]
fn test_inclusion_parents_preserve_escaping() {
    let settings = settings_with_patterns("file_scan_inclusions", &[r"{one\/two,three}/file.rs"]);
    assert!(settings.is_path_always_included(rel_path("one/two/file.rs"), false));
    assert!(settings.is_path_always_included(rel_path("one/two"), true));
    assert!(settings.is_path_always_included(rel_path("one"), true));

    let settings = settings_with_patterns("file_scan_inclusions", &[r"ignored\/nested/file.rs"]);
    assert!(settings.is_path_always_included(rel_path("ignored/nested/file.rs"), false));
    assert!(settings.is_path_always_included(rel_path("ignored/nested"), true));
    assert!(settings.is_path_always_included(rel_path("ignored"), true));
}

#[test]
fn test_inclusion_parents_preserve_character_classes() {
    let settings = settings_with_patterns("file_scan_inclusions", &[r"[a\]cache/file.rs"]);
    assert!(settings.is_path_always_included(rel_path("acache/file.rs"), false));
    assert!(settings.is_path_always_included(rel_path("acache"), true));
    assert!(!settings.is_path_always_included(rel_path("unmatched"), true));
}

#[test]
fn test_private_files_preserves_valid_patterns() {
    let settings = settings_with_patterns("private_files", &["**/private/**"]);
    assert!(settings.is_path_private(rel_path("private/file.txt")));
    assert!(settings.is_path_private(rel_path(".env.local")));

    let settings = settings_with_patterns("private_files", &["**/private/**", "["]);
    assert!(settings.is_path_private(rel_path("private/file.txt")));
    assert!(settings.is_path_private(rel_path(".env.local")));
    assert!(!settings.is_path_private(rel_path("src/main.rs")));
    assert!(PathMatcher::new(["**/private/**", "["], PathStyle::local()).is_err());

    for patterns in [&["["][..], &[][..]] {
        let settings = settings_with_patterns("private_files", patterns);
        assert!(settings.is_path_private(rel_path(".env.local")));
        assert!(!settings.is_path_private(rel_path("private/file.txt")));
    }
}

#[test]
fn test_is_path_read_only_with_glob_patterns() {
    let settings = make_settings_with_read_only(&["**/generated/**", "**/*.gen.rs"]);

    let generated_file =
        RelPath::new(Path::new("src/generated/schema.rs"), PathStyle::local()).unwrap();
    assert!(
        settings.is_path_read_only(&generated_file),
        "Files in generated directory should be read-only"
    );

    let gen_rs_file = RelPath::new(Path::new("src/types.gen.rs"), PathStyle::local()).unwrap();
    assert!(
        settings.is_path_read_only(&gen_rs_file),
        "Files with .gen.rs extension should be read-only"
    );

    let regular_file = RelPath::new(Path::new("src/main.rs"), PathStyle::local()).unwrap();
    assert!(
        !settings.is_path_read_only(&regular_file),
        "Regular files should not be read-only"
    );

    let similar_name = RelPath::new(Path::new("src/generator.rs"), PathStyle::local()).unwrap();
    assert!(
        !settings.is_path_read_only(&similar_name),
        "Files with 'generator' in name but not in generated dir should not be read-only"
    );
}

#[test]
fn test_is_path_read_only_with_specific_paths() {
    let settings = make_settings_with_read_only(&["vendor/**", "node_modules/**"]);

    let vendor_file = RelPath::new(Path::new("vendor/lib/package.js"), PathStyle::local()).unwrap();
    assert!(
        settings.is_path_read_only(&vendor_file),
        "Files in vendor directory should be read-only"
    );

    let node_modules_file = RelPath::new(
        Path::new("node_modules/lodash/index.js"),
        PathStyle::local(),
    )
    .unwrap();
    assert!(
        settings.is_path_read_only(&node_modules_file),
        "Files in node_modules should be read-only"
    );

    let src_file = RelPath::new(Path::new("src/app.js"), PathStyle::local()).unwrap();
    assert!(
        !settings.is_path_read_only(&src_file),
        "Files in src should not be read-only"
    );
}

#[test]
fn test_is_path_read_only_empty_patterns() {
    let settings = make_settings_with_read_only(&[]);

    let any_file = RelPath::new(Path::new("src/main.rs"), PathStyle::local()).unwrap();
    assert!(
        !settings.is_path_read_only(&any_file),
        "No files should be read-only when patterns are empty"
    );
}

#[test]
fn test_is_path_read_only_with_extension_pattern() {
    let settings = make_settings_with_read_only(&["**/*.lock", "**/*.min.js"]);

    let lock_file = RelPath::new(Path::new("Cargo.lock"), PathStyle::local()).unwrap();
    assert!(
        settings.is_path_read_only(&lock_file),
        "Lock files should be read-only"
    );

    let nested_lock =
        RelPath::new(Path::new("packages/app/yarn.lock"), PathStyle::local()).unwrap();
    assert!(
        settings.is_path_read_only(&nested_lock),
        "Nested lock files should be read-only"
    );

    let minified_js = RelPath::new(Path::new("dist/bundle.min.js"), PathStyle::local()).unwrap();
    assert!(
        settings.is_path_read_only(&minified_js),
        "Minified JS files should be read-only"
    );

    let regular_js = RelPath::new(Path::new("src/app.js"), PathStyle::local()).unwrap();
    assert!(
        !settings.is_path_read_only(&regular_js),
        "Regular JS files should not be read-only"
    );
}

#[expect(clippy::unwrap_used, reason = "Has to return an error")]
fn matcher_of(patterns: &[&str]) -> PathMatcher {
    PathMatcher::new(
        patterns.iter().map(|pattern| pattern.to_string()),
        PathStyle::local(),
    )
    .unwrap()
}

fn empty_settings() -> WorktreeSettings {
    WorktreeSettings {
        prevent_sharing_in_public_channels: false,
        file_scan_exclusions: PathMatcher::default(),
        file_scan_inclusions: PathMatcher::default(),
        excluded_directories: PathMatcher::default(),
        parent_dir_scan_inclusions: PathMatcher::default(),
        scan_symlinks: Default::default(),
        file_scan_depth: None,
        private_files: PathMatcher::default(),
        hidden_files: PathMatcher::default(),
        read_only_files: PathMatcher::default(),
    }
}

type PathRule = fn(&mut WorktreeSettings, PathMatcher, &RelPath) -> bool;

#[test]
fn each_path_setting_matches_whole_components_and_what_is_below_them() {
    let hidden: PathRule = |settings, matcher, path| {
        settings.hidden_files = matcher;
        settings.is_path_hidden(path)
    };
    let private: PathRule = |settings, matcher, path| {
        settings.private_files = matcher;
        settings.is_path_private(path)
    };
    let read_only: PathRule = |settings, matcher, path| {
        settings.read_only_files = matcher;
        settings.is_path_read_only(path)
    };
    let excluded: PathRule = |settings, matcher, path| {
        settings.file_scan_exclusions = matcher;
        settings.is_path_excluded(path)
    };
    let child_excluded: PathRule = |settings, matcher, path| {
        settings.file_scan_exclusions = matcher;
        settings.is_child_of_included_directory_excluded(path)
    };
    for (name, rule, pattern, path, expected) in [
        ("hidden", hidden, "secret", "a/secret/file.rs", true),
        ("hidden", hidden, "secret", "secretive/file.rs", false),
        ("hidden", hidden, "secret", "src/secretive", false),
        ("hidden", hidden, "secret", "", false),
        (
            "hidden",
            hidden,
            "**/generated/**",
            "src/generated/schema.rs",
            true,
        ),
        ("private", private, "private", "a/private/key.pem", true),
        ("private", private, "private", "privateer/key.pem", false),
        (
            "read only",
            read_only,
            "vendor/**",
            "vendor/lib/package.js",
            true,
        ),
        (
            "read only",
            read_only,
            "vendor/**",
            "src/vendor/file.js",
            false,
        ),
        ("read only", read_only, "**/*.lock", "Cargo.lock", true),
        ("read only", read_only, "**/*.lock", "Cargo.lock.bak", false),
        (
            "read only",
            read_only,
            "generated.rs",
            "generated.rs.bak",
            false,
        ),
        (
            "read only",
            read_only,
            "schemas",
            "api/schemas/file.json",
            false,
        ),
        (
            "excluded",
            excluded,
            "secret",
            "a/secret/deep/file.rs",
            true,
        ),
        ("excluded", excluded, "secret", "a/secretive/file.rs", false),
        ("excluded", excluded, "**/alpha/**", "x/alpha/y/z.rs", true),
        ("child excluded", child_excluded, "secret", "a/secret", true),
        (
            "child excluded",
            child_excluded,
            "secret",
            "secret/deep/file.rs",
            true,
        ),
        (
            "child excluded",
            child_excluded,
            "secret",
            "a/secret/deep/file.rs",
            false,
        ),
        ("child excluded", child_excluded, "*.log", "app.log", true),
    ] {
        assert_eq!(
            rule(
                &mut empty_settings(),
                matcher_of(&[pattern]),
                rel_path(path)
            ),
            expected,
            "{name}: {pattern} on {path:?}"
        );
    }
}

#[test]
fn an_excluded_directory_keeps_itself_and_excludes_what_is_inside() {
    for (pattern, path, is_directory_excluded, is_inside, is_path_excluded) in [
        ("web/node_modules", "web/node_modules", true, false, false),
        (
            "web/node_modules",
            "web/node_modules/react/index.js",
            false,
            true,
            true,
        ),
        ("web/node_modules", "web/src/index.ts", false, false, false),
        ("build", "a/build", true, false, false),
        ("build", "a/build/out.o", false, true, true),
        (
            "packages/*/dist",
            "packages/web/dist/bundle.js",
            false,
            true,
            true,
        ),
        ("**", "", false, false, false),
    ] {
        let mut settings = empty_settings();
        settings.excluded_directories = matcher_of(&[pattern]);
        let path = rel_path(path);
        assert_eq!(
            (
                settings.is_directory_excluded(path),
                settings.is_path_in_excluded_directory(path),
                settings.is_path_excluded(path),
            ),
            (is_directory_excluded, is_inside, is_path_excluded),
            "{pattern} on {path:?}"
        );
    }
}

#[test]
fn inclusions_match_files_and_folders_with_their_own_patterns() {
    for (files, folders, path, is_directory, expected) in [
        ("src", "src", "src/sub", true, true),
        ("src", "src", "srcx", true, false),
        ("src", "parent", "src/main.rs", false, true),
        ("src", "parent", "other/main.rs", false, false),
        ("docs/*.md", "docs", "docs/readme.md", false, true),
        ("docs/*.md", "docs", "docs/image.png", false, false),
        ("docs/*.md", "docs", "other", true, false),
    ] {
        let mut settings = empty_settings();
        settings.file_scan_inclusions = matcher_of(&[files]);
        settings.parent_dir_scan_inclusions = matcher_of(&[folders]);
        assert_eq!(
            settings.is_path_always_included(rel_path(path), is_directory),
            expected,
            "{files}, {folders} on {path}"
        );
    }
}

#[test]
fn a_path_outside_the_project_can_be_read_only() {
    for (pattern, path, expected) in [
        ("vendor", "vendor/lib.rs", true),
        ("**/generated/**", "/repo/generated/a.rs", true),
        ("**/*.lock", "/repo/Cargo.lock", true),
        ("**/*.lock", "/repo/src/main.rs", false),
    ] {
        let mut settings = empty_settings();
        settings.read_only_files = matcher_of(&[pattern]);
        assert_eq!(
            settings.is_std_path_read_only(Path::new(path)),
            expected,
            "{pattern} on {path}"
        );
    }
}

#[test]
fn directories_excluded_in_the_app_add_to_those_of_the_settings() {
    let mut settings = empty_settings();
    settings.excluded_directories = matcher_of(&["one"]);
    let added = ["one".to_string(), "[".to_string(), "two".to_string()];
    let settings = settings.with_excluded_directories(&added);
    for (directory, expected) in [("one", true), ("two", true), ("three", false)] {
        assert_eq!(
            settings.is_directory_excluded(rel_path(directory)),
            expected,
            "{directory}"
        );
    }
}

#[test]
fn excluded_directories_are_remembered_for_each_project_root() {
    let mut excluded = IdeExcludedDirectories::default();
    let first: std::sync::Arc<Path> = Path::new("/first").into();
    let second: std::sync::Arc<Path> = Path::new("/second").into();
    excluded.set_for_worktree(first.clone(), vec!["old".to_string()]);
    excluded.set_for_worktree(first.clone(), vec!["a".to_string()]);
    excluded.set_for_worktree(second.clone(), vec!["b".to_string()]);
    assert_eq!(excluded.for_worktree(&first), ["a"]);
    excluded.set_for_worktree(first.clone(), Vec::new());
    assert!(excluded.for_worktree(&first).is_empty());
    assert_eq!(excluded.for_worktree(&second), ["b"]);
}
