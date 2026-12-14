"""The locked-down WebView a message's original HTML is shown in (#36): the
same view as the macOS helper's (apps/macos OriginalHTML.swift).

Blocked, every load is stopped by three layers, each alone enough for most of
what a message can do, with a gap the others close (#119):
- a content filter blocking every network scheme (it alone also stops
  `<link rel=preconnect>`, which a CSP doesn't cover);
- a CSP response header on the message itself (`nl-msg://message/`);
- a proxy that goes nowhere (the discard port), on an ephemeral session.

And always: page scripts off (`enable-javascript-markup`; the helper's own
scripts run through the API), no DNS prefetching, no navigation but the
message itself (links go to `on_link`). WPE always sends `<a ping>` on a
click; blocked, the filter and the proxy stop it like any other load.
The HTML has been through core's `prepare_original` (resource hints gone).
"""

from collections.abc import Callable
from dataclasses import dataclass, field
from pathlib import Path
from urllib.parse import unquote

from .protocol import Part, Remote
from .wpe import Gio, GLib, Soup, WebKit

MESSAGE_URL = "nl-msg://message/"

# Every scheme that reaches a network, one rule each: WebKit's `url-filter`
# has no alternation. The message (`nl-msg:`) and its parts (`cid:`) aren't on it.
BLOCK_RULES = """[
  {"trigger": {"url-filter": "^https?:"}, "action": {"type": "block"}},
  {"trigger": {"url-filter": "^wss?:"}, "action": {"type": "block"}},
  {"trigger": {"url-filter": "^ftp:"}, "action": {"type": "block"}},
  {"trigger": {"url-filter": "^file:"}, "action": {"type": "block"}},
  {"trigger": {"url-filter": "^blob:"}, "action": {"type": "block"}}
]"""

# Nothing from outside the message: its parts and inline data only.
BLOCKED_CSP = (
    "default-src 'none'; img-src cid: data:; media-src cid: data:; style-src 'unsafe-inline'; "
    "font-src data:; form-action 'none'; base-uri 'none'"
)
# Remote images, media, styles and fonts too, every one over HTTPS: a plain
# `http:` URL is asked for as `https:` (upgrade-insecure-requests), so nothing
# from the message travels in the clear (#202). Still no scripts, frames, forms
# or objects.
ALLOWED_CSP = (
    "default-src 'none'; img-src cid: data: http: https:; media-src cid: data: http: https:; "
    "style-src 'unsafe-inline' http: https:; font-src data: http: https:; "
    "form-action 'none'; base-uri 'none'; upgrade-insecure-requests"
)

# Nothing listens on the discard port: a load sent through it fails.
DEAD_PROXY = "http://127.0.0.1:9"

# Links handed to the client: the web and mail.
LINK_SCHEMES = ("http:", "https:", "mailto:")


@dataclass
class Message:
    html: str
    parts: dict[str, Part]
    remote: Remote
    # Whether the message has been let in: every navigation after is refused.
    loaded: bool = False
    # Every refused load, for the tests.
    refused: list[str] = field(default_factory=list)


class Engine:
    """One per process: the web context (whose `nl-msg` and `cid` schemes
    serve each view its own message) and the compiled content filter."""

    def __init__(self, filter_dir: Path) -> None:
        self.context = WebKit.WebContext.new()
        self.context.register_uri_scheme("nl-msg", self._serve)
        self.context.register_uri_scheme("cid", self._serve)
        security = self.context.get_security_manager()
        # Parts load into the message as a page's own resources would.
        security.register_uri_scheme_as_secure("nl-msg")
        security.register_uri_scheme_as_secure("cid")
        security.register_uri_scheme_as_cors_enabled("cid")
        self._messages: dict[int, Message] = {}
        self.block = _compile_filter(filter_dir)

    def view(
        self,
        message: Message,
        on_link: Callable[[str], None],
        display: object | None = None,
    ) -> WebKit.WebView:
        """A new view for `message`, not yet loaded (`load`)."""
        settings = WebKit.Settings(
            enable_javascript_markup=False,
            enable_dns_prefetching=False,
            javascript_can_open_windows_automatically=False,
            enable_html5_local_storage=False,
            enable_html5_database=False,
            enable_page_cache=False,
        )
        session = WebKit.NetworkSession.new_ephemeral()
        content = WebKit.UserContentManager()
        view = WebKit.WebView(
            web_context=self.context,
            settings=settings,
            network_session=session,
            user_content_manager=content,
            **({"display": display} if display is not None else {}),
        )
        view.connect("decide-policy", self._decide, on_link)
        view.connect("create", lambda *_: None)
        self._messages[view.get_page_id()] = message
        self.set_remote(view, message.remote)
        return view

    def set_remote(self, view: WebKit.WebView, remote: Remote) -> None:
        """Block remote content in `view`, or allow it; takes effect at the
        next `load`."""
        message = self._messages[view.get_page_id()]
        message.remote = remote
        content = view.get_user_content_manager()
        session = view.get_network_session()
        content.remove_all_filters()
        match remote:
            case Remote.BLOCKED:
                content.add_filter(self.block)
                proxy = WebKit.NetworkProxySettings.new(DEAD_PROXY, None)
                session.set_proxy_settings(WebKit.NetworkProxyMode.CUSTOM, proxy)
            case Remote.ALLOWED:
                session.set_proxy_settings(WebKit.NetworkProxyMode.DEFAULT, None)

    def assign(self, view: WebKit.WebView, message: Message) -> None:
        """Show `message` in `view` from its next `load`, as `message.remote` says."""
        self._messages[view.get_page_id()] = message
        self.set_remote(view, message.remote)

    def load(self, view: WebKit.WebView) -> None:
        self._messages[view.get_page_id()].loaded = False
        view.load_uri(MESSAGE_URL)

    def forget(self, view: WebKit.WebView) -> None:
        self._messages.pop(view.get_page_id(), None)

    def message(self, view: WebKit.WebView) -> Message:
        return self._messages[view.get_page_id()]

    def _serve(self, request: WebKit.URISchemeRequest) -> None:
        view = request.get_web_view()
        message = self._messages.get(view.get_page_id()) if view else None
        uri = request.get_uri()
        if message is None:
            return _fail(request, "no message")
        if uri == MESSAGE_URL:
            csp = BLOCKED_CSP if message.remote == Remote.BLOCKED else ALLOWED_CSP
            body = message.html.encode()
            return _respond(request, "text/html; charset=utf-8", body, csp)
        if uri.startswith("cid:"):
            part = message.parts.get(unquote(uri.removeprefix("cid:")))
            if part is None:
                return _fail(request, "no such part")
            return _respond(request, part.mime_type, part.data, None)
        return _fail(request, "not served")

    def _decide(self, view, decision, kind, on_link) -> bool:
        if kind == WebKit.PolicyDecisionType.RESPONSE:
            decision.use()
            return True
        message = self._messages.get(view.get_page_id())
        action = decision.get_navigation_action()
        uri = action.get_request().get_uri()
        # Only the first load of the message; frames can't load (the CSP).
        first = kind == WebKit.PolicyDecisionType.NAVIGATION_ACTION
        if message and not message.loaded and first and uri == MESSAGE_URL:
            message.loaded = True
            decision.use()
            return True
        if action.get_navigation_type() == WebKit.NavigationType.LINK_CLICKED:
            if uri.lower().startswith(LINK_SCHEMES):
                on_link(uri)
        elif message:
            message.refused.append(uri)
        decision.ignore()
        return True


def _respond(request, mime_type: str, body: bytes, csp: str | None) -> None:
    stream = Gio.MemoryInputStream.new_from_bytes(GLib.Bytes.new(body))
    response = WebKit.URISchemeResponse.new(stream, len(body))
    response.set_content_type(mime_type)
    if csp is not None:
        headers = Soup.MessageHeaders.new(Soup.MessageHeadersType.RESPONSE)
        headers.append("Content-Security-Policy", csp)
        headers.append("Content-Type", mime_type)
        response.set_http_headers(headers)
    request.finish_with_response(response)


def _fail(request, why: str) -> None:
    request.finish_error(
        GLib.Error.new_literal(Gio.io_error_quark(), why, Gio.IOErrorEnum.NOT_FOUND)
    )


def _compile_filter(directory: Path) -> WebKit.UserContentFilter:
    """The block rules, compiled into a store at `directory` (WebKit keeps the
    compiled form there). Waits for it: nothing is shown without it."""
    directory.mkdir(parents=True, exist_ok=True)
    store = WebKit.UserContentFilterStore.new(str(directory))
    result: list[WebKit.UserContentFilter | GLib.Error] = []

    def saved(store, outcome) -> None:
        try:
            result.append(store.save_finish(outcome))
        except GLib.Error as e:
            result.append(e)

    store.save("block-network", GLib.Bytes.new(BLOCK_RULES.encode()), None, saved)
    context = GLib.MainContext.default()
    while not result:
        context.iteration(True)
    match result[0]:
        case GLib.Error() as e:
            raise RuntimeError(f"the content filter didn't compile: {e.message}")
        case compiled:
            return compiled
