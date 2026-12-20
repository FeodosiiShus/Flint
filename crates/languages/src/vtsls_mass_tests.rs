use super::*;

#[test]
fn scoped_paths_inside_0() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/file.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.ts");
}

#[test]
fn scoped_paths_inside_1() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/file.js").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.js");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_inside_2() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/src/main.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/main.ts");
    assert_eq!(javascript_path.as_unix_str(), "src/main.ts");
}

#[test]
fn scoped_paths_inside_3() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/src/index.tsx").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/index.tsx");
    assert_eq!(javascript_path.as_unix_str(), "src/index.tsx");
}

#[test]
fn scoped_paths_inside_4() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/src/app.jsx").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/app.jsx");
    assert_eq!(javascript_path.as_unix_str(), "src/app.jsx");
}

#[test]
fn scoped_paths_inside_5() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/lib/util.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "lib/util.ts");
    assert_eq!(javascript_path.as_unix_str(), "lib/util.ts");
}

#[test]
fn scoped_paths_inside_6() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/packages/a/src/index.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "packages/a/src/index.ts");
    assert_eq!(javascript_path.as_unix_str(), "packages/a/src/index.ts");
}

#[test]
fn scoped_paths_inside_7() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/deep/nested/dir/file.mts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "deep/nested/dir/file.mts");
    assert_eq!(javascript_path.as_unix_str(), "deep/nested/dir/file.mts");
}

#[test]
fn scoped_paths_inside_8() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/a.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "a.ts");
    assert_eq!(javascript_path.as_unix_str(), "a.ts");
}

#[test]
fn scoped_paths_inside_9() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/b.js").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "b.js");
    assert_eq!(javascript_path.as_unix_str(), "b.js");
}

#[test]
fn scoped_paths_inside_10() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/component.vue").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "component.vue");
    assert_eq!(javascript_path.as_unix_str(), "component.vue");
}

#[test]
fn scoped_paths_inside_11() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/test.spec.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "test.spec.ts");
    assert_eq!(javascript_path.as_unix_str(), "test.spec.ts");
}

#[test]
fn scoped_paths_inside_12() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/foo/bar/baz.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "foo/bar/baz.ts");
    assert_eq!(javascript_path.as_unix_str(), "foo/bar/baz.ts");
}

#[test]
fn scoped_paths_inside_13() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/README.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "README.ts");
    assert_eq!(javascript_path.as_unix_str(), "README.ts");
}

#[test]
fn scoped_paths_inside_14() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/types.d.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "types.d.ts");
    assert_eq!(javascript_path.as_unix_str(), "types.d.ts");
}

#[test]
fn scoped_paths_inside_15() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/index.mjs").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "index.mjs");
    assert_eq!(javascript_path.as_unix_str(), "index.mjs");
}

#[test]
fn scoped_paths_inside_16() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/index.cjs").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "index.cjs");
    assert_eq!(javascript_path.as_unix_str(), "index.cjs");
}

#[test]
fn scoped_paths_inside_17() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/src/foo/bar.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/foo/bar.ts");
    assert_eq!(javascript_path.as_unix_str(), "src/foo/bar.ts");
}

#[test]
fn scoped_paths_inside_18() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/src/foo/bar/baz/qux.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/foo/bar/baz/qux.ts");
    assert_eq!(javascript_path.as_unix_str(), "src/foo/bar/baz/qux.ts");
}

#[test]
fn scoped_paths_inside_19() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/one.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "one.ts");
    assert_eq!(javascript_path.as_unix_str(), "one.ts");
}

#[test]
fn scoped_paths_inside_20() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/two.tsx").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "two.tsx");
    assert_eq!(javascript_path.as_unix_str(), "two.tsx");
}

#[test]
fn scoped_paths_inside_21() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/three.js").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "three.js");
    assert_eq!(javascript_path.as_unix_str(), "three.js");
}

#[test]
fn scoped_paths_inside_22() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/four.jsx").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "four.jsx");
    assert_eq!(javascript_path.as_unix_str(), "four.jsx");
}

#[test]
fn scoped_paths_inside_23() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/packages/pkg-a/index.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "packages/pkg-a/index.ts");
    assert_eq!(javascript_path.as_unix_str(), "packages/pkg-a/index.ts");
}

#[test]
fn scoped_paths_inside_24() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/packages/pkg-b/src/lib.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "packages/pkg-b/src/lib.ts");
    assert_eq!(javascript_path.as_unix_str(), "packages/pkg-b/src/lib.ts");
}

#[test]
fn scoped_paths_inside_25() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/apps/web/src/main.tsx").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "apps/web/src/main.tsx");
    assert_eq!(javascript_path.as_unix_str(), "apps/web/src/main.tsx");
}

#[test]
fn scoped_paths_inside_26() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/apps/api/src/server.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "apps/api/src/server.ts");
    assert_eq!(javascript_path.as_unix_str(), "apps/api/src/server.ts");
}

#[test]
fn scoped_paths_inside_27() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/scripts/build.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "scripts/build.ts");
    assert_eq!(javascript_path.as_unix_str(), "scripts/build.ts");
}

#[test]
fn scoped_paths_inside_28() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/test/a.test.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "test/a.test.ts");
    assert_eq!(javascript_path.as_unix_str(), "test/a.test.ts");
}

#[test]
fn scoped_paths_inside_29() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/test/b.spec.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "test/b.spec.ts");
    assert_eq!(javascript_path.as_unix_str(), "test/b.spec.ts");
}

#[test]
fn scoped_paths_inside_30() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/x/y/z.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "x/y/z.ts");
    assert_eq!(javascript_path.as_unix_str(), "x/y/z.ts");
}

#[test]
fn scoped_paths_inside_31() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/m/n/o/p.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "m/n/o/p.ts");
    assert_eq!(javascript_path.as_unix_str(), "m/n/o/p.ts");
}

#[test]
fn scoped_paths_inside_32() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/dir/file-name.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "dir/file-name.ts");
    assert_eq!(javascript_path.as_unix_str(), "dir/file-name.ts");
}

#[test]
fn scoped_paths_inside_33() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/dir/file_name.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "dir/file_name.ts");
    assert_eq!(javascript_path.as_unix_str(), "dir/file_name.ts");
}

#[test]
fn scoped_paths_inside_34() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo/dir/file.name.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "dir/file.name.ts");
    assert_eq!(javascript_path.as_unix_str(), "dir/file.name.ts");
}

#[test]
fn scoped_paths_inside_35() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/file.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.ts");
}

#[test]
fn scoped_paths_inside_36() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/file.js").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.js");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_inside_37() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/src/main.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/main.ts");
    assert_eq!(javascript_path.as_unix_str(), "src/main.ts");
}

#[test]
fn scoped_paths_inside_38() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/src/index.tsx").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/index.tsx");
    assert_eq!(javascript_path.as_unix_str(), "src/index.tsx");
}

#[test]
fn scoped_paths_inside_39() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/src/app.jsx").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/app.jsx");
    assert_eq!(javascript_path.as_unix_str(), "src/app.jsx");
}

#[test]
fn scoped_paths_inside_40() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/lib/util.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "lib/util.ts");
    assert_eq!(javascript_path.as_unix_str(), "lib/util.ts");
}

#[test]
fn scoped_paths_inside_41() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/packages/a/src/index.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "packages/a/src/index.ts");
    assert_eq!(javascript_path.as_unix_str(), "packages/a/src/index.ts");
}

#[test]
fn scoped_paths_inside_42() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/deep/nested/dir/file.mts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "deep/nested/dir/file.mts");
    assert_eq!(javascript_path.as_unix_str(), "deep/nested/dir/file.mts");
}

#[test]
fn scoped_paths_inside_43() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/a.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "a.ts");
    assert_eq!(javascript_path.as_unix_str(), "a.ts");
}

#[test]
fn scoped_paths_inside_44() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/b.js").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "b.js");
    assert_eq!(javascript_path.as_unix_str(), "b.js");
}

#[test]
fn scoped_paths_inside_45() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/component.vue").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "component.vue");
    assert_eq!(javascript_path.as_unix_str(), "component.vue");
}

#[test]
fn scoped_paths_inside_46() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/test.spec.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "test.spec.ts");
    assert_eq!(javascript_path.as_unix_str(), "test.spec.ts");
}

#[test]
fn scoped_paths_inside_47() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/foo/bar/baz.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "foo/bar/baz.ts");
    assert_eq!(javascript_path.as_unix_str(), "foo/bar/baz.ts");
}

#[test]
fn scoped_paths_inside_48() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/README.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "README.ts");
    assert_eq!(javascript_path.as_unix_str(), "README.ts");
}

#[test]
fn scoped_paths_inside_49() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/types.d.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "types.d.ts");
    assert_eq!(javascript_path.as_unix_str(), "types.d.ts");
}

#[test]
fn scoped_paths_inside_50() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/index.mjs").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "index.mjs");
    assert_eq!(javascript_path.as_unix_str(), "index.mjs");
}

#[test]
fn scoped_paths_inside_51() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/index.cjs").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "index.cjs");
    assert_eq!(javascript_path.as_unix_str(), "index.cjs");
}

#[test]
fn scoped_paths_inside_52() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/src/foo/bar.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/foo/bar.ts");
    assert_eq!(javascript_path.as_unix_str(), "src/foo/bar.ts");
}

#[test]
fn scoped_paths_inside_53() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/src/foo/bar/baz/qux.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/foo/bar/baz/qux.ts");
    assert_eq!(javascript_path.as_unix_str(), "src/foo/bar/baz/qux.ts");
}

#[test]
fn scoped_paths_inside_54() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/one.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "one.ts");
    assert_eq!(javascript_path.as_unix_str(), "one.ts");
}

#[test]
fn scoped_paths_inside_55() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/two.tsx").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "two.tsx");
    assert_eq!(javascript_path.as_unix_str(), "two.tsx");
}

#[test]
fn scoped_paths_inside_56() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/three.js").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "three.js");
    assert_eq!(javascript_path.as_unix_str(), "three.js");
}

#[test]
fn scoped_paths_inside_57() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/four.jsx").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "four.jsx");
    assert_eq!(javascript_path.as_unix_str(), "four.jsx");
}

#[test]
fn scoped_paths_inside_58() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/packages/pkg-a/index.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "packages/pkg-a/index.ts");
    assert_eq!(javascript_path.as_unix_str(), "packages/pkg-a/index.ts");
}

#[test]
fn scoped_paths_inside_59() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/packages/pkg-b/src/lib.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "packages/pkg-b/src/lib.ts");
    assert_eq!(javascript_path.as_unix_str(), "packages/pkg-b/src/lib.ts");
}

#[test]
fn scoped_paths_inside_60() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/apps/web/src/main.tsx").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "apps/web/src/main.tsx");
    assert_eq!(javascript_path.as_unix_str(), "apps/web/src/main.tsx");
}

#[test]
fn scoped_paths_inside_61() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/apps/api/src/server.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "apps/api/src/server.ts");
    assert_eq!(javascript_path.as_unix_str(), "apps/api/src/server.ts");
}

#[test]
fn scoped_paths_inside_62() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/scripts/build.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "scripts/build.ts");
    assert_eq!(javascript_path.as_unix_str(), "scripts/build.ts");
}

#[test]
fn scoped_paths_inside_63() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/test/a.test.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "test/a.test.ts");
    assert_eq!(javascript_path.as_unix_str(), "test/a.test.ts");
}

#[test]
fn scoped_paths_inside_64() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/test/b.spec.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "test/b.spec.ts");
    assert_eq!(javascript_path.as_unix_str(), "test/b.spec.ts");
}

#[test]
fn scoped_paths_inside_65() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/x/y/z.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "x/y/z.ts");
    assert_eq!(javascript_path.as_unix_str(), "x/y/z.ts");
}

#[test]
fn scoped_paths_inside_66() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/m/n/o/p.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "m/n/o/p.ts");
    assert_eq!(javascript_path.as_unix_str(), "m/n/o/p.ts");
}

#[test]
fn scoped_paths_inside_67() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/dir/file-name.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "dir/file-name.ts");
    assert_eq!(javascript_path.as_unix_str(), "dir/file-name.ts");
}

#[test]
fn scoped_paths_inside_68() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/dir/file_name.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "dir/file_name.ts");
    assert_eq!(javascript_path.as_unix_str(), "dir/file_name.ts");
}

#[test]
fn scoped_paths_inside_69() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project/dir/file.name.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "dir/file.name.ts");
    assert_eq!(javascript_path.as_unix_str(), "dir/file.name.ts");
}

#[test]
fn scoped_paths_inside_70() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/file.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.ts");
}

#[test]
fn scoped_paths_inside_71() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/file.js").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.js");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_inside_72() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/src/main.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/main.ts");
    assert_eq!(javascript_path.as_unix_str(), "src/main.ts");
}

#[test]
fn scoped_paths_inside_73() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/src/index.tsx").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/index.tsx");
    assert_eq!(javascript_path.as_unix_str(), "src/index.tsx");
}

#[test]
fn scoped_paths_inside_74() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/src/app.jsx").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/app.jsx");
    assert_eq!(javascript_path.as_unix_str(), "src/app.jsx");
}

#[test]
fn scoped_paths_inside_75() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/lib/util.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "lib/util.ts");
    assert_eq!(javascript_path.as_unix_str(), "lib/util.ts");
}

#[test]
fn scoped_paths_inside_76() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/packages/a/src/index.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "packages/a/src/index.ts");
    assert_eq!(javascript_path.as_unix_str(), "packages/a/src/index.ts");
}

#[test]
fn scoped_paths_inside_77() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/deep/nested/dir/file.mts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "deep/nested/dir/file.mts");
    assert_eq!(javascript_path.as_unix_str(), "deep/nested/dir/file.mts");
}

#[test]
fn scoped_paths_inside_78() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/a.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "a.ts");
    assert_eq!(javascript_path.as_unix_str(), "a.ts");
}

#[test]
fn scoped_paths_inside_79() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/b.js").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "b.js");
    assert_eq!(javascript_path.as_unix_str(), "b.js");
}

#[test]
fn scoped_paths_inside_80() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/component.vue").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "component.vue");
    assert_eq!(javascript_path.as_unix_str(), "component.vue");
}

#[test]
fn scoped_paths_inside_81() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/test.spec.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "test.spec.ts");
    assert_eq!(javascript_path.as_unix_str(), "test.spec.ts");
}

#[test]
fn scoped_paths_inside_82() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/foo/bar/baz.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "foo/bar/baz.ts");
    assert_eq!(javascript_path.as_unix_str(), "foo/bar/baz.ts");
}

#[test]
fn scoped_paths_inside_83() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/README.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "README.ts");
    assert_eq!(javascript_path.as_unix_str(), "README.ts");
}

#[test]
fn scoped_paths_inside_84() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/types.d.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "types.d.ts");
    assert_eq!(javascript_path.as_unix_str(), "types.d.ts");
}

#[test]
fn scoped_paths_inside_85() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/index.mjs").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "index.mjs");
    assert_eq!(javascript_path.as_unix_str(), "index.mjs");
}

#[test]
fn scoped_paths_inside_86() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/index.cjs").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "index.cjs");
    assert_eq!(javascript_path.as_unix_str(), "index.cjs");
}

#[test]
fn scoped_paths_inside_87() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/src/foo/bar.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/foo/bar.ts");
    assert_eq!(javascript_path.as_unix_str(), "src/foo/bar.ts");
}

#[test]
fn scoped_paths_inside_88() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/src/foo/bar/baz/qux.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/foo/bar/baz/qux.ts");
    assert_eq!(javascript_path.as_unix_str(), "src/foo/bar/baz/qux.ts");
}

#[test]
fn scoped_paths_inside_89() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/one.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "one.ts");
    assert_eq!(javascript_path.as_unix_str(), "one.ts");
}

#[test]
fn scoped_paths_inside_90() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/two.tsx").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "two.tsx");
    assert_eq!(javascript_path.as_unix_str(), "two.tsx");
}

#[test]
fn scoped_paths_inside_91() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/three.js").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "three.js");
    assert_eq!(javascript_path.as_unix_str(), "three.js");
}

#[test]
fn scoped_paths_inside_92() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/four.jsx").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "four.jsx");
    assert_eq!(javascript_path.as_unix_str(), "four.jsx");
}

#[test]
fn scoped_paths_inside_93() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/packages/pkg-a/index.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "packages/pkg-a/index.ts");
    assert_eq!(javascript_path.as_unix_str(), "packages/pkg-a/index.ts");
}

#[test]
fn scoped_paths_inside_94() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/packages/pkg-b/src/lib.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "packages/pkg-b/src/lib.ts");
    assert_eq!(javascript_path.as_unix_str(), "packages/pkg-b/src/lib.ts");
}

#[test]
fn scoped_paths_inside_95() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/apps/web/src/main.tsx").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "apps/web/src/main.tsx");
    assert_eq!(javascript_path.as_unix_str(), "apps/web/src/main.tsx");
}

#[test]
fn scoped_paths_inside_96() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/apps/api/src/server.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "apps/api/src/server.ts");
    assert_eq!(javascript_path.as_unix_str(), "apps/api/src/server.ts");
}

#[test]
fn scoped_paths_inside_97() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/scripts/build.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "scripts/build.ts");
    assert_eq!(javascript_path.as_unix_str(), "scripts/build.ts");
}

#[test]
fn scoped_paths_inside_98() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/test/a.test.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "test/a.test.ts");
    assert_eq!(javascript_path.as_unix_str(), "test/a.test.ts");
}

#[test]
fn scoped_paths_inside_99() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/test/b.spec.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "test/b.spec.ts");
    assert_eq!(javascript_path.as_unix_str(), "test/b.spec.ts");
}

#[test]
fn scoped_paths_inside_100() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/x/y/z.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "x/y/z.ts");
    assert_eq!(javascript_path.as_unix_str(), "x/y/z.ts");
}

#[test]
fn scoped_paths_inside_101() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/m/n/o/p.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "m/n/o/p.ts");
    assert_eq!(javascript_path.as_unix_str(), "m/n/o/p.ts");
}

#[test]
fn scoped_paths_inside_102() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/dir/file-name.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "dir/file-name.ts");
    assert_eq!(javascript_path.as_unix_str(), "dir/file-name.ts");
}

#[test]
fn scoped_paths_inside_103() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/dir/file_name.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "dir/file_name.ts");
    assert_eq!(javascript_path.as_unix_str(), "dir/file_name.ts");
}

#[test]
fn scoped_paths_inside_104() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app/dir/file.name.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "dir/file.name.ts");
    assert_eq!(javascript_path.as_unix_str(), "dir/file.name.ts");
}

#[test]
fn scoped_paths_inside_105() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/file.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.ts");
}

#[test]
fn scoped_paths_inside_106() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/file.js").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.js");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_inside_107() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/src/main.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/main.ts");
    assert_eq!(javascript_path.as_unix_str(), "src/main.ts");
}

#[test]
fn scoped_paths_inside_108() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/src/index.tsx").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/index.tsx");
    assert_eq!(javascript_path.as_unix_str(), "src/index.tsx");
}

#[test]
fn scoped_paths_inside_109() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/src/app.jsx").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/app.jsx");
    assert_eq!(javascript_path.as_unix_str(), "src/app.jsx");
}

#[test]
fn scoped_paths_inside_110() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/lib/util.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "lib/util.ts");
    assert_eq!(javascript_path.as_unix_str(), "lib/util.ts");
}

#[test]
fn scoped_paths_inside_111() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/packages/a/src/index.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "packages/a/src/index.ts");
    assert_eq!(javascript_path.as_unix_str(), "packages/a/src/index.ts");
}

#[test]
fn scoped_paths_inside_112() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/deep/nested/dir/file.mts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "deep/nested/dir/file.mts");
    assert_eq!(javascript_path.as_unix_str(), "deep/nested/dir/file.mts");
}

#[test]
fn scoped_paths_inside_113() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/a.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "a.ts");
    assert_eq!(javascript_path.as_unix_str(), "a.ts");
}

#[test]
fn scoped_paths_inside_114() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/b.js").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "b.js");
    assert_eq!(javascript_path.as_unix_str(), "b.js");
}

#[test]
fn scoped_paths_inside_115() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/component.vue").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "component.vue");
    assert_eq!(javascript_path.as_unix_str(), "component.vue");
}

#[test]
fn scoped_paths_inside_116() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/test.spec.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "test.spec.ts");
    assert_eq!(javascript_path.as_unix_str(), "test.spec.ts");
}

#[test]
fn scoped_paths_inside_117() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/foo/bar/baz.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "foo/bar/baz.ts");
    assert_eq!(javascript_path.as_unix_str(), "foo/bar/baz.ts");
}

#[test]
fn scoped_paths_inside_118() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/README.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "README.ts");
    assert_eq!(javascript_path.as_unix_str(), "README.ts");
}

#[test]
fn scoped_paths_inside_119() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/types.d.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "types.d.ts");
    assert_eq!(javascript_path.as_unix_str(), "types.d.ts");
}

#[test]
fn scoped_paths_inside_120() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/index.mjs").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "index.mjs");
    assert_eq!(javascript_path.as_unix_str(), "index.mjs");
}

#[test]
fn scoped_paths_inside_121() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/index.cjs").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "index.cjs");
    assert_eq!(javascript_path.as_unix_str(), "index.cjs");
}

#[test]
fn scoped_paths_inside_122() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/src/foo/bar.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/foo/bar.ts");
    assert_eq!(javascript_path.as_unix_str(), "src/foo/bar.ts");
}

#[test]
fn scoped_paths_inside_123() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/src/foo/bar/baz/qux.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/foo/bar/baz/qux.ts");
    assert_eq!(javascript_path.as_unix_str(), "src/foo/bar/baz/qux.ts");
}

#[test]
fn scoped_paths_inside_124() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/one.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "one.ts");
    assert_eq!(javascript_path.as_unix_str(), "one.ts");
}

#[test]
fn scoped_paths_inside_125() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/two.tsx").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "two.tsx");
    assert_eq!(javascript_path.as_unix_str(), "two.tsx");
}

#[test]
fn scoped_paths_inside_126() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/three.js").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "three.js");
    assert_eq!(javascript_path.as_unix_str(), "three.js");
}

#[test]
fn scoped_paths_inside_127() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/four.jsx").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "four.jsx");
    assert_eq!(javascript_path.as_unix_str(), "four.jsx");
}

#[test]
fn scoped_paths_inside_128() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/packages/pkg-a/index.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "packages/pkg-a/index.ts");
    assert_eq!(javascript_path.as_unix_str(), "packages/pkg-a/index.ts");
}

#[test]
fn scoped_paths_inside_129() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/packages/pkg-b/src/lib.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "packages/pkg-b/src/lib.ts");
    assert_eq!(javascript_path.as_unix_str(), "packages/pkg-b/src/lib.ts");
}

#[test]
fn scoped_paths_inside_130() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/apps/web/src/main.tsx").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "apps/web/src/main.tsx");
    assert_eq!(javascript_path.as_unix_str(), "apps/web/src/main.tsx");
}

#[test]
fn scoped_paths_inside_131() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/apps/api/src/server.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "apps/api/src/server.ts");
    assert_eq!(javascript_path.as_unix_str(), "apps/api/src/server.ts");
}

#[test]
fn scoped_paths_inside_132() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/scripts/build.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "scripts/build.ts");
    assert_eq!(javascript_path.as_unix_str(), "scripts/build.ts");
}

#[test]
fn scoped_paths_inside_133() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/test/a.test.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "test/a.test.ts");
    assert_eq!(javascript_path.as_unix_str(), "test/a.test.ts");
}

#[test]
fn scoped_paths_inside_134() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/test/b.spec.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "test/b.spec.ts");
    assert_eq!(javascript_path.as_unix_str(), "test/b.spec.ts");
}

#[test]
fn scoped_paths_inside_135() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/x/y/z.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "x/y/z.ts");
    assert_eq!(javascript_path.as_unix_str(), "x/y/z.ts");
}

#[test]
fn scoped_paths_inside_136() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/m/n/o/p.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "m/n/o/p.ts");
    assert_eq!(javascript_path.as_unix_str(), "m/n/o/p.ts");
}

#[test]
fn scoped_paths_inside_137() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/dir/file-name.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "dir/file-name.ts");
    assert_eq!(javascript_path.as_unix_str(), "dir/file-name.ts");
}

#[test]
fn scoped_paths_inside_138() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/dir/file_name.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "dir/file_name.ts");
    assert_eq!(javascript_path.as_unix_str(), "dir/file_name.ts");
}

#[test]
fn scoped_paths_inside_139() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws/dir/file.name.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "dir/file.name.ts");
    assert_eq!(javascript_path.as_unix_str(), "dir/file.name.ts");
}

#[test]
fn scoped_paths_inside_140() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/file.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.ts");
}

#[test]
fn scoped_paths_inside_141() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/file.js").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.js");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_inside_142() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/src/main.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/main.ts");
    assert_eq!(javascript_path.as_unix_str(), "src/main.ts");
}

#[test]
fn scoped_paths_inside_143() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/src/index.tsx").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/index.tsx");
    assert_eq!(javascript_path.as_unix_str(), "src/index.tsx");
}

#[test]
fn scoped_paths_inside_144() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/src/app.jsx").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/app.jsx");
    assert_eq!(javascript_path.as_unix_str(), "src/app.jsx");
}

#[test]
fn scoped_paths_inside_145() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/lib/util.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "lib/util.ts");
    assert_eq!(javascript_path.as_unix_str(), "lib/util.ts");
}

#[test]
fn scoped_paths_inside_146() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/packages/a/src/index.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "packages/a/src/index.ts");
    assert_eq!(javascript_path.as_unix_str(), "packages/a/src/index.ts");
}

#[test]
fn scoped_paths_inside_147() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/deep/nested/dir/file.mts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "deep/nested/dir/file.mts");
    assert_eq!(javascript_path.as_unix_str(), "deep/nested/dir/file.mts");
}

#[test]
fn scoped_paths_inside_148() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/a.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "a.ts");
    assert_eq!(javascript_path.as_unix_str(), "a.ts");
}

#[test]
fn scoped_paths_inside_149() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/b.js").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "b.js");
    assert_eq!(javascript_path.as_unix_str(), "b.js");
}

#[test]
fn scoped_paths_inside_150() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/component.vue").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "component.vue");
    assert_eq!(javascript_path.as_unix_str(), "component.vue");
}

#[test]
fn scoped_paths_inside_151() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/test.spec.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "test.spec.ts");
    assert_eq!(javascript_path.as_unix_str(), "test.spec.ts");
}

#[test]
fn scoped_paths_inside_152() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/foo/bar/baz.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "foo/bar/baz.ts");
    assert_eq!(javascript_path.as_unix_str(), "foo/bar/baz.ts");
}

#[test]
fn scoped_paths_inside_153() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/README.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "README.ts");
    assert_eq!(javascript_path.as_unix_str(), "README.ts");
}

#[test]
fn scoped_paths_inside_154() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/types.d.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "types.d.ts");
    assert_eq!(javascript_path.as_unix_str(), "types.d.ts");
}

#[test]
fn scoped_paths_inside_155() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/index.mjs").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "index.mjs");
    assert_eq!(javascript_path.as_unix_str(), "index.mjs");
}

#[test]
fn scoped_paths_inside_156() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/index.cjs").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "index.cjs");
    assert_eq!(javascript_path.as_unix_str(), "index.cjs");
}

#[test]
fn scoped_paths_inside_157() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/src/foo/bar.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/foo/bar.ts");
    assert_eq!(javascript_path.as_unix_str(), "src/foo/bar.ts");
}

#[test]
fn scoped_paths_inside_158() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/src/foo/bar/baz/qux.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/foo/bar/baz/qux.ts");
    assert_eq!(javascript_path.as_unix_str(), "src/foo/bar/baz/qux.ts");
}

#[test]
fn scoped_paths_inside_159() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/one.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "one.ts");
    assert_eq!(javascript_path.as_unix_str(), "one.ts");
}

#[test]
fn scoped_paths_inside_160() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/two.tsx").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "two.tsx");
    assert_eq!(javascript_path.as_unix_str(), "two.tsx");
}

#[test]
fn scoped_paths_inside_161() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/three.js").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "three.js");
    assert_eq!(javascript_path.as_unix_str(), "three.js");
}

#[test]
fn scoped_paths_inside_162() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/four.jsx").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "four.jsx");
    assert_eq!(javascript_path.as_unix_str(), "four.jsx");
}

#[test]
fn scoped_paths_inside_163() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/packages/pkg-a/index.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "packages/pkg-a/index.ts");
    assert_eq!(javascript_path.as_unix_str(), "packages/pkg-a/index.ts");
}

#[test]
fn scoped_paths_inside_164() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/packages/pkg-b/src/lib.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "packages/pkg-b/src/lib.ts");
    assert_eq!(javascript_path.as_unix_str(), "packages/pkg-b/src/lib.ts");
}

#[test]
fn scoped_paths_inside_165() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/apps/web/src/main.tsx").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "apps/web/src/main.tsx");
    assert_eq!(javascript_path.as_unix_str(), "apps/web/src/main.tsx");
}

#[test]
fn scoped_paths_inside_166() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/apps/api/src/server.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "apps/api/src/server.ts");
    assert_eq!(javascript_path.as_unix_str(), "apps/api/src/server.ts");
}

#[test]
fn scoped_paths_inside_167() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/scripts/build.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "scripts/build.ts");
    assert_eq!(javascript_path.as_unix_str(), "scripts/build.ts");
}

#[test]
fn scoped_paths_inside_168() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/test/a.test.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "test/a.test.ts");
    assert_eq!(javascript_path.as_unix_str(), "test/a.test.ts");
}

#[test]
fn scoped_paths_inside_169() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/test/b.spec.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "test/b.spec.ts");
    assert_eq!(javascript_path.as_unix_str(), "test/b.spec.ts");
}

#[test]
fn scoped_paths_inside_170() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/x/y/z.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "x/y/z.ts");
    assert_eq!(javascript_path.as_unix_str(), "x/y/z.ts");
}

#[test]
fn scoped_paths_inside_171() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/m/n/o/p.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "m/n/o/p.ts");
    assert_eq!(javascript_path.as_unix_str(), "m/n/o/p.ts");
}

#[test]
fn scoped_paths_inside_172() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/dir/file-name.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "dir/file-name.ts");
    assert_eq!(javascript_path.as_unix_str(), "dir/file-name.ts");
}

#[test]
fn scoped_paths_inside_173() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/dir/file_name.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "dir/file_name.ts");
    assert_eq!(javascript_path.as_unix_str(), "dir/file_name.ts");
}

#[test]
fn scoped_paths_inside_174() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code/dir/file.name.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "dir/file.name.ts");
    assert_eq!(javascript_path.as_unix_str(), "dir/file.name.ts");
}

#[test]
fn scoped_paths_inside_175() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/file.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.ts");
}

#[test]
fn scoped_paths_inside_176() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/file.js").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.js");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_inside_177() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/src/main.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/main.ts");
    assert_eq!(javascript_path.as_unix_str(), "src/main.ts");
}

#[test]
fn scoped_paths_inside_178() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/src/index.tsx").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/index.tsx");
    assert_eq!(javascript_path.as_unix_str(), "src/index.tsx");
}

#[test]
fn scoped_paths_inside_179() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/src/app.jsx").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/app.jsx");
    assert_eq!(javascript_path.as_unix_str(), "src/app.jsx");
}

#[test]
fn scoped_paths_inside_180() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/lib/util.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "lib/util.ts");
    assert_eq!(javascript_path.as_unix_str(), "lib/util.ts");
}

#[test]
fn scoped_paths_inside_181() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/packages/a/src/index.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "packages/a/src/index.ts");
    assert_eq!(javascript_path.as_unix_str(), "packages/a/src/index.ts");
}

#[test]
fn scoped_paths_inside_182() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/deep/nested/dir/file.mts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "deep/nested/dir/file.mts");
    assert_eq!(javascript_path.as_unix_str(), "deep/nested/dir/file.mts");
}

#[test]
fn scoped_paths_inside_183() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/a.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "a.ts");
    assert_eq!(javascript_path.as_unix_str(), "a.ts");
}

#[test]
fn scoped_paths_inside_184() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/b.js").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "b.js");
    assert_eq!(javascript_path.as_unix_str(), "b.js");
}

#[test]
fn scoped_paths_inside_185() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/component.vue").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "component.vue");
    assert_eq!(javascript_path.as_unix_str(), "component.vue");
}

#[test]
fn scoped_paths_inside_186() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/test.spec.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "test.spec.ts");
    assert_eq!(javascript_path.as_unix_str(), "test.spec.ts");
}

#[test]
fn scoped_paths_inside_187() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/foo/bar/baz.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "foo/bar/baz.ts");
    assert_eq!(javascript_path.as_unix_str(), "foo/bar/baz.ts");
}

#[test]
fn scoped_paths_inside_188() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/README.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "README.ts");
    assert_eq!(javascript_path.as_unix_str(), "README.ts");
}

#[test]
fn scoped_paths_inside_189() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/types.d.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "types.d.ts");
    assert_eq!(javascript_path.as_unix_str(), "types.d.ts");
}

#[test]
fn scoped_paths_inside_190() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/index.mjs").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "index.mjs");
    assert_eq!(javascript_path.as_unix_str(), "index.mjs");
}

#[test]
fn scoped_paths_inside_191() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/index.cjs").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "index.cjs");
    assert_eq!(javascript_path.as_unix_str(), "index.cjs");
}

#[test]
fn scoped_paths_inside_192() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/src/foo/bar.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/foo/bar.ts");
    assert_eq!(javascript_path.as_unix_str(), "src/foo/bar.ts");
}

#[test]
fn scoped_paths_inside_193() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/src/foo/bar/baz/qux.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/foo/bar/baz/qux.ts");
    assert_eq!(javascript_path.as_unix_str(), "src/foo/bar/baz/qux.ts");
}

#[test]
fn scoped_paths_inside_194() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/one.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "one.ts");
    assert_eq!(javascript_path.as_unix_str(), "one.ts");
}

#[test]
fn scoped_paths_inside_195() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/two.tsx").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "two.tsx");
    assert_eq!(javascript_path.as_unix_str(), "two.tsx");
}

#[test]
fn scoped_paths_inside_196() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/three.js").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "three.js");
    assert_eq!(javascript_path.as_unix_str(), "three.js");
}

#[test]
fn scoped_paths_inside_197() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/four.jsx").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "four.jsx");
    assert_eq!(javascript_path.as_unix_str(), "four.jsx");
}

#[test]
fn scoped_paths_inside_198() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/packages/pkg-a/index.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "packages/pkg-a/index.ts");
    assert_eq!(javascript_path.as_unix_str(), "packages/pkg-a/index.ts");
}

#[test]
fn scoped_paths_inside_199() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/packages/pkg-b/src/lib.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "packages/pkg-b/src/lib.ts");
    assert_eq!(javascript_path.as_unix_str(), "packages/pkg-b/src/lib.ts");
}

#[test]
fn scoped_paths_inside_200() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/apps/web/src/main.tsx").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "apps/web/src/main.tsx");
    assert_eq!(javascript_path.as_unix_str(), "apps/web/src/main.tsx");
}

#[test]
fn scoped_paths_inside_201() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/apps/api/src/server.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "apps/api/src/server.ts");
    assert_eq!(javascript_path.as_unix_str(), "apps/api/src/server.ts");
}

#[test]
fn scoped_paths_inside_202() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/scripts/build.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "scripts/build.ts");
    assert_eq!(javascript_path.as_unix_str(), "scripts/build.ts");
}

#[test]
fn scoped_paths_inside_203() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/test/a.test.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "test/a.test.ts");
    assert_eq!(javascript_path.as_unix_str(), "test/a.test.ts");
}

#[test]
fn scoped_paths_inside_204() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/test/b.spec.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "test/b.spec.ts");
    assert_eq!(javascript_path.as_unix_str(), "test/b.spec.ts");
}

#[test]
fn scoped_paths_inside_205() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/x/y/z.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "x/y/z.ts");
    assert_eq!(javascript_path.as_unix_str(), "x/y/z.ts");
}

#[test]
fn scoped_paths_inside_206() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/m/n/o/p.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "m/n/o/p.ts");
    assert_eq!(javascript_path.as_unix_str(), "m/n/o/p.ts");
}

#[test]
fn scoped_paths_inside_207() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/dir/file-name.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "dir/file-name.ts");
    assert_eq!(javascript_path.as_unix_str(), "dir/file-name.ts");
}

#[test]
fn scoped_paths_inside_208() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/dir/file_name.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "dir/file_name.ts");
    assert_eq!(javascript_path.as_unix_str(), "dir/file_name.ts");
}

#[test]
fn scoped_paths_inside_209() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build/dir/file.name.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "dir/file.name.ts");
    assert_eq!(javascript_path.as_unix_str(), "dir/file.name.ts");
}

#[test]
fn scoped_paths_outside_210() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo-old/src/main.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_outside_211() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo2/src/main.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_outside_212() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/repo_bak/src/main.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_outside_213() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/other/place/file.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_outside_214() {
    let root = Path::new("/repo");
    let uri = lsp::Uri::from_file_path("/tmp/else/file.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_outside_215() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project-old/src/main.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_outside_216() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project2/src/main.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_outside_217() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/work/project_bak/src/main.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_outside_218() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/other/place/file.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_outside_219() {
    let root = Path::new("/work/project");
    let uri = lsp::Uri::from_file_path("/tmp/else/file.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_outside_220() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app-old/src/main.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_outside_221() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app2/src/main.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_outside_222() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/Users/dev/app_bak/src/main.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_outside_223() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/other/place/file.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_outside_224() {
    let root = Path::new("/Users/dev/app");
    let uri = lsp::Uri::from_file_path("/tmp/else/file.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_outside_225() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws-old/src/main.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_outside_226() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws2/src/main.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_outside_227() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/ws_bak/src/main.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_outside_228() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/other/place/file.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_outside_229() {
    let root = Path::new("/tmp/ws");
    let uri = lsp::Uri::from_file_path("/tmp/else/file.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_outside_230() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code-old/src/main.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_outside_231() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code2/src/main.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_outside_232() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/home/u/code_bak/src/main.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_outside_233() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/other/place/file.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_outside_234() {
    let root = Path::new("/home/u/code");
    let uri = lsp::Uri::from_file_path("/tmp/else/file.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_outside_235() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build-old/src/main.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_outside_236() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build2/src/main.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_outside_237() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/srv/build_bak/src/main.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_outside_238() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/other/place/file.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_outside_239() {
    let root = Path::new("/srv/build");
    let uri = lsp::Uri::from_file_path("/tmp/else/file.ts").unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_non_file_scheme_240() {
    let root = Path::new("/repo");
    let uri: lsp::Uri = "untitled:Untitled-1".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_non_file_scheme_241() {
    let root = Path::new("/work/project");
    let uri: lsp::Uri = "untitled:Untitled-1".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_non_file_scheme_242() {
    let root = Path::new("/Users/dev/app");
    let uri: lsp::Uri = "untitled:Untitled-1".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_non_file_scheme_243() {
    let root = Path::new("/repo");
    let uri: lsp::Uri = "untitled:foo.ts".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_non_file_scheme_244() {
    let root = Path::new("/work/project");
    let uri: lsp::Uri = "untitled:foo.ts".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_non_file_scheme_245() {
    let root = Path::new("/Users/dev/app");
    let uri: lsp::Uri = "untitled:foo.ts".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_non_file_scheme_246() {
    let root = Path::new("/repo");
    let uri: lsp::Uri = "untitled:main.ts".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_non_file_scheme_247() {
    let root = Path::new("/work/project");
    let uri: lsp::Uri = "untitled:main.ts".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_non_file_scheme_248() {
    let root = Path::new("/Users/dev/app");
    let uri: lsp::Uri = "untitled:main.ts".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_non_file_scheme_249() {
    let root = Path::new("/repo");
    let uri: lsp::Uri = "untitled:bar.js".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_non_file_scheme_250() {
    let root = Path::new("/work/project");
    let uri: lsp::Uri = "untitled:bar.js".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_non_file_scheme_251() {
    let root = Path::new("/Users/dev/app");
    let uri: lsp::Uri = "untitled:bar.js".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_non_file_scheme_252() {
    let root = Path::new("/repo");
    let uri: lsp::Uri = "inmemory://model/1".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_non_file_scheme_253() {
    let root = Path::new("/work/project");
    let uri: lsp::Uri = "inmemory://model/1".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_non_file_scheme_254() {
    let root = Path::new("/Users/dev/app");
    let uri: lsp::Uri = "inmemory://model/1".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_non_file_scheme_255() {
    let root = Path::new("/repo");
    let uri: lsp::Uri = "inmemory://model/2".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_non_file_scheme_256() {
    let root = Path::new("/work/project");
    let uri: lsp::Uri = "inmemory://model/2".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_non_file_scheme_257() {
    let root = Path::new("/Users/dev/app");
    let uri: lsp::Uri = "inmemory://model/2".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_non_file_scheme_258() {
    let root = Path::new("/repo");
    let uri: lsp::Uri = "vscode-notebook-cell:/repo/file.ts".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_non_file_scheme_259() {
    let root = Path::new("/work/project");
    let uri: lsp::Uri = "vscode-notebook-cell:/repo/file.ts".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_non_file_scheme_260() {
    let root = Path::new("/Users/dev/app");
    let uri: lsp::Uri = "vscode-notebook-cell:/repo/file.ts".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_non_file_scheme_261() {
    let root = Path::new("/repo");
    let uri: lsp::Uri = "ssh://host/repo/file.ts".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_non_file_scheme_262() {
    let root = Path::new("/work/project");
    let uri: lsp::Uri = "ssh://host/repo/file.ts".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_non_file_scheme_263() {
    let root = Path::new("/Users/dev/app");
    let uri: lsp::Uri = "ssh://host/repo/file.ts".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_non_file_scheme_264() {
    let root = Path::new("/repo");
    let uri: lsp::Uri = "git:/repo/file.ts?abc".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_non_file_scheme_265() {
    let root = Path::new("/work/project");
    let uri: lsp::Uri = "git:/repo/file.ts?abc".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_non_file_scheme_266() {
    let root = Path::new("/Users/dev/app");
    let uri: lsp::Uri = "git:/repo/file.ts?abc".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_non_file_scheme_267() {
    let root = Path::new("/repo");
    let uri: lsp::Uri = "https://example.com/file.ts".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_non_file_scheme_268() {
    let root = Path::new("/work/project");
    let uri: lsp::Uri = "https://example.com/file.ts".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_non_file_scheme_269() {
    let root = Path::new("/Users/dev/app");
    let uri: lsp::Uri = "https://example.com/file.ts".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_none_270() {
    let root = Path::new("/repo");
    let (typescript_path, javascript_path) = scoped_configuration_paths(None, root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_none_271() {
    let root = Path::new("/work/project");
    let (typescript_path, javascript_path) = scoped_configuration_paths(None, root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_none_272() {
    let root = Path::new("/Users/dev/app");
    let (typescript_path, javascript_path) = scoped_configuration_paths(None, root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_none_273() {
    let root = Path::new("/tmp/ws");
    let (typescript_path, javascript_path) = scoped_configuration_paths(None, root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_none_274() {
    let root = Path::new("/home/u/code");
    let (typescript_path, javascript_path) = scoped_configuration_paths(None, root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_none_275() {
    let root = Path::new("/srv/build");
    let (typescript_path, javascript_path) = scoped_configuration_paths(None, root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_normalized_inside_276() {
    let root = Path::new("/repo");
    let uri: lsp::Uri = "file:///repo/./file.ts".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.ts");
}

#[test]
fn scoped_paths_normalized_inside_277() {
    let root = Path::new("/repo");
    let uri: lsp::Uri = "file:///repo/src/../outside.ts".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "outside.ts");
    assert_eq!(javascript_path.as_unix_str(), "outside.ts");
}

#[test]
fn scoped_paths_normalized_inside_278() {
    let root = Path::new("/repo");
    let uri: lsp::Uri = "file:///repo/src/./main.ts".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/main.ts");
    assert_eq!(javascript_path.as_unix_str(), "src/main.ts");
}

#[test]
fn scoped_paths_normalized_inside_279() {
    let root = Path::new("/repo");
    let uri: lsp::Uri = "file:///repo/a/b/../c.ts".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "a/c.ts");
    assert_eq!(javascript_path.as_unix_str(), "a/c.ts");
}

#[test]
fn scoped_paths_malformed_280() {
    let root = Path::new("/repo");
    let uri: lsp::Uri = "file:///repo/%2e%2e/outside.ts".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_malformed_281() {
    let root = Path::new("/repo");
    let uri: lsp::Uri = "file:///repo/%2E%2E/outside.ts".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_malformed_282() {
    let root = Path::new("/repo");
    let uri: lsp::Uri = "file:///repo/src/%2e%2e/%2e%2e/outside.ts".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "file.ts");
    assert_eq!(javascript_path.as_unix_str(), "file.js");
}

#[test]
fn scoped_paths_encoded_283() {
    let root = Path::new("/repo");
    let uri: lsp::Uri = "file:///repo/src/my%20file.ts".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/my file.ts");
    assert_eq!(javascript_path.as_unix_str(), "src/my file.ts");
}

#[test]
fn scoped_paths_encoded_284() {
    let root = Path::new("/repo");
    let uri: lsp::Uri = "file:///repo/src/a%2Bb.ts".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/a+b.ts");
    assert_eq!(javascript_path.as_unix_str(), "src/a+b.ts");
}

#[test]
fn scoped_paths_encoded_285() {
    let root = Path::new("/repo");
    let uri: lsp::Uri = "file:///repo/src/%40types.ts".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/@types.ts");
    assert_eq!(javascript_path.as_unix_str(), "src/@types.ts");
}

#[test]
fn scoped_paths_encoded_286() {
    let root = Path::new("/repo");
    let uri: lsp::Uri = "file:///repo/src/file%23name.ts".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/file#name.ts");
    assert_eq!(javascript_path.as_unix_str(), "src/file#name.ts");
}

#[test]
fn scoped_paths_encoded_287() {
    let root = Path::new("/repo");
    let uri: lsp::Uri = "file:///repo/src/hello%20world/file.ts".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/hello world/file.ts");
    assert_eq!(javascript_path.as_unix_str(), "src/hello world/file.ts");
}

#[test]
fn scoped_paths_encoded_288() {
    let root = Path::new("/repo");
    let uri: lsp::Uri = "file:///repo/src/%5Bbrackets%5D.ts".parse().unwrap();
    let (typescript_path, javascript_path) = scoped_configuration_paths(Some(&uri), root);
    assert_eq!(typescript_path.as_unix_str(), "src/[brackets].ts");
    assert_eq!(javascript_path.as_unix_str(), "src/[brackets].ts");
}
