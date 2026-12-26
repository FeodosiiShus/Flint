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
fn extra_matcher(patterns: &[&str]) -> PathMatcher {
    PathMatcher::new(
        patterns.iter().map(|pattern| pattern.to_string()),
        PathStyle::local(),
    )
    .unwrap()
}

fn extra_settings() -> WorktreeSettings {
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

macro_rules! extra_hidden_case {
    ($name:ident, $patterns:expr, $path:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let patterns: &[&str] = &$patterns;
            let path: &str = $path;
            let expected: bool = $expected;
            let mut settings = extra_settings();
            settings.hidden_files = extra_matcher(patterns);
            assert_eq!(
                settings.is_path_hidden(rel_path(path)),
                expected,
                "patterns {:?}, path {:?}",
                patterns,
                path
            );
        }
    };
}

extra_hidden_case!(extra_hidden_exact_dir, ["secret"], "secret", true);
extra_hidden_case!(
    extra_hidden_child_of_literal_pattern,
    ["secret"],
    "secret/file.rs",
    true
);
extra_hidden_case!(
    extra_hidden_ends_with_literal_pattern,
    ["secret"],
    "a/secret",
    true
);
extra_hidden_case!(
    extra_hidden_deep_descendant_of_ending_match,
    ["secret"],
    "a/secret/file.rs",
    true
);
extra_hidden_case!(
    extra_hidden_similar_prefix_is_not_hidden,
    ["secret"],
    "secretive/file.rs",
    false
);
extra_hidden_case!(
    extra_hidden_similar_suffix_is_not_hidden,
    ["secret"],
    "src/secretive",
    false
);
extra_hidden_case!(
    extra_hidden_unrelated_file,
    ["secret"],
    "src/main.rs",
    false
);
extra_hidden_case!(extra_hidden_empty_path, ["secret"], "", false);
extra_hidden_case!(extra_hidden_vendor_file, ["vendor"], "vendor/lib.rs", true);
extra_hidden_case!(
    extra_hidden_nested_vendor_file,
    ["vendor"],
    "packages/app/vendor/lib.rs",
    true
);
extra_hidden_case!(
    extra_hidden_vendor_directory_itself,
    ["vendor"],
    "packages/vendor",
    true
);
extra_hidden_case!(
    extra_hidden_vendored_is_distinct,
    ["vendor"],
    "vendored/lib.rs",
    false
);
extra_hidden_case!(
    extra_hidden_multiple_patterns_build,
    ["build", "dist"],
    "build/a.o",
    true
);
extra_hidden_case!(
    extra_hidden_multiple_patterns_dist,
    ["build", "dist"],
    "dist/a.js",
    true
);
extra_hidden_case!(
    extra_hidden_multiple_patterns_nested_build,
    ["build", "dist"],
    "x/build/a.o",
    true
);
extra_hidden_case!(
    extra_hidden_multiple_patterns_nested_dist,
    ["build", "dist"],
    "x/dist/a.js",
    true
);
extra_hidden_case!(
    extra_hidden_multiple_patterns_non_match,
    ["build", "dist"],
    "x/distx/a.js",
    false
);
extra_hidden_case!(
    extra_hidden_multiple_patterns_rebuild,
    ["build", "dist"],
    "rebuild/a.o",
    false
);
extra_hidden_case!(
    extra_hidden_glob_direct,
    ["**/generated/**"],
    "generated/file.rs",
    true
);
extra_hidden_case!(
    extra_hidden_glob_nested,
    ["**/generated/**"],
    "src/generated/schema.rs",
    true
);
extra_hidden_case!(
    extra_hidden_glob_similar,
    ["**/generated/**"],
    "generated2/file.rs",
    false
);
extra_hidden_case!(
    extra_hidden_glob_file,
    ["**/generated/**"],
    "src/main.rs",
    false
);

macro_rules! extra_private_case {
    ($name:ident, $patterns:expr, $path:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let patterns: &[&str] = &$patterns;
            let path: &str = $path;
            let expected: bool = $expected;
            let mut settings = extra_settings();
            settings.private_files = extra_matcher(patterns);
            assert_eq!(settings.is_path_private(rel_path(path)), expected);
        }
    };
}

extra_private_case!(extra_private_exact_dir, ["private"], "private", true);
extra_private_case!(extra_private_child, ["private"], "private/key.pem", true);
extra_private_case!(
    extra_private_nested_child,
    ["private"],
    "a/private/key.pem",
    true
);
extra_private_case!(
    extra_private_trailing_segment,
    ["private"],
    "config/private",
    true
);
extra_private_case!(
    extra_private_similar_prefix,
    ["private"],
    "privateer/key.pem",
    false
);
extra_private_case!(
    extra_private_similar_suffix,
    ["private"],
    "config/privateer",
    false
);
extra_private_case!(extra_private_unrelated, ["private"], "src/main.rs", false);
extra_private_case!(
    extra_private_glob_direct,
    ["**/private/**"],
    "private/file.txt",
    true
);
extra_private_case!(
    extra_private_glob_nested,
    ["**/private/**"],
    "src/private/file.txt",
    true
);
extra_private_case!(
    extra_private_glob_unmatched,
    ["**/private/**"],
    "src/public/file.txt",
    false
);
extra_private_case!(extra_private_empty_path, ["private"], "", false);
extra_private_case!(
    extra_private_multi_pattern_second,
    ["secrets", "keys"],
    "keys/id_rsa",
    true
);

macro_rules! extra_read_only_case {
    ($name:ident, $patterns:expr, $path:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let patterns: &[&str] = &$patterns;
            let path: &str = $path;
            let expected: bool = $expected;
            let mut settings = extra_settings();
            settings.read_only_files = extra_matcher(patterns);
            assert_eq!(
                settings.is_path_read_only(rel_path(path)),
                expected,
                "patterns {:?}, path {:?}",
                patterns,
                path
            );
        }
    };
}

extra_read_only_case!(
    extra_read_only_vendor_child,
    ["vendor/**"],
    "vendor/lib/package.js",
    true
);
extra_read_only_case!(
    extra_read_only_vendor_similar,
    ["vendor/**"],
    "vendorish/file.js",
    false
);
extra_read_only_case!(
    extra_read_only_vendor_nested,
    ["vendor/**"],
    "src/vendor/file.js",
    false
);
extra_read_only_case!(
    extra_read_only_node_modules,
    ["node_modules/**"],
    "node_modules/lodash/index.js",
    true
);
extra_read_only_case!(
    extra_read_only_nested_node_modules,
    ["**/node_modules/**"],
    "packages/web/node_modules/react/index.js",
    true
);
extra_read_only_case!(extra_read_only_lock_root, ["**/*.lock"], "Cargo.lock", true);
extra_read_only_case!(
    extra_read_only_lock_nested,
    ["**/*.lock"],
    "packages/app/yarn.lock",
    true
);
extra_read_only_case!(
    extra_read_only_lock_similar,
    ["**/*.lock"],
    "Cargo.lock.bak",
    false
);
extra_read_only_case!(
    extra_read_only_generated_extension,
    ["**/*.gen.rs"],
    "src/types.gen.rs",
    true
);
extra_read_only_case!(
    extra_read_only_generated_extension_similar,
    ["**/*.gen.rs"],
    "src/generator.rs",
    false
);
extra_read_only_case!(
    extra_read_only_generated_directory,
    ["**/generated/**"],
    "src/generated/schema.rs",
    true
);
extra_read_only_case!(
    extra_read_only_generated_directory_similar,
    ["**/generated/**"],
    "src/generated2/schema.rs",
    false
);
extra_read_only_case!(
    extra_read_only_minified_nested,
    ["**/*.min.js"],
    "dist/bundle.min.js",
    true
);
extra_read_only_case!(
    extra_read_only_minified_root,
    ["**/*.min.js"],
    "bundle.min.js",
    true
);
extra_read_only_case!(
    extra_read_only_regular_js,
    ["**/*.min.js"],
    "src/app.js",
    false
);
extra_read_only_case!(
    extra_read_only_regular_rs,
    ["**/*.gen.rs", "**/generated/**"],
    "src/main.rs",
    false
);
extra_read_only_case!(
    extra_read_only_multiple_directories,
    ["vendor/**", "node_modules/**"],
    "node_modules/pkg/index.js",
    true
);
extra_read_only_case!(
    extra_read_only_multiple_directories_unmatched,
    ["vendor/**", "node_modules/**"],
    "src/index.js",
    false
);
extra_read_only_case!(
    extra_read_only_exact_source,
    ["generated.rs"],
    "generated.rs",
    true
);
extra_read_only_case!(
    extra_read_only_exact_source_prefix,
    ["generated.rs"],
    "generated.rs.bak",
    false
);
extra_read_only_case!(extra_read_only_no_patterns, [], "src/main.rs", false);
extra_read_only_case!(
    extra_read_only_literal_middle_segment,
    ["schemas"],
    "api/schemas/file.json",
    false
);

#[test]
fn extra_std_path_read_only_matches_literal_prefix() {
    let mut settings = extra_settings();
    settings.read_only_files = extra_matcher(&["vendor"]);
    assert!(settings.is_std_path_read_only(Path::new("vendor/lib.rs")));
    assert!(settings.is_std_path_read_only(Path::new("vendor")));
    assert!(!settings.is_std_path_read_only(Path::new("src/main.rs")));
}

#[test]
fn extra_std_path_read_only_matches_absolute_glob() {
    let mut settings = extra_settings();
    settings.read_only_files = extra_matcher(&["**/generated/**"]);
    assert!(settings.is_std_path_read_only(Path::new("/repo/src/generated/file.rs")));
    assert!(!settings.is_std_path_read_only(Path::new("/repo/src/main.rs")));
}

#[test]
fn extra_std_path_read_only_empty_patterns() {
    let settings = extra_settings();
    assert!(!settings.is_std_path_read_only(Path::new("/repo/src/main.rs")));
    assert!(!settings.is_std_path_read_only(Path::new("Cargo.lock")));
}

#[test]
fn extra_std_path_read_only_lock_extension() {
    let mut settings = extra_settings();
    settings.read_only_files = extra_matcher(&["**/*.lock"]);
    assert!(settings.is_std_path_read_only(Path::new("/repo/Cargo.lock")));
    assert!(!settings.is_std_path_read_only(Path::new("/repo/Cargo.toml")));
}

macro_rules! extra_child_exclusion_case {
    ($name:ident, $patterns:expr, $path:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let patterns: &[&str] = &$patterns;
            let path: &str = $path;
            let expected: bool = $expected;
            let mut settings = extra_settings();
            settings.file_scan_exclusions = extra_matcher(patterns);
            assert_eq!(
                settings.is_child_of_included_directory_excluded(rel_path(path)),
                expected
            );
        }
    };
}

extra_child_exclusion_case!(extra_child_exclusion_exact, ["secret"], "secret", true);
extra_child_exclusion_case!(
    extra_child_exclusion_child,
    ["secret"],
    "secret/file.rs",
    true
);
extra_child_exclusion_case!(extra_child_exclusion_trailing, ["secret"], "a/secret", true);
extra_child_exclusion_case!(
    extra_child_exclusion_deep_child_matches_directly,
    ["secret"],
    "secret/deep/file.rs",
    true
);
extra_child_exclusion_case!(
    extra_child_exclusion_similar,
    ["secret"],
    "secretive/file.rs",
    false
);
extra_child_exclusion_case!(
    extra_child_exclusion_unrelated,
    ["secret"],
    "src/main.rs",
    false
);
extra_child_exclusion_case!(
    extra_child_exclusion_glob,
    ["**/alpha/**"],
    "alpha/file.txt",
    true
);
extra_child_exclusion_case!(
    extra_child_exclusion_glob_other,
    ["**/alpha/**"],
    "zeta/file.txt",
    false
);
extra_child_exclusion_case!(extra_child_exclusion_empty_path, ["secret"], "", false);
extra_child_exclusion_case!(
    extra_child_exclusion_log_extension,
    ["*.log"],
    "app.log",
    true
);
extra_child_exclusion_case!(
    extra_child_exclusion_log_extension_unmatched,
    ["*.log"],
    "app.txt",
    false
);
extra_child_exclusion_case!(
    extra_child_exclusion_nested_literal_only_self,
    ["secret"],
    "a/secret/deep/file.rs",
    false
);

macro_rules! extra_path_exclusion_case {
    ($name:ident, $patterns:expr, $path:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let patterns: &[&str] = &$patterns;
            let path: &str = $path;
            let expected: bool = $expected;
            let mut settings = extra_settings();
            settings.file_scan_exclusions = extra_matcher(patterns);
            assert_eq!(settings.is_path_excluded(rel_path(path)), expected);
        }
    };
}

extra_path_exclusion_case!(extra_path_exclusion_exact, ["secret"], "secret", true);
extra_path_exclusion_case!(
    extra_path_exclusion_descendant,
    ["secret"],
    "secret/deep/file.rs",
    true
);
extra_path_exclusion_case!(
    extra_path_exclusion_nested_ancestor,
    ["secret"],
    "a/secret/deep/file.rs",
    true
);
extra_path_exclusion_case!(
    extra_path_exclusion_nested_ancestor_itself,
    ["secret"],
    "a/secret",
    true
);
extra_path_exclusion_case!(
    extra_path_exclusion_similar,
    ["secret"],
    "a/secretive/file.rs",
    false
);
extra_path_exclusion_case!(
    extra_path_exclusion_unrelated,
    ["secret"],
    "src/main.rs",
    false
);
extra_path_exclusion_case!(
    extra_path_exclusion_glob_ancestor,
    ["**/alpha/**"],
    "x/alpha/y/z.rs",
    true
);
extra_path_exclusion_case!(
    extra_path_exclusion_glob_unmatched,
    ["**/alpha/**"],
    "x/beta/y/z.rs",
    false
);
extra_path_exclusion_case!(extra_path_exclusion_empty_path, ["secret"], "", false);
extra_path_exclusion_case!(
    extra_path_exclusion_multiple_patterns,
    ["build", "dist"],
    "a/build/file",
    true
);

macro_rules! extra_excluded_dir_case {
    ($name:ident, $patterns:expr, $path:expr, $method:ident, $expected:expr) => {
        #[test]
        fn $name() {
            let patterns: &[&str] = &$patterns;
            let path: &str = $path;
            let expected: bool = $expected;
            let mut settings = extra_settings();
            settings.excluded_directories = extra_matcher(patterns);
            assert_eq!(
                settings.$method(rel_path(path)),
                expected,
                "patterns {:?}, path {:?}",
                patterns,
                path
            );
        }
    };
}

extra_excluded_dir_case!(
    extra_dir_excluded_exact,
    ["web/node_modules"],
    "web/node_modules",
    is_directory_excluded,
    true
);
extra_excluded_dir_case!(
    extra_dir_excluded_not_inside_itself,
    ["web/node_modules"],
    "web/node_modules",
    is_path_in_excluded_directory,
    false
);
extra_excluded_dir_case!(
    extra_dir_excluded_child_is_inside,
    ["web/node_modules"],
    "web/node_modules/react",
    is_path_in_excluded_directory,
    true
);
extra_excluded_dir_case!(
    extra_dir_excluded_grandchild_is_inside,
    ["web/node_modules"],
    "web/node_modules/react/index.js",
    is_path_in_excluded_directory,
    true
);
extra_excluded_dir_case!(
    extra_dir_excluded_sibling_not_inside,
    ["web/node_modules"],
    "web/src/index.ts",
    is_path_in_excluded_directory,
    false
);
extra_excluded_dir_case!(
    extra_dir_excluded_matched_dir_itself_not_path_excluded,
    ["web/node_modules"],
    "web/node_modules",
    is_path_excluded,
    false
);
extra_excluded_dir_case!(
    extra_dir_excluded_child_path_excluded,
    ["web/node_modules"],
    "web/node_modules/react/index.js",
    is_path_excluded,
    true
);
extra_excluded_dir_case!(
    extra_dir_excluded_sibling_path_not_excluded,
    ["web/node_modules"],
    "web/src/index.ts",
    is_path_excluded,
    false
);
extra_excluded_dir_case!(
    extra_dir_excluded_literal_nested,
    ["build"],
    "a/build",
    is_directory_excluded,
    true
);
extra_excluded_dir_case!(
    extra_dir_excluded_literal_nested_itself_not_path_excluded,
    ["build"],
    "a/build",
    is_path_excluded,
    false
);
extra_excluded_dir_case!(
    extra_dir_excluded_literal_nested_child_path_excluded,
    ["build"],
    "a/build/out.o",
    is_path_excluded,
    true
);
extra_excluded_dir_case!(
    extra_dir_excluded_root_never_excluded,
    ["**"],
    "",
    is_directory_excluded,
    false
);
extra_excluded_dir_case!(
    extra_dir_excluded_empty_matcher_not_excluded,
    [],
    "web/node_modules",
    is_directory_excluded,
    false
);
extra_excluded_dir_case!(
    extra_dir_excluded_glob_pattern,
    ["packages/*/dist"],
    "packages/web/dist",
    is_directory_excluded,
    true
);
extra_excluded_dir_case!(
    extra_dir_excluded_glob_child_path,
    ["packages/*/dist"],
    "packages/web/dist/bundle.js",
    is_path_excluded,
    true
);
extra_excluded_dir_case!(
    extra_dir_excluded_glob_sibling,
    ["packages/*/dist"],
    "packages/web/src/index.js",
    is_path_excluded,
    false
);

macro_rules! extra_inclusion_case {
    ($name:ident, $file_patterns:expr, $parent_patterns:expr, $path:expr, $is_dir:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let file_patterns: &[&str] = &$file_patterns;
            let parent_patterns: &[&str] = &$parent_patterns;
            let path: &str = $path;
            let is_dir: bool = $is_dir;
            let expected: bool = $expected;
            let mut settings = extra_settings();
            settings.file_scan_inclusions = extra_matcher(file_patterns);
            settings.parent_dir_scan_inclusions = extra_matcher(parent_patterns);
            assert_eq!(
                settings.is_path_always_included(rel_path(path), is_dir),
                expected,
                "path {:?}, is_dir {}",
                path,
                is_dir
            );
        }
    };
}

extra_inclusion_case!(
    extra_inclusion_dir_listed,
    ["src"],
    ["src"],
    "src",
    true,
    true
);
extra_inclusion_case!(
    extra_inclusion_dir_child,
    ["src"],
    ["src"],
    "src/sub",
    true,
    true
);
extra_inclusion_case!(
    extra_inclusion_dir_similar,
    ["src"],
    ["src"],
    "srcx",
    true,
    false
);
extra_inclusion_case!(
    extra_inclusion_file_within_listed,
    ["src"],
    ["parent"],
    "src/main.rs",
    false,
    true
);
extra_inclusion_case!(
    extra_inclusion_file_outside,
    ["src"],
    ["parent"],
    "other/main.rs",
    false,
    false
);
extra_inclusion_case!(
    extra_inclusion_file_does_not_use_parent_matcher,
    ["docs/*.md"],
    ["docs"],
    "docs/readme.md",
    false,
    true
);
extra_inclusion_case!(
    extra_inclusion_dir_does_not_use_file_matcher,
    ["docs/*.md"],
    ["docs"],
    "docs/readme.md",
    true,
    true
);
extra_inclusion_case!(
    extra_inclusion_dir_unmatched_parent,
    ["docs/*.md"],
    ["docs"],
    "other",
    true,
    false
);
extra_inclusion_case!(
    extra_inclusion_file_wrong_extension,
    ["docs/*.md"],
    ["docs"],
    "docs/image.png",
    false,
    false
);
extra_inclusion_case!(
    extra_inclusion_empty_matchers,
    [],
    [],
    "anything",
    false,
    false
);
extra_inclusion_case!(
    extra_inclusion_empty_dir_matchers,
    [],
    [],
    "anything",
    true,
    false
);
extra_inclusion_case!(
    extra_inclusion_literal_file,
    ["config.toml"],
    ["config.toml"],
    "config.toml",
    false,
    true
);
extra_inclusion_case!(
    extra_inclusion_glob_nested_file,
    ["**/nested/**"],
    ["a/nested"],
    "a/nested/file.rs",
    false,
    true
);
extra_inclusion_case!(
    extra_inclusion_glob_nested_dir,
    ["**/nested/**"],
    ["a/nested"],
    "a/nested",
    true,
    true
);

#[test]
fn extra_with_excluded_directories_appends_to_existing() {
    let mut settings = extra_settings();
    settings.excluded_directories = extra_matcher(&["one"]);
    let settings = settings.with_excluded_directories(&["two".to_string()]);
    assert!(settings.is_directory_excluded(rel_path("one")));
    assert!(settings.is_directory_excluded(rel_path("two")));
    assert!(!settings.is_directory_excluded(rel_path("three")));
}

#[test]
fn extra_with_excluded_directories_empty_keeps_existing() {
    let mut settings = extra_settings();
    settings.excluded_directories = extra_matcher(&["one"]);
    let settings = settings.with_excluded_directories(&[]);
    assert!(settings.is_directory_excluded(rel_path("one")));
}

#[test]
fn extra_with_excluded_directories_combines_repeated_and_new_patterns() {
    let mut settings = extra_settings();
    settings.excluded_directories = extra_matcher(&["same"]);
    let settings = settings.with_excluded_directories(&["same".to_string(), "other".to_string()]);
    assert!(settings.is_directory_excluded(rel_path("same")));
    assert!(settings.is_directory_excluded(rel_path("other")));
    assert!(!settings.is_directory_excluded(rel_path("unrelated")));
}

#[test]
fn extra_with_excluded_directories_ignores_invalid_patterns() {
    let settings =
        extra_settings().with_excluded_directories(&["[".to_string(), "valid".to_string()]);
    assert!(settings.is_directory_excluded(rel_path("valid")));
    assert!(!settings.is_directory_excluded(rel_path("other")));
}

#[test]
fn extra_ide_excluded_directories_empty_by_default() {
    let excluded = IdeExcludedDirectories::default();
    assert!(excluded.for_worktree(Path::new("/root")).is_empty());
}

#[test]
fn extra_ide_excluded_directories_store_for_root() {
    let mut excluded = IdeExcludedDirectories::default();
    let root: std::sync::Arc<Path> = std::sync::Arc::from(Path::new("/root"));
    excluded.set_for_worktree(root, vec!["node_modules".to_string()]);
    assert_eq!(
        excluded.for_worktree(Path::new("/root")).to_vec(),
        vec!["node_modules".to_string()]
    );
    assert!(excluded.for_worktree(Path::new("/other")).is_empty());
}

#[test]
fn extra_ide_excluded_directories_replace_for_same_root() {
    let mut excluded = IdeExcludedDirectories::default();
    let root: std::sync::Arc<Path> = std::sync::Arc::from(Path::new("/root"));
    excluded.set_for_worktree(root.clone(), vec!["one".to_string()]);
    excluded.set_for_worktree(root, vec!["two".to_string(), "three".to_string()]);
    assert_eq!(
        excluded.for_worktree(Path::new("/root")).to_vec(),
        vec!["two".to_string(), "three".to_string()]
    );
}

#[test]
fn extra_ide_excluded_directories_empty_removes_entry() {
    let mut excluded = IdeExcludedDirectories::default();
    let root: std::sync::Arc<Path> = std::sync::Arc::from(Path::new("/root"));
    excluded.set_for_worktree(root.clone(), vec!["one".to_string()]);
    excluded.set_for_worktree(root.clone(), vec![]);
    assert!(excluded.for_worktree(Path::new("/root")).is_empty());
    excluded.set_for_worktree(root, vec!["after".to_string()]);
    assert_eq!(
        excluded.for_worktree(Path::new("/root")).to_vec(),
        vec!["after".to_string()]
    );
}

#[test]
fn extra_ide_excluded_directories_isolated_between_roots() {
    let mut excluded = IdeExcludedDirectories::default();
    let first: std::sync::Arc<Path> = std::sync::Arc::from(Path::new("/first"));
    let second: std::sync::Arc<Path> = std::sync::Arc::from(Path::new("/second"));
    excluded.set_for_worktree(first, vec!["a".to_string()]);
    excluded.set_for_worktree(second, vec!["b".to_string()]);
    assert_eq!(
        excluded.for_worktree(Path::new("/first")).to_vec(),
        vec!["a".to_string()]
    );
    assert_eq!(
        excluded.for_worktree(Path::new("/second")).to_vec(),
        vec!["b".to_string()]
    );
}

#[test]
fn extra_ide_excluded_directories_remove_does_not_affect_other_roots() {
    let mut excluded = IdeExcludedDirectories::default();
    let first: std::sync::Arc<Path> = std::sync::Arc::from(Path::new("/first"));
    let second: std::sync::Arc<Path> = std::sync::Arc::from(Path::new("/second"));
    excluded.set_for_worktree(first.clone(), vec!["a".to_string()]);
    excluded.set_for_worktree(second, vec!["b".to_string()]);
    excluded.set_for_worktree(first, vec![]);
    assert!(excluded.for_worktree(Path::new("/first")).is_empty());
    assert_eq!(
        excluded.for_worktree(Path::new("/second")).to_vec(),
        vec!["b".to_string()]
    );
}

#[test]
fn extra_default_settings_scan_depth_is_five() {
    let content = SettingsContent::parse_json_with_comments(&settings::default_settings())
        .expect("default settings");
    let settings = WorktreeSettings::from_settings(&content);
    assert_eq!(settings.file_scan_depth, Some(5));
}

#[test]
fn extra_default_settings_excludes_node_modules_recursively() {
    let content = SettingsContent::parse_json_with_comments(&settings::default_settings())
        .expect("default settings");
    let settings = WorktreeSettings::from_settings(&content);
    assert!(settings.is_path_excluded(rel_path("node_modules/pkg/index.js")));
    assert!(settings.is_path_excluded(rel_path("packages/web/node_modules/pkg/index.js")));
}

#[test]
fn extra_default_settings_does_not_exclude_regular_source() {
    let content = SettingsContent::parse_json_with_comments(&settings::default_settings())
        .expect("default settings");
    let settings = WorktreeSettings::from_settings(&content);
    assert!(!settings.is_path_excluded(rel_path("src/main.rs")));
    assert!(!settings.is_directory_excluded(rel_path("src")));
}

#[test]
fn extra_default_settings_has_no_read_only_files() {
    let content = SettingsContent::parse_json_with_comments(&settings::default_settings())
        .expect("default settings");
    let settings = WorktreeSettings::from_settings(&content);
    assert!(!settings.is_path_read_only(rel_path("src/main.rs")));
    assert!(!settings.is_std_path_read_only(Path::new("src/main.rs")));
}
