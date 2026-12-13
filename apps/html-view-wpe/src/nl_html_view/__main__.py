"""`nl-html-view`: the protocol on stdin and stdout; `nl-html-view snapshot
...`: one snapshot from the command line."""

import sys


def main(argv: list[str]) -> int:
    match argv:
        case []:
            from .session import run

            return run()
        case ["snapshot", *rest]:
            from .cli import snapshot

            return snapshot(rest)
        case _:
            print(
                "usage: nl-html-view [snapshot --width N [--scale S] [--allow-remote]]",
                file=sys.stderr,
            )
            return 2


sys.exit(main(sys.argv[1:]))
