use std::{
    collections::BTreeMap,
    fmt::Write as _,
    path::{Path, PathBuf},
};

use fs::*;
use futures::StreamExt;
use gpui::{BackgroundExecutor, TestAppContext};
use tempfile::TempDir;

/// Every kind of thing a path can lead to. Each operation runs on each of them.
const PATHS: &[&str] = &[
    "file",
    "other_file",
    "folder",
    "folder/inner",
    "empty_folder",
    "link_to_file",
    "link_to_folder",
    "link_to_folder/inner",
    "broken_link",
    "missing",
    "missing/child",
    "file/child",
];

#[derive(Clone, Copy, Debug)]
enum Operation {
    CreateDir,
    CreateSymlink,
    CreateFile {
        overwrite: bool,
        ignore_if_exists: bool,
    },
    CreateFileWith,
    RemoveDir {
        recursive: bool,
        ignore_if_not_exists: bool,
    },
    RemoveFile {
        ignore_if_not_exists: bool,
    },
    AtomicWrite,
    Save,
    Write,
    Load,
    OpenSync,
    Canonicalize,
    Metadata,
    IsFile,
    IsDir,
    PathExists,
    ReadLink,
    ReadDir,
}

#[derive(Clone, Copy, Debug)]
enum Transfer {
    Copy {
        overwrite: bool,
        ignore_if_exists: bool,
    },
    Rename {
        overwrite: bool,
        ignore_if_exists: bool,
        create_parents: bool,
    },
}

fn operations() -> Vec<Operation> {
    let mut operations = vec![
        Operation::CreateDir,
        Operation::CreateSymlink,
        Operation::CreateFileWith,
        Operation::AtomicWrite,
        Operation::Save,
        Operation::Write,
        Operation::Load,
        Operation::OpenSync,
        Operation::Canonicalize,
        Operation::Metadata,
        Operation::IsFile,
        Operation::IsDir,
        Operation::PathExists,
        Operation::ReadLink,
        Operation::ReadDir,
    ];
    for first in [false, true] {
        operations.push(Operation::RemoveFile {
            ignore_if_not_exists: first,
        });
        for second in [false, true] {
            operations.push(Operation::CreateFile {
                overwrite: first,
                ignore_if_exists: second,
            });
            operations.push(Operation::RemoveDir {
                recursive: first,
                ignore_if_not_exists: second,
            });
        }
    }
    operations
}

fn transfers() -> Vec<Transfer> {
    let mut transfers = Vec::new();
    for overwrite in [false, true] {
        for ignore_if_exists in [false, true] {
            transfers.push(Transfer::Copy {
                overwrite,
                ignore_if_exists,
            });
            for create_parents in [false, true] {
                transfers.push(Transfer::Rename {
                    overwrite,
                    ignore_if_exists,
                    create_parents,
                });
            }
        }
    }
    transfers
}

async fn prepare(fs: &dyn Fs, root: &Path) -> anyhow::Result<()> {
    fs.create_dir(&root.join("folder")).await?;
    fs.create_dir(&root.join("empty_folder")).await?;
    fs.write(&root.join("file"), b"file").await?;
    fs.write(&root.join("other_file"), b"other").await?;
    fs.write(&root.join("folder/inner"), b"inner").await?;
    for (link, target) in [
        ("link_to_file", "file"),
        ("link_to_folder", "folder"),
        ("broken_link", "nowhere"),
    ] {
        fs.create_symlink(&root.join(link), root.join(target))
            .await?;
    }
    Ok(())
}

impl Operation {
    /// What the caller learns. Error messages are left out: they are allowed to differ.
    async fn run(self, fs: &dyn Fs, root: &Path, path: &Path) -> anyhow::Result<String> {
        let relative = |path: PathBuf| {
            path.strip_prefix(root)
                .map(|path| path.display().to_string())
                .unwrap_or_else(|_| format!("outside: {}", path.display()))
        };
        Ok(match self {
            Self::CreateDir => format!("{:?}", fs.create_dir(path).await?),
            Self::CreateSymlink => {
                format!("{:?}", fs.create_symlink(path, root.join("file")).await?)
            }
            Self::CreateFile {
                overwrite,
                ignore_if_exists,
            } => {
                let options = CreateOptions {
                    overwrite,
                    ignore_if_exists,
                };
                format!("{:?}", fs.create_file(path, options).await?)
            }
            Self::CreateFileWith => {
                let mut content = futures::io::Cursor::new(b"streamed".to_vec());
                let content = std::pin::Pin::new(&mut content);
                format!("{:?}", fs.create_file_with(path, content).await?)
            }
            Self::RemoveDir {
                recursive,
                ignore_if_not_exists,
            } => {
                let options = RemoveOptions {
                    recursive,
                    ignore_if_not_exists,
                };
                format!("{:?}", fs.remove_dir(path, options).await?)
            }
            Self::RemoveFile {
                ignore_if_not_exists,
            } => {
                let options = RemoveOptions {
                    recursive: false,
                    ignore_if_not_exists,
                };
                format!("{:?}", fs.remove_file(path, options).await?)
            }
            Self::AtomicWrite => format!(
                "{:?}",
                fs.atomic_write(path.to_path_buf(), "atomic".into()).await?
            ),
            Self::Save => {
                let text = "saved\n".into();
                format!("{:?}", fs.save(path, &text, text::LineEnding::Unix).await?)
            }
            Self::Write => format!("{:?}", fs.write(path, b"written").await?),
            Self::Load => fs.load(path).await?,
            Self::OpenSync => {
                let mut content = String::new();
                fs.open_sync(path).await?.read_to_string(&mut content)?;
                content
            }
            Self::Canonicalize => relative(fs.canonicalize(path).await?),
            Self::Metadata => match fs.metadata(path).await? {
                Some(metadata) => {
                    let mut text = format!(
                        "symlink: {}, folder: {}, fifo: {}, executable: {}, writable: {}",
                        metadata.is_symlink,
                        metadata.is_dir,
                        metadata.is_fifo,
                        metadata.is_executable,
                        metadata.is_writable
                    );
                    // The size of a folder or of a link depends on the file system.
                    if fs.is_file(path).await {
                        write!(text, ", length: {}", metadata.len)?;
                    }
                    text
                }
                None => "nothing".into(),
            },
            Self::IsFile => fs.is_file(path).await.to_string(),
            Self::IsDir => fs.is_dir(path).await.to_string(),
            Self::PathExists => fs.path_exists(path).to_string(),
            Self::ReadLink => relative(fs.read_link(path).await?),
            Self::ReadDir => {
                let mut children = Vec::new();
                let mut entries = fs.read_dir(path).await?;
                while let Some(entry) = entries.next().await {
                    children.push(relative(entry?));
                }
                children.sort();
                children.join(", ")
            }
        })
    }
}

impl Transfer {
    async fn run(self, fs: &dyn Fs, source: &Path, target: &Path) -> anyhow::Result<String> {
        match self {
            Self::Copy {
                overwrite,
                ignore_if_exists,
            } => {
                let options = CopyOptions {
                    overwrite,
                    ignore_if_exists,
                };
                fs.copy_file(source, target, options).await?
            }
            Self::Rename {
                overwrite,
                ignore_if_exists,
                create_parents,
            } => {
                let options = RenameOptions {
                    overwrite,
                    ignore_if_exists,
                    create_parents,
                };
                fs.rename(source, target, options).await?
            }
        }
        Ok("done".into())
    }
}

async fn tree(fs: &dyn Fs, root: &Path) -> anyhow::Result<BTreeMap<String, String>> {
    let mut tree = BTreeMap::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let mut entries = fs.read_dir(&folder).await?;
        while let Some(entry) = entries.next().await {
            let path = entry?;
            let name = path.strip_prefix(root)?.display().to_string();
            let content = if let Ok(target) = fs.read_link(&path).await {
                format!("link to {}", target.strip_prefix(root)?.display())
            } else if fs.is_dir(&path).await {
                folders.push(path);
                "folder".into()
            } else {
                fs.load(&path).await?
            };
            tree.insert(name, content);
        }
    }
    Ok(tree)
}

async fn compare(
    executor: &BackgroundExecutor,
    description: String,
    run: impl AsyncFn(&dyn Fs, &Path) -> anyhow::Result<String>,
    differences: &mut Vec<String>,
) -> anyhow::Result<()> {
    let directory = TempDir::new()?;
    // On macOS the temporary folder itself is behind a link.
    let root = directory.path().canonicalize()?;
    let real = RealFs::new(None, executor.clone());
    let fake = FakeFs::new(executor.clone());
    fake.create_dir(&root).await?;

    let mut results = Vec::new();
    for fs in [real as std::sync::Arc<dyn Fs>, fake] {
        prepare(fs.as_ref(), &root).await?;
        let before = tree(fs.as_ref(), &root).await?;
        let outcome = run(fs.as_ref(), &root)
            .await
            .unwrap_or_else(|_| "error".into());
        let after = tree(fs.as_ref(), &root).await?;
        let mut changes = Vec::new();
        for name in before.keys().chain(after.keys()) {
            if before.get(name) != after.get(name) {
                changes.push(format!("{name}: {:?}", after.get(name)));
            }
        }
        changes.sort();
        changes.dedup();
        results.push(format!("{outcome} {changes:?}"));
    }
    if let [real, fake] = results.as_slice()
        && real != fake
    {
        differences.push(format!("{description}\n    real: {real}\n    fake: {fake}"));
    }
    Ok(())
}

#[gpui::test]
async fn the_fake_file_system_does_what_the_real_one_does_to_one_path(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let executor = cx.executor();
    let mut differences = Vec::new();
    for operation in operations() {
        for path in PATHS {
            compare(
                &executor,
                format!("{operation:?} {path}"),
                async |fs, root| operation.run(fs, root, &root.join(path)).await,
                &mut differences,
            )
            .await
            .unwrap();
        }
    }
    assert!(
        differences.is_empty(),
        "{} differences\n{}",
        differences.len(),
        differences.join("\n")
    );
}

#[gpui::test]
async fn the_fake_file_system_does_what_the_real_one_does_between_two_paths(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let executor = cx.executor();
    let mut differences = Vec::new();
    for transfer in transfers() {
        for source in PATHS {
            for target in PATHS {
                compare(
                    &executor,
                    format!("{transfer:?} {source} -> {target}"),
                    async |fs, root| {
                        transfer
                            .run(fs, &root.join(source), &root.join(target))
                            .await
                    },
                    &mut differences,
                )
                .await
                .unwrap();
            }
        }
    }
    assert!(
        differences.is_empty(),
        "{} differences\n{}",
        differences.len(),
        differences.join("\n")
    );
}
