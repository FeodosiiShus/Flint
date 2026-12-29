use std::path::Path;

use collections::{HashMap, HashSet};
use db::kvp::KeyValueStore;
use gpui::{App, AppContext as _, Global, SharedString, Task};
use serde::{Deserialize, Serialize};
use util::ResultExt as _;

use super::tree::{self, TreeOptions};
use crate::branch_refs::{RefKind, RefTarget};

const STATE_KEY_PREFIX: &str = "branches_popup";
const PREVIOUS_BRANCH_KEY_PREFIX: &str = "branches_popup_previous_branch";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PopupToggles {
    pub show_actions_in_search: bool,
    pub show_repositories_in_search: bool,
    pub group_by_directory: bool,
    pub show_recent: bool,
    pub show_tags: bool,
}

impl Default for PopupToggles {
    fn default() -> Self {
        Self {
            show_actions_in_search: true,
            show_repositories_in_search: true,
            group_by_directory: true,
            show_recent: true,
            show_tags: true,
        }
    }
}

impl PopupToggles {
    pub fn tree_options(&self) -> TreeOptions {
        TreeOptions {
            group_by_directory: self.group_by_directory,
            show_recent: self.show_recent,
            show_tags: self.show_tags,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum PersistedRefKind {
    Local,
    Remote,
    Tag,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PersistedRef {
    kind: PersistedRefKind,
    name: String,
}

impl From<&RefTarget> for PersistedRef {
    fn from(target: &RefTarget) -> Self {
        let kind = match target.kind {
            RefKind::Local => PersistedRefKind::Local,
            RefKind::Remote => PersistedRefKind::Remote,
            RefKind::Tag => PersistedRefKind::Tag,
        };
        Self {
            kind,
            name: target.name.to_string(),
        }
    }
}

impl From<&PersistedRef> for RefTarget {
    fn from(persisted: &PersistedRef) -> Self {
        match persisted.kind {
            PersistedRefKind::Local => RefTarget::local(persisted.name.clone()),
            PersistedRefKind::Remote => RefTarget::remote(persisted.name.clone()),
            PersistedRefKind::Tag => RefTarget::tag(persisted.name.clone()),
        }
    }
}

/// The popup size the user resized it to, in pixels. IntelliJ remembers it only after a resize.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PopupSize {
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PersistedPopupState {
    pub added_favorites: Vec<PersistedRef>,
    pub removed_favorites: Vec<PersistedRef>,
    pub expanded: Option<Vec<String>>,
    pub toggles: PopupToggles,
    pub size: Option<PopupSize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PopupState {
    pub toggles: PopupToggles,
    pub size: Option<PopupSize>,
    added_favorites: HashSet<RefTarget>,
    removed_favorites: HashSet<RefTarget>,
    expanded: HashSet<SharedString>,
}

impl Default for PopupState {
    fn default() -> Self {
        Self {
            toggles: PopupToggles::default(),
            size: None,
            added_favorites: HashSet::default(),
            removed_favorites: HashSet::default(),
            expanded: tree::default_expanded(),
        }
    }
}

impl PopupState {
    pub fn from_persisted(persisted: PersistedPopupState) -> Self {
        let expanded = match persisted.expanded {
            Some(ids) => ids.into_iter().map(SharedString::from).collect(),
            None => tree::default_expanded(),
        };
        Self {
            toggles: persisted.toggles,
            size: persisted.size,
            added_favorites: persisted
                .added_favorites
                .iter()
                .map(RefTarget::from)
                .collect(),
            removed_favorites: persisted
                .removed_favorites
                .iter()
                .map(RefTarget::from)
                .collect(),
            expanded,
        }
    }

    pub fn to_persisted(&self) -> PersistedPopupState {
        let mut added_favorites: Vec<PersistedRef> = self
            .added_favorites
            .iter()
            .map(PersistedRef::from)
            .collect();
        added_favorites.sort();
        let mut removed_favorites: Vec<PersistedRef> = self
            .removed_favorites
            .iter()
            .map(PersistedRef::from)
            .collect();
        removed_favorites.sort();
        let mut expanded: Vec<String> = self.expanded.iter().map(|id| id.to_string()).collect();
        expanded.sort();
        PersistedPopupState {
            added_favorites,
            removed_favorites,
            expanded: Some(expanded),
            toggles: self.toggles,
            size: self.size,
        }
    }

    pub fn expanded(&self) -> &HashSet<SharedString> {
        &self.expanded
    }

    pub fn is_expanded(&self, node_id: &SharedString) -> bool {
        self.expanded.contains(node_id)
    }

    pub fn set_expanded(&mut self, node_id: SharedString, expanded: bool) {
        if expanded {
            self.expanded.insert(node_id);
        } else {
            self.expanded.remove(&node_id);
        }
    }

    pub fn resolve_favorites(&self, defaults: &HashSet<RefTarget>) -> HashSet<RefTarget> {
        let mut favorites: HashSet<RefTarget> = defaults
            .iter()
            .filter(|target| !self.removed_favorites.contains(*target))
            .cloned()
            .collect();
        favorites.extend(self.added_favorites.iter().cloned());
        favorites
    }

    pub fn is_favorite(&self, target: &RefTarget, defaults: &HashSet<RefTarget>) -> bool {
        if self.added_favorites.contains(target) {
            return true;
        }
        defaults.contains(target) && !self.removed_favorites.contains(target)
    }

    pub fn toggle_favorite(&mut self, target: &RefTarget, defaults: &HashSet<RefTarget>) -> bool {
        let was_favorite = self.is_favorite(target, defaults);
        if was_favorite {
            self.added_favorites.remove(target);
            if defaults.contains(target) {
                self.removed_favorites.insert(target.clone());
            }
        } else {
            self.removed_favorites.remove(target);
            if !defaults.contains(target) {
                self.added_favorites.insert(target.clone());
            }
        }
        !was_favorite
    }
}

pub fn serialization_key(common_dir_abs_path: &Path) -> String {
    format!(
        "{STATE_KEY_PREFIX}-{}",
        common_dir_abs_path.to_string_lossy()
    )
}

pub fn deserialize(raw: &str) -> Option<PersistedPopupState> {
    serde_json::from_str(raw).log_err()
}

pub fn serialize(state: &PersistedPopupState) -> Option<String> {
    serde_json::to_string(state).log_err()
}

pub fn load(key: String, cx: &App) -> Task<Option<PersistedPopupState>> {
    let store = KeyValueStore::global(cx);
    cx.background_spawn(async move {
        let raw = store.read_kvp(&key).log_err().flatten()?;
        deserialize(&raw)
    })
}

pub fn previous_branch_key(work_directory_abs_path: &Path) -> String {
    format!(
        "{PREVIOUS_BRANCH_KEY_PREFIX}-{}",
        work_directory_abs_path.to_string_lossy()
    )
}

/// The branch or revision HEAD was on before the last checkout Flint made in a working tree, which
/// IntelliJ preselects in the popup (`GitVcsSettings.recentBranchesByRepository`).
#[derive(Default)]
struct PreviousBranches(HashMap<String, String>);

impl Global for PreviousBranches {}

pub(crate) fn record_previous_branch(key: String, name: String, cx: &mut App) -> Task<()> {
    cx.default_global::<PreviousBranches>()
        .0
        .insert(key.clone(), name.clone());
    let store = KeyValueStore::global(cx);
    cx.background_spawn(async move {
        store.write_kvp(key, name).await.log_err();
    })
}

pub(crate) fn remembered_previous_branch(key: &str, cx: &App) -> Option<String> {
    cx.try_global::<PreviousBranches>()?.0.get(key).cloned()
}

pub(crate) fn load_previous_branch(key: String, cx: &App) -> Task<Option<String>> {
    let store = KeyValueStore::global(cx);
    cx.background_spawn(async move { store.read_kvp(&key).log_err().flatten() })
}

#[derive(Default)]
pub(crate) struct SavedPopupStates(HashMap<String, PersistedPopupState>);

impl Global for SavedPopupStates {}

impl SavedPopupStates {
    pub(crate) fn get(&self, key: &str) -> Option<&PersistedPopupState> {
        self.0.get(key)
    }
}

pub fn save(key: String, state: PersistedPopupState, cx: &App) -> Task<()> {
    let store = KeyValueStore::global(cx);
    let raw = serialize(&state);
    let write_key = key.clone();
    let write = cx.background_spawn(async move {
        if let Some(raw) = raw {
            store.write_kvp(write_key, raw).await.log_err();
        }
    });
    cx.spawn(async move |cx| {
        write.await;
        cx.update(|cx| {
            cx.default_global::<SavedPopupStates>().0.insert(key, state);
        });
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tree::{SectionKind, node_id_for_folder, node_id_for_section};

    fn defaults() -> HashSet<RefTarget> {
        [RefTarget::local("main"), RefTarget::remote("origin/main")]
            .into_iter()
            .collect()
    }

    #[test]
    fn default_state_expands_only_the_recent_section_and_enables_every_toggle() {
        let state = PopupState::default();
        assert_eq!(state.toggles, PopupToggles::default());
        assert!(state.toggles.show_actions_in_search);
        assert!(state.toggles.group_by_directory);
        assert!(state.toggles.show_recent);
        assert!(state.toggles.show_tags);
        assert_eq!(state.expanded().len(), 1);
        assert!(state.is_expanded(&node_id_for_section(SectionKind::Recent)));
    }

    #[test]
    fn default_favorites_are_kept_when_the_user_changed_nothing() {
        let state = PopupState::default();
        assert_eq!(state.resolve_favorites(&defaults()), defaults());
    }

    #[test]
    fn removing_a_default_favorite_survives_when_defaults_are_recomputed() {
        let mut state = PopupState::default();
        let main = RefTarget::local("main");
        assert!(!state.toggle_favorite(&main, &defaults()));
        let favorites = state.resolve_favorites(&defaults());
        assert!(!favorites.contains(&main));
        assert!(favorites.contains(&RefTarget::remote("origin/main")));
        assert!(!state.is_favorite(&main, &defaults()));
    }

    #[test]
    fn re_adding_a_removed_default_favorite_clears_the_removal_without_adding_it_twice() {
        let mut state = PopupState::default();
        let main = RefTarget::local("main");
        state.toggle_favorite(&main, &defaults());
        assert!(state.toggle_favorite(&main, &defaults()));
        let persisted = state.to_persisted();
        assert!(persisted.added_favorites.is_empty());
        assert!(persisted.removed_favorites.is_empty());
        assert!(state.resolve_favorites(&defaults()).contains(&main));
    }

    #[test]
    fn adding_and_removing_a_custom_favorite_round_trips() {
        let mut state = PopupState::default();
        let feature = RefTarget::local("feature/login");
        assert!(state.toggle_favorite(&feature, &defaults()));
        assert!(state.resolve_favorites(&defaults()).contains(&feature));
        assert!(!state.toggle_favorite(&feature, &defaults()));
        assert!(!state.resolve_favorites(&defaults()).contains(&feature));
        assert!(state.to_persisted().added_favorites.is_empty());
    }

    #[test]
    fn a_default_favorite_that_disappears_from_the_defaults_is_no_longer_favorite() {
        let state = PopupState::default();
        let without_main: HashSet<RefTarget> =
            [RefTarget::remote("origin/main")].into_iter().collect();
        assert!(
            !state
                .resolve_favorites(&without_main)
                .contains(&RefTarget::local("main"))
        );
    }

    #[test]
    fn favorites_of_different_kinds_with_the_same_name_stay_distinct() {
        let mut state = PopupState::default();
        assert!(state.toggle_favorite(&RefTarget::tag("release"), &defaults()));
        let favorites = state.resolve_favorites(&defaults());
        assert!(favorites.contains(&RefTarget::tag("release")));
        assert!(!favorites.contains(&RefTarget::local("release")));
    }

    #[test]
    fn persisted_state_round_trips_through_json() {
        let mut state = PopupState::default();
        state.toggle_favorite(&RefTarget::local("main"), &defaults());
        state.toggle_favorite(&RefTarget::remote("origin/feature/x"), &defaults());
        state.toggle_favorite(&RefTarget::tag("v1.0"), &defaults());
        state.set_expanded(node_id_for_section(SectionKind::Remote), true);
        state.set_expanded(node_id_for_folder(SectionKind::Remote, "origin"), true);
        state.toggles.group_by_directory = false;
        state.toggles.show_tags = false;
        state.toggles.show_repositories_in_search = false;
        state.size = Some(PopupSize {
            width: 420,
            height: 360,
        });

        let raw = serialize(&state.to_persisted()).expect("state serializes");
        let restored = PopupState::from_persisted(deserialize(&raw).expect("state deserializes"));

        assert_eq!(restored, state);
    }

    #[test]
    fn serialization_is_deterministic_regardless_of_insertion_order() {
        let mut first = PopupState::default();
        first.toggle_favorite(&RefTarget::local("b"), &defaults());
        first.toggle_favorite(&RefTarget::local("a"), &defaults());
        let mut second = PopupState::default();
        second.toggle_favorite(&RefTarget::local("a"), &defaults());
        second.toggle_favorite(&RefTarget::local("b"), &defaults());
        assert_eq!(
            serialize(&first.to_persisted()),
            serialize(&second.to_persisted())
        );
    }

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        let persisted = deserialize("{}").expect("empty object deserializes");
        let state = PopupState::from_persisted(persisted);
        assert_eq!(state, PopupState::default());
    }

    #[test]
    fn a_partial_toggle_object_keeps_the_other_toggles_enabled() {
        let persisted = deserialize(r#"{"toggles":{"show_tags":false}}"#).expect("deserializes");
        assert!(!persisted.toggles.show_tags);
        assert!(persisted.toggles.show_recent);
        assert!(persisted.toggles.group_by_directory);
        assert!(persisted.toggles.show_actions_in_search);
        assert!(persisted.toggles.show_repositories_in_search);
    }

    #[test]
    fn corrupt_json_is_rejected_instead_of_panicking() {
        assert_eq!(deserialize("not json"), None);
        assert_eq!(deserialize(r#"{"toggles": 3}"#), None);
    }

    #[test]
    fn an_explicitly_empty_expanded_list_stays_collapsed() {
        let persisted = deserialize(r#"{"expanded":[]}"#).expect("deserializes");
        let state = PopupState::from_persisted(persisted);
        assert!(state.expanded().is_empty());
    }

    #[test]
    fn the_popup_size_is_unset_until_the_user_resizes() {
        assert_eq!(PopupState::default().size, None);
        let persisted =
            deserialize(r#"{"size":{"width":500,"height":400}}"#).expect("deserializes");
        assert_eq!(
            PopupState::from_persisted(persisted).size,
            Some(PopupSize {
                width: 500,
                height: 400
            })
        );
    }

    #[test]
    fn previous_branch_keys_are_scoped_by_the_working_tree() {
        let first = previous_branch_key(Path::new("/work/one"));
        let second = previous_branch_key(Path::new("/work/one-worktree"));
        assert_ne!(first, second);
        assert_ne!(first, serialization_key(Path::new("/work/one")));
    }

    #[test]
    fn serialization_key_is_scoped_by_the_repository_common_dir() {
        let first = serialization_key(Path::new("/work/one/.git"));
        let second = serialization_key(Path::new("/work/two/.git"));
        assert_ne!(first, second);
        assert!(first.contains("/work/one/.git"));
    }

    #[test]
    fn persisted_refs_keep_their_kind_and_unicode_names() {
        for target in [
            RefTarget::local("feature/ünï"),
            RefTarget::remote("origin/ветка"),
            RefTarget::tag("v1.0/🚀"),
        ] {
            let persisted = PersistedRef::from(&target);
            assert_eq!(RefTarget::from(&persisted), target);
        }
        assert_ne!(
            PersistedRef::from(&RefTarget::local("x")),
            PersistedRef::from(&RefTarget::tag("x"))
        );
    }

    #[test]
    fn persisted_state_refuses_what_it_cannot_read() {
        for raw in [
            "",
            "null",
            "[1]",
            "\"state\"",
            r#"{"toggles": {"show_tags": "yes"}}"#,
            r#"{"added_favorites": [{"kind": "branch", "name": "main"}]}"#,
            r#"{"added_favorites": [{"kind": "local"}]}"#,
            r#"{"size": {"width": -1, "height": 10}}"#,
            r#"{"expanded": "section:Local"}"#,
        ] {
            assert_eq!(deserialize(raw), None, "{raw:?}");
        }
        // serde reads a struct from a JSON array too, so an empty array is the default state.
        assert_eq!(deserialize("[]"), Some(PersistedPopupState::default()));
    }

    #[test]
    fn favorites_saved_by_an_earlier_session_are_read_back() {
        let raw = r#"{"added_favorites":[{"kind":"local","name":"a"},{"kind":"remote","name":"origin/b"},{"kind":"tag","name":"v1"}]}"#;
        let state = PopupState::from_persisted(deserialize(raw).expect("readable"));
        for target in [
            RefTarget::local("a"),
            RefTarget::remote("origin/b"),
            RefTarget::tag("v1"),
        ] {
            assert!(
                state.is_favorite(&target, &HashSet::default()),
                "{target:?}"
            );
        }
    }

    #[test]
    fn persisted_state_ignores_fields_it_does_not_know() {
        let state =
            deserialize(r#"{"written_by": "a later Flint", "size": {"width": 1, "height": 2}}"#)
                .expect("readable");
        assert_eq!(
            state.size,
            Some(PopupSize {
                width: 1,
                height: 2
            })
        );
        assert_eq!(state.toggles, PopupToggles::default());
        assert_eq!(state.expanded, None);
    }

    #[test]
    fn an_unknown_expanded_node_is_kept_and_harmless() {
        let state = PopupState::from_persisted(PersistedPopupState {
            expanded: Some(vec!["folder:Gone:x".to_string(), String::new()]),
            ..PersistedPopupState::default()
        });
        assert!(state.is_expanded(&SharedString::new_static("folder:Gone:x")));
        assert!(!state.is_expanded(&node_id_for_section(SectionKind::Recent)));
        assert_eq!(state.expanded().len(), 2);
    }

    #[test]
    fn expanding_twice_and_collapsing_what_is_not_open_change_nothing() {
        let mut state = PopupState::default();
        let folder = node_id_for_folder(SectionKind::Local, "ветка");
        state.set_expanded(folder.clone(), true);
        state.set_expanded(folder.clone(), true);
        assert_eq!(state.expanded().len(), 2);
        state.set_expanded(node_id_for_section(SectionKind::Tags), false);
        assert_eq!(state.expanded().len(), 2);
        state.set_expanded(folder.clone(), false);
        assert!(!state.is_expanded(&folder));
    }

    #[test]
    fn toggling_a_favorite_twice_restores_the_state() {
        let defaults = defaults();
        for target in [RefTarget::local("main"), RefTarget::tag("v1")] {
            let mut state = PopupState::default();
            let before = state.clone();
            let first = state.toggle_favorite(&target, &defaults);
            let second = state.toggle_favorite(&target, &defaults);
            assert_ne!(first, second, "{target:?}");
            assert_eq!(state, before, "{target:?}");
        }
    }

    #[test]
    fn the_toggles_map_onto_the_tree_options() {
        let toggles = PopupToggles {
            show_actions_in_search: false,
            show_repositories_in_search: false,
            group_by_directory: false,
            show_recent: true,
            show_tags: false,
        };
        assert_eq!(
            toggles.tree_options(),
            TreeOptions {
                group_by_directory: false,
                show_recent: true,
                show_tags: false
            }
        );
        assert_eq!(
            PopupToggles::default().tree_options(),
            TreeOptions::default()
        );
    }

    #[test]
    fn keys_keep_unicode_paths_and_differ_between_kinds() {
        let path = Path::new("/work/мой репо/.git");
        assert_eq!(
            serialization_key(path),
            "branches_popup-/work/мой репо/.git"
        );
        assert_eq!(
            previous_branch_key(Path::new("/work/мой репо")),
            "branches_popup_previous_branch-/work/мой репо"
        );
        assert_ne!(serialization_key(path), previous_branch_key(path));
    }

    #[test]
    fn serialized_state_reads_back_equal() {
        let mut state = PopupState::default();
        state.toggle_favorite(&RefTarget::remote("origin/ветка"), &defaults());
        state.toggle_favorite(&RefTarget::local("main"), &defaults());
        state.set_expanded(node_id_for_folder(SectionKind::Remote, "origin"), true);
        state.size = Some(PopupSize {
            width: u32::MAX,
            height: 0,
        });
        let raw = serialize(&state.to_persisted()).expect("serializable");
        let read_back = PopupState::from_persisted(deserialize(&raw).expect("readable"));
        assert_eq!(read_back, state);
    }

    mod properties {
        use super::*;
        use proptest::prelude::*;

        fn targets() -> Vec<RefTarget> {
            vec![
                RefTarget::local("main"),
                RefTarget::local("feature/ünï"),
                RefTarget::remote("origin/main"),
                RefTarget::remote("origin/ветка"),
                RefTarget::tag("main"),
                RefTarget::tag("v1.0"),
            ]
        }

        fn defaults_from(mask: u8) -> HashSet<RefTarget> {
            targets()
                .into_iter()
                .enumerate()
                .filter(|(index, _)| mask & (1 << index) != 0)
                .map(|(_, target)| target)
                .collect()
        }

        #[derive(Clone, Debug)]
        enum Operation {
            ToggleFavorite(usize),
            SetExpanded(usize, bool),
            Resize(u32, u32),
            ToggleTags,
        }

        fn operation() -> impl Strategy<Value = Operation> {
            prop_oneof![
                (0..6usize).prop_map(Operation::ToggleFavorite),
                (0..4usize, any::<bool>())
                    .prop_map(|(node, expanded)| Operation::SetExpanded(node, expanded)),
                (any::<u32>(), any::<u32>())
                    .prop_map(|(width, height)| Operation::Resize(width, height)),
                Just(Operation::ToggleTags),
            ]
        }

        fn state_after(operations: &[Operation], defaults: &HashSet<RefTarget>) -> PopupState {
            let nodes = ["section:Local", "folder:feature", "folder:ветка/x", ""];
            let targets = targets();
            let mut state = PopupState::default();
            for operation in operations {
                match operation {
                    Operation::ToggleFavorite(index) => {
                        if let Some(target) = targets.get(*index) {
                            state.toggle_favorite(target, defaults);
                        }
                    }
                    Operation::SetExpanded(index, expanded) => {
                        if let Some(node) = nodes.get(*index) {
                            state.set_expanded(SharedString::new_static(node), *expanded);
                        }
                    }
                    Operation::Resize(width, height) => {
                        state.size = Some(PopupSize {
                            width: *width,
                            height: *height,
                        });
                    }
                    Operation::ToggleTags => state.toggles.show_tags = !state.toggles.show_tags,
                }
            }
            state
        }

        proptest! {
            #![proptest_config(ProptestConfig {
                cases: 512,
                failure_persistence: None,
                ..ProptestConfig::default()
            })]

            #[test]
            fn any_popup_state_reads_back_equal(
                operations in prop::collection::vec(operation(), 0..24),
                mask in any::<u8>(),
            ) {
                let defaults = defaults_from(mask);
                let state = state_after(&operations, &defaults);
                let raw = serialize(&state.to_persisted()).expect("serializes");
                let read_back = deserialize(&raw).map(PopupState::from_persisted);
                prop_assert_eq!(read_back, Some(state));
            }

            #[test]
            fn the_resolved_favorites_are_exactly_the_favorite_refs(
                operations in prop::collection::vec(operation(), 0..24),
                mask in any::<u8>(),
            ) {
                let defaults = defaults_from(mask);
                let state = state_after(&operations, &defaults);
                let resolved = state.resolve_favorites(&defaults);
                for target in targets() {
                    prop_assert_eq!(
                        resolved.contains(&target),
                        state.is_favorite(&target, &defaults),
                        "{:?}",
                        target
                    );
                }
            }

            #[test]
            fn toggling_a_favorite_flips_it_and_twice_restores_the_state(
                operations in prop::collection::vec(operation(), 0..24),
                mask in any::<u8>(),
                index in 0..6usize,
            ) {
                let defaults = defaults_from(mask);
                let original = state_after(&operations, &defaults);
                let target = targets().swap_remove(index);
                let mut state = original.clone();
                let was_favorite = state.is_favorite(&target, &defaults);
                prop_assert_eq!(state.toggle_favorite(&target, &defaults), !was_favorite);
                prop_assert_eq!(state.is_favorite(&target, &defaults), !was_favorite);
                prop_assert_eq!(state.toggle_favorite(&target, &defaults), was_favorite);
                prop_assert_eq!(
                    state.resolve_favorites(&defaults),
                    original.resolve_favorites(&defaults)
                );
            }
        }
    }
}
