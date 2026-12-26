"""Starts the real Flint on a display of its own, cut off from the user's files, accounts and network.

The tests and script/ui-check share this. Finding elements, waiting for them, input and pictures are
the work of xa11y (https://xa11y.dev), which reads the accessibility tree that screen readers use.
"""

import json
import os
import shutil
import signal
import subprocess
import tempfile
import time
from dataclasses import dataclass
from pathlib import Path

FOLDER = Path(__file__).resolve().parent
ROOT = FOLDER.parent.parent
AGENT_SESSION = ROOT / "crates/agents_window/src/thread/fixtures/claude_session.json"
SOFTWARE_VULKAN = "lvp_icd*.json"
VULKAN_DRIVERS = Path("/usr/share/vulkan/icd.d")
ACCESSIBILITY_BUS = Path("/usr/libexec/at-spi-bus-launcher")
# Every process of a session has this in its environment, so that none is left behind.
MARKER = "FLINT_UI_CHECK"
WINDOW_SIZE = "1512x945"
SYSTEM_PATH = "/usr/bin:/bin"

# The branch in the title bar shows last. Before that Flint may bring its first window to the front
# once more, over one that was opened meanwhile.
PROJECT_IS_OPEN = 'switch[name="main"]'

SETTINGS = {
    "auto_update": False,
    "auto_install_extensions": {"html": False, "java": False, "csharp": False},
    "enable_language_server": False,
    "cursor_blink": False,
    "reduce_motion": "on",
    "telemetry": {"diagnostics": False, "metrics": False},
}

# Without a frame around a window the positions of its elements are positions on the screen.
WINDOW_MANAGER = """<?xml version="1.0"?>
<openbox_config xmlns="http://openbox.org/3.4/rc">
  <focus><focusNew>yes</focusNew></focus>
  <applications><application class="*"><decor>no</decor><focus>yes</focus></application></applications>
  <keyboard/><mouse/>
</openbox_config>
"""


class FlintError(Exception):
    """Flint could not be started, or something it needs is missing."""


@dataclass
class Desktop:
    """A screen in memory with a window manager and the buses for accessibility. xa11y connects to
    one for the whole life of its process, so several Flints in a row share it."""

    folder: Path
    environment: dict

    def stop(self):
        end_processes(self.folder)
        shutil.rmtree(self.folder, ignore_errors=True)


@dataclass
class Flint:
    """A running Flint with its own home, settings and project."""

    folder: Path
    log: Path
    process_id: int
    project: Path

    @property
    def is_running(self):
        # The number alone may belong to another process by now.
        return any(process_id == self.process_id for process_id, _ in marked_processes(self.folder))

    def why_it_ended(self):
        lines = self.log.read_text(errors="replace").splitlines() if self.log.exists() else []
        for index, line in enumerate(lines):
            if "panicked at" in line:
                return "\n".join(lines[index : index + 4])
        errors = [line for line in lines if "ERROR" in line]
        return "\n".join((errors or lines)[-5:])

    def stop(self):
        """Ends Flint and returns the processes that it left behind, which are ended too."""
        if self.is_running:
            os.kill(self.process_id, signal.SIGTERM)
            wait_until(lambda: not self.is_running, 5)
        # What Flint started sees its input end and needs a moment to end as well.
        wait_until(lambda: not marked_processes(self.folder), 5)
        left_behind = [name for _, name in marked_processes(self.folder)]
        end_processes(self.folder)
        app_log = self.folder / "data" / "logs" / "Flint.log"
        if app_log.exists():
            shutil.copy(app_log, self.log.with_name("Flint.log"))
        shutil.rmtree(self.folder, ignore_errors=True)
        return left_behind


def is_running(process_id):
    try:
        return Path(f"/proc/{process_id}/stat").read_text().rsplit(")", 1)[1].split()[0] != "Z"
    except OSError:
        return False


def marked_processes(folder):
    """The processes of a session, also those that left its process group."""
    wanted = f"{MARKER}={folder.name}".encode()
    found = []
    for process in Path("/proc").glob("[0-9]*"):
        try:
            if wanted in (process / "environ").read_bytes().split(b"\0") and is_running(process.name):
                name = (process / "cmdline").read_bytes().replace(b"\0", b" ").decode(errors="replace")
                found.append((int(process.name), name.strip()))
        except OSError:
            continue
    return found


def end_processes(folder):
    for wanted_signal in (signal.SIGTERM, signal.SIGKILL):
        for process_id, _ in marked_processes(folder):
            try:
                os.kill(process_id, wanted_signal)
            except ProcessLookupError:
                continue
        if wait_until(lambda: not marked_processes(folder), 3):
            return


def wait_until(condition, seconds):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if condition():
            return True
        time.sleep(0.02)
    return bool(condition())


def missing_packages():
    packages = [
        package
        for program, package in {"Xvfb": "xvfb", "openbox": "openbox", "dbus-daemon": "dbus"}.items()
        if not shutil.which(program)
    ]
    if not ACCESSIBILITY_BUS.exists():
        packages.append("at-spi2-core")
    if not list(VULKAN_DRIVERS.glob(SOFTWARE_VULKAN)):
        packages.append("mesa-vulkan-drivers")
    return packages


def git(project, *arguments, day=1):
    when = f"2026-01-{day:02}T12:00:00+00:00"
    environment = {
        "PATH": SYSTEM_PATH,
        "HOME": str(project.parent / "home"),
        "GIT_AUTHOR_DATE": when,
        "GIT_COMMITTER_DATE": when,
    }
    subprocess.run(["git", *arguments], cwd=project, env=environment, check=True, capture_output=True)


def make_project(project):
    """A small repository with two branches, some history, and changes that aren't committed."""
    shutil.copytree(FOLDER / "demo-project", project)
    notes = (project / "notes.txt").read_text()
    (project / "notes.txt").unlink()
    git(project, "init", "--initial-branch=main")
    git(project, "add", ".")
    git(project, "commit", "-m", "Print the forecast")
    (project / "notes.txt").write_text(notes)
    git(project, "add", ".")
    git(project, "commit", "-m", "Write down what is left to do", day=2)
    git(project, "branch", "wind")
    main = project / "src" / "main.rs"
    main.write_text(main.read_text().replace("0..3", "0..7"))
    (project / "todo.txt").write_text("Buy an umbrella\n")


def mac_shortcuts():
    """The shortcuts that Flint only loads by itself on a Mac, as a keymap of the user."""
    sections = []
    for name in ("macos/jetbrains.json", "specific-overrides-macos.json"):
        text = (ROOT / "assets" / "keymaps" / name).read_text()
        sections.append(text[text.index("[") + 1 : text.rindex("]")].rstrip().rstrip(","))
    return f"[{','.join(sections)}\n]\n"


def make_home(folder, settings):
    home, programs = folder / "home", folder / "programs"
    configuration = folder / "data" / "config"
    for path in (home, programs, configuration):
        path.mkdir(parents=True)
    (configuration / "settings.json").write_text(json.dumps({**SETTINGS, **settings}, indent=2))
    (configuration / "keymap.json").write_text(mac_shortcuts())
    (home / ".gitconfig").write_text("[user]\n\tname = Demo\n\temail = demo@example.com\n")
    # Flint asks the login shell for the environment, and that one starts from /etc/profile.
    (home / ".profile").write_text(f'export PATH="{programs}:{SYSTEM_PATH}"\n')
    (home / ".bashrc").write_text(f'export PATH="{programs}:{SYSTEM_PATH}"\nPS1="$ "\n')
    # Flint asks the program for a session's title and the adapter for everything else.
    (programs / "claude").write_text("#!/bin/sh\necho 'Weather forecast'\n")
    (programs / "claude").chmod(0o755)
    (programs / "claude-agent-acp").symlink_to(FOLDER / "fake-agent")
    return home, programs


def base_environment(folder):
    """Nothing of the caller's environment gets in: no keys, no proxies, no other settings."""
    return {
        MARKER: folder.name,
        "HOME": str(folder),
        "USER": "demo",
        "LANG": "C.UTF-8",
        "PATH": SYSTEM_PATH,
        "XDG_RUNTIME_DIR": str(folder),
    }


def flint_environment(desktop, folder, home, programs, scale):
    return {
        **desktop.environment,
        MARKER: folder.name,
        "HOME": str(home),
        "SHELL": "/bin/bash",
        "PATH": f"{programs}:{SYSTEM_PATH}",
        "FLINT_FAKE_AGENT_SESSION": str(AGENT_SESSION),
        "ZED_EXPERIMENTAL_A11Y": "1",
        "ZED_ALLOW_ROOT": "true",
        "ZED_ALLOW_EMULATED_GPU": "1",
        "ZED_WINDOW_SIZE": WINDOW_SIZE.replace("x", ","),
        "ZED_WINDOW_POSITION": "0,0",
        "GPUI_X11_SCALE_FACTOR": str(scale),
        "VK_DRIVER_FILES": str(next(VULKAN_DRIVERS.glob(SOFTWARE_VULKAN))),
        "RUST_BACKTRACE": "1",
    }


def spawn(command, environment, **options):
    quiet = {"stdin": subprocess.DEVNULL, "stdout": subprocess.DEVNULL, "stderr": subprocess.DEVNULL}
    return subprocess.Popen(command, env=environment, start_new_session=True, **{**quiet, **options})


def start_desktop(scale=1):
    if packages := missing_packages():
        raise FlintError(f"Install {' '.join(packages)} first")
    folder = Path(tempfile.mkdtemp(prefix="flint-desktop-"))
    desktop = Desktop(folder, base_environment(folder))
    try:
        fill_desktop(desktop, scale)
    except BaseException:
        desktop.stop()
        raise
    return desktop


def fill_desktop(desktop, scale):
    folder, environment = desktop.folder, desktop.environment
    width, height = (int(int(side) * scale) for side in WINDOW_SIZE.split("x"))
    reader, writer = os.pipe()
    screen = f"{width}x{height}x24"
    spawn(
        ["Xvfb", "-displayfd", str(writer), "-screen", "0", screen, "-nolisten", "tcp"],
        environment,
        pass_fds=[writer],
    )
    os.close(writer)
    with os.fdopen(reader) as numbers:
        number = numbers.readline().strip()
    if not number:
        raise FlintError("Xvfb did not start")
    environment["DISPLAY"] = f":{number}"
    (folder / "openbox.xml").write_text(WINDOW_MANAGER)
    spawn(["openbox", "--config-file", str(folder / "openbox.xml")], environment)
    bus = spawn(
        ["dbus-daemon", "--session", "--print-address", "--nofork"],
        environment,
        stdout=subprocess.PIPE,
        text=True,
    )
    environment["DBUS_SESSION_BUS_ADDRESS"] = bus.stdout.readline().strip()
    # Flint builds its accessibility tree once a screen reader is said to be there.
    spawn([str(ACCESSIBILITY_BUS), "--launch-immediately", "--a11y=1", "--screen-reader=1"], environment)


def without_network():
    """The start of a command that runs without any network, not even that of this machine."""
    for command in (["unshare", "--net"], ["unshare", "--map-current-user", "--net"]):
        if subprocess.run([*command, "true"], capture_output=True).returncode == 0:
            return command
    raise FlintError('Flint can\'t be cut off from the network here: "unshare --net" isn\'t allowed')


def start(desktop, binary, log, settings=None, paths=None, scale=1):
    """Starts `binary` with the demo project, or with `paths`."""
    if not os.access(binary, os.X_OK):
        raise FlintError(f"{binary} is not a program")
    command = [*without_network(), str(binary)]
    folder = Path(tempfile.mkdtemp(prefix="flint-ui-"))
    try:
        home, programs = make_home(folder, settings or {})
        project = folder / "weather"
        make_project(project)
        opened = [str(project)] if paths is None else [str(path) for path in paths]
        with log.open("w") as output:
            process = spawn(
                [*command, "--user-data-dir", str(folder / "data"), *opened],
                flint_environment(desktop, folder, home, programs, scale),
                cwd=home,
                stdout=output,
                stderr=subprocess.STDOUT,
            )
    except BaseException:
        shutil.rmtree(folder)
        raise
    return Flint(folder, log, process.pid, project)
