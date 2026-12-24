use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result, anyhow};

pub async fn open_in_external_terminal(directory: &Path) -> Result<()> {
    let ghostty = ghostty_app();
    run_open(ghostty.as_deref(), directory).await
}

pub async fn open_folder_with(application: &Path, directory: &Path) -> Result<()> {
    run_open(Some(application), directory).await
}

async fn run_open(application: Option<&Path>, directory: &Path) -> Result<()> {
    let status = crate::command::new_command("open")
        .args(open_arguments(application, directory))
        .status()
        .await
        .context("starting open")?;
    if !status.success() {
        return Err(anyhow!("open exited with {status}"));
    }
    Ok(())
}

pub fn ghostty_app() -> Option<PathBuf> {
    [
        PathBuf::from("/Applications/Ghostty.app"),
        crate::paths::home_dir().join("Applications/Ghostty.app"),
    ]
    .into_iter()
    .find(|candidate| candidate.is_dir())
}

fn open_arguments<'a>(ghostty: Option<&'a Path>, directory: &'a Path) -> [&'a OsStr; 3] {
    [
        OsStr::new("-a"),
        ghostty
            .map(Path::as_os_str)
            .unwrap_or_else(|| OsStr::new("Terminal")),
        directory.as_os_str(),
    ]
}

#[cfg(test)]
mod tests {
    use super::open_arguments;
    use std::{ffi::OsStr, path::Path};

    #[test]
    fn ghostty_opens_the_folder_when_it_is_installed() {
        assert_eq!(
            open_arguments(
                Some(Path::new("/Applications/Ghostty.app")),
                Path::new("/code/app"),
            ),
            [
                OsStr::new("-a"),
                OsStr::new("/Applications/Ghostty.app"),
                OsStr::new("/code/app"),
            ]
        );
    }

    #[test]
    fn terminal_opens_the_folder_when_ghostty_is_missing() {
        assert_eq!(
            open_arguments(None, Path::new("/code/app")),
            [
                OsStr::new("-a"),
                OsStr::new("Terminal"),
                OsStr::new("/code/app"),
            ]
        );
    }

    #[test]
    fn spaces_and_cyrillic_stay_in_one_argument() {
        assert_eq!(
            open_arguments(
                Some(Path::new("/Applications/My Ghostty.app")),
                Path::new("/код/проект"),
            ),
            [
                OsStr::new("-a"),
                OsStr::new("/Applications/My Ghostty.app"),
                OsStr::new("/код/проект"),
            ]
        );
    }
}
