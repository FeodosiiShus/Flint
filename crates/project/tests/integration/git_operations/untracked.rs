use super::*;

/// Flint counts every line of an untracked file as added, as Git does against an empty file.
pub(super) fn add_untracked_stats(directory: &Path, stats: &mut BTreeMap<String, DiffStat>) {
    let listing = git_output(
        directory,
        &["ls-files", "--others", "--exclude-standard", "-z"],
    );
    assert!(listing.status.success(), "git ls-files failed");
    let paths = String::from_utf8(listing.stdout).expect("paths are utf-8");
    // A nested repository is listed as a folder.
    for path in paths
        .split_terminator('\0')
        .filter(|path| !path.ends_with('/'))
    {
        let comparison = git_output(
            directory,
            &["diff", "--no-index", "--numstat", "--", "/dev/null", path],
        );
        let comparison = String::from_utf8(comparison.stdout).expect("numstat is utf-8");
        let added = comparison.split('\t').next().unwrap_or_default();
        if added == "-" {
            continue;
        }
        let added = if added.is_empty() {
            0
        } else {
            added.parse().expect("added field is a number")
        };
        stats
            .entry(path.to_string())
            .or_insert(DiffStat { added, deleted: 0 });
    }
}

pub(super) fn numeric_stats(
    entries: &BTreeMap<String, Option<DiffStat>>,
) -> BTreeMap<String, DiffStat> {
    entries
        .iter()
        .filter_map(|(path, stat)| stat.map(|stat| (path.clone(), stat)))
        .collect()
}
