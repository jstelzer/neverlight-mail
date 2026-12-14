"""The helper itself, run as a client runs it: the launcher, over its pipes
(the macOS helper's HTMLViewHelperTests, on WPE). Needs WPE WebKit 2.0."""

import base64
import json
import os
import queue
import socket
import subprocess
import sys
import threading
import time
import unittest
from pathlib import Path

from . import corpus
from .pngread import Image, read

LAUNCHER = Path(__file__).resolve().parent.parent / "nl-html-view"
# A one-pixel PNG, pure red (RGB, no alpha).
RED_PIXEL = base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVQI12P4z8AAAAMBAQAY3Y2wAAAAAElFTkSuQmCC"
)
# The longest wait for one event, in seconds.
WAIT = 30


class Helper:
    """The helper as a child process, one JSON line at a time."""

    def __init__(self, env: dict[str, str] | None = None) -> None:
        self.process = subprocess.Popen(
            [str(LAUNCHER)],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=sys.stderr,
            env=env,
        )
        self.lines: queue.Queue[bytes] = queue.Queue()
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self) -> None:
        assert self.process.stdout is not None
        for line in self.process.stdout:
            self.lines.put(line)
        self.lines.put(b"")

    def send(self, message: dict) -> None:
        assert self.process.stdin is not None
        self.process.stdin.write(json.dumps(message).encode() + b"\n")
        self.process.stdin.flush()

    def next(self) -> dict:
        line = self.lines.get(timeout=WAIT)
        if not line:
            raise AssertionError("the helper ended")
        return json.loads(line)

    def stop(self) -> int:
        if self.process.stdin:
            self.process.stdin.close()
        code = self.process.wait(timeout=WAIT)
        if self.process.stdout:
            self.process.stdout.close()
        return code


class LoadWatcher:
    """A server on loopback that records what each connection asks for and
    refuses it: nothing a message asks for is served. A plain-HTTP request
    is recorded as its method and path, a TLS handshake (an upgraded
    request: its path is encrypted) as `TLS`. With `answer` off it never
    answers: a host that takes a connection and hangs."""

    def __init__(self, answer: bool = True) -> None:
        self.answer = answer
        self.server = socket.create_server(("127.0.0.1", 0))
        self.port = self.server.getsockname()[1]
        self.seen: list[str] = []
        threading.Thread(target=self._serve, daemon=True).start()

    def _serve(self) -> None:
        while True:
            try:
                connection, _ = self.server.accept()
            except OSError:
                return
            # Each on its own: one that never sends must not hold the rest.
            threading.Thread(target=self._handle, args=(connection,), daemon=True).start()

    def _handle(self, connection: socket.socket) -> None:
        with connection:
            if not self.answer:
                time.sleep(WAIT)
                return
            connection.settimeout(5)
            try:
                data = connection.recv(65536)
            except OSError:
                data = b""
            if data.startswith(b"\x16\x03"):
                self.seen.append("TLS")
                return
            first = data.split(b"\r\n", 1)[0].decode(errors="replace")
            self.seen.append(" ".join(first.split(" ")[:2]) or "(a connection, no request)")
            connection.sendall(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n")

    def stop(self) -> None:
        self.server.close()


class HelperTests(unittest.TestCase):
    def setUp(self) -> None:
        self.helper = Helper()
        hello = self.helper.next()
        self.assertEqual(hello["type"], "hello")
        self.assertEqual(hello["protocol"], 1)
        self.modes = hello["modes"]

    def tearDown(self) -> None:
        self.assertEqual(self.helper.stop(), 0)

    def show(
        self, html: str, parts: list[dict] | None = None, remote: str = "blocked", scale=2.0
    ) -> None:
        self.helper.send(
            {
                "type": "show",
                "html": html,
                "parts": parts or [],
                "remote": remote,
                "mode": {"kind": "snapshot", "width": 300, "scale": scale},
            }
        )

    def page(self) -> tuple[dict, Image]:
        event = self.helper.next()
        self.assertEqual(event["type"], "snapshot", event)
        image = read(base64.b64decode(event["png"]))
        self.assertEqual((image.width, image.height), (event["width"], event["height"]))
        return event, image

    def snapshot(self, html: str, **kwargs) -> tuple[dict, Image]:
        self.show(html, **kwargs)
        return self.page()

    def assert_red(self, image: Image, x: int, y: int) -> None:
        r, g, b = image.pixel(x, y)
        self.assertGreater(r, 230, (r, g, b))
        self.assertLess(g, 77, (r, g, b))
        self.assertLess(b, 77, (r, g, b))

    def test_hello_offers_snapshots_everywhere(self) -> None:
        self.assertIn("snapshot", self.modes)
        if not os.environ.get("WAYLAND_DISPLAY"):
            self.assertNotIn("window", self.modes)

    def test_a_snapshot_is_the_whole_page_at_its_scale(self) -> None:
        _, image = self.snapshot("<body style='margin:0'><div style='height:1200px'></div></body>")
        self.assertEqual((image.width, image.height), (600, 2400))

    def test_a_short_message_is_short(self) -> None:
        _, image = self.snapshot(
            "<body style='margin:0'><div style='height:40px'></div></body>", scale=1
        )
        self.assertEqual(image.height, 40)

    def test_inline_parts_are_drawn(self) -> None:
        html = (
            "<body style='margin:0'><img src='cid:red@x' "
            "style='display:block;width:100px;height:100px'></body>"
        )
        parts = [
            {
                "content_id": "red@x",
                "mime_type": "image/png",
                "data": base64.b64encode(RED_PIXEL).decode(),
            }
        ]
        _, image = self.snapshot(html, parts=parts, scale=1)
        self.assert_red(image, 50, 50)

    def test_a_lazy_image_far_down_is_drawn(self) -> None:
        html = (
            "<body style='margin:0'><div style='height:2000px'></div>"
            "<img loading='lazy' src='cid:red@x' "
            "style='display:block;width:100px;height:100px'></body>"
        )
        parts = [
            {
                "content_id": "red@x",
                "mime_type": "image/png",
                "data": base64.b64encode(RED_PIXEL).decode(),
            }
        ]
        _, image = self.snapshot(html, parts=parts, scale=1)
        self.assertEqual(image.height, 2100)
        self.assert_red(image, 50, 2050)

    def test_scripts_dont_run(self) -> None:
        html = (
            "<body style='margin:0'><div id='x' style='width:100px;height:100px'></div>"
            "<script>document.getElementById('x').style.background = 'red'</script>"
            "<img src='cid:missing' onerror=\"document.body.style.background = 'red'\"></body>"
        )
        _, image = self.snapshot(html, scale=1)
        self.assertEqual(image.pixel(50, 50), (255, 255, 255))

    def test_blocked_makes_no_request(self) -> None:
        """The leak test: a hostile message aimed at a loopback watcher (where
        the filter and the CSP must hold on their own: no proxy covers
        loopback), blocked."""
        watcher = LoadWatcher()
        try:
            self.snapshot(corpus.hostile(f"http://127.0.0.1:{watcher.port}"))
            # Past the meta refresh's second.
            time.sleep(1.5)
            self.assertEqual(watcher.seen, [])
        finally:
            watcher.stop()

    def test_allowed_reaches_the_watcher_over_https_only(self) -> None:
        """The control: allowed, the same message reaches it, and every
        plain-HTTP URL in it is asked for over HTTPS (#202)."""
        watcher = LoadWatcher()
        try:
            self.snapshot(corpus.hostile(f"http://127.0.0.1:{watcher.port}"), remote="allowed")
            time.sleep(1.5)
            self.assertIn("TLS", watcher.seen)
            # Nothing in the clear: handshakes, and preconnects that sent nothing.
            self.assertLessEqual(
                set(watcher.seen), {"TLS", "(a connection, no request)"}, watcher.seen
            )
        finally:
            watcher.stop()

    def test_allowed_still_loads_no_script_frame_or_object(self) -> None:
        """Allowed is remote images, media, styles and fonts: scripts (and a
        script's image), frames and objects reach nothing."""
        watcher = LoadWatcher()
        try:
            self.snapshot(corpus.no_images(f"http://127.0.0.1:{watcher.port}"), remote="allowed")
            time.sleep(1.5)
            self.assertEqual(watcher.seen, [])
        finally:
            watcher.stop()

    def test_a_host_that_never_answers_doesnt_hold_the_snapshot(self) -> None:
        """Allowed: an image whose host takes the connection and never
        answers. The page is drawn anyway, after the load's deadline."""
        watcher = LoadWatcher(answer=False)
        try:
            started = time.monotonic()
            self.snapshot(
                f"<p>x</p><img src='http://127.0.0.1:{watcher.port}/img' width=10 height=10>",
                remote="allowed",
            )
            self.assertLess(time.monotonic() - started, WAIT)
        finally:
            watcher.stop()

    def test_resize_and_remote_render_again(self) -> None:
        self.snapshot("<body style='margin:0'><div style='height:100px'></div></body>", scale=1)
        self.helper.send({"type": "resize", "width": 500})
        event, _ = self.page()
        self.assertEqual(event["width"], 500)
        self.helper.send({"type": "remote", "remote": "allowed"})
        event, _ = self.page()
        self.assertEqual(event["width"], 500)

    def test_a_bad_request_is_an_error_and_the_helper_goes_on(self) -> None:
        self.helper.send({"type": "launch_missiles"})
        self.assertEqual(self.helper.next()["type"], "error")
        self.helper.send({"type": "remote", "remote": "allowed"})
        self.assertEqual(self.helper.next()["type"], "error")
        _, image = self.snapshot("<p>still here</p>", scale=1)
        self.assertEqual(image.width, 300)


class CloseTests(unittest.TestCase):
    def test_close_ends_the_helper_with_its_input_still_open(self) -> None:
        helper = Helper()
        self.assertEqual(helper.next()["type"], "hello")
        helper.send({"type": "close"})
        self.assertEqual(helper.process.wait(timeout=WAIT), 0)
        helper.stop()


class CommandLineTests(unittest.TestCase):
    def test_the_command_line_writes_a_png(self) -> None:
        done = subprocess.run(
            [str(LAUNCHER), "snapshot", "--width", "320", "--scale", "2"],
            input=b"<body style='margin:0'><div style='height:50px'></div></body>",
            capture_output=True,
            timeout=WAIT,
            check=True,
        )
        image = read(done.stdout)
        self.assertEqual((image.width, image.height), (640, 100))

    def test_bad_arguments_are_refused(self) -> None:
        done = subprocess.run(
            [str(LAUNCHER), "snapshot", "--width", "0"], capture_output=True, timeout=WAIT
        )
        self.assertNotEqual(done.returncode, 0)
        self.assertEqual(done.stdout, b"")


if __name__ == "__main__":
    unittest.main()
