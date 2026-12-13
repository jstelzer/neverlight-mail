"""The protocol, as crates/html-view/src/protocol_tests.rs pins it."""

import json
import unittest

from nl_html_view import protocol
from nl_html_view.protocol import (
    Close,
    Part,
    Remote,
    RequestError,
    Resize,
    SetRemote,
    Show,
    Snapshot,
    Window,
)


def line(message: dict) -> str:
    return json.dumps(message)


class Requests(unittest.TestCase):
    def test_a_show_in_each_mode(self) -> None:
        parts = [{"content_id": "logo@x", "mime_type": "image/png", "data": "iVBORw=="}]
        window = protocol.parse(
            line(
                {
                    "type": "show",
                    "html": "<p>Hi</p>",
                    "parts": parts,
                    "remote": "blocked",
                    "mode": {"kind": "window", "title": "Sale"},
                }
            )
        )
        self.assertEqual(
            window,
            Show(
                "<p>Hi</p>",
                (Part("logo@x", "image/png", b"\x89PNG"),),
                Remote.BLOCKED,
                Window("Sale"),
            ),
        )
        snapshot = protocol.parse(
            line(
                {
                    "type": "show",
                    "html": "",
                    "parts": [],
                    "remote": "allowed",
                    "mode": {"kind": "snapshot", "width": 800, "scale": 2.0},
                }
            )
        )
        self.assertEqual(snapshot, Show("", (), Remote.ALLOWED, Snapshot(800, 2.0)))

    def test_a_whole_number_scale_reads(self) -> None:
        shown = protocol.parse(
            line(
                {
                    "type": "show",
                    "html": "",
                    "parts": [],
                    "remote": "blocked",
                    "mode": {"kind": "snapshot", "width": 800, "scale": 2},
                }
            )
        )
        self.assertEqual(shown.mode, Snapshot(800, 2.0))

    def test_the_other_requests(self) -> None:
        self.assertEqual(
            protocol.parse(line({"type": "remote", "remote": "allowed"})),
            SetRemote(Remote.ALLOWED),
        )
        self.assertEqual(protocol.parse(line({"type": "resize", "width": 640})), Resize(640))
        self.assertEqual(protocol.parse(line({"type": "close"})), Close())

    def test_bad_requests_are_refused_with_a_reason(self) -> None:
        bad = [
            "not json",
            "[]",
            line({"type": "launch_missiles"}),
            line({"type": "resize", "width": 0}),
            line({"type": "resize", "width": True}),
            line({"type": "resize", "width": "640"}),
            line({"type": "remote", "remote": "sometimes"}),
            line({"type": "show", "html": "", "parts": [], "remote": "blocked", "mode": {}}),
            line(
                {
                    "type": "show",
                    "html": "",
                    "parts": [{"content_id": "x", "mime_type": "image/png", "data": "@@"}],
                    "remote": "blocked",
                    "mode": {"kind": "window", "title": ""},
                }
            ),
            line(
                {
                    "type": "show",
                    "html": "",
                    "parts": [],
                    "remote": "blocked",
                    "mode": {"kind": "snapshot", "width": 800, "scale": 0},
                }
            ),
        ]
        for text in bad:
            with self.subTest(text=text), self.assertRaises(RequestError):
                protocol.parse(text)


class Events(unittest.TestCase):
    def read(self, data: bytes) -> dict:
        self.assertTrue(data.endswith(b"\n"))
        self.assertEqual(data.count(b"\n"), 1)
        return json.loads(data)

    def test_what_the_helper_sends(self) -> None:
        self.assertEqual(
            self.read(protocol.hello(["window", "snapshot"])),
            {"type": "hello", "protocol": 1, "modes": ["window", "snapshot"]},
        )
        self.assertEqual(
            self.read(protocol.snapshot(b"\x89PNG", 1600, 9000)),
            {"type": "snapshot", "png": "iVBORw==", "width": 1600, "height": 9000},
        )
        self.assertEqual(
            self.read(protocol.link("https://shop.example/sale")),
            {"type": "link", "url": "https://shop.example/sale"},
        )
        self.assertEqual(self.read(protocol.closed()), {"type": "closed"})
        self.assertEqual(
            self.read(protocol.error("no display")), {"type": "error", "message": "no display"}
        )


if __name__ == "__main__":
    unittest.main()
