use super::*;
use fs::{CopyOptions, CreateOptions, RemoveOptions, RenameOptions, copy_recursive};
use gpui::PromptLevel;

pub(super) fn resolve_edit_name(filename: &str) -> Option<(PathBuf, bool)> {
    if filename.trim().is_empty() {
        return None;
    }
    let ends_with_separator = match PathStyle::local() {
        PathStyle::Unix => filename.ends_with('/'),
        PathStyle::Windows => filename.ends_with('/') || filename.ends_with('\\'),
    };
    if PathStyle::local().entry_name_error(filename).is_some() {
        return None;
    }
    let relative = RelPath::new(Path::new(filename), PathStyle::local()).ok()?;
    if relative.is_empty() {
        return None;
    }
    Some((PathBuf::from(relative.as_std_path()), ends_with_separator))
}

pub(in crate::inspector) fn same_path_ignoring_case(first: &Path, second: &Path) -> bool {
    let mut first_components = first.components();
    let mut second_components = second.components();
    loop {
        match (first_components.next(), second_components.next()) {
            (None, None) => return true,
            (Some(first), Some(second)) => {
                let first = first.as_os_str().to_string_lossy();
                let second = second.as_os_str().to_string_lossy();
                if first.to_lowercase() != second.to_lowercase() {
                    return false;
                }
            }
            (Some(_), None) | (None, Some(_)) => return false,
        }
    }
}

pub(super) fn disjoint_paths(mut paths: Vec<PathBuf>) -> Vec<PathBuf> {
    paths.sort();
    paths.dedup();
    let mut kept = Vec::new();
    for path in paths {
        if kept.iter().any(|kept: &PathBuf| path.starts_with(kept)) {
            continue;
        }
        kept.push(path);
    }
    kept
}

pub(super) fn removal_detail(names: &[String], cx: &App) -> Option<String> {
    if names.len() <= 1 {
        return None;
    }
    const CUTOFF_POINT: usize = 10;
    let mut listed = names.iter().take(CUTOFF_POINT).cloned().collect::<Vec<_>>();
    let omitted = names.len().saturating_sub(CUTOFF_POINT);
    if omitted == 1 {
        listed.push(".. 1 file not shown".to_string());
    } else if omitted > 1 {
        listed.push(format!(".. {omitted} files not shown"));
    }
    Some(workspace::prompt_detail::code_block(
        "text",
        &listed.join("\n"),
        None,
        cx,
    ))
}

pub(super) fn multiple_files_message(names: &[String]) -> String {
    match names {
        [name] => format!("Do you want to trash \u{201c}{name}\u{201d}?"),
        _ => format!("Do you want to trash the following {} files?", names.len()),
    }
}

pub(super) async fn rename_case_only(fs: &dyn Fs, from: &Path, to: &Path) -> Result<()> {
    let parent = from.parent().context("the file has no folder")?;
    let name = from.file_name().context("the file has no name")?;
    let mut index = 0usize;
    let temporary = loop {
        let candidate = parent.join(format!(".{}.flint-rename-{index}", name.to_string_lossy()));
        if !fs.path_exists(&candidate) {
            break candidate;
        }
        index += 1;
    };
    fs.rename(from, &temporary, RenameOptions::default())
        .await?;
    match fs.rename(&temporary, to, RenameOptions::default()).await {
        Ok(()) => Ok(()),
        Err(error) => {
            fs.rename(&temporary, from, RenameOptions::default())
                .await
                .log_err();
            Err(error)
        }
    }
}

pub(super) async fn duplicate_one(fs: &dyn Fs, source: &Path) -> Result<PathBuf> {
    let metadata = fs
        .metadata(source)
        .await?
        .context("the file no longer exists")?;
    let target = duplicate_target(fs, source, metadata.is_dir)?;
    if let Err(error) = copy_recursive(
        fs,
        source,
        &target,
        CopyOptions {
            overwrite: false,
            ignore_if_exists: false,
        },
    )
    .await
    {
        if metadata.is_dir
            && let Err(cleanup_error) = fs
                .remove_dir(
                    &target,
                    RemoveOptions {
                        recursive: true,
                        ignore_if_not_exists: true,
                    },
                )
                .await
        {
            return Err(error.context(format!(
                "the partial copy at {} could not be removed: {cleanup_error:#}",
                target.display()
            )));
        }
        return Err(error);
    }
    Ok(target)
}

pub(super) fn duplicate_target(fs: &dyn Fs, source: &Path, is_directory: bool) -> Result<PathBuf> {
    let parent = source.parent().context("the file has no folder")?;
    let file_name = source.file_name().context("the file has no name")?;
    let file_name = file_name.to_string_lossy().into_owned();
    let (stem, extension) = if is_directory {
        (file_name, None)
    } else {
        let path = Path::new(&file_name);
        let stem = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| file_name.clone());
        let extension = path
            .extension()
            .map(|extension| extension.to_string_lossy().into_owned());
        (stem, extension)
    };
    let mut index = 0usize;
    loop {
        let suffix = if index == 0 {
            " copy".to_string()
        } else {
            format!(" copy {index}")
        };
        let name = match &extension {
            Some(extension) => format!("{stem}{suffix}.{extension}"),
            None => format!("{stem}{suffix}"),
        };
        let candidate = parent.join(name);
        if !fs.path_exists(&candidate) {
            return Ok(candidate);
        }
        index += 1;
    }
}

pub(super) fn refuse_unsaved_changes(path: &Path, action: &str, window: &mut Window, cx: &mut App) {
    let name = file_name(path);
    let message = format!("“{name}” has unsaved changes in the editor");
    let detail = format!("Save or discard the changes before {action}.");
    show_error(window, cx, &message, Some(detail));
}

pub(super) fn show_error(window: &mut Window, cx: &mut App, message: &str, detail: Option<String>) {
    drop(window.prompt(
        PromptLevel::Warning,
        message,
        detail.as_deref(),
        &["OK"],
        cx,
    ));
}

pub(super) fn name_edit_selection_end(is_new: bool, is_directory: bool, name: &str) -> usize {
    if is_new {
        0
    } else if is_directory {
        name.len()
    } else {
        Path::new(name)
            .file_stem()
            .map(|stem| stem.to_string_lossy().len())
            .unwrap_or(name.len())
    }
}

pub(super) enum NameEditOutcome {
    Created { path: PathBuf, is_directory: bool },
    Renamed { from: PathBuf, to: PathBuf },
}

pub(in crate::inspector) struct NameEditOperation {
    pub(super) replaces: Option<PathBuf>,
    pub(super) case_only: bool,
    pub(super) is_directory: bool,
    pub(super) target: PathBuf,
}

impl NameEditOperation {
    pub(super) async fn run(self, fs: &dyn Fs) -> anyhow::Result<NameEditOutcome> {
        let NameEditOperation {
            replaces,
            case_only,
            is_directory,
            target,
        } = self;
        let operation = NameEditOperation {
            replaces,
            case_only,
            is_directory,
            target,
        };
        if operation.replaces.is_some() {
            operation.rename(fs).await
        } else {
            operation.create(fs).await
        }
    }
}

impl NameEditOperation {
    async fn rename(self, fs: &dyn Fs) -> anyhow::Result<NameEditOutcome> {
        let NameEditOperation {
            replaces,
            case_only,
            target,
            ..
        } = self;
        let Some(from) = replaces else {
            anyhow::bail!("rename without a file to rename");
        };
        if case_only {
            rename_case_only(fs, &from, &target).await?;
        } else {
            refuse_if_exists(fs, &target).await?;
            fs.rename(
                &from,
                &target,
                RenameOptions {
                    overwrite: false,
                    ignore_if_exists: false,
                    create_parents: true,
                },
            )
            .await?;
        }
        Ok(NameEditOutcome::Renamed { from, to: target })
    }

    async fn create(self, fs: &dyn Fs) -> anyhow::Result<NameEditOutcome> {
        let NameEditOperation {
            is_directory,
            target,
            ..
        } = self;
        if is_directory {
            refuse_if_exists(fs, &target).await?;
            fs.create_dir(&target).await?;
        } else {
            if let Some(parent) = target.parent() {
                fs.create_dir(parent).await?;
            }
            fs.create_file(
                &target,
                CreateOptions {
                    overwrite: false,
                    ignore_if_exists: false,
                },
            )
            .await?;
        }
        Ok(NameEditOutcome::Created {
            path: target,
            is_directory,
        })
    }
}

async fn refuse_if_exists(fs: &dyn Fs, target: &Path) -> anyhow::Result<()> {
    if fs.metadata(target).await?.is_some() {
        anyhow::bail!("\u{201c}{}\u{201d} already exists.", target.display());
    }
    Ok(())
}

pub(super) fn case_only_change(fs: &dyn Fs, old: &Path, new: &Path) -> bool {
    old != new && !fs.is_path_case_sensitive(new) && same_path_ignoring_case(old, new)
}

pub(super) fn partition_existing_paths(
    fs: &dyn Fs,
    paths: Vec<PathBuf>,
) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut vanished = Vec::new();
    let mut existing = Vec::new();
    for path in paths {
        if fs.path_exists(&path) {
            existing.push(path);
        } else {
            vanished.push(path);
        }
    }
    (vanished, disjoint_paths(existing))
}

pub(super) async fn trash_all(
    fs: std::sync::Arc<dyn Fs>,
    paths: Vec<PathBuf>,
) -> (Vec<PathBuf>, Vec<(PathBuf, String)>) {
    let mut trashed = Vec::new();
    let mut failures = Vec::new();
    for path in paths {
        match fs
            .trash(
                &path,
                RemoveOptions {
                    recursive: true,
                    ignore_if_not_exists: false,
                },
            )
            .await
        {
            Ok(_) => trashed.push(path),
            Err(error) => failures.push((path, format!("{error:#}"))),
        }
    }
    (trashed, failures)
}

pub(super) fn trash_failure_message(trashed: usize, failures: usize) -> String {
    if failures == 1 && trashed + failures == 1 {
        "Could not move the file to Trash".to_string()
    } else {
        format!(
            "Could not move {failures} of {} files to Trash",
            trashed + failures
        )
    }
}

pub(in crate::inspector) struct ReadyNameEdit {
    pub(in crate::inspector) operation: NameEditOperation,
    pub(in crate::inspector) failure_message: String,
    pub(in crate::inspector) base_directory: PathBuf,
}

pub(super) enum NameEditTarget {
    Ready(ReadyNameEdit),
    Cancel,
    Taken(PathBuf),
    Unresolvable,
}

fn name_is_taken(fs: &dyn Fs, replaces: Option<&Path>, target: &Path) -> bool {
    if let Some(replaces) = replaces {
        replaces != target && fs.path_exists(target) && !case_only_change(fs, replaces, target)
    } else {
        fs.path_exists(target)
    }
}

pub(super) fn resolve_name_target(fs: &dyn Fs, edit: &NameEdit, filename: &str) -> NameEditTarget {
    let Some((relative, ends_with_separator)) = resolve_edit_name(filename) else {
        return NameEditTarget::Unresolvable;
    };
    let is_directory = edit.is_directory || (edit.replaces.is_none() && ends_with_separator);
    let target = edit.directory.join(&relative);
    if edit.replaces.as_deref() == Some(target.as_path()) {
        return NameEditTarget::Cancel;
    }
    if name_is_taken(fs, edit.replaces.as_deref(), &target) {
        return NameEditTarget::Taken(relative);
    }
    let case_only = edit
        .replaces
        .as_deref()
        .is_some_and(|replaces| case_only_change(fs, replaces, &target));
    let old_name = edit.replaces.as_deref().map(file_name).unwrap_or_default();
    let failure_message = match (&edit.replaces, is_directory) {
        (Some(_), _) => format!("Could not rename “{old_name}”"),
        (None, true) => "Could not create the folder".to_string(),
        (None, false) => "Could not create the file".to_string(),
    };
    NameEditTarget::Ready(ReadyNameEdit {
        operation: NameEditOperation {
            replaces: edit.replaces.clone(),
            case_only,
            is_directory,
            target,
        },
        failure_message,
        base_directory: edit.directory.clone(),
    })
}
