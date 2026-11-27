#!/usr/bin/env python3
"""Decode a 32-bit Thumb BL pair under ARMv4T and ARMv5+/ARMv7 semantics.

Prints the offset each interpretation implies, so we can tell which one the
assembler in this Apple clang actually encoded for -mcpu=arm7tdmi.
"""
import sys


def v4(word):
    w0, w1 = word >> 16, word & 0xFFFF
    if (w0 >> 11) != 0b101 and (w0 >> 11) != 0b111:
        return None
    S = (w0 >> 10) & 1
    imm10 = w0 & 0x3FF
    imm11 = w1 & 0x7FF
    off = (imm11 << 1) | (imm10 << 12)
    if S:
        off -= 1 << 23          # ARMv4T: 23-bit signed (S + imm10<<12), +-4 MiB
    return off


def v5(word):
    """ARMv5T/v6/v7: imm11 + imm10<<12 + (H<<21); ARMv7 adds J1/J2 -> I1/I2."""
    w0, w1 = word >> 16, word & 0xFFFF
    S = (w0 >> 10) & 1
    imm10 = w0 & 0x3FF
    J1, J2 = (w1 >> 13) & 1, (w1 >> 11) & 1
    imm11 = w1 & 0x7FF
    I1, I2 = ~(J1 ^ S) & 1, ~(J2 ^ S) & 1
    v = (S << 24) | (I1 << 23) | (I2 << 22) | (imm10 << 12) | (imm11 << 1)
    return v - (1 << 25) if v & (1 << 24) else v


if __name__ == "__main__":
  for arg in sys.argv[1:]:
      w = int(arg, 16)
      print(f"{w:#010x}  armv4t={v4(w):+#x} ({v4(w):+d})  armv5/v7={v5(w):+#x} ({v5(w):+d})")
