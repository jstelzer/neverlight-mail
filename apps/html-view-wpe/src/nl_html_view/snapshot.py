"""Snapshot mode: the message rendered offscreen, its whole height, to a PNG
(the macOS helper's Snapshot.swift). WPE's headless platform needs no display,
so this works over ssh."""

import math
import time
from collections.abc import Callable
from dataclasses import dataclass
from enum import Enum, auto

from . import png
from .view import Engine, Message
from .wpe import GLib, Headless, WebKit

# The tallest page rendered, in CSS pixels; longer ones are cut off.
MAX_HEIGHT = 32_000
# The longest wait for the page to load, in seconds: a page has loaded only
# when every resource it asked for has, and a host that takes a connection
# and never answers would hold it forever. Then it's stopped, and drawn with
# what came.
LOAD_WAIT = 10
# The longest wait for a page's images, in seconds.
IMAGE_WAIT = 5.0
# How often to look whether they're done, in milliseconds.
POLL = 50
# How many times the page is sized to its height before it must have settled.
SETTLE = 3

# The helper's own scripts (the message's are off).
EAGER_IMAGES = (
    "for (const img of document.querySelectorAll('img[loading]')) img.loading = 'eager'; 0"
)
HEIGHT = (
    "Math.max(document.documentElement.scrollHeight,"
    " document.body ? document.body.scrollHeight : 0)"
)
IMAGES_DONE = "Array.from(document.images).every(img => img.complete)"


@dataclass(frozen=True)
class Rendered:
    png: bytes
    width: int
    height: int


type Done = Callable[[Rendered | str], None]


class Stage(Enum):
    LOADING = auto()
    RENDERING = auto()


class Render:
    """One snapshot: lay the message out `width` CSS pixels wide (a view
    `width * scale` device pixels wide at zoom `scale`), one pixel tall so the
    height measured is the content's, then load its images (lazy ones too:
    a one-pixel view never has them in sight), size it to its height, and
    capture it. A page still loading after `LOAD_WAIT` is stopped and drawn as
    it is. `done` gets the PNG, or why not."""

    def __init__(
        self,
        engine: Engine,
        display: Headless.DisplayHeadless,
        message: Message,
        width: int,
        scale: float,
        on_link: Callable[[str], None],
        done: Done,
    ) -> None:
        self.engine = engine
        self.width = width
        self.scale = scale
        self.done = done
        self.finished = False
        self.stage = Stage.LOADING
        self.view = engine.view(message, on_link, display)
        self.toplevel = self.view.get_wpe_view().get_toplevel()
        self.view.set_zoom_level(scale)
        self._size(1)
        self.view.connect("load-changed", self._load_changed)
        self.view.connect("load-failed", self._load_failed)
        engine.load(self.view)
        GLib.timeout_add_seconds(LOAD_WAIT, self._load_deadline)

    def _px(self, css: int | float) -> int:
        return max(math.ceil(css * self.scale), 1)

    def _size(self, height: int) -> None:
        self.toplevel.resize(self._px(self.width), self._px(height))

    def _finish(self, result: Rendered | str) -> None:
        if self.finished:
            return
        self.finished = True
        self.engine.forget(self.view)
        self.done(result)

    def _load_failed(self, _view, _event, uri, error) -> bool:
        if self.stage == Stage.LOADING:
            self._finish(f"the message didn't load: {error.message}")
        return True

    def _load_changed(self, _view, event) -> None:
        if event == WebKit.LoadEvent.FINISHED:
            self._render()

    def _load_deadline(self) -> bool:
        if self.stage == Stage.LOADING and not self.finished:
            # Rendering first, so the stop's own failure is ignored.
            self._render()
            self.view.stop_loading()
        return False

    def _render(self) -> None:
        if self.stage != Stage.LOADING:
            return
        self.stage = Stage.RENDERING
        self._run(EAGER_IMAGES, lambda _: self._run(HEIGHT, self._measured_first))

    def _run(self, script: str, then: Callable[[object], None]) -> None:
        def evaluated(view, outcome) -> None:
            try:
                value = view.evaluate_javascript_finish(outcome)
            except GLib.Error as e:
                return self._finish(f"the helper's script failed: {e.message}")
            return then(value)

        self.view.evaluate_javascript(script, -1, None, None, None, evaluated)

    @staticmethod
    def _height(value) -> int:
        return min(max(math.ceil(value.to_double()), 1), MAX_HEIGHT)

    def _measured_first(self, value) -> None:
        self._settle(self._height(value), SETTLE)

    def _settle(self, height: int, tries: int) -> None:
        self.height = height
        self._size(height)
        deadline = time.monotonic() + IMAGE_WAIT
        self._wait_for_images(
            deadline, lambda: self._run(HEIGHT, lambda v: self._resettle(v, tries))
        )

    def _resettle(self, value, tries: int) -> None:
        height = self._height(value)
        if height == self.height or tries <= 1:
            self._capture()
        else:
            self._settle(height, tries - 1)

    def _wait_for_images(self, deadline: float, then: Callable[[], None]) -> None:
        """Until every image has loaded or failed (a blocked one fails at
        once), or the deadline; what hasn't loaded by then is drawn as it is."""

        def checked(value) -> None:
            if value.to_boolean() or time.monotonic() >= deadline:
                then()
            else:
                GLib.timeout_add(POLL, lambda: self._run(IMAGES_DONE, checked) and False)

        self._run(IMAGES_DONE, checked)

    def _capture(self) -> None:
        self._size(self.height)

        def captured(view, outcome) -> None:
            try:
                image = view.get_snapshot_finish(outcome)
            except GLib.Error as e:
                return self._finish(f"the snapshot failed: {e.message}")
            width, height = image.get_width(), image.get_height()
            pixels = image.as_bytes().get_data()
            return self._finish(
                Rendered(png.from_bgra(pixels, width, height, image.get_stride()), width, height)
            )

        options = WebKit.SnapshotOptions(0)
        self.view.get_snapshot(WebKit.SnapshotRegion.VISIBLE, options, None, captured)
