"""PNG from WebKit's pixels, with the standard library only."""

import struct
import zlib

# zlib's level: a snapshot is sent once, over a pipe; speed matters more.
LEVEL = 3


def _chunk(kind: bytes, data: bytes) -> bytes:
    body = kind + data
    return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))


def from_bgra(pixels: bytes, width: int, height: int, stride: int) -> bytes:
    """An opaque RGB PNG from 32-bit pixels in memory order B, G, R, A
    (Cairo's ARGB32 on a little-endian machine), `stride` bytes a row."""
    rows = bytearray()
    for y in range(height):
        row = pixels[y * stride : y * stride + width * 4]
        rgb = bytearray(width * 3)
        rgb[0::3] = row[2::4]
        rgb[1::3] = row[1::4]
        rgb[2::3] = row[0::4]
        rows += b"\x00" + rgb
    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + _chunk(b"IHDR", header)
        + _chunk(b"IDAT", zlib.compress(bytes(rows), LEVEL))
        + _chunk(b"IEND", b"")
    )
