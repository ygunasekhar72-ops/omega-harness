"""Generates an .ico for the OMEGA desktop shell (pure stdlib, no PIL).

Draws the app's ring-and-dot mark: warm background, bronze ring, inner dot.
Every size is stored as a PNG entry inside the ICO container.
"""
import math
import struct
import zlib
from pathlib import Path

BG = (247, 246, 242)
RING = (139, 94, 60)
DOT = (139, 94, 60)
SIZES = (16, 24, 32, 48, 64, 128, 256)


def render(size: int) -> bytes:
    cx = cy = (size - 1) / 2.0
    outer = size * 0.40
    inner = size * 0.30
    dot = size * 0.115
    px = bytearray()
    for y in range(size):
        px.append(0)  # PNG filter type 0 for this scanline
        for x in range(size):
            d = math.hypot(x - cx, y - cy)
            # anti-aliased coverage for ring and dot
            ring = _cover(d, inner, outer)
            core = _cover(d, 0.0, dot)
            col = _blend(BG, RING, max(ring, core))
            px.extend(col)
    raw = bytes(px)
    return _png(size, size, raw)


def _cover(d: float, lo: float, hi: float) -> float:
    """1 inside the band, fading over ~1px at each edge."""
    if d < lo:
        return 0.0
    return max(0.0, min(1.0, hi - d + 0.5))


def _blend(base, over, a: float):
    return tuple(
        int(round(base[i] * (1 - a) + over[i] * a)) for i in range(3)
    ) + (255,)


def _png(w: int, h: int, raw: bytes) -> bytes:
    def chunk(tag: bytes, data: bytes) -> bytes:
        return (struct.pack(">I", len(data)) + tag + data
                + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF))

    ihdr = struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0)  # 8-bit RGBA
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr)
            + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def main() -> None:
    images = [(s, render(s)) for s in SIZES]
    header = struct.pack("<HHH", 0, 1, len(images))
    offset = 6 + 16 * len(images)
    entries, blobs = b"", b""
    for size, data in images:
        dim = 0 if size >= 256 else size
        entries += struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32,
                               len(data), offset)
        blobs += data
        offset += len(data)
    out = Path("desktop/OmegaDesktop/omega.ico")
    out.write_bytes(header + entries + blobs)
    print("ICON", out, out.stat().st_size, "bytes,", len(images), "sizes")


if __name__ == "__main__":
    main()
