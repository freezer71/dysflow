#!/usr/bin/env python3
"""Assemble une icône Windows (.ico) à partir de PNG carrés.

    python3 -I scripts/ico.py sortie.ico 16.png 20.png … 256.png

Chaque PNG entre tel quel (Windows Vista et suivants lisent les entrées
PNG), dans l'ordre donné ; sa taille vient de son en-tête IHDR. Appelé par
scripts/logo.sh.
"""

import struct
import sys


def side(png: bytes) -> int:
    if png[:8] != b"\x89PNG\r\n\x1a\n" or png[12:16] != b"IHDR":
        raise SystemExit("pas un PNG")
    width, height = struct.unpack(">II", png[16:24])
    if width != height or not 1 <= width <= 256:
        raise SystemExit(f"tuile de {width}×{height} : carrée, 256 au plus")
    return width


def ico(pngs: list[bytes]) -> bytes:
    head = struct.pack("<HHH", 0, 1, len(pngs))
    offset = len(head) + 16 * len(pngs)
    entries, data = b"", b""
    for png in pngs:
        n = side(png) % 256  # 256 s'écrit 0
        entries += struct.pack("<BBBBHHII", n, n, 0, 0, 1, 32, len(png), offset)
        offset += len(png)
        data += png
    return head + entries + data


def main() -> None:
    out, *inputs = sys.argv[1:]
    pngs = []
    for path in inputs:
        with open(path, "rb") as f:
            pngs.append(f.read())
    with open(out, "wb") as f:
        f.write(ico(pngs))


if __name__ == "__main__":
    main()
