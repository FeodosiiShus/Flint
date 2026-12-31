//! Commits kept visible in the graph, with their parents rewritten across the hidden ones.

use super::*;

struct GraphTables<'a> {
    commits: &'a [Arc<InitialGraphCommitData>],
    visible: &'a [bool],
    parent_indices: &'a [SmallVec<[usize; 2]>],
    child_indices: &'a [SmallVec<[usize; 2]>],
    numbers: &'a [i64],
    dotted_parents: &'a [SmallVec<[usize; 1]>],
}

impl GraphTables<'_> {
    fn visible_at(&self, index: usize) -> bool {
        self.visible.get(index).copied().unwrap_or(false)
    }

    fn number_at(&self, index: usize) -> i64 {
        self.numbers.get(index).copied().unwrap_or(i64::MIN)
    }

    fn parents_of(&self, index: usize) -> &[usize] {
        self.parent_indices
            .get(index)
            .map_or(&[], |parents| parents)
    }

    fn children_of(&self, index: usize) -> &[usize] {
        self.child_indices
            .get(index)
            .map_or(&[], |children| children)
    }

    fn dotted_of(&self, index: usize) -> &[usize] {
        self.dotted_parents
            .get(index)
            .map_or(&[], |parents| parents)
    }

    fn sha_at(&self, index: usize) -> Option<Oid> {
        self.commits.get(index).map(|commit| commit.sha)
    }
}

struct GraphWork {
    parent_indices: Vec<SmallVec<[usize; 2]>>,
    child_indices: Vec<SmallVec<[usize; 2]>>,
    visible: Vec<bool>,
    numbers: Vec<i64>,
    dotted_parents: Vec<SmallVec<[usize; 1]>>,
}

impl GraphWork {
    fn tables<'a>(&'a self, commits: &'a [Arc<InitialGraphCommitData>]) -> GraphTables<'a> {
        GraphTables {
            commits,
            visible: &self.visible,
            parent_indices: &self.parent_indices,
            child_indices: &self.child_indices,
            numbers: &self.numbers,
            dotted_parents: &self.dotted_parents,
        }
    }

    fn set_number(&mut self, index: usize, value: i64) {
        if let Some(slot) = self.numbers.get_mut(index) {
            *slot = value;
        }
    }

    fn link_dotted(&mut self, target: usize, parent: usize) {
        if let Some(parents) = self.dotted_parents.get_mut(target) {
            parents.push(parent);
        }
    }
}

fn prepare_graph(
    commits: &[Arc<InitialGraphCommitData>],
    is_visible: impl Fn(&InitialGraphCommitData) -> bool,
) -> GraphWork {
    let index_by_sha = commits
        .iter()
        .enumerate()
        .map(|(index, commit)| (commit.sha, index))
        .collect::<HashMap<_, _>>();
    let parent_indices = commits
        .iter()
        .map(|commit| {
            commit
                .parents
                .iter()
                .filter_map(|parent| index_by_sha.get(parent).copied())
                .collect::<SmallVec<[usize; 2]>>()
        })
        .collect::<Vec<_>>();
    let mut child_indices = vec![SmallVec::<[usize; 2]>::new(); commits.len()];
    for (index, parents) in parent_indices.iter().enumerate() {
        for &parent in parents {
            if let Some(children) = child_indices.get_mut(parent) {
                children.push(index);
            }
        }
    }
    let visible = commits
        .iter()
        .map(|commit| is_visible(commit.as_ref()))
        .collect::<Vec<_>>();
    GraphWork {
        parent_indices,
        child_indices,
        visible,
        numbers: vec![i64::MIN; commits.len()],
        dotted_parents: vec![SmallVec::<[usize; 1]>::new(); commits.len()],
    }
}

fn number_upwards(commits: &[Arc<InitialGraphCommitData>], work: &mut GraphWork) {
    for index in 0..commits.len() {
        let tables = work.tables(commits);
        let mut nearest_up = i64::MIN;
        if tables.visible_at(index) {
            let mut max_adjacent = i64::MIN;
            for &child in tables.children_of(index) {
                if tables.visible_at(child) {
                    max_adjacent = max_adjacent.max(tables.number_at(child));
                } else {
                    nearest_up = nearest_up.max(tables.number_at(child));
                }
            }
            if nearest_up == max_adjacent || nearest_up == i64::MIN {
                work.set_number(index, max_adjacent);
            } else {
                if let Ok(child) = usize::try_from(nearest_up) {
                    work.link_dotted(child, index);
                }
                work.set_number(index, nearest_up);
            }
        } else {
            for &child in tables.children_of(index) {
                let candidate = if tables.visible_at(child) {
                    child as i64
                } else {
                    tables.number_at(child)
                };
                nearest_up = nearest_up.max(candidate);
            }
            work.set_number(index, nearest_up);
        }
    }
}

fn number_downwards(commits: &[Arc<InitialGraphCommitData>], work: &mut GraphWork) {
    work.numbers.fill(i64::MAX);
    for index in (0..commits.len()).rev() {
        let tables = work.tables(commits);
        let mut nearest_down = i64::MAX;
        if tables.visible_at(index) {
            let mut min_adjacent = i64::MAX;
            for &parent in tables.parents_of(index) {
                if tables.visible_at(parent) {
                    min_adjacent = min_adjacent.min(tables.number_at(parent));
                } else {
                    nearest_down = nearest_down.min(tables.number_at(parent));
                }
            }
            if nearest_down == min_adjacent || nearest_down == i64::MAX {
                work.set_number(index, min_adjacent);
            } else {
                if let Ok(parent) = usize::try_from(nearest_down) {
                    work.link_dotted(index, parent);
                }
                work.set_number(index, nearest_down);
            }
        } else {
            for &parent in tables.parents_of(index) {
                let candidate = if tables.visible_at(parent) {
                    parent as i64
                } else {
                    tables.number_at(parent)
                };
                nearest_down = nearest_down.min(candidate);
            }
            work.set_number(index, nearest_down);
        }
    }
}

fn visible_parents(
    tables: &GraphTables<'_>,
    index: usize,
    parents: &mut SmallVec<[Oid; 1]>,
    rewritten: &mut Vec<Oid>,
) {
    for &parent in tables
        .parents_of(index)
        .iter()
        .filter(|parent| tables.visible_at(**parent))
    {
        let Some(parent_sha) = tables.sha_at(parent) else {
            continue;
        };
        if !parents.contains(&parent_sha) {
            parents.push(parent_sha);
        }
    }
    for &parent in tables.dotted_of(index) {
        let Some(parent_sha) = tables.sha_at(parent) else {
            continue;
        };
        if !parents.contains(&parent_sha) {
            parents.push(parent_sha);
            rewritten.push(parent_sha);
        }
    }
}

pub fn visible_graph_commits(
    commits: &[Arc<InitialGraphCommitData>],
    is_visible: impl Fn(&InitialGraphCommitData) -> bool,
) -> Vec<Arc<InitialGraphCommitData>> {
    let mut work = prepare_graph(commits, is_visible);
    number_upwards(commits, &mut work);
    number_downwards(commits, &mut work);
    let tables = work.tables(commits);
    commits
        .iter()
        .enumerate()
        .filter(|(index, _)| tables.visible_at(*index))
        .map(|(index, commit)| {
            let mut parents = SmallVec::<[Oid; 1]>::new();
            let mut rewritten_parents = Vec::new();
            visible_parents(&tables, index, &mut parents, &mut rewritten_parents);
            Arc::new(InitialGraphCommitData {
                sha: commit.sha,
                parents,
                ref_names: commit.ref_names.clone(),
                committer_timestamp: commit.committer_timestamp,
                dotted_parents: rewritten_parents,
            })
        })
        .collect()
}
