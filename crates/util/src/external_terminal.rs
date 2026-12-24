use std::{
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result, anyhow};

pub async fn open_in_external_terminal(directory: &Path) -> Result<()> {
    anyhow::ensure!(
        directory.is_dir(),
        "{} is not a folder",
        directory.display()
    );
    // Elsewhere `open` is `xdg-open`, which takes no application.
    if !cfg!(target_os = "macos") {
        // Not finding Ghostty only means another terminal opens.
        return run_terminal(which::which("ghostty").ok(), directory).await;
    }
    let ghostty = ghostty_app();
    run_open(ghostty.as_deref(), directory).await
}

async fn run_terminal(ghostty: Option<PathBuf>, directory: &Path) -> Result<()> {
    let (program, arguments) = terminal_command(ghostty, directory);
    let status = crate::command::new_command(&program)
        .args(&arguments)
        .current_dir(directory)
        .status()
        .await
        .with_context(|| format!("starting {}", program.display()))?;
    if !status.success() {
        return Err(anyhow!("{} exited with {status}", program.display()));
    }
    Ok(())
}

fn terminal_command(ghostty: Option<PathBuf>, directory: &Path) -> (PathBuf, Vec<OsString>) {
    match ghostty {
        Some(ghostty) => {
            let mut working_directory = OsString::from("--working-directory=");
            working_directory.push(directory);
            (ghostty, vec![working_directory])
        }
        None => (PathBuf::from("x-terminal-emulator"), Vec::new()),
    }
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
    use super::{open_arguments, terminal_command};
    use std::{
        ffi::{OsStr, OsString},
        path::{Path, PathBuf},
    };

    #[test]
    fn without_macos_ghostty_on_the_path_gets_the_folder() {
        assert_eq!(
            terminal_command(
                Some(PathBuf::from("/usr/bin/ghostty")),
                Path::new("/code/my app"),
            ),
            (
                PathBuf::from("/usr/bin/ghostty"),
                vec![OsString::from("--working-directory=/code/my app")],
            )
        );
        assert_eq!(
            terminal_command(None, Path::new("/code/app")),
            (PathBuf::from("x-terminal-emulator"), Vec::new())
        );
    }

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
