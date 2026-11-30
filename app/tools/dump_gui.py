"""Research helper: dump the control rectangles of KotOR .gui layouts (read-only).

Reads chitin.key to find a resource by name, pulls its bytes out of the BIF archive, parses the
GFF ("GUI V3.2") structure and prints every control's TAG and EXTENT (LEFT, TOP, WIDTH, HEIGHT).
Used to learn how the HUD layouts (mipc28x6 ... mipc216x12) are laid out; never writes to the game.

Usage: python -I dump_gui.py <game folder> <resref> [<resref> ...]
"""

import struct
import sys
from pathlib import Path

GUI_TYPE = 2047  # restype of .gui in KEY/BIF tables


def read_key(game: Path):
    """Return {(resref_lower, restype): (bif_path, index)} from chitin.key."""
    data = (game / "chitin.key").read_bytes()
    bif_count, key_count, file_off, key_off = struct.unpack_from("<IIII", data, 8)
    bifs = []
    for i in range(bif_count):
        _size, name_off, name_len, _drives = struct.unpack_from("<IIHH", data, file_off + i * 12)
        name = data[name_off:name_off + name_len].split(b"\0")[0].decode().replace("\\", "/")
        bifs.append(game / name)
    table = {}
    for i in range(key_count):
        resref, restype, resid = struct.unpack_from("<16sHI", data, key_off + i * 22)
        table[(resref.split(b"\0")[0].decode().lower(), restype)] = (bifs[resid >> 20], resid & 0xFFFFF)
    return table


def read_bif(path: Path, index: int) -> bytes:
    """Return the bytes of variable resource number `index` inside a BIFF V1 archive."""
    with open(path, "rb") as f:
        head = f.read(20)
        _sig, var_count, _fixed, var_off = struct.unpack("<8sIII", head)
        f.seek(var_off)
        table = f.read(var_count * 16)
        for i in range(var_count):
            rid, off, size, _t = struct.unpack_from("<IIII", table, i * 16)
            if rid & 0xFFFFF == index:
                f.seek(off)
                return f.read(size)
    raise KeyError(index)


class Gff:
    """Minimal GFF V3.2 reader: structs, fields, labels; enough for GUI files."""

    def __init__(self, data: bytes):
        self.d = data
        h = struct.unpack_from("<8s12I", data, 0)
        (_, self.s_off, self.s_cnt, self.f_off, self.f_cnt, self.l_off, self.l_cnt,
         self.fd_off, self.fd_len, self.fi_off, self.fi_len, self.li_off, self.li_len) = h

    def label(self, i):
        return self.d[self.l_off + i * 16:self.l_off + i * 16 + 16].split(b"\0")[0].decode()

    def struct_fields(self, si):
        _stype, idx, count = struct.unpack_from("<III", self.d, self.s_off + si * 12)
        if count == 1:
            return [idx]
        return list(struct.unpack_from(f"<{count}I", self.d, self.fi_off + idx))

    def field(self, fi):
        ftype, lab, val = struct.unpack_from("<III", self.d, self.f_off + fi * 12)
        name = self.label(lab)
        if ftype in (0, 1, 2, 3, 4, 5):
            v = struct.unpack("<i", struct.pack("<I", val))[0] if ftype in (3, 5) else val
            if ftype == 3:
                v = struct.unpack("<h", struct.pack("<H", val & 0xFFFF))[0]
        elif ftype == 8:
            v = struct.unpack("<f", struct.pack("<I", val))[0]
        elif ftype == 10:  # CExoString
            n = struct.unpack_from("<I", self.d, self.fd_off + val)[0]
            v = self.d[self.fd_off + val + 4:self.fd_off + val + 4 + n].decode("latin-1")
        elif ftype == 11:  # ResRef
            n = self.d[self.fd_off + val]
            v = self.d[self.fd_off + val + 1:self.fd_off + val + 1 + n].decode("latin-1")
        elif ftype == 14:
            v = ("struct", val)
        elif ftype == 15:
            n = struct.unpack_from("<I", self.d, self.li_off + val)[0]
            v = ("list", list(struct.unpack_from(f"<{n}I", self.d, self.li_off + val + 4)))
        else:
            v = ("type", ftype)
        return name, v

    def obj(self, si):
        out = {}
        for fi in self.struct_fields(si):
            k, v = self.field(fi)
            out[k] = v
        return out


def dump(g: Gff, si: int, depth=0):
    o = g.obj(si)
    ext = o.get("EXTENT")
    rect = ""
    if isinstance(ext, tuple) and ext[0] == "struct":
        e = g.obj(ext[1])
        rect = f"x={e.get('LEFT')} y={e.get('TOP')} w={e.get('WIDTH')} h={e.get('HEIGHT')}"
    print("  " * depth + f"{o.get('TAG', '?')} [type {o.get('CONTROLTYPE', '-')}] {rect}")
    ctl = o.get("CONTROLS")
    if isinstance(ctl, tuple) and ctl[0] == "list":
        for c in ctl[1]:
            dump(g, c, depth + 1)


def main():
    game = Path(sys.argv[1])
    key = read_key(game)
    for name in sys.argv[2:]:
        hit = key.get((name.lower(), GUI_TYPE))
        if not hit:
            print(f"== {name}: not in chitin.key")
            continue
        data = read_bif(*hit)
        print(f"== {name} ({len(data)} bytes, {hit[0].name})")
        dump(Gff(data), 0)


if __name__ == "__main__":
    main()
