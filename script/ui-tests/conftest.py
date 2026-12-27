"""What every UI test gets: a running Flint, real mouse and keyboard input, and pictures.

A test names elements by role and name, waits for what a person would see, and asserts that.
"""

import io
import os
import re

import flint_app
import pytest
from PIL import Image

RESULTS = flint_app.ROOT / "target" / "ui-tests"
PICTURES = flint_app.FOLDER / "pictures"
# Two pictures may differ this much per pixel, from 0 to 1, before it counts: about what the eye sees.
PICTURE_THRESHOLD = 0.1
DEFAULT_TIMEOUT = 10


def pytest_addoption(parser):
    parser.addoption(
        "--flint", default=str(flint_app.ROOT / "target/debug/flint"), help="the Flint binary to test"
    )


class App:
    """Flint as a person uses it. `find` returns a locator of xa11y, which looks anew each time."""

    def __init__(self, flint):
        import xa11y

        self.flint = flint
        self.xa11y = xa11y
        try:
            self.application = xa11y.App.by_pid(flint.process_id, timeout=60)
            self.input = xa11y.input_sim()
            self.find("window").wait_visible(60)
        except xa11y.XA11yError as error:
            if flint.is_running:
                raise
            raise flint_app.FlintError(f"Flint did not open a window: {flint.why_it_ended()}") from error

    def find(self, selector):
        return self.application.locator(selector)

    def click(self, selector, **options):
        """Clicks with the mouse once the element holds still."""
        self.input.click(self.find(selector).wait_stable(), **options)

    def type(self, text):
        self.input.type_text(text)

    def press(self, shortcut):
        """Presses a shortcut of the Mac app, such as `Meta+Shift+p`."""
        *held, key = shortcut.split("+")
        self.input.chord(key, held)

    def see(self, selector, timeout=DEFAULT_TIMEOUT):
        return self.find(selector).wait_visible(timeout)

    def see_no(self, selector, timeout=DEFAULT_TIMEOUT):
        self.find(selector).wait_hidden(timeout)

    def screen(self):
        """All that Flint shows, one element a line."""
        return self.application.dump()

    def picture(self, selector=None):
        element = self.find(selector).wait_stable() if selector else None
        return Image.open(io.BytesIO(self.xa11y.screenshot(element=element).to_png())).convert("RGB")


@pytest.fixture(scope="session")
def desktop():
    desktop = flint_app.start_desktop()
    # xa11y takes these from the environment of its process.
    os.environ.update({name: desktop.environment[name] for name in ("DISPLAY", "DBUS_SESSION_BUS_ADDRESS")})
    os.environ["XA11Y_DEFAULT_TIMEOUT"] = str(DEFAULT_TIMEOUT)
    yield desktop
    desktop.stop()


@pytest.fixture
def results(request):
    """Where a test leaves what helps to understand a failure."""
    folder = RESULTS / re.sub(r"\W+", "-", request.node.name).strip("-")
    folder.mkdir(parents=True, exist_ok=True)
    return folder


@pytest.fixture
def start_flint(request, desktop, results):
    """Starts Flint with settings or folders of the test's own."""
    started = []

    def start(settings=None, paths=None):
        flint = flint_app.start(desktop, request.config.getoption("--flint"), results / "output.log", settings, paths)
        started.append(flint)
        app = App(flint)
        request.node.flint_app = app
        return app

    yield start
    left_behind = [name for flint in started for name in flint.stop()]
    assert not left_behind, f"Flint has quit, but these still ran: {left_behind}"


@pytest.fixture
def app(start_flint):
    """Flint with the demo project open."""
    app = start_flint()
    app.see(flint_app.PROJECT_IS_OPEN)
    return app


@pytest.fixture
def looks_like(image_snapshot):
    """Compares a picture with the approved one in `pictures/`."""

    def compare(picture, name):
        PICTURES.mkdir(exist_ok=True)
        image_snapshot(picture, PICTURES / f"{name}.png", threshold=PICTURE_THRESHOLD)

    return compare


@pytest.hookimpl(wrapper=True)
def pytest_runtest_makereport(item, call):
    report = yield
    app = getattr(item, "flint_app", None)
    if report.when == "call" and report.failed and app is not None:
        folder = item.funcargs["results"]
        lines = [f"Picture and log: {folder}"]
        if app.flint.is_running:
            app.picture().save(folder / "failure.png")
            (folder / "screen.txt").write_text(app.screen())
            lines.append(app.screen())
        else:
            lines.append(f"Flint has ended: {app.flint.why_it_ended()}")
        report.sections.append(("What Flint showed", "\n".join(lines)))
    return report
