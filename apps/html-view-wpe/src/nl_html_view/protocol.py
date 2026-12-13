"""The helper's side of crates/html-view/PROTOCOL.md: JSON lines in, JSON
lines out. No engine here, so it's tested on its own."""

import base64
import binascii
import json
from dataclasses import dataclass
from enum import StrEnum

PROTOCOL = 1


class Remote(StrEnum):
    BLOCKED = "blocked"
    ALLOWED = "allowed"


@dataclass(frozen=True)
class Part:
    content_id: str
    mime_type: str
    data: bytes


@dataclass(frozen=True)
class Window:
    title: str


@dataclass(frozen=True)
class Snapshot:
    width: int
    scale: float


type Mode = Window | Snapshot


@dataclass(frozen=True)
class Show:
    html: str
    parts: tuple[Part, ...]
    remote: Remote
    mode: Mode


@dataclass(frozen=True)
class SetRemote:
    remote: Remote


@dataclass(frozen=True)
class Resize:
    width: int


@dataclass(frozen=True)
class Close:
    pass


type Request = Show | SetRemote | Resize | Close


class RequestError(ValueError):
    """A line that isn't a request: the helper says so and goes on."""


def _field[T](message: dict, name: str, kind: type[T]) -> T:
    value = message.get(name)
    # JSON numbers: an int is a float too, but a bool is never a number.
    if kind is float and isinstance(value, int) and not isinstance(value, bool):
        value = float(value)
    if not isinstance(value, kind) or isinstance(value, bool) != (kind is bool):
        raise RequestError(f"{name}: expected {kind.__name__}")
    return value


def _remote(message: dict) -> Remote:
    try:
        return Remote(_field(message, "remote", str))
    except ValueError as e:
        raise RequestError(f"remote: {e}") from e


def _part(part: object) -> Part:
    if not isinstance(part, dict):
        raise RequestError("parts: expected objects")
    try:
        data = base64.b64decode(_field(part, "data", str), validate=True)
    except binascii.Error as e:
        raise RequestError(f"parts: data: {e}") from e
    return Part(_field(part, "content_id", str), _field(part, "mime_type", str), data)


def _mode(mode: object) -> Mode:
    if not isinstance(mode, dict):
        raise RequestError("mode: expected an object")
    match _field(mode, "kind", str):
        case "window":
            return Window(_field(mode, "title", str))
        case "snapshot":
            width = _field(mode, "width", int)
            scale = _field(mode, "scale", float)
            if width < 1 or not 0 < scale <= 8:
                raise RequestError("mode: width at least 1, scale above 0 and at most 8")
            return Snapshot(width, scale)
        case other:
            raise RequestError(f"mode: no mode {other}")


def parse(line: bytes | str) -> Request:
    try:
        message = json.loads(line)
    except json.JSONDecodeError as e:
        raise RequestError(f"not JSON: {e}") from e
    if not isinstance(message, dict):
        raise RequestError("expected an object")
    match _field(message, "type", str):
        case "show":
            parts = _field(message, "parts", list)
            return Show(
                html=_field(message, "html", str),
                parts=tuple(_part(p) for p in parts),
                remote=_remote(message),
                mode=_mode(message.get("mode")),
            )
        case "remote":
            return SetRemote(_remote(message))
        case "resize":
            width = _field(message, "width", int)
            if width < 1:
                raise RequestError("width: at least 1")
            return Resize(width)
        case "close":
            return Close()
        case other:
            raise RequestError(f"no request {other}")


def _line(message: dict) -> bytes:
    return json.dumps(message, separators=(",", ":")).encode() + b"\n"


def hello(modes: list[str]) -> bytes:
    return _line({"type": "hello", "protocol": PROTOCOL, "modes": modes})


def snapshot(png: bytes, width: int, height: int) -> bytes:
    data = base64.b64encode(png).decode()
    return _line({"type": "snapshot", "png": data, "width": width, "height": height})


def link(url: str) -> bytes:
    return _line({"type": "link", "url": url})


def closed() -> bytes:
    return _line({"type": "closed"})


def error(message: str) -> bytes:
    return _line({"type": "error", "message": message})
