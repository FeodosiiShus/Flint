//! The one way to hand a file to the system's default application. The system goes by what a file
//! is, not by what its name or the link to it suggests, so that is looked at first.

use std::{
    io::Read as _,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result, bail};
use gpui::{
    App, AppContext as _, ClipboardItem, PromptButton, PromptLevel, SharedString, TaskExt as _,
    Window,
};
use url::Url;

use crate::{
    Workspace,
    notifications::{
        NotificationId, show_app_notification, simple_message_notification::MessageNotification,
    },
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
        cx.open_url(trimmed(link));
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
    let detail = address_detail(&address);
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

fn address_detail(address: &str) -> String {
    let longest_run = address
        .split(|character| character != '`')
        .map(str::len)
        .max()
        .unwrap_or(0);
    let fence = "`".repeat(longest_run.max(2) + 1);
    format!("{fence}\n{address}\n{fence}")
}

pub(crate) fn path_of_file_url(url: &Url) -> PathBuf {
    url.to_file_path()
        .unwrap_or_else(|()| PathBuf::from(url.path()))
}

/// What becomes of a link to `path` that Flint could not show itself. A `file:` link is not
/// handed to the system as it is, since that would skip looking at the file.
pub(crate) fn open_unshown(url_or_path: &str, path: &Path, cx: &mut App) {
    if scheme_of(url_or_path).is_some_and(|scheme| scheme == "file") {
        open_with_system(path, cx);
    } else {
        cx.open_url(url_or_path);
    }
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

    #[test]
    fn an_address_stands_on_one_code_block() {
        assert_eq!(
            address_detail("https://example.com/a"),
            "```\nhttps://example.com/a\n```"
        );
        assert_eq!(
            address_detail("https://example.com/a`b"),
            "````\nhttps://example.com/a`b\n````"
        );
        assert_eq!(
            address_detail("https://example.com/``"),
            "```\nhttps://example.com/``\n```"
        );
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
