use super::*;
use std::path::{Path, PathBuf};

#[test]
fn remap_single_repo_0() {
    let selected = PathBuf::from("/worktrees/feature-a");
    let repos = vec![(PathBuf::from("/repos/app"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/repos/app"),
            PathBuf::from("/worktrees/feature-a")
        )]
    );
}

#[test]
fn remap_single_repo_1() {
    let selected = PathBuf::from("/worktrees/feature-a");
    let repos = vec![(PathBuf::from("/repos/backend"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/repos/backend"),
            PathBuf::from("/worktrees/feature-a")
        )]
    );
}

#[test]
fn remap_single_repo_2() {
    let selected = PathBuf::from("/worktrees/feature-a");
    let repos = vec![(PathBuf::from("/repos/frontend"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/worktrees/feature-a")
        )]
    );
}

#[test]
fn remap_single_repo_3() {
    let selected = PathBuf::from("/worktrees/feature-a");
    let repos = vec![(PathBuf::from("/repos/service"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/repos/service"),
            PathBuf::from("/worktrees/feature-a")
        )]
    );
}

#[test]
fn remap_single_repo_4() {
    let selected = PathBuf::from("/worktrees/feature-a");
    let repos = vec![(PathBuf::from("/home/u/proj"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/home/u/proj"),
            PathBuf::from("/worktrees/feature-a")
        )]
    );
}

#[test]
fn remap_single_repo_5() {
    let selected = PathBuf::from("/worktrees/feature-a");
    let repos = vec![(PathBuf::from("/srv/p"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/srv/p"),
            PathBuf::from("/worktrees/feature-a")
        )]
    );
}

#[test]
fn remap_single_repo_6() {
    let selected = PathBuf::from("/worktrees/feature-b");
    let repos = vec![(PathBuf::from("/repos/app"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/repos/app"),
            PathBuf::from("/worktrees/feature-b")
        )]
    );
}

#[test]
fn remap_single_repo_7() {
    let selected = PathBuf::from("/worktrees/feature-b");
    let repos = vec![(PathBuf::from("/repos/backend"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/repos/backend"),
            PathBuf::from("/worktrees/feature-b")
        )]
    );
}

#[test]
fn remap_single_repo_8() {
    let selected = PathBuf::from("/worktrees/feature-b");
    let repos = vec![(PathBuf::from("/repos/frontend"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/worktrees/feature-b")
        )]
    );
}

#[test]
fn remap_single_repo_9() {
    let selected = PathBuf::from("/worktrees/feature-b");
    let repos = vec![(PathBuf::from("/repos/service"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/repos/service"),
            PathBuf::from("/worktrees/feature-b")
        )]
    );
}

#[test]
fn remap_single_repo_10() {
    let selected = PathBuf::from("/worktrees/feature-b");
    let repos = vec![(PathBuf::from("/home/u/proj"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/home/u/proj"),
            PathBuf::from("/worktrees/feature-b")
        )]
    );
}

#[test]
fn remap_single_repo_11() {
    let selected = PathBuf::from("/worktrees/feature-b");
    let repos = vec![(PathBuf::from("/srv/p"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/srv/p"),
            PathBuf::from("/worktrees/feature-b")
        )]
    );
}

#[test]
fn remap_single_repo_12() {
    let selected = PathBuf::from("/worktrees/main");
    let repos = vec![(PathBuf::from("/repos/app"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/repos/app"),
            PathBuf::from("/worktrees/main")
        )]
    );
}

#[test]
fn remap_single_repo_13() {
    let selected = PathBuf::from("/worktrees/main");
    let repos = vec![(PathBuf::from("/repos/backend"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/repos/backend"),
            PathBuf::from("/worktrees/main")
        )]
    );
}

#[test]
fn remap_single_repo_14() {
    let selected = PathBuf::from("/worktrees/main");
    let repos = vec![(PathBuf::from("/repos/frontend"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/worktrees/main")
        )]
    );
}

#[test]
fn remap_single_repo_15() {
    let selected = PathBuf::from("/worktrees/main");
    let repos = vec![(PathBuf::from("/repos/service"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/repos/service"),
            PathBuf::from("/worktrees/main")
        )]
    );
}

#[test]
fn remap_single_repo_16() {
    let selected = PathBuf::from("/worktrees/main");
    let repos = vec![(PathBuf::from("/home/u/proj"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/home/u/proj"),
            PathBuf::from("/worktrees/main")
        )]
    );
}

#[test]
fn remap_single_repo_17() {
    let selected = PathBuf::from("/worktrees/main");
    let repos = vec![(PathBuf::from("/srv/p"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(PathBuf::from("/srv/p"), PathBuf::from("/worktrees/main"))]
    );
}

#[test]
fn remap_single_repo_18() {
    let selected = PathBuf::from("/worktrees/release-1");
    let repos = vec![(PathBuf::from("/repos/app"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/repos/app"),
            PathBuf::from("/worktrees/release-1")
        )]
    );
}

#[test]
fn remap_single_repo_19() {
    let selected = PathBuf::from("/worktrees/release-1");
    let repos = vec![(PathBuf::from("/repos/backend"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/repos/backend"),
            PathBuf::from("/worktrees/release-1")
        )]
    );
}

#[test]
fn remap_single_repo_20() {
    let selected = PathBuf::from("/worktrees/release-1");
    let repos = vec![(PathBuf::from("/repos/frontend"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/worktrees/release-1")
        )]
    );
}

#[test]
fn remap_single_repo_21() {
    let selected = PathBuf::from("/worktrees/release-1");
    let repos = vec![(PathBuf::from("/repos/service"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/repos/service"),
            PathBuf::from("/worktrees/release-1")
        )]
    );
}

#[test]
fn remap_single_repo_22() {
    let selected = PathBuf::from("/worktrees/release-1");
    let repos = vec![(PathBuf::from("/home/u/proj"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/home/u/proj"),
            PathBuf::from("/worktrees/release-1")
        )]
    );
}

#[test]
fn remap_single_repo_23() {
    let selected = PathBuf::from("/worktrees/release-1");
    let repos = vec![(PathBuf::from("/srv/p"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/srv/p"),
            PathBuf::from("/worktrees/release-1")
        )]
    );
}

#[test]
fn remap_single_repo_24() {
    let selected = PathBuf::from("/repos/wt/foo");
    let repos = vec![(PathBuf::from("/repos/app"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(PathBuf::from("/repos/app"), PathBuf::from("/repos/wt/foo"))]
    );
}

#[test]
fn remap_single_repo_25() {
    let selected = PathBuf::from("/repos/wt/foo");
    let repos = vec![(PathBuf::from("/repos/backend"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/wt/foo")
        )]
    );
}

#[test]
fn remap_single_repo_26() {
    let selected = PathBuf::from("/repos/wt/foo");
    let repos = vec![(PathBuf::from("/repos/frontend"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/wt/foo")
        )]
    );
}

#[test]
fn remap_single_repo_27() {
    let selected = PathBuf::from("/repos/wt/foo");
    let repos = vec![(PathBuf::from("/repos/service"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/repos/service"),
            PathBuf::from("/repos/wt/foo")
        )]
    );
}

#[test]
fn remap_single_repo_28() {
    let selected = PathBuf::from("/repos/wt/foo");
    let repos = vec![(PathBuf::from("/home/u/proj"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/home/u/proj"),
            PathBuf::from("/repos/wt/foo")
        )]
    );
}

#[test]
fn remap_single_repo_29() {
    let selected = PathBuf::from("/repos/wt/foo");
    let repos = vec![(PathBuf::from("/srv/p"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(PathBuf::from("/srv/p"), PathBuf::from("/repos/wt/foo"))]
    );
}

#[test]
fn remap_single_repo_30() {
    let selected = PathBuf::from("/repos/wt/bar");
    let repos = vec![(PathBuf::from("/repos/app"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(PathBuf::from("/repos/app"), PathBuf::from("/repos/wt/bar"))]
    );
}

#[test]
fn remap_single_repo_31() {
    let selected = PathBuf::from("/repos/wt/bar");
    let repos = vec![(PathBuf::from("/repos/backend"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/wt/bar")
        )]
    );
}

#[test]
fn remap_single_repo_32() {
    let selected = PathBuf::from("/repos/wt/bar");
    let repos = vec![(PathBuf::from("/repos/frontend"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/wt/bar")
        )]
    );
}

#[test]
fn remap_single_repo_33() {
    let selected = PathBuf::from("/repos/wt/bar");
    let repos = vec![(PathBuf::from("/repos/service"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/repos/service"),
            PathBuf::from("/repos/wt/bar")
        )]
    );
}

#[test]
fn remap_single_repo_34() {
    let selected = PathBuf::from("/repos/wt/bar");
    let repos = vec![(PathBuf::from("/home/u/proj"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/home/u/proj"),
            PathBuf::from("/repos/wt/bar")
        )]
    );
}

#[test]
fn remap_single_repo_35() {
    let selected = PathBuf::from("/repos/wt/bar");
    let repos = vec![(PathBuf::from("/srv/p"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(PathBuf::from("/srv/p"), PathBuf::from("/repos/wt/bar"))]
    );
}

#[test]
fn remap_single_repo_36() {
    let selected = PathBuf::from("/tmp/wt/x");
    let repos = vec![(PathBuf::from("/repos/app"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(PathBuf::from("/repos/app"), PathBuf::from("/tmp/wt/x"))]
    );
}

#[test]
fn remap_single_repo_37() {
    let selected = PathBuf::from("/tmp/wt/x");
    let repos = vec![(PathBuf::from("/repos/backend"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(PathBuf::from("/repos/backend"), PathBuf::from("/tmp/wt/x"))]
    );
}

#[test]
fn remap_single_repo_38() {
    let selected = PathBuf::from("/tmp/wt/x");
    let repos = vec![(PathBuf::from("/repos/frontend"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(PathBuf::from("/repos/frontend"), PathBuf::from("/tmp/wt/x"))]
    );
}

#[test]
fn remap_single_repo_39() {
    let selected = PathBuf::from("/tmp/wt/x");
    let repos = vec![(PathBuf::from("/repos/service"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(PathBuf::from("/repos/service"), PathBuf::from("/tmp/wt/x"))]
    );
}

#[test]
fn remap_single_repo_40() {
    let selected = PathBuf::from("/tmp/wt/x");
    let repos = vec![(PathBuf::from("/home/u/proj"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(PathBuf::from("/home/u/proj"), PathBuf::from("/tmp/wt/x"))]
    );
}

#[test]
fn remap_single_repo_41() {
    let selected = PathBuf::from("/tmp/wt/x");
    let repos = vec![(PathBuf::from("/srv/p"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(PathBuf::from("/srv/p"), PathBuf::from("/tmp/wt/x"))]
    );
}

#[test]
fn remap_single_repo_42() {
    let selected = PathBuf::from("/var/tmp/wt/y");
    let repos = vec![(PathBuf::from("/repos/app"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(PathBuf::from("/repos/app"), PathBuf::from("/var/tmp/wt/y"))]
    );
}

#[test]
fn remap_single_repo_43() {
    let selected = PathBuf::from("/var/tmp/wt/y");
    let repos = vec![(PathBuf::from("/repos/backend"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/repos/backend"),
            PathBuf::from("/var/tmp/wt/y")
        )]
    );
}

#[test]
fn remap_single_repo_44() {
    let selected = PathBuf::from("/var/tmp/wt/y");
    let repos = vec![(PathBuf::from("/repos/frontend"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/var/tmp/wt/y")
        )]
    );
}

#[test]
fn remap_single_repo_45() {
    let selected = PathBuf::from("/var/tmp/wt/y");
    let repos = vec![(PathBuf::from("/repos/service"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/repos/service"),
            PathBuf::from("/var/tmp/wt/y")
        )]
    );
}

#[test]
fn remap_single_repo_46() {
    let selected = PathBuf::from("/var/tmp/wt/y");
    let repos = vec![(PathBuf::from("/home/u/proj"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(
            PathBuf::from("/home/u/proj"),
            PathBuf::from("/var/tmp/wt/y")
        )]
    );
}

#[test]
fn remap_single_repo_47() {
    let selected = PathBuf::from("/var/tmp/wt/y");
    let repos = vec![(PathBuf::from("/srv/p"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(PathBuf::from("/srv/p"), PathBuf::from("/var/tmp/wt/y"))]
    );
}

#[test]
fn remap_single_repo_48() {
    let selected = PathBuf::from("/a/b/c");
    let repos = vec![(PathBuf::from("/repos/app"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(PathBuf::from("/repos/app"), PathBuf::from("/a/b/c"))]
    );
}

#[test]
fn remap_single_repo_49() {
    let selected = PathBuf::from("/a/b/c");
    let repos = vec![(PathBuf::from("/repos/backend"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(PathBuf::from("/repos/backend"), PathBuf::from("/a/b/c"))]
    );
}

#[test]
fn remap_single_repo_50() {
    let selected = PathBuf::from("/a/b/c");
    let repos = vec![(PathBuf::from("/repos/frontend"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(PathBuf::from("/repos/frontend"), PathBuf::from("/a/b/c"))]
    );
}

#[test]
fn remap_single_repo_51() {
    let selected = PathBuf::from("/a/b/c");
    let repos = vec![(PathBuf::from("/repos/service"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(PathBuf::from("/repos/service"), PathBuf::from("/a/b/c"))]
    );
}

#[test]
fn remap_single_repo_52() {
    let selected = PathBuf::from("/a/b/c");
    let repos = vec![(PathBuf::from("/home/u/proj"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(PathBuf::from("/home/u/proj"), PathBuf::from("/a/b/c"))]
    );
}

#[test]
fn remap_single_repo_53() {
    let selected = PathBuf::from("/a/b/c");
    let repos = vec![(PathBuf::from("/srv/p"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(PathBuf::from("/srv/p"), PathBuf::from("/a/b/c"))]
    );
}

#[test]
fn remap_single_repo_54() {
    let selected = PathBuf::from("/x/y/z");
    let repos = vec![(PathBuf::from("/repos/app"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(PathBuf::from("/repos/app"), PathBuf::from("/x/y/z"))]
    );
}

#[test]
fn remap_single_repo_55() {
    let selected = PathBuf::from("/x/y/z");
    let repos = vec![(PathBuf::from("/repos/backend"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(PathBuf::from("/repos/backend"), PathBuf::from("/x/y/z"))]
    );
}

#[test]
fn remap_single_repo_56() {
    let selected = PathBuf::from("/x/y/z");
    let repos = vec![(PathBuf::from("/repos/frontend"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(PathBuf::from("/repos/frontend"), PathBuf::from("/x/y/z"))]
    );
}

#[test]
fn remap_single_repo_57() {
    let selected = PathBuf::from("/x/y/z");
    let repos = vec![(PathBuf::from("/repos/service"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(PathBuf::from("/repos/service"), PathBuf::from("/x/y/z"))]
    );
}

#[test]
fn remap_single_repo_58() {
    let selected = PathBuf::from("/x/y/z");
    let repos = vec![(PathBuf::from("/home/u/proj"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(PathBuf::from("/home/u/proj"), PathBuf::from("/x/y/z"))]
    );
}

#[test]
fn remap_single_repo_59() {
    let selected = PathBuf::from("/x/y/z");
    let repos = vec![(PathBuf::from("/srv/p"), vec![])];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![(PathBuf::from("/srv/p"), PathBuf::from("/x/y/z"))]
    );
}

#[test]
fn remap_two_repos_basename_match_60() {
    let selected = PathBuf::from("/repos/frontend-wt/feature-a");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/feature-a"),
                ref_name: Some("feature-a".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-wt/feature-a"),
                ref_name: Some("feature-a".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/frontend-wt/feature-a")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/backend-wt/feature-a")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_61() {
    let selected = PathBuf::from("/repos/frontend-wt/feature-a");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/feature-a"),
                ref_name: Some("feature-a".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/api"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/api-wt/feature-a"),
                ref_name: Some("feature-a".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/frontend-wt/feature-a")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/api"),
            PathBuf::from("/repos/api-wt/feature-a")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_62() {
    let selected = PathBuf::from("/repos/frontend-wt/feature-a");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/feature-a"),
                ref_name: Some("feature-a".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/b"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/b-wt/feature-a"),
                ref_name: Some("feature-a".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/frontend-wt/feature-a")
        )
    );
    assert_eq!(
        remapping[1],
        (PathBuf::from("/b"), PathBuf::from("/b-wt/feature-a"))
    );
}

#[test]
fn remap_two_repos_basename_match_63() {
    let selected = PathBuf::from("/repos/app-wt/feature-a");
    let repos = vec![
        (
            PathBuf::from("/repos/app"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/app-wt/feature-a"),
                ref_name: Some("feature-a".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-wt/feature-a"),
                ref_name: Some("feature-a".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/app"),
            PathBuf::from("/repos/app-wt/feature-a")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/backend-wt/feature-a")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_64() {
    let selected = PathBuf::from("/repos/app-wt/feature-a");
    let repos = vec![
        (
            PathBuf::from("/repos/app"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/app-wt/feature-a"),
                ref_name: Some("feature-a".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/api"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/api-wt/feature-a"),
                ref_name: Some("feature-a".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/app"),
            PathBuf::from("/repos/app-wt/feature-a")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/api"),
            PathBuf::from("/repos/api-wt/feature-a")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_65() {
    let selected = PathBuf::from("/repos/app-wt/feature-a");
    let repos = vec![
        (
            PathBuf::from("/repos/app"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/app-wt/feature-a"),
                ref_name: Some("feature-a".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/b"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/b-wt/feature-a"),
                ref_name: Some("feature-a".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/app"),
            PathBuf::from("/repos/app-wt/feature-a")
        )
    );
    assert_eq!(
        remapping[1],
        (PathBuf::from("/b"), PathBuf::from("/b-wt/feature-a"))
    );
}

#[test]
fn remap_two_repos_basename_match_66() {
    let selected = PathBuf::from("/a-wt/feature-a");
    let repos = vec![
        (
            PathBuf::from("/a"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/a-wt/feature-a"),
                ref_name: Some("feature-a".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-wt/feature-a"),
                ref_name: Some("feature-a".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (PathBuf::from("/a"), PathBuf::from("/a-wt/feature-a"))
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/backend-wt/feature-a")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_67() {
    let selected = PathBuf::from("/a-wt/feature-a");
    let repos = vec![
        (
            PathBuf::from("/a"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/a-wt/feature-a"),
                ref_name: Some("feature-a".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/api"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/api-wt/feature-a"),
                ref_name: Some("feature-a".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (PathBuf::from("/a"), PathBuf::from("/a-wt/feature-a"))
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/api"),
            PathBuf::from("/repos/api-wt/feature-a")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_68() {
    let selected = PathBuf::from("/a-wt/feature-a");
    let repos = vec![
        (
            PathBuf::from("/a"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/a-wt/feature-a"),
                ref_name: Some("feature-a".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/b"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/b-wt/feature-a"),
                ref_name: Some("feature-a".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (PathBuf::from("/a"), PathBuf::from("/a-wt/feature-a"))
    );
    assert_eq!(
        remapping[1],
        (PathBuf::from("/b"), PathBuf::from("/b-wt/feature-a"))
    );
}

#[test]
fn remap_two_repos_basename_match_69() {
    let selected = PathBuf::from("/repos/frontend-wt/feature-b");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/feature-b"),
                ref_name: Some("feature-b".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-wt/feature-b"),
                ref_name: Some("feature-b".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/frontend-wt/feature-b")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/backend-wt/feature-b")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_70() {
    let selected = PathBuf::from("/repos/frontend-wt/feature-b");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/feature-b"),
                ref_name: Some("feature-b".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/api"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/api-wt/feature-b"),
                ref_name: Some("feature-b".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/frontend-wt/feature-b")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/api"),
            PathBuf::from("/repos/api-wt/feature-b")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_71() {
    let selected = PathBuf::from("/repos/frontend-wt/feature-b");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/feature-b"),
                ref_name: Some("feature-b".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/b"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/b-wt/feature-b"),
                ref_name: Some("feature-b".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/frontend-wt/feature-b")
        )
    );
    assert_eq!(
        remapping[1],
        (PathBuf::from("/b"), PathBuf::from("/b-wt/feature-b"))
    );
}

#[test]
fn remap_two_repos_basename_match_72() {
    let selected = PathBuf::from("/repos/app-wt/feature-b");
    let repos = vec![
        (
            PathBuf::from("/repos/app"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/app-wt/feature-b"),
                ref_name: Some("feature-b".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-wt/feature-b"),
                ref_name: Some("feature-b".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/app"),
            PathBuf::from("/repos/app-wt/feature-b")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/backend-wt/feature-b")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_73() {
    let selected = PathBuf::from("/repos/app-wt/feature-b");
    let repos = vec![
        (
            PathBuf::from("/repos/app"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/app-wt/feature-b"),
                ref_name: Some("feature-b".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/api"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/api-wt/feature-b"),
                ref_name: Some("feature-b".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/app"),
            PathBuf::from("/repos/app-wt/feature-b")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/api"),
            PathBuf::from("/repos/api-wt/feature-b")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_74() {
    let selected = PathBuf::from("/repos/app-wt/feature-b");
    let repos = vec![
        (
            PathBuf::from("/repos/app"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/app-wt/feature-b"),
                ref_name: Some("feature-b".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/b"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/b-wt/feature-b"),
                ref_name: Some("feature-b".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/app"),
            PathBuf::from("/repos/app-wt/feature-b")
        )
    );
    assert_eq!(
        remapping[1],
        (PathBuf::from("/b"), PathBuf::from("/b-wt/feature-b"))
    );
}

#[test]
fn remap_two_repos_basename_match_75() {
    let selected = PathBuf::from("/a-wt/feature-b");
    let repos = vec![
        (
            PathBuf::from("/a"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/a-wt/feature-b"),
                ref_name: Some("feature-b".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-wt/feature-b"),
                ref_name: Some("feature-b".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (PathBuf::from("/a"), PathBuf::from("/a-wt/feature-b"))
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/backend-wt/feature-b")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_76() {
    let selected = PathBuf::from("/a-wt/feature-b");
    let repos = vec![
        (
            PathBuf::from("/a"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/a-wt/feature-b"),
                ref_name: Some("feature-b".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/api"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/api-wt/feature-b"),
                ref_name: Some("feature-b".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (PathBuf::from("/a"), PathBuf::from("/a-wt/feature-b"))
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/api"),
            PathBuf::from("/repos/api-wt/feature-b")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_77() {
    let selected = PathBuf::from("/a-wt/feature-b");
    let repos = vec![
        (
            PathBuf::from("/a"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/a-wt/feature-b"),
                ref_name: Some("feature-b".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/b"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/b-wt/feature-b"),
                ref_name: Some("feature-b".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (PathBuf::from("/a"), PathBuf::from("/a-wt/feature-b"))
    );
    assert_eq!(
        remapping[1],
        (PathBuf::from("/b"), PathBuf::from("/b-wt/feature-b"))
    );
}

#[test]
fn remap_two_repos_basename_match_78() {
    let selected = PathBuf::from("/repos/frontend-wt/main");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/main"),
                ref_name: Some("main".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-wt/main"),
                ref_name: Some("main".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/frontend-wt/main")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/backend-wt/main")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_79() {
    let selected = PathBuf::from("/repos/frontend-wt/main");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/main"),
                ref_name: Some("main".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/api"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/api-wt/main"),
                ref_name: Some("main".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/frontend-wt/main")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/api"),
            PathBuf::from("/repos/api-wt/main")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_80() {
    let selected = PathBuf::from("/repos/frontend-wt/main");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/main"),
                ref_name: Some("main".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/b"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/b-wt/main"),
                ref_name: Some("main".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/frontend-wt/main")
        )
    );
    assert_eq!(
        remapping[1],
        (PathBuf::from("/b"), PathBuf::from("/b-wt/main"))
    );
}

#[test]
fn remap_two_repos_basename_match_81() {
    let selected = PathBuf::from("/repos/app-wt/main");
    let repos = vec![
        (
            PathBuf::from("/repos/app"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/app-wt/main"),
                ref_name: Some("main".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-wt/main"),
                ref_name: Some("main".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/app"),
            PathBuf::from("/repos/app-wt/main")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/backend-wt/main")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_82() {
    let selected = PathBuf::from("/repos/app-wt/main");
    let repos = vec![
        (
            PathBuf::from("/repos/app"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/app-wt/main"),
                ref_name: Some("main".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/api"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/api-wt/main"),
                ref_name: Some("main".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/app"),
            PathBuf::from("/repos/app-wt/main")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/api"),
            PathBuf::from("/repos/api-wt/main")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_83() {
    let selected = PathBuf::from("/repos/app-wt/main");
    let repos = vec![
        (
            PathBuf::from("/repos/app"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/app-wt/main"),
                ref_name: Some("main".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/b"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/b-wt/main"),
                ref_name: Some("main".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/app"),
            PathBuf::from("/repos/app-wt/main")
        )
    );
    assert_eq!(
        remapping[1],
        (PathBuf::from("/b"), PathBuf::from("/b-wt/main"))
    );
}

#[test]
fn remap_two_repos_basename_match_84() {
    let selected = PathBuf::from("/a-wt/main");
    let repos = vec![
        (
            PathBuf::from("/a"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/a-wt/main"),
                ref_name: Some("main".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-wt/main"),
                ref_name: Some("main".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (PathBuf::from("/a"), PathBuf::from("/a-wt/main"))
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/backend-wt/main")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_85() {
    let selected = PathBuf::from("/a-wt/main");
    let repos = vec![
        (
            PathBuf::from("/a"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/a-wt/main"),
                ref_name: Some("main".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/api"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/api-wt/main"),
                ref_name: Some("main".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (PathBuf::from("/a"), PathBuf::from("/a-wt/main"))
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/api"),
            PathBuf::from("/repos/api-wt/main")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_86() {
    let selected = PathBuf::from("/a-wt/main");
    let repos = vec![
        (
            PathBuf::from("/a"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/a-wt/main"),
                ref_name: Some("main".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/b"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/b-wt/main"),
                ref_name: Some("main".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (PathBuf::from("/a"), PathBuf::from("/a-wt/main"))
    );
    assert_eq!(
        remapping[1],
        (PathBuf::from("/b"), PathBuf::from("/b-wt/main"))
    );
}

#[test]
fn remap_two_repos_basename_match_87() {
    let selected = PathBuf::from("/repos/frontend-wt/dev");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/dev"),
                ref_name: Some("dev".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-wt/dev"),
                ref_name: Some("dev".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/frontend-wt/dev")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/backend-wt/dev")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_88() {
    let selected = PathBuf::from("/repos/frontend-wt/dev");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/dev"),
                ref_name: Some("dev".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/api"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/api-wt/dev"),
                ref_name: Some("dev".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/frontend-wt/dev")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/api"),
            PathBuf::from("/repos/api-wt/dev")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_89() {
    let selected = PathBuf::from("/repos/frontend-wt/dev");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/dev"),
                ref_name: Some("dev".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/b"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/b-wt/dev"),
                ref_name: Some("dev".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/frontend-wt/dev")
        )
    );
    assert_eq!(
        remapping[1],
        (PathBuf::from("/b"), PathBuf::from("/b-wt/dev"))
    );
}

#[test]
fn remap_two_repos_basename_match_90() {
    let selected = PathBuf::from("/repos/app-wt/dev");
    let repos = vec![
        (
            PathBuf::from("/repos/app"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/app-wt/dev"),
                ref_name: Some("dev".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-wt/dev"),
                ref_name: Some("dev".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/app"),
            PathBuf::from("/repos/app-wt/dev")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/backend-wt/dev")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_91() {
    let selected = PathBuf::from("/repos/app-wt/dev");
    let repos = vec![
        (
            PathBuf::from("/repos/app"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/app-wt/dev"),
                ref_name: Some("dev".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/api"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/api-wt/dev"),
                ref_name: Some("dev".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/app"),
            PathBuf::from("/repos/app-wt/dev")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/api"),
            PathBuf::from("/repos/api-wt/dev")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_92() {
    let selected = PathBuf::from("/repos/app-wt/dev");
    let repos = vec![
        (
            PathBuf::from("/repos/app"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/app-wt/dev"),
                ref_name: Some("dev".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/b"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/b-wt/dev"),
                ref_name: Some("dev".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/app"),
            PathBuf::from("/repos/app-wt/dev")
        )
    );
    assert_eq!(
        remapping[1],
        (PathBuf::from("/b"), PathBuf::from("/b-wt/dev"))
    );
}

#[test]
fn remap_two_repos_basename_match_93() {
    let selected = PathBuf::from("/a-wt/dev");
    let repos = vec![
        (
            PathBuf::from("/a"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/a-wt/dev"),
                ref_name: Some("dev".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-wt/dev"),
                ref_name: Some("dev".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (PathBuf::from("/a"), PathBuf::from("/a-wt/dev"))
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/backend-wt/dev")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_94() {
    let selected = PathBuf::from("/a-wt/dev");
    let repos = vec![
        (
            PathBuf::from("/a"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/a-wt/dev"),
                ref_name: Some("dev".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/api"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/api-wt/dev"),
                ref_name: Some("dev".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (PathBuf::from("/a"), PathBuf::from("/a-wt/dev"))
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/api"),
            PathBuf::from("/repos/api-wt/dev")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_95() {
    let selected = PathBuf::from("/a-wt/dev");
    let repos = vec![
        (
            PathBuf::from("/a"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/a-wt/dev"),
                ref_name: Some("dev".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/b"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/b-wt/dev"),
                ref_name: Some("dev".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (PathBuf::from("/a"), PathBuf::from("/a-wt/dev"))
    );
    assert_eq!(
        remapping[1],
        (PathBuf::from("/b"), PathBuf::from("/b-wt/dev"))
    );
}

#[test]
fn remap_two_repos_basename_match_96() {
    let selected = PathBuf::from("/repos/frontend-wt/release-1");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/release-1"),
                ref_name: Some("release-1".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-wt/release-1"),
                ref_name: Some("release-1".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/frontend-wt/release-1")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/backend-wt/release-1")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_97() {
    let selected = PathBuf::from("/repos/frontend-wt/release-1");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/release-1"),
                ref_name: Some("release-1".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/api"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/api-wt/release-1"),
                ref_name: Some("release-1".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/frontend-wt/release-1")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/api"),
            PathBuf::from("/repos/api-wt/release-1")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_98() {
    let selected = PathBuf::from("/repos/frontend-wt/release-1");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/release-1"),
                ref_name: Some("release-1".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/b"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/b-wt/release-1"),
                ref_name: Some("release-1".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/frontend-wt/release-1")
        )
    );
    assert_eq!(
        remapping[1],
        (PathBuf::from("/b"), PathBuf::from("/b-wt/release-1"))
    );
}

#[test]
fn remap_two_repos_basename_match_99() {
    let selected = PathBuf::from("/repos/app-wt/release-1");
    let repos = vec![
        (
            PathBuf::from("/repos/app"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/app-wt/release-1"),
                ref_name: Some("release-1".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-wt/release-1"),
                ref_name: Some("release-1".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/app"),
            PathBuf::from("/repos/app-wt/release-1")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/backend-wt/release-1")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_100() {
    let selected = PathBuf::from("/repos/app-wt/release-1");
    let repos = vec![
        (
            PathBuf::from("/repos/app"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/app-wt/release-1"),
                ref_name: Some("release-1".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/api"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/api-wt/release-1"),
                ref_name: Some("release-1".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/app"),
            PathBuf::from("/repos/app-wt/release-1")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/api"),
            PathBuf::from("/repos/api-wt/release-1")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_101() {
    let selected = PathBuf::from("/repos/app-wt/release-1");
    let repos = vec![
        (
            PathBuf::from("/repos/app"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/app-wt/release-1"),
                ref_name: Some("release-1".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/b"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/b-wt/release-1"),
                ref_name: Some("release-1".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/app"),
            PathBuf::from("/repos/app-wt/release-1")
        )
    );
    assert_eq!(
        remapping[1],
        (PathBuf::from("/b"), PathBuf::from("/b-wt/release-1"))
    );
}

#[test]
fn remap_two_repos_basename_match_102() {
    let selected = PathBuf::from("/a-wt/release-1");
    let repos = vec![
        (
            PathBuf::from("/a"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/a-wt/release-1"),
                ref_name: Some("release-1".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-wt/release-1"),
                ref_name: Some("release-1".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (PathBuf::from("/a"), PathBuf::from("/a-wt/release-1"))
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/backend-wt/release-1")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_103() {
    let selected = PathBuf::from("/a-wt/release-1");
    let repos = vec![
        (
            PathBuf::from("/a"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/a-wt/release-1"),
                ref_name: Some("release-1".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/api"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/api-wt/release-1"),
                ref_name: Some("release-1".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (PathBuf::from("/a"), PathBuf::from("/a-wt/release-1"))
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/api"),
            PathBuf::from("/repos/api-wt/release-1")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_104() {
    let selected = PathBuf::from("/a-wt/release-1");
    let repos = vec![
        (
            PathBuf::from("/a"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/a-wt/release-1"),
                ref_name: Some("release-1".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/b"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/b-wt/release-1"),
                ref_name: Some("release-1".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (PathBuf::from("/a"), PathBuf::from("/a-wt/release-1"))
    );
    assert_eq!(
        remapping[1],
        (PathBuf::from("/b"), PathBuf::from("/b-wt/release-1"))
    );
}

#[test]
fn remap_two_repos_basename_match_105() {
    let selected = PathBuf::from("/repos/frontend-wt/hotfix");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/hotfix"),
                ref_name: Some("hotfix".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-wt/hotfix"),
                ref_name: Some("hotfix".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/frontend-wt/hotfix")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/backend-wt/hotfix")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_106() {
    let selected = PathBuf::from("/repos/frontend-wt/hotfix");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/hotfix"),
                ref_name: Some("hotfix".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/api"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/api-wt/hotfix"),
                ref_name: Some("hotfix".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/frontend-wt/hotfix")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/api"),
            PathBuf::from("/repos/api-wt/hotfix")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_107() {
    let selected = PathBuf::from("/repos/frontend-wt/hotfix");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/hotfix"),
                ref_name: Some("hotfix".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/b"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/b-wt/hotfix"),
                ref_name: Some("hotfix".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/frontend-wt/hotfix")
        )
    );
    assert_eq!(
        remapping[1],
        (PathBuf::from("/b"), PathBuf::from("/b-wt/hotfix"))
    );
}

#[test]
fn remap_two_repos_basename_match_108() {
    let selected = PathBuf::from("/repos/app-wt/hotfix");
    let repos = vec![
        (
            PathBuf::from("/repos/app"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/app-wt/hotfix"),
                ref_name: Some("hotfix".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-wt/hotfix"),
                ref_name: Some("hotfix".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/app"),
            PathBuf::from("/repos/app-wt/hotfix")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/backend-wt/hotfix")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_109() {
    let selected = PathBuf::from("/repos/app-wt/hotfix");
    let repos = vec![
        (
            PathBuf::from("/repos/app"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/app-wt/hotfix"),
                ref_name: Some("hotfix".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/api"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/api-wt/hotfix"),
                ref_name: Some("hotfix".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/app"),
            PathBuf::from("/repos/app-wt/hotfix")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/api"),
            PathBuf::from("/repos/api-wt/hotfix")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_110() {
    let selected = PathBuf::from("/repos/app-wt/hotfix");
    let repos = vec![
        (
            PathBuf::from("/repos/app"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/app-wt/hotfix"),
                ref_name: Some("hotfix".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/b"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/b-wt/hotfix"),
                ref_name: Some("hotfix".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/app"),
            PathBuf::from("/repos/app-wt/hotfix")
        )
    );
    assert_eq!(
        remapping[1],
        (PathBuf::from("/b"), PathBuf::from("/b-wt/hotfix"))
    );
}

#[test]
fn remap_two_repos_basename_match_111() {
    let selected = PathBuf::from("/a-wt/hotfix");
    let repos = vec![
        (
            PathBuf::from("/a"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/a-wt/hotfix"),
                ref_name: Some("hotfix".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-wt/hotfix"),
                ref_name: Some("hotfix".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (PathBuf::from("/a"), PathBuf::from("/a-wt/hotfix"))
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/backend-wt/hotfix")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_112() {
    let selected = PathBuf::from("/a-wt/hotfix");
    let repos = vec![
        (
            PathBuf::from("/a"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/a-wt/hotfix"),
                ref_name: Some("hotfix".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/api"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/api-wt/hotfix"),
                ref_name: Some("hotfix".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (PathBuf::from("/a"), PathBuf::from("/a-wt/hotfix"))
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/api"),
            PathBuf::from("/repos/api-wt/hotfix")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_113() {
    let selected = PathBuf::from("/a-wt/hotfix");
    let repos = vec![
        (
            PathBuf::from("/a"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/a-wt/hotfix"),
                ref_name: Some("hotfix".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/b"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/b-wt/hotfix"),
                ref_name: Some("hotfix".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (PathBuf::from("/a"), PathBuf::from("/a-wt/hotfix"))
    );
    assert_eq!(
        remapping[1],
        (PathBuf::from("/b"), PathBuf::from("/b-wt/hotfix"))
    );
}

#[test]
fn remap_two_repos_basename_match_114() {
    let selected = PathBuf::from("/repos/frontend-wt/bugfix-1");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/bugfix-1"),
                ref_name: Some("bugfix-1".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-wt/bugfix-1"),
                ref_name: Some("bugfix-1".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/frontend-wt/bugfix-1")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/backend-wt/bugfix-1")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_115() {
    let selected = PathBuf::from("/repos/frontend-wt/bugfix-1");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/bugfix-1"),
                ref_name: Some("bugfix-1".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/api"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/api-wt/bugfix-1"),
                ref_name: Some("bugfix-1".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/frontend-wt/bugfix-1")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/api"),
            PathBuf::from("/repos/api-wt/bugfix-1")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_116() {
    let selected = PathBuf::from("/repos/frontend-wt/bugfix-1");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/bugfix-1"),
                ref_name: Some("bugfix-1".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/b"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/b-wt/bugfix-1"),
                ref_name: Some("bugfix-1".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/frontend-wt/bugfix-1")
        )
    );
    assert_eq!(
        remapping[1],
        (PathBuf::from("/b"), PathBuf::from("/b-wt/bugfix-1"))
    );
}

#[test]
fn remap_two_repos_basename_match_117() {
    let selected = PathBuf::from("/repos/app-wt/bugfix-1");
    let repos = vec![
        (
            PathBuf::from("/repos/app"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/app-wt/bugfix-1"),
                ref_name: Some("bugfix-1".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-wt/bugfix-1"),
                ref_name: Some("bugfix-1".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/app"),
            PathBuf::from("/repos/app-wt/bugfix-1")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/backend-wt/bugfix-1")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_118() {
    let selected = PathBuf::from("/repos/app-wt/bugfix-1");
    let repos = vec![
        (
            PathBuf::from("/repos/app"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/app-wt/bugfix-1"),
                ref_name: Some("bugfix-1".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/api"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/api-wt/bugfix-1"),
                ref_name: Some("bugfix-1".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/app"),
            PathBuf::from("/repos/app-wt/bugfix-1")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/api"),
            PathBuf::from("/repos/api-wt/bugfix-1")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_119() {
    let selected = PathBuf::from("/repos/app-wt/bugfix-1");
    let repos = vec![
        (
            PathBuf::from("/repos/app"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/app-wt/bugfix-1"),
                ref_name: Some("bugfix-1".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/b"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/b-wt/bugfix-1"),
                ref_name: Some("bugfix-1".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/app"),
            PathBuf::from("/repos/app-wt/bugfix-1")
        )
    );
    assert_eq!(
        remapping[1],
        (PathBuf::from("/b"), PathBuf::from("/b-wt/bugfix-1"))
    );
}

#[test]
fn remap_two_repos_basename_match_120() {
    let selected = PathBuf::from("/a-wt/bugfix-1");
    let repos = vec![
        (
            PathBuf::from("/a"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/a-wt/bugfix-1"),
                ref_name: Some("bugfix-1".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-wt/bugfix-1"),
                ref_name: Some("bugfix-1".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (PathBuf::from("/a"), PathBuf::from("/a-wt/bugfix-1"))
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/backend-wt/bugfix-1")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_121() {
    let selected = PathBuf::from("/a-wt/bugfix-1");
    let repos = vec![
        (
            PathBuf::from("/a"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/a-wt/bugfix-1"),
                ref_name: Some("bugfix-1".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/api"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/api-wt/bugfix-1"),
                ref_name: Some("bugfix-1".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (PathBuf::from("/a"), PathBuf::from("/a-wt/bugfix-1"))
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/api"),
            PathBuf::from("/repos/api-wt/bugfix-1")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_122() {
    let selected = PathBuf::from("/a-wt/bugfix-1");
    let repos = vec![
        (
            PathBuf::from("/a"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/a-wt/bugfix-1"),
                ref_name: Some("bugfix-1".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/b"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/b-wt/bugfix-1"),
                ref_name: Some("bugfix-1".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (PathBuf::from("/a"), PathBuf::from("/a-wt/bugfix-1"))
    );
    assert_eq!(
        remapping[1],
        (PathBuf::from("/b"), PathBuf::from("/b-wt/bugfix-1"))
    );
}

#[test]
fn remap_two_repos_basename_match_123() {
    let selected = PathBuf::from("/repos/frontend-wt/topic-x");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/topic-x"),
                ref_name: Some("topic-x".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-wt/topic-x"),
                ref_name: Some("topic-x".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/frontend-wt/topic-x")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/backend-wt/topic-x")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_124() {
    let selected = PathBuf::from("/repos/frontend-wt/topic-x");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/topic-x"),
                ref_name: Some("topic-x".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/api"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/api-wt/topic-x"),
                ref_name: Some("topic-x".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/frontend-wt/topic-x")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/api"),
            PathBuf::from("/repos/api-wt/topic-x")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_125() {
    let selected = PathBuf::from("/repos/frontend-wt/topic-x");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/topic-x"),
                ref_name: Some("topic-x".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/b"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/b-wt/topic-x"),
                ref_name: Some("topic-x".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/frontend-wt/topic-x")
        )
    );
    assert_eq!(
        remapping[1],
        (PathBuf::from("/b"), PathBuf::from("/b-wt/topic-x"))
    );
}

#[test]
fn remap_two_repos_basename_match_126() {
    let selected = PathBuf::from("/repos/app-wt/topic-x");
    let repos = vec![
        (
            PathBuf::from("/repos/app"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/app-wt/topic-x"),
                ref_name: Some("topic-x".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-wt/topic-x"),
                ref_name: Some("topic-x".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/app"),
            PathBuf::from("/repos/app-wt/topic-x")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/backend-wt/topic-x")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_127() {
    let selected = PathBuf::from("/repos/app-wt/topic-x");
    let repos = vec![
        (
            PathBuf::from("/repos/app"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/app-wt/topic-x"),
                ref_name: Some("topic-x".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/api"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/api-wt/topic-x"),
                ref_name: Some("topic-x".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/app"),
            PathBuf::from("/repos/app-wt/topic-x")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/api"),
            PathBuf::from("/repos/api-wt/topic-x")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_128() {
    let selected = PathBuf::from("/repos/app-wt/topic-x");
    let repos = vec![
        (
            PathBuf::from("/repos/app"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/app-wt/topic-x"),
                ref_name: Some("topic-x".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/b"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/b-wt/topic-x"),
                ref_name: Some("topic-x".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/app"),
            PathBuf::from("/repos/app-wt/topic-x")
        )
    );
    assert_eq!(
        remapping[1],
        (PathBuf::from("/b"), PathBuf::from("/b-wt/topic-x"))
    );
}

#[test]
fn remap_two_repos_basename_match_129() {
    let selected = PathBuf::from("/a-wt/topic-x");
    let repos = vec![
        (
            PathBuf::from("/a"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/a-wt/topic-x"),
                ref_name: Some("topic-x".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-wt/topic-x"),
                ref_name: Some("topic-x".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (PathBuf::from("/a"), PathBuf::from("/a-wt/topic-x"))
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/backend-wt/topic-x")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_130() {
    let selected = PathBuf::from("/a-wt/topic-x");
    let repos = vec![
        (
            PathBuf::from("/a"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/a-wt/topic-x"),
                ref_name: Some("topic-x".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/api"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/api-wt/topic-x"),
                ref_name: Some("topic-x".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (PathBuf::from("/a"), PathBuf::from("/a-wt/topic-x"))
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/api"),
            PathBuf::from("/repos/api-wt/topic-x")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_131() {
    let selected = PathBuf::from("/a-wt/topic-x");
    let repos = vec![
        (
            PathBuf::from("/a"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/a-wt/topic-x"),
                ref_name: Some("topic-x".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/b"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/b-wt/topic-x"),
                ref_name: Some("topic-x".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (PathBuf::from("/a"), PathBuf::from("/a-wt/topic-x"))
    );
    assert_eq!(
        remapping[1],
        (PathBuf::from("/b"), PathBuf::from("/b-wt/topic-x"))
    );
}

#[test]
fn remap_two_repos_basename_match_132() {
    let selected = PathBuf::from("/repos/frontend-wt/wip");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/wip"),
                ref_name: Some("wip".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-wt/wip"),
                ref_name: Some("wip".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/frontend-wt/wip")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/backend-wt/wip")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_133() {
    let selected = PathBuf::from("/repos/frontend-wt/wip");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/wip"),
                ref_name: Some("wip".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/api"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/api-wt/wip"),
                ref_name: Some("wip".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/frontend-wt/wip")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/api"),
            PathBuf::from("/repos/api-wt/wip")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_134() {
    let selected = PathBuf::from("/repos/frontend-wt/wip");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/wip"),
                ref_name: Some("wip".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/b"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/b-wt/wip"),
                ref_name: Some("wip".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/frontend-wt/wip")
        )
    );
    assert_eq!(
        remapping[1],
        (PathBuf::from("/b"), PathBuf::from("/b-wt/wip"))
    );
}

#[test]
fn remap_two_repos_basename_match_135() {
    let selected = PathBuf::from("/repos/app-wt/wip");
    let repos = vec![
        (
            PathBuf::from("/repos/app"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/app-wt/wip"),
                ref_name: Some("wip".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-wt/wip"),
                ref_name: Some("wip".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/app"),
            PathBuf::from("/repos/app-wt/wip")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/backend-wt/wip")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_136() {
    let selected = PathBuf::from("/repos/app-wt/wip");
    let repos = vec![
        (
            PathBuf::from("/repos/app"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/app-wt/wip"),
                ref_name: Some("wip".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/api"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/api-wt/wip"),
                ref_name: Some("wip".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/app"),
            PathBuf::from("/repos/app-wt/wip")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/api"),
            PathBuf::from("/repos/api-wt/wip")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_137() {
    let selected = PathBuf::from("/repos/app-wt/wip");
    let repos = vec![
        (
            PathBuf::from("/repos/app"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/app-wt/wip"),
                ref_name: Some("wip".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/b"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/b-wt/wip"),
                ref_name: Some("wip".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/app"),
            PathBuf::from("/repos/app-wt/wip")
        )
    );
    assert_eq!(
        remapping[1],
        (PathBuf::from("/b"), PathBuf::from("/b-wt/wip"))
    );
}

#[test]
fn remap_two_repos_basename_match_138() {
    let selected = PathBuf::from("/a-wt/wip");
    let repos = vec![
        (
            PathBuf::from("/a"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/a-wt/wip"),
                ref_name: Some("wip".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-wt/wip"),
                ref_name: Some("wip".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (PathBuf::from("/a"), PathBuf::from("/a-wt/wip"))
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/backend-wt/wip")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_139() {
    let selected = PathBuf::from("/a-wt/wip");
    let repos = vec![
        (
            PathBuf::from("/a"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/a-wt/wip"),
                ref_name: Some("wip".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/api"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/api-wt/wip"),
                ref_name: Some("wip".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (PathBuf::from("/a"), PathBuf::from("/a-wt/wip"))
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/api"),
            PathBuf::from("/repos/api-wt/wip")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_140() {
    let selected = PathBuf::from("/a-wt/wip");
    let repos = vec![
        (
            PathBuf::from("/a"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/a-wt/wip"),
                ref_name: Some("wip".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/b"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/b-wt/wip"),
                ref_name: Some("wip".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (PathBuf::from("/a"), PathBuf::from("/a-wt/wip"))
    );
    assert_eq!(
        remapping[1],
        (PathBuf::from("/b"), PathBuf::from("/b-wt/wip"))
    );
}

#[test]
fn remap_two_repos_basename_match_141() {
    let selected = PathBuf::from("/repos/frontend-wt/stable");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/stable"),
                ref_name: Some("stable".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-wt/stable"),
                ref_name: Some("stable".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/frontend-wt/stable")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/backend-wt/stable")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_142() {
    let selected = PathBuf::from("/repos/frontend-wt/stable");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/stable"),
                ref_name: Some("stable".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/api"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/api-wt/stable"),
                ref_name: Some("stable".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/frontend-wt/stable")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/api"),
            PathBuf::from("/repos/api-wt/stable")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_143() {
    let selected = PathBuf::from("/repos/frontend-wt/stable");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/stable"),
                ref_name: Some("stable".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/b"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/b-wt/stable"),
                ref_name: Some("stable".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/frontend"),
            PathBuf::from("/repos/frontend-wt/stable")
        )
    );
    assert_eq!(
        remapping[1],
        (PathBuf::from("/b"), PathBuf::from("/b-wt/stable"))
    );
}

#[test]
fn remap_two_repos_basename_match_144() {
    let selected = PathBuf::from("/repos/app-wt/stable");
    let repos = vec![
        (
            PathBuf::from("/repos/app"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/app-wt/stable"),
                ref_name: Some("stable".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-wt/stable"),
                ref_name: Some("stable".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/app"),
            PathBuf::from("/repos/app-wt/stable")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/backend-wt/stable")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_145() {
    let selected = PathBuf::from("/repos/app-wt/stable");
    let repos = vec![
        (
            PathBuf::from("/repos/app"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/app-wt/stable"),
                ref_name: Some("stable".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/api"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/api-wt/stable"),
                ref_name: Some("stable".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/app"),
            PathBuf::from("/repos/app-wt/stable")
        )
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/api"),
            PathBuf::from("/repos/api-wt/stable")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_146() {
    let selected = PathBuf::from("/repos/app-wt/stable");
    let repos = vec![
        (
            PathBuf::from("/repos/app"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/app-wt/stable"),
                ref_name: Some("stable".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/b"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/b-wt/stable"),
                ref_name: Some("stable".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (
            PathBuf::from("/repos/app"),
            PathBuf::from("/repos/app-wt/stable")
        )
    );
    assert_eq!(
        remapping[1],
        (PathBuf::from("/b"), PathBuf::from("/b-wt/stable"))
    );
}

#[test]
fn remap_two_repos_basename_match_147() {
    let selected = PathBuf::from("/a-wt/stable");
    let repos = vec![
        (
            PathBuf::from("/a"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/a-wt/stable"),
                ref_name: Some("stable".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-wt/stable"),
                ref_name: Some("stable".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (PathBuf::from("/a"), PathBuf::from("/a-wt/stable"))
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/backend"),
            PathBuf::from("/repos/backend-wt/stable")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_148() {
    let selected = PathBuf::from("/a-wt/stable");
    let repos = vec![
        (
            PathBuf::from("/a"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/a-wt/stable"),
                ref_name: Some("stable".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/api"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/api-wt/stable"),
                ref_name: Some("stable".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (PathBuf::from("/a"), PathBuf::from("/a-wt/stable"))
    );
    assert_eq!(
        remapping[1],
        (
            PathBuf::from("/repos/api"),
            PathBuf::from("/repos/api-wt/stable")
        )
    );
}

#[test]
fn remap_two_repos_basename_match_149() {
    let selected = PathBuf::from("/a-wt/stable");
    let repos = vec![
        (
            PathBuf::from("/a"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/a-wt/stable"),
                ref_name: Some("stable".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/b"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/b-wt/stable"),
                ref_name: Some("stable".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0],
        (PathBuf::from("/a"), PathBuf::from("/a-wt/stable"))
    );
    assert_eq!(
        remapping[1],
        (PathBuf::from("/b"), PathBuf::from("/b-wt/stable"))
    );
}

#[test]
fn remap_second_repo_fallback_150() {
    let selected = PathBuf::from("/repos/frontend-wt/feature-a");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/feature-a"),
                ref_name: Some("feature-a".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-stable"),
                ref_name: Some("stable-base".into()),
                sha: "bbb".into(),
                is_main: true,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0].1,
        PathBuf::from("/repos/frontend-wt/feature-a")
    );
    assert_eq!(remapping[1].1, PathBuf::from("/repos/backend"));
}

#[test]
fn remap_second_repo_fallback_151() {
    let selected = PathBuf::from("/repos/frontend-wt/feature-b");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/feature-b"),
                ref_name: Some("feature-b".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-stable"),
                ref_name: Some("stable-base".into()),
                sha: "bbb".into(),
                is_main: true,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0].1,
        PathBuf::from("/repos/frontend-wt/feature-b")
    );
    assert_eq!(remapping[1].1, PathBuf::from("/repos/backend"));
}

#[test]
fn remap_second_repo_fallback_152() {
    let selected = PathBuf::from("/repos/frontend-wt/main");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/main"),
                ref_name: Some("main".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-stable"),
                ref_name: Some("stable-base".into()),
                sha: "bbb".into(),
                is_main: true,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/repos/frontend-wt/main"));
    assert_eq!(remapping[1].1, PathBuf::from("/repos/backend"));
}

#[test]
fn remap_second_repo_fallback_153() {
    let selected = PathBuf::from("/repos/frontend-wt/dev");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/dev"),
                ref_name: Some("dev".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-stable"),
                ref_name: Some("stable-base".into()),
                sha: "bbb".into(),
                is_main: true,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/repos/frontend-wt/dev"));
    assert_eq!(remapping[1].1, PathBuf::from("/repos/backend"));
}

#[test]
fn remap_second_repo_fallback_154() {
    let selected = PathBuf::from("/repos/frontend-wt/release-1");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/release-1"),
                ref_name: Some("release-1".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-stable"),
                ref_name: Some("stable-base".into()),
                sha: "bbb".into(),
                is_main: true,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0].1,
        PathBuf::from("/repos/frontend-wt/release-1")
    );
    assert_eq!(remapping[1].1, PathBuf::from("/repos/backend"));
}

#[test]
fn remap_second_repo_fallback_155() {
    let selected = PathBuf::from("/repos/frontend-wt/hotfix");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/hotfix"),
                ref_name: Some("hotfix".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-stable"),
                ref_name: Some("stable-base".into()),
                sha: "bbb".into(),
                is_main: true,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/repos/frontend-wt/hotfix"));
    assert_eq!(remapping[1].1, PathBuf::from("/repos/backend"));
}

#[test]
fn remap_second_repo_fallback_156() {
    let selected = PathBuf::from("/repos/frontend-wt/bugfix-1");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/bugfix-1"),
                ref_name: Some("bugfix-1".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-stable"),
                ref_name: Some("stable-base".into()),
                sha: "bbb".into(),
                is_main: true,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/repos/frontend-wt/bugfix-1"));
    assert_eq!(remapping[1].1, PathBuf::from("/repos/backend"));
}

#[test]
fn remap_second_repo_fallback_157() {
    let selected = PathBuf::from("/repos/frontend-wt/topic-x");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/topic-x"),
                ref_name: Some("topic-x".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-stable"),
                ref_name: Some("stable-base".into()),
                sha: "bbb".into(),
                is_main: true,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/repos/frontend-wt/topic-x"));
    assert_eq!(remapping[1].1, PathBuf::from("/repos/backend"));
}

#[test]
fn remap_second_repo_fallback_158() {
    let selected = PathBuf::from("/repos/frontend-wt/wip");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/wip"),
                ref_name: Some("wip".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-stable"),
                ref_name: Some("stable-base".into()),
                sha: "bbb".into(),
                is_main: true,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/repos/frontend-wt/wip"));
    assert_eq!(remapping[1].1, PathBuf::from("/repos/backend"));
}

#[test]
fn remap_second_repo_fallback_159() {
    let selected = PathBuf::from("/repos/frontend-wt/stable");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/stable"),
                ref_name: Some("stable".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-stable"),
                ref_name: Some("stable-base".into()),
                sha: "bbb".into(),
                is_main: true,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/repos/frontend-wt/stable"));
    assert_eq!(remapping[1].1, PathBuf::from("/repos/backend"));
}

#[test]
fn remap_ref_match_when_basename_differs_160() {
    let selected = PathBuf::from("/repos/frontend-wt/feature-a");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/feature-a"),
                ref_name: Some("feature-a".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-stable"),
                    ref_name: Some("stable-base".into()),
                    sha: "bbb".into(),
                    is_main: true,
                    is_bare: false,
                },
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-worktrees/feature-a-checkout"),
                    ref_name: Some("feature-a".into()),
                    sha: "ccc".into(),
                    is_main: false,
                    is_bare: false,
                },
            ],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0].1,
        PathBuf::from("/repos/frontend-wt/feature-a")
    );
    assert_eq!(
        remapping[1].1,
        PathBuf::from("/repos/backend-worktrees/feature-a-checkout")
    );
}

#[test]
fn remap_ref_match_when_basename_differs_161() {
    let selected = PathBuf::from("/repos/frontend-wt/feature-b");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/feature-b"),
                ref_name: Some("feature-b".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-stable"),
                    ref_name: Some("stable-base".into()),
                    sha: "bbb".into(),
                    is_main: true,
                    is_bare: false,
                },
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-worktrees/feature-b-checkout"),
                    ref_name: Some("feature-b".into()),
                    sha: "ccc".into(),
                    is_main: false,
                    is_bare: false,
                },
            ],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0].1,
        PathBuf::from("/repos/frontend-wt/feature-b")
    );
    assert_eq!(
        remapping[1].1,
        PathBuf::from("/repos/backend-worktrees/feature-b-checkout")
    );
}

#[test]
fn remap_ref_match_when_basename_differs_162() {
    let selected = PathBuf::from("/repos/frontend-wt/main");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/main"),
                ref_name: Some("main".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-stable"),
                    ref_name: Some("stable-base".into()),
                    sha: "bbb".into(),
                    is_main: true,
                    is_bare: false,
                },
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-worktrees/main-checkout"),
                    ref_name: Some("main".into()),
                    sha: "ccc".into(),
                    is_main: false,
                    is_bare: false,
                },
            ],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/repos/frontend-wt/main"));
    assert_eq!(
        remapping[1].1,
        PathBuf::from("/repos/backend-worktrees/main-checkout")
    );
}

#[test]
fn remap_ref_match_when_basename_differs_163() {
    let selected = PathBuf::from("/repos/frontend-wt/dev");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/dev"),
                ref_name: Some("dev".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-stable"),
                    ref_name: Some("stable-base".into()),
                    sha: "bbb".into(),
                    is_main: true,
                    is_bare: false,
                },
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-worktrees/dev-checkout"),
                    ref_name: Some("dev".into()),
                    sha: "ccc".into(),
                    is_main: false,
                    is_bare: false,
                },
            ],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/repos/frontend-wt/dev"));
    assert_eq!(
        remapping[1].1,
        PathBuf::from("/repos/backend-worktrees/dev-checkout")
    );
}

#[test]
fn remap_ref_match_when_basename_differs_164() {
    let selected = PathBuf::from("/repos/frontend-wt/release-1");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/release-1"),
                ref_name: Some("release-1".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-stable"),
                    ref_name: Some("stable-base".into()),
                    sha: "bbb".into(),
                    is_main: true,
                    is_bare: false,
                },
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-worktrees/release-1-checkout"),
                    ref_name: Some("release-1".into()),
                    sha: "ccc".into(),
                    is_main: false,
                    is_bare: false,
                },
            ],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0].1,
        PathBuf::from("/repos/frontend-wt/release-1")
    );
    assert_eq!(
        remapping[1].1,
        PathBuf::from("/repos/backend-worktrees/release-1-checkout")
    );
}

#[test]
fn remap_ref_match_when_basename_differs_165() {
    let selected = PathBuf::from("/repos/frontend-wt/hotfix");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/hotfix"),
                ref_name: Some("hotfix".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-stable"),
                    ref_name: Some("stable-base".into()),
                    sha: "bbb".into(),
                    is_main: true,
                    is_bare: false,
                },
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-worktrees/hotfix-checkout"),
                    ref_name: Some("hotfix".into()),
                    sha: "ccc".into(),
                    is_main: false,
                    is_bare: false,
                },
            ],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/repos/frontend-wt/hotfix"));
    assert_eq!(
        remapping[1].1,
        PathBuf::from("/repos/backend-worktrees/hotfix-checkout")
    );
}

#[test]
fn remap_ref_match_when_basename_differs_166() {
    let selected = PathBuf::from("/repos/frontend-wt/bugfix-1");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/bugfix-1"),
                ref_name: Some("bugfix-1".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-stable"),
                    ref_name: Some("stable-base".into()),
                    sha: "bbb".into(),
                    is_main: true,
                    is_bare: false,
                },
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-worktrees/bugfix-1-checkout"),
                    ref_name: Some("bugfix-1".into()),
                    sha: "ccc".into(),
                    is_main: false,
                    is_bare: false,
                },
            ],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/repos/frontend-wt/bugfix-1"));
    assert_eq!(
        remapping[1].1,
        PathBuf::from("/repos/backend-worktrees/bugfix-1-checkout")
    );
}

#[test]
fn remap_ref_match_when_basename_differs_167() {
    let selected = PathBuf::from("/repos/frontend-wt/topic-x");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/topic-x"),
                ref_name: Some("topic-x".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-stable"),
                    ref_name: Some("stable-base".into()),
                    sha: "bbb".into(),
                    is_main: true,
                    is_bare: false,
                },
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-worktrees/topic-x-checkout"),
                    ref_name: Some("topic-x".into()),
                    sha: "ccc".into(),
                    is_main: false,
                    is_bare: false,
                },
            ],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/repos/frontend-wt/topic-x"));
    assert_eq!(
        remapping[1].1,
        PathBuf::from("/repos/backend-worktrees/topic-x-checkout")
    );
}

#[test]
fn remap_ref_match_when_basename_differs_168() {
    let selected = PathBuf::from("/repos/frontend-wt/wip");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/wip"),
                ref_name: Some("wip".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-stable"),
                    ref_name: Some("stable-base".into()),
                    sha: "bbb".into(),
                    is_main: true,
                    is_bare: false,
                },
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-worktrees/wip-checkout"),
                    ref_name: Some("wip".into()),
                    sha: "ccc".into(),
                    is_main: false,
                    is_bare: false,
                },
            ],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/repos/frontend-wt/wip"));
    assert_eq!(
        remapping[1].1,
        PathBuf::from("/repos/backend-worktrees/wip-checkout")
    );
}

#[test]
fn remap_ref_match_when_basename_differs_169() {
    let selected = PathBuf::from("/repos/frontend-wt/stable");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/stable"),
                ref_name: Some("stable".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-stable"),
                    ref_name: Some("stable-base".into()),
                    sha: "bbb".into(),
                    is_main: true,
                    is_bare: false,
                },
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-worktrees/stable-checkout"),
                    ref_name: Some("stable".into()),
                    sha: "ccc".into(),
                    is_main: false,
                    is_bare: false,
                },
            ],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/repos/frontend-wt/stable"));
    assert_eq!(
        remapping[1].1,
        PathBuf::from("/repos/backend-worktrees/stable-checkout")
    );
}

#[test]
fn remap_ambiguous_basename_fallback_170() {
    let selected = PathBuf::from("/repos/frontend-wt/feature-a");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/feature-a"),
                ref_name: Some("feature-a".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-a/feature-a"),
                    ref_name: Some("a".into()),
                    sha: "bbb".into(),
                    is_main: false,
                    is_bare: false,
                },
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-b/feature-a"),
                    ref_name: Some("b".into()),
                    sha: "ccc".into(),
                    is_main: false,
                    is_bare: false,
                },
            ],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0].1,
        PathBuf::from("/repos/frontend-wt/feature-a")
    );
    assert_eq!(remapping[1].1, PathBuf::from("/repos/backend"));
}

#[test]
fn remap_ambiguous_basename_fallback_171() {
    let selected = PathBuf::from("/repos/frontend-wt/feature-b");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/feature-b"),
                ref_name: Some("feature-b".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-a/feature-b"),
                    ref_name: Some("a".into()),
                    sha: "bbb".into(),
                    is_main: false,
                    is_bare: false,
                },
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-b/feature-b"),
                    ref_name: Some("b".into()),
                    sha: "ccc".into(),
                    is_main: false,
                    is_bare: false,
                },
            ],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0].1,
        PathBuf::from("/repos/frontend-wt/feature-b")
    );
    assert_eq!(remapping[1].1, PathBuf::from("/repos/backend"));
}

#[test]
fn remap_ambiguous_basename_fallback_172() {
    let selected = PathBuf::from("/repos/frontend-wt/main");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/main"),
                ref_name: Some("main".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-a/main"),
                    ref_name: Some("a".into()),
                    sha: "bbb".into(),
                    is_main: false,
                    is_bare: false,
                },
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-b/main"),
                    ref_name: Some("b".into()),
                    sha: "ccc".into(),
                    is_main: false,
                    is_bare: false,
                },
            ],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/repos/frontend-wt/main"));
    assert_eq!(remapping[1].1, PathBuf::from("/repos/backend"));
}

#[test]
fn remap_ambiguous_basename_fallback_173() {
    let selected = PathBuf::from("/repos/frontend-wt/dev");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/dev"),
                ref_name: Some("dev".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-a/dev"),
                    ref_name: Some("a".into()),
                    sha: "bbb".into(),
                    is_main: false,
                    is_bare: false,
                },
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-b/dev"),
                    ref_name: Some("b".into()),
                    sha: "ccc".into(),
                    is_main: false,
                    is_bare: false,
                },
            ],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/repos/frontend-wt/dev"));
    assert_eq!(remapping[1].1, PathBuf::from("/repos/backend"));
}

#[test]
fn remap_ambiguous_basename_fallback_174() {
    let selected = PathBuf::from("/repos/frontend-wt/release-1");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/release-1"),
                ref_name: Some("release-1".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-a/release-1"),
                    ref_name: Some("a".into()),
                    sha: "bbb".into(),
                    is_main: false,
                    is_bare: false,
                },
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-b/release-1"),
                    ref_name: Some("b".into()),
                    sha: "ccc".into(),
                    is_main: false,
                    is_bare: false,
                },
            ],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(
        remapping[0].1,
        PathBuf::from("/repos/frontend-wt/release-1")
    );
    assert_eq!(remapping[1].1, PathBuf::from("/repos/backend"));
}

#[test]
fn remap_ambiguous_basename_fallback_175() {
    let selected = PathBuf::from("/repos/frontend-wt/hotfix");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/hotfix"),
                ref_name: Some("hotfix".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-a/hotfix"),
                    ref_name: Some("a".into()),
                    sha: "bbb".into(),
                    is_main: false,
                    is_bare: false,
                },
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-b/hotfix"),
                    ref_name: Some("b".into()),
                    sha: "ccc".into(),
                    is_main: false,
                    is_bare: false,
                },
            ],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/repos/frontend-wt/hotfix"));
    assert_eq!(remapping[1].1, PathBuf::from("/repos/backend"));
}

#[test]
fn remap_ambiguous_basename_fallback_176() {
    let selected = PathBuf::from("/repos/frontend-wt/bugfix-1");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/bugfix-1"),
                ref_name: Some("bugfix-1".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-a/bugfix-1"),
                    ref_name: Some("a".into()),
                    sha: "bbb".into(),
                    is_main: false,
                    is_bare: false,
                },
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-b/bugfix-1"),
                    ref_name: Some("b".into()),
                    sha: "ccc".into(),
                    is_main: false,
                    is_bare: false,
                },
            ],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/repos/frontend-wt/bugfix-1"));
    assert_eq!(remapping[1].1, PathBuf::from("/repos/backend"));
}

#[test]
fn remap_ambiguous_basename_fallback_177() {
    let selected = PathBuf::from("/repos/frontend-wt/topic-x");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/topic-x"),
                ref_name: Some("topic-x".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-a/topic-x"),
                    ref_name: Some("a".into()),
                    sha: "bbb".into(),
                    is_main: false,
                    is_bare: false,
                },
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-b/topic-x"),
                    ref_name: Some("b".into()),
                    sha: "ccc".into(),
                    is_main: false,
                    is_bare: false,
                },
            ],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/repos/frontend-wt/topic-x"));
    assert_eq!(remapping[1].1, PathBuf::from("/repos/backend"));
}

#[test]
fn remap_ambiguous_basename_fallback_178() {
    let selected = PathBuf::from("/repos/frontend-wt/wip");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/wip"),
                ref_name: Some("wip".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-a/wip"),
                    ref_name: Some("a".into()),
                    sha: "bbb".into(),
                    is_main: false,
                    is_bare: false,
                },
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-b/wip"),
                    ref_name: Some("b".into()),
                    sha: "ccc".into(),
                    is_main: false,
                    is_bare: false,
                },
            ],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/repos/frontend-wt/wip"));
    assert_eq!(remapping[1].1, PathBuf::from("/repos/backend"));
}

#[test]
fn remap_ambiguous_basename_fallback_179() {
    let selected = PathBuf::from("/repos/frontend-wt/stable");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-wt/stable"),
                ref_name: Some("stable".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend"),
            vec![
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-a/stable"),
                    ref_name: Some("a".into()),
                    sha: "bbb".into(),
                    is_main: false,
                    is_bare: false,
                },
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-b/stable"),
                    ref_name: Some("b".into()),
                    sha: "ccc".into(),
                    is_main: false,
                    is_bare: false,
                },
            ],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/repos/frontend-wt/stable"));
    assert_eq!(remapping[1].1, PathBuf::from("/repos/backend"));
}

#[test]
fn remap_empty_repos() {
    let remapping = resolve_worktree_switch_remapping(Path::new("/x"), &[]).unwrap();
    assert!(remapping.is_empty());
}

#[test]
fn remap_three_repos_mixed_180() {
    let selected = PathBuf::from("/r1-wt/feature-a");
    let repos = vec![
        (
            PathBuf::from("/r1"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/r1-wt/feature-a"),
                ref_name: Some("feature-a".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/r2"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/r2-stable"),
                ref_name: Some("stable-base".into()),
                sha: "bbb".into(),
                is_main: true,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/r3"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/r3-other/feature-a"),
                ref_name: Some("feature-a".into()),
                sha: "ccc".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/r1-wt/feature-a"));
    assert_eq!(remapping[1].1, PathBuf::from("/r2"));
    assert_eq!(remapping[2].1, PathBuf::from("/r3-other/feature-a"));
}

#[test]
fn remap_three_repos_mixed_181() {
    let selected = PathBuf::from("/r1-wt/feature-b");
    let repos = vec![
        (
            PathBuf::from("/r1"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/r1-wt/feature-b"),
                ref_name: Some("feature-b".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/r2"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/r2-stable"),
                ref_name: Some("stable-base".into()),
                sha: "bbb".into(),
                is_main: true,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/r3"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/r3-other/feature-b"),
                ref_name: Some("feature-b".into()),
                sha: "ccc".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/r1-wt/feature-b"));
    assert_eq!(remapping[1].1, PathBuf::from("/r2"));
    assert_eq!(remapping[2].1, PathBuf::from("/r3-other/feature-b"));
}

#[test]
fn remap_three_repos_mixed_182() {
    let selected = PathBuf::from("/r1-wt/main");
    let repos = vec![
        (
            PathBuf::from("/r1"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/r1-wt/main"),
                ref_name: Some("main".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/r2"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/r2-stable"),
                ref_name: Some("stable-base".into()),
                sha: "bbb".into(),
                is_main: true,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/r3"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/r3-other/main"),
                ref_name: Some("main".into()),
                sha: "ccc".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/r1-wt/main"));
    assert_eq!(remapping[1].1, PathBuf::from("/r2"));
    assert_eq!(remapping[2].1, PathBuf::from("/r3-other/main"));
}

#[test]
fn remap_three_repos_mixed_183() {
    let selected = PathBuf::from("/r1-wt/dev");
    let repos = vec![
        (
            PathBuf::from("/r1"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/r1-wt/dev"),
                ref_name: Some("dev".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/r2"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/r2-stable"),
                ref_name: Some("stable-base".into()),
                sha: "bbb".into(),
                is_main: true,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/r3"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/r3-other/dev"),
                ref_name: Some("dev".into()),
                sha: "ccc".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/r1-wt/dev"));
    assert_eq!(remapping[1].1, PathBuf::from("/r2"));
    assert_eq!(remapping[2].1, PathBuf::from("/r3-other/dev"));
}

#[test]
fn remap_three_repos_mixed_184() {
    let selected = PathBuf::from("/r1-wt/release-1");
    let repos = vec![
        (
            PathBuf::from("/r1"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/r1-wt/release-1"),
                ref_name: Some("release-1".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/r2"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/r2-stable"),
                ref_name: Some("stable-base".into()),
                sha: "bbb".into(),
                is_main: true,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/r3"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/r3-other/release-1"),
                ref_name: Some("release-1".into()),
                sha: "ccc".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/r1-wt/release-1"));
    assert_eq!(remapping[1].1, PathBuf::from("/r2"));
    assert_eq!(remapping[2].1, PathBuf::from("/r3-other/release-1"));
}

#[test]
fn remap_three_repos_mixed_185() {
    let selected = PathBuf::from("/r1-wt/hotfix");
    let repos = vec![
        (
            PathBuf::from("/r1"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/r1-wt/hotfix"),
                ref_name: Some("hotfix".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/r2"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/r2-stable"),
                ref_name: Some("stable-base".into()),
                sha: "bbb".into(),
                is_main: true,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/r3"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/r3-other/hotfix"),
                ref_name: Some("hotfix".into()),
                sha: "ccc".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/r1-wt/hotfix"));
    assert_eq!(remapping[1].1, PathBuf::from("/r2"));
    assert_eq!(remapping[2].1, PathBuf::from("/r3-other/hotfix"));
}

#[test]
fn remap_three_repos_mixed_186() {
    let selected = PathBuf::from("/r1-wt/bugfix-1");
    let repos = vec![
        (
            PathBuf::from("/r1"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/r1-wt/bugfix-1"),
                ref_name: Some("bugfix-1".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/r2"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/r2-stable"),
                ref_name: Some("stable-base".into()),
                sha: "bbb".into(),
                is_main: true,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/r3"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/r3-other/bugfix-1"),
                ref_name: Some("bugfix-1".into()),
                sha: "ccc".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/r1-wt/bugfix-1"));
    assert_eq!(remapping[1].1, PathBuf::from("/r2"));
    assert_eq!(remapping[2].1, PathBuf::from("/r3-other/bugfix-1"));
}

#[test]
fn remap_three_repos_mixed_187() {
    let selected = PathBuf::from("/r1-wt/topic-x");
    let repos = vec![
        (
            PathBuf::from("/r1"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/r1-wt/topic-x"),
                ref_name: Some("topic-x".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/r2"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/r2-stable"),
                ref_name: Some("stable-base".into()),
                sha: "bbb".into(),
                is_main: true,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/r3"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/r3-other/topic-x"),
                ref_name: Some("topic-x".into()),
                sha: "ccc".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/r1-wt/topic-x"));
    assert_eq!(remapping[1].1, PathBuf::from("/r2"));
    assert_eq!(remapping[2].1, PathBuf::from("/r3-other/topic-x"));
}

#[test]
fn remap_three_repos_mixed_188() {
    let selected = PathBuf::from("/r1-wt/wip");
    let repos = vec![
        (
            PathBuf::from("/r1"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/r1-wt/wip"),
                ref_name: Some("wip".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/r2"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/r2-stable"),
                ref_name: Some("stable-base".into()),
                sha: "bbb".into(),
                is_main: true,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/r3"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/r3-other/wip"),
                ref_name: Some("wip".into()),
                sha: "ccc".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/r1-wt/wip"));
    assert_eq!(remapping[1].1, PathBuf::from("/r2"));
    assert_eq!(remapping[2].1, PathBuf::from("/r3-other/wip"));
}

#[test]
fn remap_three_repos_mixed_189() {
    let selected = PathBuf::from("/r1-wt/stable");
    let repos = vec![
        (
            PathBuf::from("/r1"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/r1-wt/stable"),
                ref_name: Some("stable".into()),
                sha: "aaa".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/r2"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/r2-stable"),
                ref_name: Some("stable-base".into()),
                sha: "bbb".into(),
                is_main: true,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/r3"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/r3-other/stable"),
                ref_name: Some("stable".into()),
                sha: "ccc".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
    ];
    let remapping = resolve_worktree_switch_remapping(&selected, &repos).unwrap();
    assert_eq!(remapping[0].1, PathBuf::from("/r1-wt/stable"));
    assert_eq!(remapping[1].1, PathBuf::from("/r2"));
    assert_eq!(remapping[2].1, PathBuf::from("/r3-other/stable"));
}
