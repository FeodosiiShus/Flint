//! Naming and removing the files the actions work on.

use super::*;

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

pub(crate) fn same_path_ignoring_case(first: &Path, second: &Path) -> bool {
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

fn duplicate_target(fs: &dyn Fs, source: &Path, is_directory: bool) -> Result<PathBuf> {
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

/// The disk work of a confirmed name edit.
pub(super) struct NameEditWork {
    pub(super) request: NameEditRequest,
    pub(super) target: PathBuf,
    pub(super) case_only: bool,
}

/// Renames or creates the edited target on disk.
pub(super) async fn run_name_edit(
    fs: Arc<dyn Fs>,
    work: NameEditWork,
) -> Result<super::NameEditOutcome> {
    let NameEditWork {
        request,
        target,
        case_only,
    } = work;
    let NameEditRequest {
        replaces,
        is_directory,
        ..
    } = request;
    if let Some(from) = replaces {
        rename_on_disk(
            fs.as_ref(),
            FileRename {
                from: &from,
                target: &target,
                case_only,
            },
        )
        .await?;
        return Ok(super::NameEditOutcome::Renamed { from, to: target });
    }
    create_on_disk(fs.as_ref(), &target, is_directory).await?;
    Ok(super::NameEditOutcome::Created {
        path: target,
        is_directory,
    })
}

struct FileRename<'a> {
    from: &'a Path,
    target: &'a Path,
    case_only: bool,
}

async fn rename_on_disk(fs: &dyn Fs, rename: FileRename<'_>) -> Result<()> {
    let FileRename {
        from,
        target,
        case_only,
    } = rename;
    if case_only {
        return rename_case_only(fs, from, target).await;
    }
    if fs.metadata(target).await?.is_some() {
        anyhow::bail!("“{}” already exists.", target.display());
    }
    fs.rename(
        from,
        target,
        RenameOptions {
            overwrite: false,
            ignore_if_exists: false,
            create_parents: true,
        },
    )
    .await?;
    Ok(())
}

async fn create_on_disk(fs: &dyn Fs, target: &Path, is_directory: bool) -> Result<()> {
    if is_directory {
        if fs.metadata(target).await?.is_some() {
            anyhow::bail!("“{}” already exists.", target.display());
        }
        fs.create_dir(target).await?;
    } else {
        if let Some(parent) = target.parent() {
            fs.create_dir(parent).await?;
        }
        fs.create_file(
            target,
            CreateOptions {
                overwrite: false,
                ignore_if_exists: false,
            },
        )
        .await?;
    }
    Ok(())
}
