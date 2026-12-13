#!/usr/bin/env python3
"""Spike (#36): show one email's original HTML in WPE WebKit 2.0, with
remote content blocked by independent layers.

    nl_html_view.py MESSAGE.html [--parts DIR] [--remote blocked|allowed]
                    [--layers filter,csp,proxy] [--headless --snapshot OUT.png]

The HTML is loaded from a string (no file URL). `cid:` URLs are served from
DIR (a file named by the Content-ID, its type from its extension). Link
clicks are not followed: each is printed to stdout as a JSON line, for the
mail client to open in the browser. Every subresource WebKit starts is
logged to stderr.

Layers for `blocked` (all by default; each can be tested alone):
  filter  a WebKit content blocker: every URL except data:, cid:, about:
  csp     a default Content-Security-Policy with the same allowance
  proxy   an ephemeral network session sent through a dead proxy
Run the whole thing under `unshare -rn` for a fourth: no network at all.
"""

import argparse
import json
import mimetypes
import os
import struct
import sys
import tempfile
import zlib

import gi

gi.require_version("WPEWebKit", "2.0")
gi.require_version("WPEPlatform", "2.0")
from gi.repository import Gio, GLib, WPEPlatform, WPEWebKit  # noqa: E402

ALLOWED_SCHEMES = ("data:", "cid:", "about:")

# Content blocker rules: block everything, then let our own schemes through.
FILTER_RULES = [
    {"trigger": {"url-filter": ".*"}, "action": {"type": "block"}},
]+[
    # The content blocker's regexes have no alternation: one rule per scheme.
    {"trigger": {"url-filter": f"^{scheme}:"}, "action": {"type": "ignore-previous-rules"}}
    for scheme in ("data", "cid", "about")
]

CSP = (
    "default-src 'none'; img-src data: cid:; style-src 'unsafe-inline' data: cid:; "
    "font-src data: cid:; media-src data: cid:; form-action 'none'; base-uri 'none'"
)

# A port nothing listens on (discard), so a load through the proxy fails.
DEAD_PROXY = "http://127.0.0.1:9"


def log(*args):
    print("[nl-html-view]", *args, file=sys.stderr, flush=True)


def emit(event, **fields):
    print(json.dumps({"event": event, **fields}), flush=True)


def settings_for(remote):
    s = WPEWebKit.Settings()
    s.set_enable_javascript(False)
    s.set_enable_javascript_markup(False)
    s.set_javascript_can_open_windows_automatically(False)
    s.set_javascript_can_access_clipboard(False)
    # Hyperlink auditing (<a ping>) and DNS prefetching settings are
    # deprecated no-ops in 2.54: the content filter and CSP must cover them.
    s.set_enable_html5_local_storage(False)
    s.set_enable_page_cache(False)
    s.set_enable_webgl(False)
    s.set_enable_webrtc(False)
    s.set_enable_media(False)
    s.set_enable_media_stream(False)
    s.set_enable_mediasource(False)
    s.set_enable_encrypted_media(False)
    s.set_allow_file_access_from_file_urls(False)
    s.set_allow_universal_access_from_file_urls(False)
    s.set_disable_web_security(False)
    # data: and cid: images; with remote blocked, nothing else can load anyway.
    s.set_auto_load_images(True)
    return s


def save_filter(loop):
    """Compile the content blocker in a private temp store."""
    store_dir = tempfile.mkdtemp(prefix="nl-html-view-filters.")
    store = WPEWebKit.UserContentFilterStore.new(store_dir)
    result = {}

    def done(store, res):
        try:
            result["filter"] = store.save_finish(res)
        except GLib.Error as e:
            result["error"] = e.message
        loop.quit()

    rules = GLib.Bytes.new(json.dumps(FILTER_RULES).encode())
    store.save("nl-block-remote", rules, None, done)
    loop.run()
    if "error" in result:
        raise SystemExit(f"content filter didn't compile: {result['error']}")
    return result["filter"]


def serve_cid(parts_dir):
    def handler(request):
        cid = request.get_path()
        path = os.path.join(parts_dir, cid) if parts_dir else None
        if not path or os.path.dirname(os.path.realpath(path)) != os.path.realpath(parts_dir) \
                or not os.path.isfile(path):
            log("cid not found:", cid)
            request.finish_error(GLib.Error.new_literal(Gio.io_error_quark(), "no such part", Gio.IOErrorEnum.NOT_FOUND))
            return
        with open(path, "rb") as f:
            data = f.read()
        mime = mimetypes.guess_type(path)[0] or "application/octet-stream"
        stream = Gio.MemoryInputStream.new_from_bytes(GLib.Bytes.new(data))
        request.finish(stream, len(data), mime)

    return handler


def decide_policy(loaded):
    def handler(view, decision, kind):
        if kind == WPEWebKit.PolicyDecisionType.RESPONSE:
            decision.use()
            return True
        action = decision.get_navigation_action()
        uri = action.get_request().get_uri()
        # Our own load_html is the only navigation the view makes.
        if not loaded["started"] and uri.startswith("about:"):
            loaded["started"] = True
            decision.use()
            return True
        if action.get_navigation_type() == WPEWebKit.NavigationType.LINK_CLICKED:
            emit("link", uri=uri)
        else:
            log("navigation refused:", uri, action.get_navigation_type().value_nick)
        decision.ignore()
        return True

    return handler


def write_png(path, image):
    """WebKitImage (BGRA8888, premultiplied) to an RGB PNG."""
    w, h, stride = image.get_width(), image.get_height(), image.get_stride()
    raw = image.as_bytes().get_data()
    rows = bytearray()
    for y in range(h):
        row = raw[y * stride:y * stride + w * 4]
        rows.append(0)
        for x in range(0, w * 4, 4):
            b, g, r = row[x], row[x + 1], row[x + 2]
            rows += bytes((r, g, b))
    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
    png += chunk(b"IDAT", zlib.compress(bytes(rows), 6)) + chunk(b"IEND", b"")
    with open(path, "wb") as f:
        f.write(png)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("html")
    ap.add_argument("--parts")
    ap.add_argument("--remote", choices=["blocked", "allowed"], default="blocked")
    ap.add_argument("--layers", default="filter,csp,proxy")
    ap.add_argument("--headless", action="store_true")
    ap.add_argument("--snapshot")
    ap.add_argument("--width", type=int, default=900)
    ap.add_argument("--height", type=int, default=1000)
    ap.add_argument("--settle-ms", type=int, default=2500)
    args = ap.parse_args()
    layers = set(filter(None, args.layers.split(","))) if args.remote == "blocked" else set()

    with open(args.html, encoding="utf-8", errors="replace") as f:
        html = f.read()

    loop = GLib.MainLoop()
    if args.headless:
        gi.require_version("WPEPlatformHeadless", "2.0")
        from gi.repository import WPEPlatformHeadless
        display = WPEPlatformHeadless.DisplayHeadless.new()
    else:
        display = WPEPlatform.Display.get_default()

    context = WPEWebKit.WebContext.new()
    context.register_uri_scheme("cid", serve_cid(args.parts))

    session = WPEWebKit.NetworkSession.new_ephemeral()
    if "proxy" in layers:
        session.set_proxy_settings(WPEWebKit.NetworkProxyMode.CUSTOM,
                                   WPEWebKit.NetworkProxySettings.new(DEAD_PROXY, None))

    content = WPEWebKit.UserContentManager()
    if "filter" in layers:
        content.add_filter(save_filter(loop))

    props = dict(display=display, web_context=context, network_session=session,
                 user_content_manager=content, settings=settings_for(args.remote))
    if "csp" in layers:
        props["default_content_security_policy"] = CSP
    view = WPEWebKit.WebView(**props)
    log("remote:", args.remote, "layers:", ",".join(sorted(layers)) or "none")

    loaded = {"started": False}
    view.connect("decide-policy", decide_policy(loaded))
    view.connect("create", lambda *a: None)
    view.connect("resource-load-started",
                 lambda v, res, req: log("resource:", req.get_uri()))
    view.connect("load-failed", lambda v, ev, uri, err: log("load failed:", uri, err.message) or False)
    view.connect("web-process-terminated", lambda v, reason: (log("web process ended:", reason.value_nick), loop.quit()))

    wpe_view = view.get_wpe_view()
    toplevel = wpe_view.get_toplevel()
    if toplevel is not None:
        toplevel.resize(args.width, args.height)
        toplevel.set_title("Original message (remote content %s)" % args.remote)
    wpe_view.map()
    wpe_view.set_visible(True)
    view.connect("close", lambda *a: loop.quit())

    def snapshot():
        def done(v, res):
            try:
                write_png(args.snapshot, v.get_snapshot_finish(res))
                log("snapshot:", args.snapshot)
            except GLib.Error as e:
                log("snapshot failed:", e.message)
            loop.quit()
        view.get_snapshot(WPEWebKit.SnapshotRegion.FULL_DOCUMENT, WPEWebKit.SnapshotOptions(0), None, done)
        return False

    def on_load(v, event):
        if event == WPEWebKit.LoadEvent.FINISHED:
            emit("loaded")
            if args.headless:
                # Let late loads (lazy images, fonts, refresh) start before we stop.
                GLib.timeout_add(args.settle_ms, snapshot if args.snapshot else (lambda: loop.quit()))

    view.connect("load-changed", on_load)
    view.load_html(html, None)
    loop.run()


if __name__ == "__main__":
    main()
