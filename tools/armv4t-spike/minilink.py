#!/usr/bin/env python3
"""Hand-rolled absolute linker for ARMv4T hook code (spike for ticket 0009).

Places the SHF_ALLOC sections of one or more ELF32 ARM relocatables at a fixed
absolute address and applies relocations. Emits a flat blob (what gets written
into the osos image) and a linked ELF executable so objdump can disassemble it
at its real addresses.

Usage: minilink.py --base 0x10358000 --syms syms.json --out hook -o hook.elf in.o...
"""
import argparse, json, struct, sys

SHT_REL, SHT_SYMTAB, SHT_NOBITS = 9, 2, 8
SHF_ALLOC, SHF_EXECINSTR, SHF_WRITE = 2, 4, 1

# ARM ELF relocation numbers, verified against the objects this spike produced.
R = {0: "NONE", 2: "ABS32", 3: "REL32", 7: "THM_ABS5", 10: "THM_CALL",
     11: "THM_PC8", 14: "THM_MOVW_ABS_NC", 15: "THM_MOVT_ABS", 16: "THM_JUMP19",
     17: "THM_JUMP6", 19: "THM_JUMP24", 24: "THM_JUMP11", 25: "THM_JUMP8",
     28: "CALL", 29: "JUMP24", 38: "TARGET1", 40: "V4BX", 41: "TARGET2",
     42: "PREL31", 43: "MOVW_ABS_NC", 44: "MOVT_ABS", 45: "PREL32"}


class Obj:
    def __init__(self, data):
        self.d = data
        assert data[:4] == b"\x7fELF" and data[4] == 1 and data[5] == 1, "need ELF32 LE"
        assert struct.unpack_from("<H", data, 18)[0] == 40, "need EM_ARM"
        shoff, = struct.unpack_from("<I", data, 0x20)          # e_shoff
        shentsize, shnum, shstrndx = struct.unpack_from("<HHH", data, 0x2E)
        self.sh = []
        for i in range(shnum):
            o = shoff + i * shentsize
            name, kind, flags, addr, off, size, link, info, align, entsz = \
                struct.unpack_from("<10I", data, o)
            self.sh.append(dict(i=i, kind=kind, flags=flags, off=off, size=size,
                                link=link, info=info, align=align))
        ss = self.sh[shstrndx]
        raw = data[ss["off"]:ss["off"] + ss["size"]]

        def cstr(o):
            return raw[o:raw.index(b"\0", o)].decode()

        for s in self.sh:
            s["name"] = cstr(struct.unpack_from("<I", data, shoff + s["i"] * shentsize)[0])

    def symbols(self):
        st = next(s for s in self.sh if s["kind"] == SHT_SYMTAB)
        strtab = self.sh[st["link"]]
        out = {}
        sb = strtab
        for o in range(st["off"], st["off"] + st["size"], 16):
            nameoff, value = struct.unpack_from("<II", self.d, o)
            info = self.d[o + 12]
            shndx, = struct.unpack_from("<H", self.d, o + 14)
            nm = self.d[sb["off"] + nameoff:]
            out[(self.file, (o - st["off"]) // 16)] = (nm[:nm.index(b"\0")].decode(), value, info, shndx)
        return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--base", type=lambda x: int(x, 0), required=True)
    ap.add_argument("--syms", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("objects", nargs="+")
    a = ap.parse_args()
    firmware = {k: int(v, 0) if isinstance(v, str) else v for k, v in json.load(open(a.syms)).items()}

    objs, syms = [], {}
    for path in a.objects:
        o = Obj(open(path, "rb").read())
        o.file = path
        objs.append(o)
        syms.update(o.symbols())

    # 1. place SHF_ALLOC PROGBITS/NOBITS: text, then data, then bss
    place, cursor, layout = {}, a.base, []
    buckets = []
    for o in objs:
        for s in o.sh:
            if s["flags"] & SHF_ALLOC and s["size"] and s["kind"] in (1, SHT_NOBITS):
                buckets.append((0 if s["flags"] & SHF_EXECINSTR else
                                (2 if s["kind"] == SHT_NOBITS else 1), o, s))
    for rank, o, s in sorted(buckets, key=lambda b: (b[0], b[2]["i"])):
        align = max(s["align"], 4)
        cursor = (cursor + align - 1) // align * align
        place[(id(o), s["i"])] = cursor
        layout.append((rank, o, s, cursor))
        cursor += s["size"]
    blob = bytearray(cursor - a.base)
    for rank, o, s, at in layout:
        if s["kind"] != SHT_NOBITS:
            blob[at - a.base:at - a.base + s["size"]] = o.d[s["off"]:s["off"] + s["size"]]

    def addr(o, si):
        name, value, info, shndx = syms[(o.file, si)]
        if shndx == 0:
            if name not in firmware:
                sys.exit(f"undefined symbol {name!r} (not in --syms)")
            return firmware[name], name
        key = (id(o), shndx)
        if key not in place:
            sys.exit(f"symbol {name!r} is in unloaded section {o.sh[shndx]['name']}")
        return place[key] + value, name

    # 2. relocations
    seen, kinds = {}, set()
    for o in objs:
        for s in o.sh:
            if s["kind"] != SHT_REL:
                continue
            tgt = place.get((id(o), s["info"]))
            if tgt is None:
                continue
            for i in range(0, s["size"], 8):
                r_off, r_info = struct.unpack_from("<II", o.d, s["off"] + i)
                kind, si = r_info & 0xFF, r_info >> 8
                kinds.add(kind)
                p = tgt + r_off
                at = p - a.base
                word, = struct.unpack_from("<I", blob, at)
                if kind in (0, 40):                       # NONE, V4BX
                    continue
                S, _ = addr(o, si)
                if kind in (2, 38):                       # ABS32, TARGET1 == ABS32
                    v = (S + word) & 0xFFFFFFFF
                elif kind == 3:                           # REL32
                    v = (S + word - p) & 0xFFFFFFFF
                elif kind in (28, 29):                    # CALL, JUMP24 (ARM, +-32 MiB)
                    off = ((word & 0xFFFFFF) ^ 0x800000) - 0x800000
                    delta = S + off * 4 - p
                    if delta & 3 or not -(1 << 25) <= delta < (1 << 25):
                        sys.exit(f"ARM branch at {p:#x} cannot reach {S:#x} ({delta:#x})")
                    v = (word & 0xFF000000) | ((delta >> 2) & 0xFFFFFF)
                elif kind == 10:                          # THM_CALL (32-bit Thumb BL)
                    hi = struct.unpack_from("<H", blob, at)[0]
                    lo = struct.unpack_from("<H", blob, at + 2)[0]
                    # ARMv4T Thumb BL: PC = at + 4; S:imm10<<12 + imm11<<1
                    sgn = -1 if hi & 0x400 else 1
                    delta = (sgn * (((hi & 0x3FF) << 12) | ((lo & 0x7FF) << 1))) + S - (p + 4)
                    if not -(1 << 22) <= delta < (1 << 22):
                        sys.exit(f"ARMv4T Thumb BL at {p:#x} cannot reach {S:#x} "
                                 f"({delta:#x}, limit is +-4 MiB on ARMv4T)")
                    hi = (hi & 0xF800) | (0x400 if delta < 0 else 0) | \
                         (((delta >> 12) & 0x3FF) if delta >= 0 else ((-delta >> 12) & 0x3FF))
                    lo = (lo & 0xF800) | 0x100 | ((delta >> 1) & 0x7FF)
                    struct.pack_into("<HH", blob, at, hi, lo)
                    seen[(at, kind)] = True
                    continue
                elif kind == 24:                          # THM_JUMP11 (T1 B, +-2 KiB)
                    lo = struct.unpack_from("<H", blob, at)[0]
                    off = ((lo & 0x7FF) ^ 0x400) - 0x400
                    delta = S + off * 2 - (p + 4)
                    if not -2048 <= delta <= 2046:
                        sys.exit(f"Thumb T1 B at {p:#x} cannot reach {S:#x} "
                                 f"({delta:#x}, ARMv4T has no wide B)")
                    struct.pack_into("<H", blob, at, (lo & 0xF800) | ((delta >> 1) & 0x7FF))
                    seen[(at, kind)] = True
                    continue
                elif kind == 42:                          # PREL31 (unwind tables only)
                    v = ((S + (word << 1) - p) >> 1) & 0x7FFFFFFF
                else:
                    sys.exit(f"relocation {R.get(kind, kind)} ({kind}) not supported")
                struct.pack_into("<I", blob, at, v)

    # 3. symbol table for the hook writer (WORD / POINTER hooks need addresses)
    table = {}
    for o in objs:
        st = next((s for s in o.sh if s["kind"] == SHT_SYMTAB), None)
        if not st:
            continue
        for i in range(st["size"] // 16):
            name, value, info, shndx = syms[(o.file, i)]
            if name and (info >> 4) == 1 and (id(o), shndx) in place:
                table[name] = place[(id(o), shndx)] + value

    open(a.out + ".bin", "wb").write(blob)
    print(f"base={a.base:#x} end={cursor:#x} bytes={len(blob)}")
    for rank, o, s, at in layout:
        print(f"  {at:#010x} {s['size']:6d} {o.file}:{s['name']}")
    print("symbols:", {k: hex(v) for k, v in sorted(table.items())})
    print("relocation kinds seen:", sorted(R.get(k, k) for k in kinds))
    json.dump({k: hex(v) for k, v in table.items()}, open(a.out + ".symbols.json", "w"), indent=1)

    # 4. wrap in a minimal ELF executable so objdump can disassemble at real VAs
    shstr, names = b"\0", {"": 0}
    for n in (".text", ".rodata", ".bss", ".shstrtab"):
        names[n] = len(shstr)
        shstr += n.encode() + b"\0"
    ehs, phes, shes = 52, 32, 40
    blob_off = ehs + phes
    ph = struct.pack("<IIIIIIII", 1, blob_off, a.base, a.base, len(blob), len(blob), 5, 4)
    secs = [struct.pack("<10I", 0, 0, 0, 0, 0, 0, 0, 0, 0, 0)]
    span = {}
    for rank, _o, s, at in layout:
        at -= a.base
        lo, hi = span.get(rank, (at, at))
        span[rank] = (min(lo, at), max(hi, at + s["size"]))
    for rank, nm, kind, flags in ((0, ".text", 1, SHF_ALLOC | SHF_EXECINSTR),
                                  (1, ".rodata", 1, SHF_ALLOC),
                                  (2, ".bss", SHT_NOBITS, SHF_ALLOC | SHF_WRITE)):
        if rank not in span:
            continue
        lo, hi = span[rank]
        secs.append(struct.pack("<10I", names[nm], kind, flags, a.base + lo,
                                0 if kind == SHT_NOBITS else blob_off + lo, hi - lo, 0, 0, 4, 0))
    shoff = blob_off + len(blob) + 16
    secs.append(struct.pack("<10I", names[".shstrtab"], 3, 0, 0,
                            shoff + (len(secs) + 1) * shes, len(shstr), 0, 0, 1, 0))
    eh = struct.pack("<4sBBBBB7sHHIIIIIHHHHHH", b"\x7fELF", 1, 1, 1, 0, 0, bytes(7),
                     2, 40, 1, a.base, ehs, shoff, 0, ehs, phes, 1, shes, len(secs),                     len(secs) - 1)
    with open(a.out + ".elf", "wb") as f:
        f.write(eh + ph + bytes(blob) + b"\0" * 16 + b"".join(secs) + shstr)


main()
