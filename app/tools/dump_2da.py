"""Research helper: print a binary 2DA ("2DA V2.b") table from the game's archives (read-only).

Usage: python -I dump_2da.py <game folder> <resref> [filter-text]
"""

import struct
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from dump_gui import read_bif, read_key  # noqa: E402  (same folder helper)

RESTYPE_2DA = 2017


def parse_2da(d: bytes):
    """Return (columns, rows) where rows are (label, [cells])."""
    assert d[:8] == b"2DA V2.b", d[:8]
    p = 9  # header + newline
    end = d.index(b"\0", p)
    cols = d[p:end].decode("latin-1").split("\t")[:-1]
    p = end + 1
    nrows = struct.unpack_from("<I", d, p)[0]
    p += 4
    labels = []
    for _ in range(nrows):
        e = d.index(b"\t", p)
        labels.append(d[p:e].decode("latin-1"))
        p = e + 1
    ncells = nrows * len(cols)
    offs = struct.unpack_from(f"<{ncells}H", d, p)
    p += ncells * 2
    p += 2  # data size
    rows = []
    for r in range(nrows):
        cells = []
        for c in range(len(cols)):
            o = p + offs[r * len(cols) + c]
            e = d.index(b"\0", o)
            cells.append(d[o:e].decode("latin-1"))
        rows.append((labels[r], cells))
    return cols, rows


def main():
    game = Path(sys.argv[1])
    name = sys.argv[2].lower()
    flt = sys.argv[3].lower() if len(sys.argv) > 3 else None
    key = read_key(game)
    hit = key.get((name, RESTYPE_2DA))
    if not hit:
        print("not found")
        return
    cols, rows = parse_2da(read_bif(*hit))
    print("label\t" + "\t".join(cols))
    for label, cells in rows:
        line = label + "\t" + "\t".join(cells)
        if flt is None or flt in line.lower():
            print(line)


if __name__ == "__main__":
    main()
