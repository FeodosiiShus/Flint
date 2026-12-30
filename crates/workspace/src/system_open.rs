//! The one way to hand a file to the system's default application. The system goes by what a file
//! is, not by what its name or the link to it suggests, so that is looked at first.

use std::{
    io::Read as _,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result, bail};
use gpui::{
    App, AppContext as _, ClipboardItem, Context, PromptButton, PromptLevel, SharedString,
    TaskExt as _, Window,
};
use url::Url;

use crate::{
    OpenOptions, OpenVisible, ProjectPath, Workspace,
    notifications::{
        NotificationId, show_app_notification, simple_message_notification::MessageNotification,
    },
    prompt_detail::code_block,
};

const PROGRAM_EXTENSIONS: &[&str] = &[
    "action", "app", "appimage", "com", "command", "desktop", "exe", "fileloc", "inetloc", "jar",
    "scr", "terminal", "tool", "webloc", "workflow",
];
const SCRIPT_EXTENSIONS: &[&str] = &[
    "applescript",
    "bash",
    "bat",
    "cmd",
    "csh",
    "fish",
    "ksh",
    "php",
    "pl",
    "ps1",
    "py",
    "pyw",
    "rb",
    "scpt",
    "scptd",
    "sh",
    "tcsh",
    "vbs",
    "zsh",
];
const INSTALLER_EXTENSIONS: &[&str] = &[
    "deb",
    "dmg",
    "mobileconfig",
    "mpkg",
    "msi",
    "msix",
    "pkg",
    "prefpane",
    "rpm",
    "saver",
];
/// How a compiled program starts: ELF, the kinds of Mach-O, and Windows.
const PROGRAM_STARTS: &[&[u8]] = &[
    b"\x7fELF",
    b"\xfe\xed\xfa\xce",
    b"\xfe\xed\xfa\xcf",
    b"\xce\xfa\xed\xfe",
    b"\xcf\xfa\xed\xfe",
    b"\xca\xfe\xba\xbe",
    b"MZ",
];

/// What opening a file would run.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Runs {
    Program,
    Script,
    Installer,
}

impl Runs {
    fn described(self) -> &'static str {
        match self {
            Runs::Program => "a program",
            Runs::Script => "a script",
            Runs::Installer => "an installer",
        }
    }
}

/// Addresses of these kinds open at once.
const OPENED_AT_ONCE: &[&str] = &["http", "https", "mailto", "tel"];
/// Addresses of these kinds, and Apple's `x-apple` ones, run something or connect somewhere, so
/// a link never opens them. Any other kind is asked about.
const ONLY_COPIED: &[&str] = &[
    "afp",
    "alfred",
    "app-prefs",
    "applescript",
    "automator",
    "blob",
    "cifs",
    "cursor",
    "data",
    "dav",
    "davs",
    "docker-desktop",
    "facetime",
    "facetime-audio",
    "flint",
    "ftp",
    "ftps",
    "git",
    "hammerspoon",
    "help",
    "idea",
    "imessage",
    "iterm2",
    "itms",
    "itms-apps",
    "itms-services",
    "itunes",
    "javascript",
    "jetbrains",
    "jnlp",
    "keyboardmaestro",
    "kmtrigger",
    "ldap",
    "ldaps",
    "macappstore",
    "man",
    "nfs",
    "obsidian",
    "osascript",
    "prefs",
    "raycast",
    "rdp",
    "rsync",
    "scp",
    "sftp",
    "shell",
    "shortcuts",
    "smb",
    "sms",
    "ssh",
    "svn",
    "swiftbar",
    "telnet",
    "terminal",
    "vnc",
    "vscode",
    "vscode-insiders",
    "warp",
    "webdav",
    "webdavs",
    "workflow",
    "x-help",
    "x-man-page",
    "x-terminal-emulator",
    "xbar",
    "zed",
];

struct SystemOpenNotification;

/// The kind of address `link` is, in small letters, or `None` for a path, such as `main.rs:12`
/// or one that starts with a drive letter.
pub fn scheme_of(link: &str) -> Option<String> {
    let (scheme, rest) = trimmed(link).split_once(':')?;
    let is_scheme = scheme.len() > 1
        && scheme.starts_with(|first: char| first.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "+-.".contains(character));
    let scheme = scheme.to_ascii_lowercase();
    let names_a_line = !rest.is_empty()
        && rest
            .chars()
            .all(|character| character.is_ascii_digit() || ":-".contains(character));
    let is_known = OPENED_AT_ONCE.contains(&scheme.as_str()) || is_only_copied(&scheme);
    (is_scheme && !rest.starts_with(':') && (is_known || !names_a_line)).then_some(scheme)
}

fn is_only_copied(scheme: &str) -> bool {
    ONLY_COPIED.contains(&scheme) || scheme.starts_with("x-apple")
}

fn trimmed(link: &str) -> &str {
    link.trim_matches(|character: char| character.is_whitespace() || character.is_control())
}

/// A scheme-less string that is a path, not an address without its scheme: it names a
/// file (`./nope.md`, `docs/nope.md`, `/nope.md`, `main.rs:12`) rather than a host
/// (`example.com/page`, `//example.com`).
fn looks_like_path(link: &str) -> bool {
    if link.starts_with("//") {
        return false;
    }
    if link.starts_with(['.', '/', '~', '\\']) {
        return true;
    }
    match link.split_once('/') {
        Some((first_segment, _)) => !first_segment.contains('.'),
        None => link.contains('.'),
    }
}

/// `link` as it is shown and opened: with nothing in it that would hide or reorder a part.
pub fn shown_address(link: &str) -> String {
    let link = trimmed(link);
    if link.bytes().all(|byte| byte.is_ascii_graphic()) {
        return link.to_string();
    }
    let parsed = Url::parse(link).map(String::from);
    parsed
        .as_deref()
        .unwrap_or(link)
        .bytes()
        .map(|byte| {
            if byte.is_ascii_graphic() {
                char::from(byte).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

/// Follows a link from a document, a terminal or an agent. A `file:` link is looked at like any
/// file, a web page or a mail address opens at once, and the user is asked about the rest.
pub fn open_link(link: &str, window: &mut Window, cx: &mut App) {
    let Some(scheme) = scheme_of(link) else {
        let link = trimmed(link);
        if looks_like_path(link) {
            // Without a workspace there is nothing to resolve the path
            // against, and handing a bare path to the OS only shows a system
            // message and takes the focus away from Flint. A file that is
            // there still opens with the system; a missing one is reported
            // here.
            let path = PathBuf::from(link);
            let shown = link.to_string();
            let exists = cx.background_spawn({
                let path = path.clone();
                async move { std::fs::metadata(&path).is_ok() }
            });
            cx.spawn(async move |cx| {
                if exists.await {
                    cx.update(|cx| open_with_system(&path, cx));
                } else {
                    cx.update(|cx| tell(format!("Could not open {shown}: no such file."), cx));
                }
            })
            .detach();
        } else {
            cx.open_url(link);
        }
        return;
    };
    if scheme == "file" {
        match Url::parse(trimmed(link)) {
            Ok(url) => open_with_system(&path_of_file_url(&url), cx),
            Err(error) => tell(
                format!("Could not open {}: {error}", shown_address(link)),
                cx,
            ),
        }
        return;
    }
    let address = shown_address(link);
    if OPENED_AT_ONCE.contains(&scheme.as_str()) {
        cx.open_url(&address);
    } else {
        ask_about(address, !is_only_copied(&scheme), window, cx);
    }
}

/// Follows a link that a file, a language server or a document holds: a file opens in the
/// editor, and anything else goes where [`open_link`] sends it.
pub fn follow_link(link: &str, window: &mut Window, cx: &mut App) {
    if let Some(workspace) = Workspace::for_window(window, cx) {
        workspace.update(cx, |workspace, cx| {
            workspace.open_url_or_file(link, None, window, cx)
        });
    } else {
        open_link(link, window, cx);
    }
}

impl Workspace {
    /// Opens a URL or file path, intelligently routing to the appropriate handler:
    ///
    /// - `http://` and `https://` URLs are opened in the system's default browser
    /// - `file://` URIs are opened as files in the editor
    /// - Paths without a URL scheme are treated as file paths:
    ///   - Absolute paths are opened directly, with a message when the file is not there
    ///   - Relative paths are first resolved against `base_path` (if provided),
    ///     then against visible project worktrees
    /// - Other URI schemes (e.g., `mailto:`, `vscode:`) are passed to the system handler
    ///
    /// # Arguments
    /// * `url_or_path` - The URL or file path to open
    /// * `base_path` - Optional base directory for resolving relative paths (e.g., the
    ///   directory containing a markdown file). If not provided, relative paths are
    ///   resolved against project worktrees.
    ///
    /// This method provides a unified way to handle links that may be either URLs
    /// or file paths, such as those found in markdown documents, terminal output,
    /// or LSP responses.
    pub fn open_url_or_file(
        &mut self,
        url_or_path: &str,
        base_path: Option<&Path>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(scheme) = scheme_of(url_or_path) {
            match Url::parse(url_or_path) {
                Ok(url) if scheme == "file" => self.open_abs_path_if_exists(
                    path_of_file_url(&url),
                    url_or_path.to_owned(),
                    window,
                    cx,
                ),
                _ => open_link(url_or_path, window, cx),
            }
            return;
        }

        // Not a valid URL - treat as a file path
        let project = self.project();
        let path_style = project.read(cx).path_style(cx);
        let project_is_local = project.read(cx).is_local();

        // If it's an absolute path, open it directly
        if path_style.is_absolute(url_or_path) {
            self.open_abs_path_if_exists(
                PathBuf::from(url_or_path),
                url_or_path.to_owned(),
                window,
                cx,
            );
            return;
        }

        // Try to resolve relative path against base_path first
        let Some(resolved_path) = base_path.and_then(|base| {
            path_style
                .join(base, Path::new(url_or_path))
                .map(PathBuf::from)
        }) else {
            self.open_project_path_or_url(None, url_or_path.to_owned(), window, cx);
            return;
        };
        if !project_is_local {
            self.open_project_path_or_url(Some(resolved_path), url_or_path.to_owned(), window, cx);
            return;
        }

        // The existence check goes through `Fs` rather than `Path::exists` so it
        // does not block the UI thread.
        let fs = self.app_state.fs.clone();
        let url_or_path = url_or_path.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let exists = matches!(fs.metadata(&resolved_path).await, Ok(Some(_)));
            this.update_in(cx, |this, window, cx| {
                if exists {
                    this.open_abs_path_or_system(resolved_path, window, cx);
                } else {
                    this.open_project_path_or_url(None, url_or_path, window, cx);
                }
            })
        })
        .detach_and_log_err(cx);
    }

    fn show_could_not_open(&mut self, message: String, cx: &mut Context<Self>) {
        struct CouldNotOpenNotification;

        self.show_notification(
            NotificationId::unique::<CouldNotOpenNotification>(),
            cx,
            |cx| cx.new(|cx| MessageNotification::new(message, cx)),
        );
    }

    /// Opens an absolute path or `file:` link, but first checks that the file is there:
    /// without the check a missing file opens as a new, empty buffer. A remote project
    /// is not checked against this machine's file system.
    fn open_abs_path_if_exists(
        &mut self,
        abs_path: PathBuf,
        url_or_path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.project().read(cx).is_local() {
            self.open_abs_path_or_system(abs_path, window, cx);
            return;
        }
        // An absolute path is a path on this machine, so it is checked against
        // this machine's file system. The project's `Fs` describes its
        // worktrees, which need not hold a file that is there.
        let path = abs_path.clone();
        cx.spawn_in(window, async move |this, cx| {
            let exists = cx
                .background_spawn(async move { std::fs::metadata(&path).is_ok() })
                .await;
            this.update_in(cx, |this, window, cx| {
                if exists {
                    this.open_abs_path_or_system(abs_path, window, cx);
                } else {
                    this.show_could_not_open(
                        format!("Could not open {url_or_path}: no such file."),
                        cx,
                    );
                }
            })
        })
        .detach_and_log_err(cx);
    }

    /// What Flint can't show itself is opened by the system, except a program, which
    /// is shown in its folder.
    fn open_abs_path_or_system(
        &mut self,
        abs_path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let task = self.open_abs_path(
            abs_path.clone(),
            OpenOptions {
                visible: Some(OpenVisible::None),
                ..Default::default()
            },
            window,
            cx,
        );
        (**cx)
            .spawn(async move |cx| {
                if task.await.is_err() {
                    cx.update(|cx| open_with_system(&abs_path, cx));
                }
            })
            .detach();
    }

    fn open_project_path_or_url(
        &mut self,
        path_from_base: Option<PathBuf>,
        url_or_path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Try to resolve against project worktrees
        let project_path = self.project().update(cx, |project, cx| {
            path_from_base
                .as_deref()
                .and_then(|base_path| project.find_project_path(base_path, cx))
                .or_else(|| project.find_project_path(Path::new(&url_or_path), cx))
        });
        let Some(project_path) = project_path else {
            self.show_not_in_project(&url_or_path, cx);
            return;
        };

        let project = self.project().read(cx);
        if project.entry_for_path(&project_path, cx).is_some() {
            self.open_linked_project_path(project_path, url_or_path, window, cx);
            return;
        }
        // `find_project_path` also resolves paths that don't exist yet, so that
        // a new file can be opened by path. For a link, that would open a new,
        // empty buffer instead of saying the file is not there. A file in an
        // ignored folder has no entry either, so the file system decides.
        let Some(abs_path) = project.absolute_path(&project_path, cx) else {
            self.show_not_in_project(&url_or_path, cx);
            return;
        };
        let fs = self.app_state.fs.clone();
        cx.spawn_in(window, async move |this, cx| {
            let exists = matches!(fs.metadata(&abs_path).await, Ok(Some(_)));
            this.update_in(cx, |this, window, cx| {
                if exists {
                    this.open_linked_project_path(project_path, url_or_path, window, cx);
                } else {
                    this.show_not_in_project(&url_or_path, cx);
                }
            })
        })
        .detach_and_log_err(cx);
    }

    /// Handing such a path to the OS as a URL would give a relative path to
    /// `openURL`, which only shows a system message and takes the focus away
    /// from Flint.
    fn show_not_in_project(&mut self, url_or_path: &str, cx: &mut Context<Self>) {
        self.show_could_not_open(
            format!("Could not open {url_or_path}: no such file in the project."),
            cx,
        );
    }

    fn open_linked_project_path(
        &mut self,
        project_path: ProjectPath,
        url_or_path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let task = self.open_path(project_path, None, true, window, cx);
        let workspace = self.weak_self.clone();
        (**cx)
            .spawn(async move |cx| {
                if let Err(error) = task.await {
                    let message = format!("Could not open {url_or_path}: {error:#}");
                    if workspace
                        .update(cx, |workspace, cx| {
                            workspace.show_could_not_open(message, cx);
                        })
                        .is_err()
                    {
                        log::error!("could not show why {url_or_path} could not be opened");
                    }
                }
            })
            .detach();
    }
}

/// Neither Return nor Escape opens the address: the first button cancels.
fn ask_about(address: String, may_open: bool, window: &mut Window, cx: &mut App) {
    let message = if may_open {
        "Open this address?"
    } else {
        "A link does not open this kind of address"
    };
    let mut buttons = vec![PromptButton::cancel("Cancel")];
    if may_open {
        buttons.push(PromptButton::new("Open"));
    }
    buttons.push(PromptButton::new("Copy Address"));
    let level = if may_open {
        PromptLevel::Info
    } else {
        PromptLevel::Warning
    };
    let detail = code_block("", &address, None, cx);
    let answer = window.prompt(level, message, Some(&detail), &buttons, cx);
    cx.spawn(async move |cx| {
        let chosen = buttons
            .get(answer.await?)
            .map(|button| button.label().clone());
        cx.update(|cx| match chosen.as_ref().map(|chosen| chosen.as_ref()) {
            Some("Open") => cx.open_url(&address),
            Some("Copy Address") => {
                cx.write_to_clipboard(ClipboardItem::new_string(address));
            }
            _ => {}
        });
        anyhow::Ok(())
    })
    .detach_and_log_err(cx);
}

pub(crate) fn path_of_file_url(url: &Url) -> PathBuf {
    url.to_file_path()
        .unwrap_or_else(|()| PathBuf::from(url.path()))
}

/// Opens the file or folder at `path` with the system's default application. A program, a script
/// or an installer is shown in its folder instead, and the user is told what it is.
pub fn open_with_system(path: &Path, cx: &mut App) {
    open_looked_at(path, |real, cx| cx.open_with_system(real), cx);
}

/// Opens a page on this machine at the part its address names, unless it is something that
/// would run.
pub fn open_local_page(address: &Url, cx: &mut App) {
    let fragment = address.fragment().map(str::to_string);
    let open = move |real: &Path, cx: &mut App| match Url::from_file_path(real) {
        Ok(mut page) => {
            page.set_fragment(fragment.as_deref());
            cx.open_url(page.as_str());
        }
        Err(()) => tell(format!("Could not open {}", real.display()), cx),
    };
    open_looked_at(&path_of_file_url(address), open, cx);
}

fn open_looked_at(path: &Path, open: impl FnOnce(&Path, &mut App) + 'static, cx: &mut App) {
    let path = path.to_path_buf();
    let looked_at = cx.background_spawn({
        let path = path.clone();
        async move { look_at(&path) }
    });
    cx.spawn(async move |cx| {
        let looked_at = looked_at.await;
        cx.update(|cx| match looked_at {
            Ok((real, None)) => open(&real, cx),
            Ok((real, Some(runs))) => {
                cx.reveal_path(&real);
                tell(refusal(&path, &real, runs), cx);
            }
            Err(error) => tell(format!("{error:#}"), cx),
        });
    })
    .detach();
}

fn tell(message: String, cx: &mut App) {
    let message = SharedString::from(message);
    show_app_notification(
        NotificationId::unique::<SystemOpenNotification>(),
        cx,
        move |cx| {
            let message = message.clone();
            cx.new(|cx| MessageNotification::new(message, cx))
        },
    );
}

fn refusal(path: &Path, real: &Path, runs: Runs) -> String {
    let name_of = |path: &Path| {
        path.file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned()
    };
    let (asked, found) = (name_of(path), name_of(real));
    let subject = if asked == found {
        format!("{asked} is")
    } else {
        format!("{asked} leads to {found}, which is")
    };
    format!(
        "{subject} {}, so it was not opened. It is shown in its folder.",
        runs.described()
    )
}

/// The file `path` really is, and what opening it would run.
fn look_at(path: &Path) -> Result<(PathBuf, Option<Runs>)> {
    let real = std::fs::canonicalize(path)
        .with_context(|| format!("Could not open {}", path.display()))?;
    let runs = what_runs(&real).with_context(|| format!("Could not open {}", real.display()))?;
    Ok((real, runs))
}

fn what_runs(path: &Path) -> Result<Option<Runs>> {
    let metadata = std::fs::metadata(path)?;
    let extension = path
        .extension()
        .map(|extension| extension.to_string_lossy().to_ascii_lowercase());
    let by_name = extension.as_deref().and_then(|extension| {
        [
            (PROGRAM_EXTENSIONS, Runs::Program),
            (SCRIPT_EXTENSIONS, Runs::Script),
            (INSTALLER_EXTENSIONS, Runs::Installer),
        ]
        .into_iter()
        .find_map(|(extensions, runs)| extensions.contains(&extension).then_some(runs))
    });
    // A folder can be a bundle, which the name tells.
    if by_name.is_some() || metadata.is_dir() {
        return Ok(by_name);
    }
    // Reading anything else, such as a pipe, could wait forever.
    if !metadata.is_file() {
        bail!("it is not a file");
    }
    let mut start = Vec::new();
    std::fs::File::open(path)?.take(4).read_to_end(&mut start)?;
    Ok(if start.starts_with(b"#!") {
        Some(Runs::Script)
    } else if start.starts_with(b"xar!") {
        Some(Runs::Installer)
    } else if PROGRAM_STARTS.iter().any(|bytes| start.starts_with(bytes))
        // The system runs an executable without an extension in a terminal.
        || extension.is_none() && is_executable(&metadata)
    {
        Some(Runs::Program)
    } else {
        None
    })
}

#[cfg(unix)]
fn is_executable(metadata: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    metadata.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_executable(_: &std::fs::Metadata) -> bool {
    false
}

#[cfg(all(test, unix))]
mod tests {
    use std::{fs, os::unix::fs::PermissionsExt as _};

    use gpui::TestAppContext;

    use super::*;

    #[test]
    fn what_would_run_is_told_from_what_only_opens() {
        let directory = tempfile::tempdir().expect("a temporary folder");
        let root = directory.path();
        let file = |name: &str, contents: &[u8], mode: u32| {
            let path = root.join(name);
            fs::write(&path, contents).expect("the file can be written");
            fs::set_permissions(&path, fs::Permissions::from_mode(mode))
                .expect("the mode can be set");
            what_runs(&path).expect("the file can be read")
        };
        assert_eq!(file("notes.txt", b"hello", 0o644), None);
        assert_eq!(file("photo.jpg", b"\xff\xd8\xff", 0o755), None);
        assert_eq!(file("empty", b"", 0o644), None);
        assert_eq!(file("tool", b"echo", 0o755), Some(Runs::Program));
        assert_eq!(
            file("binary.dat", b"\x7fELF\x02", 0o644),
            Some(Runs::Program)
        );
        assert_eq!(file("readme.md", b"#!/bin/sh\n", 0o644), Some(Runs::Script));
        assert_eq!(file("Setup.PKG", b"", 0o644), Some(Runs::Installer));
        assert_eq!(file("archive", b"xar!", 0o644), Some(Runs::Installer));

        let bundle = root.join("Calculator.app");
        fs::create_dir(&bundle).expect("the folder can be made");
        assert_eq!(what_runs(&bundle).ok(), Some(Some(Runs::Program)));
        assert_eq!(what_runs(root).ok(), Some(None));
        assert!(look_at(&root.join("missing")).is_err());
    }

    #[gpui::test]
    async fn a_link_to_a_document_opens_the_document(cx: &mut TestAppContext) {
        let directory = tempfile::tempdir().expect("a temporary folder");
        let document = directory.path().join("notes.txt");
        let link = directory.path().join("link");
        fs::write(&document, "hello").expect("the file can be written");
        std::os::unix::fs::symlink(&document, &link).expect("the link can be made");

        cx.update(|cx| open_with_system(&link, cx));
        cx.run_until_parked();

        let document = fs::canonicalize(document).expect("the file is there");
        assert_eq!(cx.opened_with_system(), [document]);
        assert!(cx.revealed_paths().is_empty());
    }
}
