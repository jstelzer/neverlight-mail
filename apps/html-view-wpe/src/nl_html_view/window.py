"""Window mode: the message in a window of its own, on the desktop's display
(Wayland). One window a session: a new message or a change to remote content
loads again in it."""

from collections.abc import Callable

from .view import Engine, Message
from .wpe import GLib, Headless, Platform, WebKit

# The window's first size, in logical pixels.
SIZE = (900, 1000)


def desktop() -> Platform.Display | None:
    """The desktop's display, if there is one to open a window on."""
    try:
        display = Platform.Display.get_default()
    except GLib.Error:
        return None
    if display is None or isinstance(display, Headless.DisplayHeadless):
        return None
    return display


class WindowShow:
    def __init__(
        self,
        engine: Engine,
        display: Platform.Display,
        on_link: Callable[[str], None],
        on_closed: Callable[[], None],
    ) -> None:
        self.engine = engine
        self.display = display
        self.on_link = on_link
        self.on_closed = on_closed
        self.view: WebKit.WebView | None = None

    def show(self, message: Message, title: str) -> None:
        if self.view is None:
            self.view = self.engine.view(message, self.on_link, self.display)
            wpe = self.view.get_wpe_view()
            wpe.connect("closed", self._closed)
            toplevel = wpe.get_toplevel()
            toplevel.resize(*SIZE)
        else:
            self.engine.assign(self.view, message)
        self.view.get_wpe_view().get_toplevel().set_title(title)
        self.engine.load(self.view)

    def reload(self) -> None:
        if self.view is not None:
            self.engine.load(self.view)

    def _closed(self, _wpe_view) -> None:
        if self.view is not None:
            self.engine.forget(self.view)
        self.view = None
        self.on_closed()
