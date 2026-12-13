"""`nl-html-view snapshot --width N [--scale S] [--allow-remote] < message.html
> page.png`: snapshot mode without a client."""

import argparse
import sys

from .protocol import Remote
from .session import cache_dir
from .snapshot import Render, Rendered
from .view import Engine, Message
from .wpe import GLib, Headless


def snapshot(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(prog="nl-html-view snapshot")
    parser.add_argument("--width", type=int, required=True, help="CSS pixels")
    parser.add_argument("--scale", type=float, default=1.0, help="device pixels per CSS pixel")
    parser.add_argument("--allow-remote", action="store_true", help="load remote content")
    args = parser.parse_args(argv)
    if args.width < 1 or not 0 < args.scale <= 8:
        parser.error("--width at least 1, --scale above 0 and at most 8")
    html = sys.stdin.buffer.read().decode("utf-8", errors="replace")
    remote = Remote.ALLOWED if args.allow_remote else Remote.BLOCKED
    loop = GLib.MainLoop()
    result: list[Rendered | str] = []

    def done(outcome: Rendered | str) -> None:
        result.append(outcome)
        loop.quit()

    engine = Engine(cache_dir() / "filters")
    message = Message(html, {}, remote)
    render = Render(
        engine,
        Headless.DisplayHeadless.new(),
        message,
        args.width,
        args.scale,
        lambda _url: None,
        done,
    )
    loop.run()
    del render
    match result:
        case [Rendered(png=png)]:
            sys.stdout.buffer.write(png)
            return 0
        case [str(why)]:
            print(f"nl-html-view: {why}", file=sys.stderr)
            return 1
        case _:
            return 1
