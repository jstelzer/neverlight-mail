"""A client's session: the hello, then its requests, run one at a time in
order on the main loop, and the events they cause. Requests are read on a
thread; the main loop runs the engine."""

import os
import sys
import threading
from collections import deque
from collections.abc import Callable
from pathlib import Path
from typing import NoReturn

from . import protocol
from .protocol import Close, RequestError, Resize, SetRemote, Show, Snapshot, Window
from .snapshot import Render, Rendered
from .view import Engine, Message
from .window import WindowShow, desktop
from .wpe import GLib, Headless


def cache_dir() -> Path:
    base = os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache"
    return Path(base) / "neverlight-mail" / "nl-html-view"


class Session:
    def __init__(self, engine: Engine, write: Callable[[bytes], None], loop: GLib.MainLoop) -> None:
        self.engine = engine
        self.write = write
        self.loop = loop
        self.headless = Headless.DisplayHeadless.new()
        display = desktop() if os.environ.get("WAYLAND_DISPLAY") else None
        self.window = (
            WindowShow(engine, display, self._link, self._window_closed) if display else None
        )
        self.queue: deque[protocol.Request] = deque()
        self.busy = False
        # What's shown, to show again on `remote` or `resize`.
        self.shown: Show | None = None
        self.render: Render | None = None

    def modes(self) -> list[str]:
        return ["window", "snapshot"] if self.window else ["snapshot"]

    def receive(self, line: bytes) -> None:
        if not line.strip():
            return
        try:
            self.queue.append(protocol.parse(line))
        except RequestError as e:
            self.write(protocol.error(str(e)))
        self._next()

    def ended(self) -> None:
        self.loop.quit()

    def _next(self) -> None:
        while not self.busy and self.queue:
            self._handle(self.queue.popleft())

    def _handle(self, request: protocol.Request) -> None:
        match request:
            case Show():
                self.shown = request
                self._show()
            case SetRemote(remote=remote):
                if self.shown is None:
                    self.write(protocol.error("nothing is shown"))
                    return
                self.shown = Show(self.shown.html, self.shown.parts, remote, self.shown.mode)
                self._show()
            case Resize(width=width):
                match self.shown:
                    case Show(mode=Snapshot(scale=scale)) as shown:
                        self.shown = Show(
                            shown.html, shown.parts, shown.remote, Snapshot(width, scale)
                        )
                        self._show()
                    case _:
                        pass
            case Close():
                self.loop.quit()

    def _message(self, shown: Show) -> Message:
        parts = {p.content_id: p for p in shown.parts}
        return Message(shown.html, parts, shown.remote)

    def _show(self) -> None:
        shown = self.shown
        assert shown is not None
        match shown.mode:
            case Window(title=title):
                if self.window is None:
                    self.write(protocol.error("no window here: there's no desktop session"))
                    return
                self.window.show(self._message(shown), title)
            case Snapshot(width=width, scale=scale):
                self.busy = True
                self.render = Render(
                    self.engine,
                    self.headless,
                    self._message(shown),
                    width,
                    scale,
                    self._link,
                    self._rendered,
                )

    def _rendered(self, result: Rendered | str) -> None:
        match result:
            case Rendered(png=png, width=width, height=height):
                self.write(protocol.snapshot(png, width, height))
            case str(why):
                self.write(protocol.error(why))
        self.render = None
        self.busy = False
        GLib.idle_add(lambda: self._next() and False)

    def _link(self, url: str) -> None:
        self.write(protocol.link(url))

    def _window_closed(self) -> None:
        self.write(protocol.closed())


def run() -> NoReturn:
    out = sys.stdout.buffer
    lock = threading.Lock()

    def write(line: bytes) -> None:
        with lock:
            out.write(line)
            out.flush()

    loop = GLib.MainLoop()
    engine = Engine(cache_dir() / "filters")
    session = Session(engine, write, loop)
    write(protocol.hello(session.modes()))

    def read() -> None:
        for line in sys.stdin.buffer:
            GLib.idle_add(lambda line=line: session.receive(line) and False)
        GLib.idle_add(lambda: session.ended() and False)

    threading.Thread(target=read, daemon=True).start()
    loop.run()
    # Done (a `close`, or the end of the input). The reader may still be
    # blocked in a read holding stdin's lock, which interpreter shutdown
    # can't get past: what's written is flushed, and the process ends here.
    with lock:
        out.flush()
    os._exit(0)
