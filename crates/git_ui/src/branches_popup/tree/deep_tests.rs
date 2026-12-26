#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1943 lines")
)]
use std::cmp::Ordering;
use std::sync::atomic::AtomicBool;

use collections::HashSet;
use git::repository::{Branch, Tag, Upstream, UpstreamTracking, UpstreamTrackingStatus};
use gpui::SharedString;

use super::*;
use crate::branch_refs::RefTarget;

fn local_branch(name: &str) -> Branch {
    Branch {
        slashed_remote: None,
        is_head: false,
        ref_name: SharedString::from(format!("refs/heads/{name}")),
        upstream: None,
        most_recent_commit: None,
    }
}

fn remote_branch(name: &str) -> Branch {
    Branch {
        slashed_remote: None,
        is_head: false,
        ref_name: SharedString::from(format!("refs/remotes/{name}")),
        upstream: None,
        most_recent_commit: None,
    }
}

fn tracking_branch(name: &str, upstream: &str, ahead: u32, behind: u32) -> Branch {
    Branch {
        slashed_remote: None,
        upstream: Some(Upstream {
            slashed_remote: None,
            ref_name: SharedString::from(upstream.to_string()),
            tracking: UpstreamTracking::Tracked(UpstreamTrackingStatus { ahead, behind }),
        }),
        ..local_branch(name)
    }
}

fn tag(name: &str) -> Tag {
    Tag {
        name: SharedString::from(name.to_string()),
        commit_sha: SharedString::from("0123456789abcdef"),
        object_sha: SharedString::from("0123456789abcdef"),
    }
}

fn locals(names: &[&str]) -> Vec<Branch> {
    names.iter().map(|name| local_branch(name)).collect()
}

fn remotes(names: &[&str]) -> Vec<Branch> {
    names.iter().map(|name| remote_branch(name)).collect()
}

fn tags(names: &[&str]) -> Vec<Tag> {
    names.iter().map(|name| tag(name)).collect()
}

fn shared(names: &[&str]) -> Vec<SharedString> {
    names
        .iter()
        .map(|name| SharedString::from(name.to_string()))
        .collect()
}

#[derive(Default)]
struct Fixture {
    local: Vec<Branch>,
    remote: Vec<Branch>,
    tags: Vec<Tag>,
    recent: Vec<SharedString>,
    current: Option<String>,
    head_tag: Option<String>,
    favorites: HashSet<RefTarget>,
    options: TreeOptions,
    expanded: HashSet<SharedString>,
    expand_all: bool,
    query: String,
}

impl Fixture {
    fn rows(&self) -> Vec<TreeRow> {
        build_rows(&TreeInput {
            local: &self.local,
            remote: &self.remote,
            tags: &self.tags,
            recent: &self.recent,
            current_branch: self.current.as_deref(),
            head_tag: self.head_tag.as_deref(),
            favorites: &self.favorites,
            options: self.options,
            expanded: &self.expanded,
            expand_all: self.expand_all,
            query: &self.query,
        })
    }

    fn expand_sections(&mut self, kinds: &[SectionKind]) -> &mut Self {
        for kind in kinds {
            self.expanded.insert(node_id_for_section(*kind));
        }
        self
    }

    fn expand_folder(&mut self, section: SectionKind, path: &str) -> &mut Self {
        self.expanded.insert(node_id_for_folder(section, path));
        self
    }

    fn input(&self) -> TreeInput<'_> {
        TreeInput {
            local: &self.local,
            remote: &self.remote,
            tags: &self.tags,
            recent: &self.recent,
            current_branch: self.current.as_deref(),
            head_tag: self.head_tag.as_deref(),
            favorites: &self.favorites,
            options: self.options,
            expanded: &self.expanded,
            expand_all: self.expand_all,
            query: &self.query,
        }
    }
}

fn row_refs(rows: &[TreeRow]) -> Vec<&RefRow> {
    rows.iter()
        .filter_map(|row| match row {
            TreeRow::Ref(row) => Some(row),
            _ => None,
        })
        .collect()
}

fn row_labels(rows: &[TreeRow]) -> Vec<String> {
    rows.iter()
        .map(|row| match row {
            TreeRow::Section(section) => format!("S:{}", section.kind.label()),
            TreeRow::Folder(folder) => format!("D:{}:{}", folder.path, folder.expanded),
            TreeRow::Ref(row) => format!("R:{}", row.label),
        })
        .collect()
}

fn row_sections(rows: &[TreeRow]) -> Vec<(SectionKind, bool)> {
    rows.iter()
        .filter_map(|row| match row {
            TreeRow::Section(section) => Some((section.kind, section.expanded)),
            _ => None,
        })
        .collect()
}

#[test]
fn section_labels_are_stable() {
    assert_eq!(SectionKind::Recent.label(), "Recent");
    assert_eq!(SectionKind::Local.label(), "Local");
    assert_eq!(SectionKind::Remote.label(), "Remote");
    assert_eq!(SectionKind::Tags.label(), "Tags");
}

#[test]
fn section_all_lists_recent_local_remote_tags_in_order() {
    assert_eq!(
        SectionKind::ALL,
        [
            SectionKind::Recent,
            SectionKind::Local,
            SectionKind::Remote,
            SectionKind::Tags,
        ]
    );
}

#[test]
fn section_title_without_repository_is_label() {
    for kind in SectionKind::ALL {
        assert_eq!(kind.title(None), kind.label());
    }
}

#[test]
fn section_title_with_repository_names_each_kind() {
    assert_eq!(
        SectionKind::Recent.title(Some("repo")),
        "Recent Branches in repo"
    );
    assert_eq!(
        SectionKind::Local.title(Some("repo")),
        "Local Branches in repo"
    );
    assert_eq!(
        SectionKind::Remote.title(Some("repo")),
        "Remote Branches in repo"
    );
    assert_eq!(SectionKind::Tags.title(Some("repo")), "Tags in repo");
}

#[test]
fn node_id_for_section_formats_each_label() {
    assert_eq!(
        node_id_for_section(SectionKind::Recent).as_ref(),
        "section:Recent"
    );
    assert_eq!(
        node_id_for_section(SectionKind::Local).as_ref(),
        "section:Local"
    );
    assert_eq!(
        node_id_for_section(SectionKind::Remote).as_ref(),
        "section:Remote"
    );
    assert_eq!(
        node_id_for_section(SectionKind::Tags).as_ref(),
        "section:Tags"
    );
}

#[test]
fn node_id_for_folder_includes_section_and_path() {
    assert_eq!(
        node_id_for_folder(SectionKind::Local, "feature/login").as_ref(),
        "folder:Local:feature/login"
    );
}

#[test]
fn node_id_for_folder_preserves_unicode_and_empty_path() {
    assert_eq!(
        node_id_for_folder(SectionKind::Remote, "оригин/ветка").as_ref(),
        "folder:Remote:оригин/ветка"
    );
    assert_eq!(
        node_id_for_folder(SectionKind::Tags, "").as_ref(),
        "folder:Tags:"
    );
}

#[test]
fn default_expanded_contains_recent_only() {
    let expanded = default_expanded();
    assert!(expanded.contains(&node_id_for_section(SectionKind::Recent)));
    assert!(!expanded.contains(&node_id_for_section(SectionKind::Local)));
    assert!(!expanded.contains(&node_id_for_section(SectionKind::Remote)));
    assert!(!expanded.contains(&node_id_for_section(SectionKind::Tags)));
    assert_eq!(expanded.len(), 1);
}

#[test]
fn default_favorites_include_main_and_master_when_present() {
    let favorites = default_favorites(&locals(&["main", "master", "dev"]), &[]);
    let expected: HashSet<RefTarget> = [RefTarget::local("main"), RefTarget::local("master")]
        .into_iter()
        .collect();
    assert_eq!(favorites, expected);
}

#[test]
fn default_favorites_include_origin_main_and_master_only() {
    let remotes = remotes(&[
        "origin/main",
        "origin/master",
        "upstream/main",
        "origin/dev",
    ]);
    let favorites = default_favorites(&[], &remotes);
    let expected: HashSet<RefTarget> = [
        RefTarget::remote("origin/main"),
        RefTarget::remote("origin/master"),
    ]
    .into_iter()
    .collect();
    assert_eq!(favorites, expected);
}

#[test]
fn default_favorites_are_empty_without_matching_branches() {
    assert!(default_favorites(&locals(&["feature/x"]), &remotes(&["origin/feature/x"])).is_empty());
}

#[test]
fn default_favorites_ignore_remotes_when_only_local_matches() {
    let favorites = default_favorites(&locals(&["main"]), &remotes(&["upstream/main"]));
    assert_eq!(favorites, [RefTarget::local("main")].into_iter().collect());
}

#[test]
fn ancestor_node_ids_without_grouping_returns_section_only() {
    assert_eq!(
        ancestor_node_ids(SectionKind::Local, "feature/deep/leaf", false),
        vec![node_id_for_section(SectionKind::Local)]
    );
}

#[test]
fn ancestor_node_ids_for_plain_name_returns_section_only() {
    assert_eq!(
        ancestor_node_ids(SectionKind::Local, "main", true),
        vec![node_id_for_section(SectionKind::Local)]
    );
}

#[test]
fn ancestor_node_ids_walk_nested_folders() {
    let ids = ancestor_node_ids(SectionKind::Local, "feature/deep/leaf", true);
    assert_eq!(
        ids,
        vec![
            node_id_for_section(SectionKind::Local),
            node_id_for_folder(SectionKind::Local, "feature"),
            node_id_for_folder(SectionKind::Local, "feature/deep"),
        ]
    );
}

#[test]
fn ancestor_node_ids_preserve_unicode_path_segments() {
    let ids = ancestor_node_ids(SectionKind::Remote, "оригин/ветка/лист", true);
    assert_eq!(
        ids,
        vec![
            node_id_for_section(SectionKind::Remote),
            node_id_for_folder(SectionKind::Remote, "оригин"),
            node_id_for_folder(SectionKind::Remote, "оригин/ветка"),
        ]
    );
}

#[test]
fn ancestor_node_ids_with_leading_slash_keep_empty_folder_component() {
    let ids = ancestor_node_ids(SectionKind::Tags, "/leaf", true);
    assert_eq!(
        ids,
        vec![
            node_id_for_section(SectionKind::Tags),
            node_id_for_folder(SectionKind::Tags, ""),
        ]
    );
}

#[test]
fn tree_options_default_enables_grouping_recent_and_tags() {
    let options = TreeOptions::default();
    assert!(options.group_by_directory);
    assert!(options.show_recent);
    assert!(options.show_tags);
}

#[test]
fn build_rows_without_refs_yields_no_rows() {
    let fixture = Fixture::default();
    assert!(fixture.rows().is_empty());
}

#[test]
fn build_rows_emits_sections_in_fixed_order() {
    let mut fixture = Fixture {
        local: locals(&["main"]),
        remote: remotes(&["origin/main"]),
        tags: tags(&["v1"]),
        recent: shared(&["main"]),
        ..Fixture::default()
    };
    fixture.expand_sections(&SectionKind::ALL);
    let rows = fixture.rows();
    assert_eq!(
        row_sections(&rows),
        vec![
            (SectionKind::Recent, true),
            (SectionKind::Local, true),
            (SectionKind::Remote, true),
            (SectionKind::Tags, true),
        ]
    );
}

#[test]
fn build_rows_collapses_unexpanded_sections() {
    let fixture = Fixture {
        local: locals(&["main"]),
        tags: tags(&["v1"]),
        expanded: default_expanded(),
        ..Fixture::default()
    };
    let rows = fixture.rows();
    assert_eq!(
        row_sections(&rows),
        vec![(SectionKind::Local, false), (SectionKind::Tags, false)]
    );
}

#[test]
fn build_rows_without_show_recent_omits_recent_section() {
    let mut fixture = Fixture {
        local: locals(&["main"]),
        recent: shared(&["main"]),
        options: TreeOptions {
            show_recent: false,
            ..TreeOptions::default()
        },
        ..Fixture::default()
    };
    fixture.expand_sections(&SectionKind::ALL);
    assert_eq!(row_labels(&fixture.rows()), vec!["S:Local", "R:main"]);
}

#[test]
fn build_rows_without_show_tags_omits_tags_section() {
    let mut fixture = Fixture {
        tags: tags(&["v1"]),
        options: TreeOptions {
            show_tags: false,
            ..TreeOptions::default()
        },
        ..Fixture::default()
    };
    fixture.expand_sections(&SectionKind::ALL);
    assert!(fixture.rows().is_empty());
}

#[test]
fn build_rows_expand_all_overrides_expanded_set() {
    let fixture = Fixture {
        local: locals(&["main", "feature/login"]),
        expand_all: true,
        ..Fixture::default()
    };
    let labels = row_labels(&fixture.rows());
    assert_eq!(
        labels,
        vec!["S:Local", "D:feature:true", "R:login", "R:main"]
    );
}

#[test]
fn build_rows_marks_expanded_folders() {
    let mut fixture = Fixture {
        local: locals(&["feature/a", "feature/b"]),
        ..Fixture::default()
    };
    fixture.expand_sections(&[SectionKind::Local]);
    fixture.expand_folder(SectionKind::Local, "feature");
    let labels = row_labels(&fixture.rows());
    assert_eq!(labels, vec!["S:Local", "D:feature:true", "R:a", "R:b"]);
}

#[test]
fn expanding_inner_folder_without_parent_does_not_reveal_it() {
    let mut fixture = Fixture {
        local: locals(&["a/b/c"]),
        ..Fixture::default()
    };
    fixture.expand_sections(&[SectionKind::Local]);
    fixture.expand_folder(SectionKind::Local, "a/b");
    let labels = row_labels(&fixture.rows());
    assert_eq!(labels, vec!["S:Local", "D:a:false"]);
}

#[test]
fn folder_labels_use_the_last_segment_and_full_path() {
    let mut fixture = Fixture {
        local: locals(&["feature/login"]),
        ..Fixture::default()
    };
    fixture.expand_sections(&[SectionKind::Local]);
    fixture.expand_folder(SectionKind::Local, "feature");
    let rows = fixture.rows();
    let folder = rows
        .iter()
        .find_map(|row| match row {
            TreeRow::Folder(folder) => Some(folder),
            _ => None,
        })
        .expect("folder row");
    assert_eq!(folder.path.as_ref(), "feature");
    assert_eq!(folder.label.as_ref(), "feature");
    assert_eq!(folder.depth, 1);
    assert_eq!(folder.section, SectionKind::Local);
    assert!(folder.expanded);
}

#[test]
fn nested_folder_rows_carry_their_own_path_and_label() {
    let mut fixture = Fixture {
        local: locals(&["team/area/leaf"]),
        ..Fixture::default()
    };
    fixture.expand_sections(&[SectionKind::Local]);
    fixture.expand_folder(SectionKind::Local, "team");
    fixture.expand_folder(SectionKind::Local, "team/area");
    let rows = fixture.rows();
    let folders: Vec<(String, String, usize)> = rows
        .iter()
        .filter_map(|row| match row {
            TreeRow::Folder(folder) => Some((
                folder.path.to_string(),
                folder.label.to_string(),
                folder.depth,
            )),
            _ => None,
        })
        .collect();
    assert_eq!(
        folders,
        vec![
            ("team".to_string(), "team".to_string(), 1),
            ("team/area".to_string(), "area".to_string(), 2),
        ]
    );
}

#[test]
fn ref_row_labels_are_leaf_names_under_folders() {
    let mut fixture = Fixture {
        local: locals(&["feature/login"]),
        ..Fixture::default()
    };
    fixture.expand_sections(&[SectionKind::Local]);
    fixture.expand_folder(SectionKind::Local, "feature");
    let rows = fixture.rows();
    let row = row_refs(&rows)[0];
    assert_eq!(row.target, RefTarget::local("feature/login"));
    assert_eq!(row.label.as_ref(), "login");
    assert_eq!(row.depth, 2);
    assert_eq!(row.section, SectionKind::Local);
}

#[test]
fn ref_row_keeps_full_label_when_grouping_is_off() {
    let mut fixture = Fixture {
        local: locals(&["feature/login"]),
        options: TreeOptions {
            group_by_directory: false,
            ..TreeOptions::default()
        },
        ..Fixture::default()
    };
    fixture.expand_sections(&[SectionKind::Local]);
    let rows = fixture.rows();
    assert_eq!(row_refs(&rows)[0].label.as_ref(), "feature/login");
}

#[test]
fn current_branch_is_flagged_in_local_and_recent() {
    let mut fixture = Fixture {
        local: locals(&["main", "dev"]),
        recent: shared(&["dev", "main"]),
        current: Some("dev".to_string()),
        ..Fixture::default()
    };
    fixture.expand_sections(&[SectionKind::Recent, SectionKind::Local]);
    let rows = fixture.rows();
    let refs = row_refs(&rows);
    let dev_rows: Vec<_> = refs
        .iter()
        .filter(|row| row.target == RefTarget::local("dev"))
        .collect();
    assert_eq!(dev_rows.len(), 2);
    assert!(dev_rows.iter().all(|row| row.is_current));
    assert!(
        !refs
            .iter()
            .find(|row| row.target == RefTarget::local("main"))
            .expect("main row")
            .is_current
    );
}

#[test]
fn favorite_branch_is_flagged_in_section() {
    let mut fixture = Fixture {
        local: locals(&["main", "dev"]),
        ..Fixture::default()
    };
    fixture.favorites.insert(RefTarget::local("dev"));
    fixture.expand_sections(&[SectionKind::Local]);
    let rows = fixture.rows();
    let refs = row_refs(&rows);
    let dev = refs
        .iter()
        .find(|row| row.target == RefTarget::local("dev"))
        .expect("dev row");
    let main = refs
        .iter()
        .find(|row| row.target == RefTarget::local("main"))
        .expect("main row");
    assert!(dev.is_favorite);
    assert!(!main.is_favorite);
}

#[test]
fn local_branch_tracking_status_is_translated_to_incoming_and_outgoing() {
    let mut fixture = Fixture {
        local: vec![tracking_branch("main", "refs/remotes/origin/main", 5, 3)],
        ..Fixture::default()
    };
    fixture.expand_sections(&[SectionKind::Local]);
    let refs = fixture.rows();
    let row = row_refs(&refs)[0];
    assert_eq!(row.tracked.as_deref(), Some("origin/main"));
    assert_eq!(row.outgoing, 5);
    assert_eq!(row.incoming, 3);
}

#[test]
fn tracking_branch_without_remote_upstream_uses_branch_name() {
    let mut fixture = Fixture {
        local: vec![tracking_branch("topic", "refs/heads/main", 1, 2)],
        ..Fixture::default()
    };
    fixture.expand_sections(&[SectionKind::Local]);
    let rows = fixture.rows();
    let row = row_refs(&rows)[0];
    assert_eq!(row.tracked.as_deref(), Some("main"));
}

#[test]
fn gone_upstream_still_reports_tracked_name_but_no_counts() {
    let branch = Branch {
        slashed_remote: None,
        upstream: Some(Upstream {
            slashed_remote: None,
            ref_name: SharedString::from("refs/remotes/origin/gone"),
            tracking: UpstreamTracking::Gone,
        }),
        ..local_branch("topic")
    };
    let mut fixture = Fixture {
        local: vec![branch],
        ..Fixture::default()
    };
    fixture.expand_sections(&[SectionKind::Local]);
    let rows = fixture.rows();
    let row = row_refs(&rows)[0];
    assert_eq!(row.tracked.as_deref(), Some("origin/gone"));
    assert_eq!((row.incoming, row.outgoing), (0, 0));
}

#[test]
fn remote_rows_have_no_tracking_counts() {
    let mut fixture = Fixture {
        remote: remotes(&["origin/main"]),
        ..Fixture::default()
    };
    fixture.expand_sections(&[SectionKind::Remote]);
    fixture.expand_folder(SectionKind::Remote, "origin");
    let rows = fixture.rows();
    let row = row_refs(&rows)[0];
    assert_eq!(row.tracked, None);
    assert_eq!((row.incoming, row.outgoing), (0, 0));
    assert!(!row.is_current);
}

#[test]
fn remote_head_entries_are_skipped_in_rows() {
    let mut fixture = Fixture {
        remote: remotes(&["origin/HEAD", "origin/main", "origin/feature/HEAD"]),
        options: TreeOptions {
            group_by_directory: false,
            ..TreeOptions::default()
        },
        ..Fixture::default()
    };
    fixture.expand_sections(&[SectionKind::Remote]);
    let rows = fixture.rows();
    let labels: Vec<&str> = row_refs(&rows)
        .iter()
        .map(|row| row.label.as_ref())
        .collect();
    assert_eq!(labels, vec!["origin/main"]);
}

#[test]
fn tags_are_marked_current_when_head_tag_matches() {
    let mut fixture = Fixture {
        tags: tags(&["v1", "v2"]),
        head_tag: Some("v2".to_string()),
        ..Fixture::default()
    };
    fixture.expand_sections(&[SectionKind::Tags]);
    let rows = fixture.rows();
    let refs = row_refs(&rows);
    assert!(
        refs.iter()
            .find(|row| row.label == "v2")
            .expect("v2")
            .is_current
    );
    assert!(
        !refs
            .iter()
            .find(|row| row.label == "v1")
            .expect("v1")
            .is_current
    );
}

#[test]
fn tag_rows_use_tag_targets() {
    let mut fixture = Fixture {
        tags: tags(&["v1"]),
        ..Fixture::default()
    };
    fixture.expand_sections(&[SectionKind::Tags]);
    let rows = fixture.rows();
    assert_eq!(row_refs(&rows)[0].target, RefTarget::tag("v1"));
    assert_eq!(row_refs(&rows)[0].section, SectionKind::Tags);
}

#[test]
fn recent_lists_only_existing_local_branches_and_deduplicates() {
    let mut fixture = Fixture {
        local: locals(&["main", "dev"]),
        recent: shared(&["dev", "missing", "dev", "main"]),
        ..Fixture::default()
    };
    fixture.expand_sections(&[SectionKind::Recent]);
    let rows = fixture.rows();
    let labels: Vec<&str> = row_refs(&rows)
        .iter()
        .map(|row| row.label.as_ref())
        .collect();
    assert_eq!(labels, vec!["dev", "main"]);
}

#[test]
fn recent_is_capped_at_five_entries() {
    let names = ["a", "b", "c", "d", "e", "f"];
    let mut fixture = Fixture {
        local: locals(&names),
        recent: shared(&names),
        ..Fixture::default()
    };
    fixture.expand_sections(&[SectionKind::Recent]);
    let rows = fixture.rows();
    let labels: Vec<&str> = row_refs(&rows)
        .iter()
        .map(|row| row.label.as_ref())
        .collect();
    assert_eq!(labels, vec!["a", "b", "c", "d", "e"]);
}

#[test]
fn recent_without_show_recent_leaves_branches_in_local_only() {
    let mut fixture = Fixture {
        local: locals(&["main", "dev"]),
        recent: shared(&["dev"]),
        options: TreeOptions {
            show_recent: false,
            ..TreeOptions::default()
        },
        ..Fixture::default()
    };
    fixture.expand_sections(&SectionKind::ALL);
    let rows = fixture.rows();
    assert_eq!(row_sections(&rows), vec![(SectionKind::Local, true)]);
    assert!(
        row_refs(&rows)
            .iter()
            .any(|row| row.target == RefTarget::local("dev"))
    );
}

#[test]
fn local_keeps_recent_branches_when_not_filtering() {
    let mut fixture = Fixture {
        local: locals(&["main", "dev"]),
        recent: shared(&["dev"]),
        ..Fixture::default()
    };
    fixture.expand_sections(&[SectionKind::Recent, SectionKind::Local]);
    let rows = fixture.rows();
    let local_refs: Vec<_> = row_refs(&rows)
        .into_iter()
        .filter(|row| row.section == SectionKind::Local)
        .collect();
    assert_eq!(local_refs.len(), 2);
}

#[test]
fn local_removes_recent_branches_while_filtering() {
    let fixture = Fixture {
        local: locals(&["main", "dev"]),
        recent: shared(&["dev"]),
        query: "dev".to_string(),
        expand_all: true,
        ..Fixture::default()
    };
    let rows = fixture.rows();
    assert_eq!(row_sections(&rows), vec![(SectionKind::Recent, true)]);
    assert_eq!(row_refs(&rows).len(), 1);
}

#[test]
fn filtering_keeps_matching_remote_branches_under_folders() {
    let fixture = Fixture {
        remote: remotes(&["origin/feature/login", "origin/other"]),
        query: "login".to_string(),
        expand_all: true,
        ..Fixture::default()
    };
    let rows = fixture.rows();
    assert_eq!(row_refs(&rows).len(), 1);
    assert_eq!(
        row_refs(&rows)[0].target,
        RefTarget::remote("origin/feature/login")
    );
}

#[test]
fn filter_without_matches_yields_no_rows() {
    let fixture = Fixture {
        local: locals(&["main", "dev"]),
        remote: remotes(&["origin/main"]),
        tags: tags(&["v1"]),
        query: "zzzz".to_string(),
        expand_all: true,
        ..Fixture::default()
    };
    assert!(fixture.rows().is_empty());
}

#[test]
fn slash_filter_is_ignored() {
    let mut fixture = Fixture {
        local: locals(&["main"]),
        query: "/".to_string(),
        expand_all: true,
        ..Fixture::default()
    };
    assert_eq!(row_refs(&fixture.rows()).len(), 1);
    fixture.query = " / ".to_string();
    assert_eq!(row_refs(&fixture.rows()).len(), 1);
}

#[test]
fn filtered_ref_score_matches_popup_query_score() {
    let fixture = Fixture {
        local: locals(&["main", "x-main"]),
        query: "main".to_string(),
        expand_all: true,
        ..Fixture::default()
    };
    let rows = fixture.rows();
    for row in row_refs(&rows) {
        let (score, _) = match_popup_query("main", &row.target.name).expect("matches");
        assert_eq!(row.score, score);
    }
}

#[test]
fn highlight_positions_adjust_to_leaf_label() {
    let fixture = Fixture {
        local: locals(&["feature/login"]),
        query: "login".to_string(),
        expand_all: true,
        ..Fixture::default()
    };
    let rows = fixture.rows();
    assert_eq!(row_refs(&rows)[0].highlight_positions, vec![0, 1, 2, 3, 4]);
}

#[test]
fn highlight_positions_in_folder_name_are_dropped_when_label_is_leaf() {
    let fixture = Fixture {
        local: locals(&["feature/login"]),
        query: "feat".to_string(),
        expand_all: true,
        ..Fixture::default()
    };
    let rows = fixture.rows();
    assert!(row_refs(&rows)[0].highlight_positions.is_empty());
}

#[test]
fn highlight_positions_keep_folder_offsets_when_grouping_is_off() {
    let fixture = Fixture {
        local: locals(&["feature/login"]),
        options: TreeOptions {
            group_by_directory: false,
            ..TreeOptions::default()
        },
        query: "feat".to_string(),
        expand_all: true,
        ..Fixture::default()
    };
    let rows = fixture.rows();
    assert_eq!(row_refs(&rows)[0].highlight_positions, vec![0, 1, 2, 3]);
}

#[test]
fn unfiltered_rows_have_zero_scores_and_no_highlights() {
    let mut fixture = Fixture {
        local: locals(&["main", "feature/login"]),
        ..Fixture::default()
    };
    fixture.expand_sections(&SectionKind::ALL);
    let rows = fixture.rows();
    for row in row_refs(&rows) {
        assert_eq!(row.score, 0);
        assert!(row.highlight_positions.is_empty());
    }
}

#[test]
fn grouping_sorts_folders_before_plain_refs() {
    let mut fixture = Fixture {
        local: locals(&["zeta", "feature/x", "alpha"]),
        ..Fixture::default()
    };
    fixture.expand_sections(&[SectionKind::Local]);
    let labels = row_labels(&fixture.rows());
    assert_eq!(
        labels,
        vec!["S:Local", "D:feature:false", "R:alpha", "R:zeta"]
    );
}

#[test]
fn current_branch_sorts_first_in_local() {
    let mut fixture = Fixture {
        local: locals(&["alpha", "zeta", "main"]),
        current: Some("zeta".to_string()),
        ..Fixture::default()
    };
    fixture.expand_sections(&[SectionKind::Local]);
    let rows = fixture.rows();
    assert_eq!(row_refs(&rows)[0].target, RefTarget::local("zeta"));
}

#[test]
fn favorite_sorts_before_plain_refs() {
    let mut fixture = Fixture {
        local: locals(&["alpha", "beta", "zeta"]),
        ..Fixture::default()
    };
    fixture.favorites.insert(RefTarget::local("zeta"));
    fixture.expand_sections(&[SectionKind::Local]);
    let rows = fixture.rows();
    assert_eq!(row_refs(&rows)[0].target, RefTarget::local("zeta"));
}

#[test]
fn recent_preserves_reflog_order() {
    let mut fixture = Fixture {
        local: locals(&["alpha", "beta", "gamma"]),
        recent: shared(&["gamma", "alpha", "beta"]),
        ..Fixture::default()
    };
    fixture.expand_sections(&[SectionKind::Recent]);
    let rows = fixture.rows();
    let names: Vec<String> = row_refs(&rows)
        .iter()
        .map(|row| row.target.name.to_string())
        .collect();
    assert_eq!(names, vec!["gamma", "alpha", "beta"]);
}

#[test]
fn remote_sections_sort_by_remote_then_natural_name() {
    let mut fixture = Fixture {
        remote: remotes(&[
            "upstream/main",
            "origin/dev",
            "origin/main10",
            "origin/main2",
        ]),
        options: TreeOptions {
            group_by_directory: false,
            ..TreeOptions::default()
        },
        ..Fixture::default()
    };
    fixture.expand_sections(&[SectionKind::Remote]);
    let rows = fixture.rows();
    let names: Vec<String> = row_refs(&rows)
        .iter()
        .map(|row| row.target.name.to_string())
        .collect();
    assert_eq!(
        names,
        vec![
            "origin/dev",
            "origin/main2",
            "origin/main10",
            "upstream/main"
        ]
    );
}

#[test]
fn tags_sort_naturally() {
    let mut fixture = Fixture {
        tags: tags(&["v1.10", "v1.2", "v1.9"]),
        ..Fixture::default()
    };
    fixture.expand_sections(&[SectionKind::Tags]);
    let rows = fixture.rows();
    let names: Vec<String> = row_refs(&rows)
        .iter()
        .map(|row| row.label.to_string())
        .collect();
    assert_eq!(names, vec!["v1.2", "v1.9", "v1.10"]);
}

#[test]
fn matched_refs_can_be_laid_out_for_different_expansion_states() {
    let fixture = Fixture {
        local: locals(&["main", "feature/login"]),
        ..Fixture::default()
    };
    let mut matched = MatchedRefs::new(&fixture.input());
    let collapsed = matched.rows(&HashSet::default(), false);
    let expanded = matched.rows(&HashSet::default(), true);
    assert_eq!(row_labels(&collapsed), vec!["S:Local"]);
    assert_eq!(
        row_labels(&expanded),
        vec!["S:Local", "D:feature:true", "R:login", "R:main"]
    );
}

#[test]
fn matched_refs_new_cancellable_returns_none_when_cancelled() {
    let fixture = Fixture {
        local: locals(&["main"]),
        ..Fixture::default()
    };
    let cancelled = AtomicBool::new(true);
    assert!(MatchedRefs::new_cancellable(&fixture.input(), &cancelled).is_none());
}

#[test]
fn matched_refs_new_cancellable_matches_when_not_cancelled() {
    let fixture = Fixture {
        local: locals(&["main"]),
        ..Fixture::default()
    };
    let cancelled = AtomicBool::new(false);
    let mut matched = MatchedRefs::new_cancellable(&fixture.input(), &cancelled).expect("matches");
    let rows = matched.rows(&HashSet::default(), true);
    assert_eq!(row_refs(&rows).len(), 1);
}

#[test]
fn matched_refs_new_ignores_cancelled_state_from_scratch() {
    let fixture = Fixture {
        local: locals(&["main"]),
        ..Fixture::default()
    };
    let mut matched = MatchedRefs::new(&fixture.input());
    assert_eq!(matched.rows(&HashSet::default(), true).len(), 2);
}

#[test]
fn match_entry_without_query_returns_zero_score_and_no_positions() {
    assert_eq!(match_entry(None, "main"), Some((0, Vec::new())));
}

#[test]
fn match_entry_with_query_delegates_to_popup_matcher() {
    let matcher = QueryMatcher::new("main");
    assert_eq!(
        match_entry(Some(&matcher), "x-main"),
        match_popup_query("main", "x-main")
    );
}

#[test]
fn match_entry_with_non_matching_query_is_none() {
    let matcher = QueryMatcher::new("zzz");
    assert_eq!(match_entry(Some(&matcher), "main"), None);
}

#[test]
fn recent_branch_names_respects_cap_and_preserves_order() {
    let local = locals(&["a", "b", "c", "d", "e", "f"]);
    let recent = shared(&["f", "e", "d", "c", "b", "a"]);
    let input = TreeInput {
        local: &local,
        remote: &[],
        tags: &[],
        recent: &recent,
        current_branch: None,
        head_tag: None,
        favorites: &HashSet::default(),
        options: TreeOptions::default(),
        expanded: &HashSet::default(),
        expand_all: false,
        query: "",
    };
    assert_eq!(recent_branch_names(&input), vec!["f", "e", "d", "c", "b"]);
}

#[test]
fn recent_branch_names_skips_unknown_and_duplicate_entries() {
    let local = locals(&["main", "dev"]);
    let recent = shared(&["dev", "missing", "dev", "main"]);
    let input = TreeInput {
        local: &local,
        remote: &[],
        tags: &[],
        recent: &recent,
        current_branch: None,
        head_tag: None,
        favorites: &HashSet::default(),
        options: TreeOptions::default(),
        expanded: &HashSet::default(),
        expand_all: false,
        query: "",
    };
    assert_eq!(recent_branch_names(&input), vec!["dev", "main"]);
}

#[test]
fn recent_branch_names_is_empty_without_recent() {
    let local = locals(&["main"]);
    let input = TreeInput {
        local: &local,
        remote: &[],
        tags: &[],
        recent: &[],
        current_branch: None,
        head_tag: None,
        favorites: &HashSet::default(),
        options: TreeOptions::default(),
        expanded: &HashSet::default(),
        expand_all: false,
        query: "",
    };
    assert!(recent_branch_names(&input).is_empty());
}

#[test]
fn section_child_count_counts_collapsed_direct_children() {
    let fixture = Fixture {
        local: locals(&["main", "feature/a", "feature/b", "dev"]),
        recent: shared(&["main", "feature/a"]),
        ..Fixture::default()
    };
    let input = fixture.input();
    assert_eq!(section_child_count(&input, SectionKind::Recent), 2);
    assert_eq!(section_child_count(&input, SectionKind::Local), 3);
    assert_eq!(section_child_count(&input, SectionKind::Remote), 0);
    assert_eq!(section_child_count(&input, SectionKind::Tags), 0);
}

#[test]
fn section_child_count_counts_flat_refs_without_grouping() {
    let fixture = Fixture {
        local: locals(&["feature/a", "feature/b", "main"]),
        options: TreeOptions {
            group_by_directory: false,
            ..TreeOptions::default()
        },
        ..Fixture::default()
    };
    assert_eq!(section_child_count(&fixture.input(), SectionKind::Local), 3);
}

#[test]
fn section_child_count_reports_remote_folder_as_single_child() {
    let fixture = Fixture {
        remote: remotes(&["origin/main", "origin/dev", "upstream/x"]),
        ..Fixture::default()
    };
    assert_eq!(
        section_child_count(&fixture.input(), SectionKind::Remote),
        2
    );
}

#[test]
fn section_child_count_counts_all_children_regardless_of_query() {
    let fixture = Fixture {
        local: locals(&["main", "feature/login", "dev"]),
        options: TreeOptions {
            group_by_directory: false,
            ..TreeOptions::default()
        },
        query: "dev".to_string(),
        ..Fixture::default()
    };
    assert_eq!(section_child_count(&fixture.input(), SectionKind::Local), 3);
}

#[test]
fn section_child_count_skips_tags_when_tags_hidden() {
    let fixture = Fixture {
        tags: tags(&["v1"]),
        options: TreeOptions {
            show_tags: false,
            ..TreeOptions::default()
        },
        ..Fixture::default()
    };
    assert_eq!(section_child_count(&fixture.input(), SectionKind::Tags), 0);
}

#[test]
fn fold_char_lowercases_ascii_and_unicode() {
    assert_eq!(fold_char('A'), 'a');
    assert_eq!(fold_char('Z'), 'z');
    assert_eq!(fold_char('Ж'), 'ж');
    assert_eq!(fold_char('1'), '1');
}

#[test]
fn fold_char_handles_multi_char_lowercase_with_first_char() {
    assert_eq!(fold_char('İ'), 'i');
}

#[test]
fn fold_char_leaves_symbols_unchanged() {
    assert_eq!(fold_char('/'), '/');
    assert_eq!(fold_char('🚀'), '🚀');
}

#[test]
fn character_gain_first_column_gets_word_start_and_exact_bonus() {
    let text: Vec<char> = "main".chars().collect();
    assert_eq!(
        character_gain(&text, 0, 'm'),
        MATCHED_CHARACTER_SCORE + WORD_START_BONUS + EXACT_CASE_BONUS
    );
}

#[test]
fn character_gain_lowercase_after_lowercase_is_not_word_start() {
    let text: Vec<char> = "main".chars().collect();
    assert_eq!(
        character_gain(&text, 1, 'a'),
        MATCHED_CHARACTER_SCORE + EXACT_CASE_BONUS
    );
}

#[test]
fn character_gain_after_separator_gets_word_start_bonus() {
    let text: Vec<char> = "a/b".chars().collect();
    assert_eq!(
        character_gain(&text, 2, 'b'),
        MATCHED_CHARACTER_SCORE + WORD_START_BONUS + EXACT_CASE_BONUS
    );
}

#[test]
fn character_gain_upper_after_lower_gets_word_start_bonus() {
    let text: Vec<char> = "aB".chars().collect();
    assert_eq!(
        character_gain(&text, 1, 'B'),
        MATCHED_CHARACTER_SCORE + WORD_START_BONUS + EXACT_CASE_BONUS
    );
}

#[test]
fn character_gain_upper_after_upper_gets_no_word_start_bonus() {
    let text: Vec<char> = "AB".chars().collect();
    assert_eq!(
        character_gain(&text, 1, 'B'),
        MATCHED_CHARACTER_SCORE + EXACT_CASE_BONUS
    );
}

#[test]
fn character_gain_case_mismatch_loses_exact_bonus() {
    let text: Vec<char> = "main".chars().collect();
    assert_eq!(
        character_gain(&text, 0, 'M'),
        MATCHED_CHARACTER_SCORE + WORD_START_BONUS
    );
}

#[test]
fn match_name_reports_positions_from_query_matcher() {
    let matcher = QueryMatcher::new("login");
    assert_eq!(
        match_name(&matcher, "feature/login"),
        Some((
            match_popup_query("login", "feature/login").unwrap().0,
            vec![8, 9, 10, 11, 12]
        ))
    );
}

#[test]
fn match_name_returns_none_when_query_fails() {
    let matcher = QueryMatcher::new("zzz");
    assert_eq!(match_name(&matcher, "feature/login"), None);
}

#[test]
fn match_popup_query_returns_none_for_unmatched_text() {
    assert_eq!(match_popup_query("zzz", "main"), None);
}

#[test]
fn match_popup_query_fragments_flatten_to_character_positions() {
    let (score, positions) = match_popup_query("fea log", "feature/login").expect("matches");
    assert!(score > 0);
    assert_eq!(positions, vec![0, 1, 2, 8, 9, 10]);
}

#[test]
fn match_popup_query_scores_earlier_matches_higher() {
    let (start, _) = match_popup_query("main", "main").unwrap();
    let (later, _) = match_popup_query("main", "x-main").unwrap();
    assert!(start > later);
}

#[test]
fn match_popup_query_degree_equals_match_name_degree() {
    let matcher = QueryMatcher::new("feature");
    let found = matcher.match_name("feature/login").unwrap();
    assert_eq!(
        match_popup_query("feature", "feature/login").unwrap().0,
        i64::from(found.degree)
    );
}

#[test]
fn match_query_empty_query_scores_zero_without_positions() {
    assert_eq!(match_query("", "main"), Some((0, Vec::new())));
    assert_eq!(match_query("  \t ", "main"), Some((0, Vec::new())));
}

#[test]
fn match_query_empty_query_matches_empty_text() {
    assert_eq!(match_query("", ""), Some((0, Vec::new())));
}

#[test]
fn match_query_rejects_query_longer_than_text() {
    assert_eq!(match_query("main", "mai"), None);
}

#[test]
fn match_query_exact_match_score_uses_gains_and_bonuses() {
    assert_eq!(match_query("main", "main"), Some((10095, vec![0, 1, 2, 3])));
}

#[test]
fn match_query_case_folded_score_loses_exact_case_bonus() {
    assert_eq!(match_query("MAIN", "main"), Some((10091, vec![0, 1, 2, 3])));
}

#[test]
fn match_query_word_start_after_separator_score() {
    assert_eq!(match_query("m", "x-main"), Some((10024, vec![2])));
}

#[test]
fn match_query_scattered_consecutive_matches_score() {
    assert_eq!(
        match_query("fl", "feature/login"),
        Some((10052, vec![0, 8]))
    );
}

#[test]
fn match_query_two_separated_characters_score() {
    assert_eq!(match_query("ac", "abc"), Some((10037, vec![0, 2])));
}

#[test]
fn match_query_adjacent_characters_get_consecutive_bonus() {
    assert_eq!(match_query("bc", "abc"), Some((10033, vec![1, 2])));
}

#[test]
fn match_query_unicode_positions_and_score() {
    assert_eq!(match_query("вет", "ветка"), Some((10072, vec![0, 1, 2])));
}

#[test]
fn match_query_with_repeated_query_character_needs_two_occurrences() {
    assert_eq!(match_query("aa", "a"), None);
    assert_eq!(match_query("aa", "aba"), Some((10037, vec![0, 2])));
}

#[test]
fn match_query_prefers_best_columns_with_dynamic_programming() {
    assert_eq!(
        match_query("an", "banana").map(|(_, positions)| positions),
        Some(vec![1, 2])
    );
}

#[test]
fn match_query_case_insensitive_positions() {
    assert_eq!(
        match_query("MAIN", "x-main").map(|(_, positions)| positions),
        Some(vec![2, 3, 4, 5])
    );
}

#[test]
fn match_query_exact_case_beats_folded_case_for_equal_text() {
    let (exact, _) = match_query("Main", "Main").unwrap();
    let (folded, _) = match_query("main", "Main").unwrap();
    assert_eq!(exact, 10095);
    assert_eq!(folded, 10094);
}

#[test]
fn natural_compare_empty_strings_equal() {
    assert_eq!(natural_compare("", ""), Ordering::Equal);
}

#[test]
fn natural_compare_empty_is_less_than_non_empty() {
    assert_eq!(natural_compare("", "a"), Ordering::Less);
    assert_eq!(natural_compare("a", ""), Ordering::Greater);
}

#[test]
fn natural_compare_digit_runs_compare_numerically() {
    assert_eq!(natural_compare("v2", "v10"), Ordering::Less);
    assert_eq!(natural_compare("v10", "v2"), Ordering::Greater);
    assert_eq!(natural_compare("v010", "v10"), Ordering::Less);
}

#[test]
fn natural_compare_is_case_insensitive_with_tiebreak() {
    assert_eq!(natural_compare("Alpha", "beta"), Ordering::Less);
    assert_eq!(natural_compare("alpha", "Beta"), Ordering::Less);
    assert_eq!(natural_compare("a", "A"), Ordering::Greater);
}

#[test]
fn natural_compare_unicode_digits_and_prefixes() {
    assert_eq!(natural_compare("ветка2", "ветка10"), Ordering::Less);
    assert_eq!(natural_compare("fix", "fix-1"), Ordering::Less);
    assert_eq!(natural_compare("9", "a"), Ordering::Less);
}

#[test]
fn natural_compare_is_antisymmetric_for_sample_pairs() {
    let pairs = [
        ("a", "b"),
        ("v1", "v10"),
        ("A", "a"),
        ("feature/x", "feature-x"),
        ("ветка", "ветка2"),
        ("", "x"),
        ("007", "7"),
    ];
    for (left, right) in pairs {
        assert_eq!(
            natural_compare(left, right),
            natural_compare(right, left).reverse()
        );
    }
}

#[test]
fn digit_runs_ignore_leading_zeros() {
    assert_eq!(compare_digit_runs("000123", "123"), Ordering::Equal);
    assert_eq!(compare_digit_runs("001", "01"), Ordering::Equal);
    assert_eq!(compare_digit_runs("2", "10"), Ordering::Less);
    assert_eq!(compare_digit_runs("100", "99"), Ordering::Greater);
}

#[test]
fn digit_runs_compare_by_length_then_value() {
    assert_eq!(compare_digit_runs("9", "10"), Ordering::Less);
    assert_eq!(compare_digit_runs("10", "11"), Ordering::Less);
    assert_eq!(compare_digit_runs("99", "98"), Ordering::Greater);
}

#[test]
fn take_digits_stops_at_non_digit_without_consuming_it() {
    let mut chars = "12a34".chars().peekable();
    assert_eq!(take_digits(&mut chars), "12");
    assert_eq!(chars.collect::<String>(), "a34");
}

#[test]
fn take_digits_without_digits_returns_empty() {
    let mut chars = "abc".chars().peekable();
    assert_eq!(take_digits(&mut chars), "");
    assert_eq!(chars.next(), Some('a'));
}

#[test]
fn active_query_rejects_blank_and_slash() {
    assert_eq!(active_query(""), None);
    assert_eq!(active_query("   "), None);
    assert_eq!(active_query("/"), None);
    assert_eq!(active_query(" / "), None);
}

#[test]
fn active_query_trims_and_keeps_text() {
    assert_eq!(active_query(" main "), Some("main"));
    assert_eq!(active_query("/x"), Some("/x"));
    assert_eq!(active_query("//"), Some("//"));
}

#[test]
fn is_remote_head_matches_exact_head_and_slash_suffix() {
    assert!(is_remote_head("HEAD"));
    assert!(is_remote_head("origin/HEAD"));
    assert!(is_remote_head("a/b/HEAD"));
}

#[test]
fn is_remote_head_rejects_partial_suffixes() {
    assert!(!is_remote_head(""));
    assert!(!is_remote_head("head"));
    assert!(!is_remote_head("origin/AHEAD"));
    assert!(!is_remote_head("xHEAD"));
    assert!(!is_remote_head("HEAD/x"));
}

#[test]
fn tracked_name_uses_stripped_ref_name_variants() {
    let upstream = |name: &str| Upstream {
        slashed_remote: None,
        ref_name: SharedString::from(name.to_string()),
        tracking: UpstreamTracking::Gone,
    };
    assert_eq!(
        tracked_name(&upstream("refs/remotes/origin/main")).as_ref(),
        "origin/main"
    );
    assert_eq!(tracked_name(&upstream("refs/heads/main")).as_ref(), "main");
    assert_eq!(
        tracked_name(&upstream("refs/tags/v1")).as_ref(),
        "refs/tags/v1"
    );
    assert_eq!(tracked_name(&upstream("weird")).as_ref(), "weird");
}

#[test]
fn entry_order_key_prioritizes_current_then_favorite_then_folder() {
    let entry = |name: &str, is_current: bool, is_favorite: bool| Entry {
        target: RefTarget::local(name.to_string()),
        is_current,
        is_favorite,
        tracked: None,
        incoming: 0,
        outgoing: 0,
        match_positions: Vec::new(),
        score: 0,
    };
    let current = entry("cur", true, false);
    let favorite = entry("fav", false, true);
    let folder_plain = entry("feature/x", false, false);
    let plain = entry("plain", false, false);
    assert_eq!(entry_order_key(&current, true), (false, true, true));
    assert_eq!(entry_order_key(&favorite, true), (true, false, true));
    assert_eq!(entry_order_key(&folder_plain, true), (true, true, false));
    assert_eq!(entry_order_key(&plain, true), (true, true, true));
    assert_eq!(entry_order_key(&folder_plain, false), (true, true, true));
}

#[test]
fn subtree_group_orders_favorites_then_folders_then_plain_leaves() {
    let leaf = |is_current: bool, is_favorite: bool| {
        FolderChild::Leaf(Leaf {
            label: String::new(),
            entry: Entry {
                target: RefTarget::local("x"),
                is_current,
                is_favorite,
                tracked: None,
                incoming: 0,
                outgoing: 0,
                match_positions: Vec::new(),
                score: 0,
            },
        })
    };
    let folder = FolderChild::Folder {
        label: "dir".to_string(),
        node: FolderNode::default(),
    };
    assert_eq!(subtree_group(&leaf(true, false)), 0);
    assert_eq!(subtree_group(&leaf(false, true)), 0);
    assert_eq!(subtree_group(&folder), 1);
    assert_eq!(subtree_group(&leaf(false, false)), 2);
}

#[test]
fn emit_node_emits_folder_rows_and_refs_with_depth() {
    let mut node = FolderNode::default();
    for name in ["feature/a", "feature/b", "main"] {
        node.insert(
            Entry {
                target: RefTarget::local(name.to_string()),
                is_current: false,
                is_favorite: false,
                tracked: None,
                incoming: 0,
                outgoing: 0,
                match_positions: Vec::new(),
                score: 0,
            },
            true,
        );
    }
    let expanded = HashSet::default();
    let context = EmitContext {
        section: SectionKind::Local,
        expanded: &expanded,
        force_expanded: false,
    };
    let mut rows = Vec::new();
    emit_node(&node, "", 1, &context, &mut rows);
    assert_eq!(row_labels(&rows), vec!["D:feature:false", "R:main"]);
}

#[test]
fn folder_node_insert_merges_shared_parent_folders() {
    let mut node = FolderNode::default();
    for name in ["a/x", "a/y", "a/z"] {
        node.insert(
            Entry {
                target: RefTarget::local(name.to_string()),
                is_current: false,
                is_favorite: false,
                tracked: None,
                incoming: 0,
                outgoing: 0,
                match_positions: Vec::new(),
                score: 0,
            },
            true,
        );
    }
    assert_eq!(node.children.len(), 1);
    match &node.children[0] {
        FolderChild::Folder { label, node } => {
            assert_eq!(label, "a");
            assert_eq!(node.children.len(), 3);
        }
        _ => panic!("expected folder"),
    }
}

#[test]
fn folder_node_insert_without_grouping_appends_leaf() {
    let mut node = FolderNode::default();
    node.insert(
        Entry {
            target: RefTarget::local("feature/x"),
            is_current: false,
            is_favorite: false,
            tracked: None,
            incoming: 0,
            outgoing: 0,
            match_positions: Vec::new(),
            score: 0,
        },
        false,
    );
    assert_eq!(node.children.len(), 1);
    assert!(matches!(node.children[0], FolderChild::Leaf(_)));
}

#[test]
fn ref_row_offset_clamps_highlights_that_fall_before_label() {
    let leaf = Leaf {
        label: "leaf".to_string(),
        entry: Entry {
            target: RefTarget::local("dir/leaf"),
            is_current: false,
            is_favorite: false,
            tracked: None,
            incoming: 0,
            outgoing: 0,
            match_positions: vec![0, 3, 4, 5],
            score: 7,
        },
    };
    let TreeRow::Ref(row) = ref_row(&leaf, 2, SectionKind::Local) else {
        panic!("expected ref row");
    };
    assert_eq!(row.highlight_positions, vec![0, 1]);
    assert_eq!(row.depth, 2);
    assert_eq!(row.score, 7);
}

#[test]
fn section_entries_for_recent_uses_matching_local_entry() {
    let fixture = Fixture {
        local: locals(&["main", "dev"]),
        recent: shared(&["dev", "missing"]),
        ..Fixture::default()
    };
    let cancelled = AtomicBool::new(false);
    let entries = section_entries(
        SectionKind::Recent,
        &fixture.input(),
        None,
        &["dev"],
        &cancelled,
    );
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].target, RefTarget::local("dev"));
}

#[test]
fn section_entries_stops_when_cancelled_after_cleanup() {
    let fixture = Fixture {
        local: locals(&["main"]),
        ..Fixture::default()
    };
    let cancelled = AtomicBool::new(true);
    assert!(
        section_entries(SectionKind::Local, &fixture.input(), None, &[], &cancelled).is_empty()
    );
}

#[test]
fn sort_entries_uses_current_favorite_folder_priority() {
    let make = |name: &str, current: bool, favorite: bool| Entry {
        target: RefTarget::local(name.to_string()),
        is_current: current,
        is_favorite: favorite,
        tracked: None,
        incoming: 0,
        outgoing: 0,
        match_positions: Vec::new(),
        score: 0,
    };
    let mut entries = vec![
        make("beta", false, false),
        make("feature/a", false, false),
        make("fav", false, true),
        make("cur", true, false),
        make("alpha", false, false),
    ];
    sort_entries(&mut entries, true);
    let names: Vec<String> = entries
        .iter()
        .map(|entry| entry.target.name.to_string())
        .collect();
    assert_eq!(names, vec!["cur", "fav", "feature/a", "alpha", "beta"]);
}

#[test]
fn sort_entries_ignores_directory_priority_when_grouping_is_off() {
    let make = |name: &str| Entry {
        target: RefTarget::local(name.to_string()),
        is_current: false,
        is_favorite: false,
        tracked: None,
        incoming: 0,
        outgoing: 0,
        match_positions: Vec::new(),
        score: 0,
    };
    let mut entries = vec![make("feature/a"), make("main")];
    sort_entries(&mut entries, false);
    let names: Vec<String> = entries
        .iter()
        .map(|entry| entry.target.name.to_string())
        .collect();
    assert_eq!(names, vec!["feature/a", "main"]);
}

#[test]
fn matched_refs_sections_do_not_include_empty_sections() {
    let fixture = Fixture {
        local: locals(&["main"]),
        tags: tags(&["v1"]),
        options: TreeOptions::default(),
        ..Fixture::default()
    };
    let mut matched = MatchedRefs::new(&fixture.input());
    let rows = matched.rows(&HashSet::default(), false);
    let kinds: Vec<SectionKind> = row_sections(&rows)
        .into_iter()
        .map(|(kind, _)| kind)
        .collect();
    assert_eq!(kinds, vec![SectionKind::Local, SectionKind::Tags]);
}

#[test]
fn matched_refs_query_filters_empty_sections_out() {
    let fixture = Fixture {
        local: locals(&["main"]),
        remote: remotes(&["origin/main"]),
        query: "main".to_string(),
        ..Fixture::default()
    };
    let mut matched = MatchedRefs::new(&fixture.input());
    let rows = matched.rows(&HashSet::default(), true);
    let kinds: Vec<SectionKind> = row_sections(&rows)
        .into_iter()
        .map(|(kind, _)| kind)
        .collect();
    assert_eq!(kinds, vec![SectionKind::Local, SectionKind::Remote]);
}

#[test]
fn filtering_remote_keeps_recent_extracted_state_consistent() {
    let fixture = Fixture {
        local: locals(&["main"]),
        remote: remotes(&["origin/other"]),
        recent: shared(&["main"]),
        query: "main".to_string(),
        expand_all: true,
        ..Fixture::default()
    };
    let rows = fixture.rows();
    assert_eq!(row_sections(&rows), vec![(SectionKind::Recent, true)]);
    assert_eq!(row_refs(&rows).len(), 1);
    assert_eq!(row_refs(&rows)[0].section, SectionKind::Recent);
}

#[test]
fn filter_matches_tags_by_tag_name() {
    let fixture = Fixture {
        tags: tags(&["release-1.0", "beta"]),
        query: "release".to_string(),
        expand_all: true,
        ..Fixture::default()
    };
    let rows = fixture.rows();
    assert_eq!(row_refs(&rows).len(), 1);
    assert_eq!(row_refs(&rows)[0].target, RefTarget::tag("release-1.0"));
}

#[test]
fn recent_matches_by_full_branch_name() {
    let fixture = Fixture {
        local: locals(&["feature/login", "main"]),
        recent: shared(&["feature/login"]),
        query: "login".to_string(),
        expand_all: true,
        ..Fixture::default()
    };
    let rows = fixture.rows();
    assert_eq!(row_refs(&rows).len(), 1);
    assert_eq!(row_refs(&rows)[0].section, SectionKind::Recent);
    assert_eq!(row_refs(&rows)[0].label, "login");
}

#[test]
fn build_rows_with_grouping_disabled_keeps_section_child_order() {
    let mut fixture = Fixture {
        local: locals(&["beta", "alpha", "feature/x"]),
        options: TreeOptions {
            group_by_directory: false,
            ..TreeOptions::default()
        },
        ..Fixture::default()
    };
    fixture.expand_sections(&[SectionKind::Local]);
    let names: Vec<String> = row_refs(&fixture.rows())
        .iter()
        .map(|row| row.target.name.to_string())
        .collect();
    assert_eq!(names, vec!["alpha", "beta", "feature/x"]);
}

#[test]
fn build_rows_with_empty_folder_name_keeps_leaf() {
    let mut fixture = Fixture {
        local: locals(&["/leaf"]),
        ..Fixture::default()
    };
    fixture.expand_sections(&[SectionKind::Local]);
    fixture.expand_folder(SectionKind::Local, "");
    let labels = row_labels(&fixture.rows());
    assert_eq!(labels, vec!["S:Local", "D::true", "R:leaf"]);
}

#[test]
fn matched_refs_does_not_rebuild_tree_between_layouts() {
    let fixture = Fixture {
        local: locals(&["a/x", "a/y"]),
        ..Fixture::default()
    };
    let mut matched = MatchedRefs::new(&fixture.input());
    let first = matched.rows(&HashSet::default(), true);
    let second = matched.rows(&HashSet::default(), true);
    assert_eq!(row_labels(&first), row_labels(&second));
}

#[test]
fn matched_refs_remember_expand_all_between_calls() {
    let fixture = Fixture {
        local: locals(&["feature/a"]),
        query: "a".to_string(),
        ..Fixture::default()
    };
    let mut matched = MatchedRefs::new(&fixture.input());
    let rows = matched.rows(&HashSet::default(), true);
    assert_eq!(row_labels(&rows), vec!["S:Local", "D:feature:true", "R:a"]);
}

#[test]
fn match_query_scores_best_branch_pair_consistently() {
    let left = match_query("fb", "feature/branch").unwrap();
    let right = match_query("fb", "fbranch").unwrap();
    assert!(left.0 > right.0);
}

#[test]
fn match_query_handles_zero_query_over_long_name() {
    assert_eq!(match_query("", &"a".repeat(500)), Some((0, Vec::new())));
}

#[test]
fn match_popup_query_handles_long_names() {
    let name = format!("feature/{}", "x".repeat(500));
    assert!(match_popup_query("xxx", &name).is_some());
}

#[test]
fn tree_input_remains_queryable_with_owned_storage() {
    let local = locals(&["main"]);
    let favorites: HashSet<RefTarget> = [RefTarget::local("main")].into_iter().collect();
    let expanded = default_expanded();
    let input = TreeInput {
        local: &local,
        remote: &[],
        tags: &[],
        recent: &[],
        current_branch: Some("main"),
        head_tag: None,
        favorites: &favorites,
        options: TreeOptions::default(),
        expanded: &expanded,
        expand_all: true,
        query: "",
    };
    let rows = build_rows(&input);
    let refs = row_refs(&rows);
    assert_eq!(refs.len(), 1);
    assert!(refs[0].is_current && refs[0].is_favorite);
}
