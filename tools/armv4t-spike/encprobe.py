#!/usr/bin/env python3
"""How far does the Thumb BL that this clang emits actually reach on ARMv4T?

Assembles `bl tgt` with -mcpu=arm7tdmi, puts tgt D bytes ahead, and decodes the
two halfwords under ARMv4T (S + imm10<<12 + imm11<<1, PC = +6) and ARMv5+/v7
(S:I1:I2:imm10:imm11<<1, PC = +6) semantics. Only one of the two can be right.
"""
import subprocess, struct, sys, pathlib
sys.path.insert(0, str(pathlib.Path(__file__).parent))
from thmdec import v4, v5

CLANG = "/usr/bin/clang"
TMP = pathlib.Path("/tmp/pp-spike/enc-probe")
TMP.mkdir(exist_ok=True)

TEMPLATE = """.syntax unified
.thumb
.thumb_func
.globl tf
tf:
  bl  tgt
  .space {pad}, 0
tgt:
  .thumb_func
  bx  lr
"""

for dist in (0x1000, 0x4000, 0x100000, 0x300000, 0x3FFF00, 0x400000, 0x7FF000, 0x1000000):
    pad = dist - 6                       # PC for the Thumb BL is instr + 6
    src = TMP / f"t{dist:x}.s"
    src.write_text(TEMPLATE.format(pad=pad))
    obj = src.with_suffix(".o")
    r = subprocess.run([CLANG, "--target=armv4t-none-eabi", "-mcpu=arm7tdmi",
                        "-c", str(src), "-o", str(obj)], capture_output=True, text=True)
    if r.returncode:
        print(f"dist={dist:#x}: assembler REFUSED: {r.stderr.strip().splitlines()[0]}")
        continue
    data = obj.read_bytes()
    # .text starts after the ELF header + section headers; find it by size search
    import re
    shoff, = struct.unpack_from("<I", data, 0x20)
    shentsize, shnum, shstrndx = struct.unpack_from("<HHH", data, 0x2E)
    off = None
    for i in range(shnum):
        e = shoff + i * shentsize
        noff, kind, flags, addr, o, size = struct.unpack_from("<6I", data, e)
        ss = shoff + shstrndx * shentsize
        ssoff = struct.unpack_from("<I", data, ss + 16)[0]
        nb = data[ssoff + noff:]; nb = nb[:nb.index(b"\0")]
        if nb == b".text" and size:
            off = o
    word = struct.unpack_from("<I", data, off)[0]
    a, b = v4(word), v5(word)
    tag = "ARMv4T" if a == dist else ("ARMv5+/v7" if b == dist else "NEITHER")
    print(f"dist={dist:#09x} bytes={word:#010x}  armv4t={a if a is not None else 'n/a'}  "
          f"armv5v7={b if b is not None else 'n/a'}  -> {tag}")
