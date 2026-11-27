# ARMv4T in-place code spike

Recovered from a spike that died mid-run when the machine slept. This is a spike, not a build system, and
nothing here is wired into anything. Ticket [0023](../../issues/0023-place-armv4t-code-at-a-chosen-address-on-the-host.md)
finishes it and decides what, if anything, graduates into `tools/`.

## What is here

| File | What it does |
|---|---|
| `minilink.py` | Hand-rolled absolute linker. Places the `SHF_ALLOC` sections of one or more ELF32 ARM relocatables at a fixed address, applies relocations, emits a flat blob plus a linked ELF so `objdump` can disassemble at the real addresses. Needs `--base`, `--syms syms.json`, `--out`, and the objects. |
| `thmdec.py` | Thumb instruction decoder, used because Capstone's Thumb coverage was not trustworthy for the encodings under test. |
| `encprobe.py`, `bisect.py` | Encoding probes: assemble a candidate, disassemble it, compare, and bisect which encoding a given assembler emits. |
| `hook.c`, `callee_thumb.c`, `arm_calls_thumb.c` | A hook plus callees in both ISAs, for testing interworking calls and the relocations they generate. |
| `addr.c`, `bigconst.c`, `tc.c`, `tn.c` | Address and constant-materialisation probes: what code clang emits to reach a full 32-bit absolute address. |
| `*.s` | Assembler-level probes: `blx`, `v4bx`, `movw` (ARMv6, must be rejected), Thumb unified-syntax variants. |
| `brew.log` | A dry run of what Homebrew would add, recorded so the toolchain question is answerable without repeating it. |

## Toolchain facts, re-checked in this repo on 2026-11-27

- GNU binutils for `arm-none-eabi` is installed, version `2.47.20260726`, providing `as`, `ld` and `objdump`.
  `arm-none-eabi-as -mcpu=arm7tdmi` assembles the probes.
- There is no `arm-none-eabi-gcc`. Compiling C for this target goes through Apple clang 21 with
  `--target=arm-none-eabi -mcpu=arm7tdmi -marm -ffreestanding`, which produced a valid `elf32-littlearm`
  object here.
- `ld.lld` is present, but `minilink.py` exists because GNU `ld` will not place sections at an arbitrary
  absolute address without a script and an ELF header we do not want.
- Capstone 5.0.7 is available only inside a virtualenv (`python3 -m venv` plus `pip install capstone`); the
  system `python3` has no Capstone, so a disassembly script that assumes it will fail.

## What is still unproven

Ticket 0023 owns these. Nothing here yet shows a hook placed at a real free address inside the osos image, with
branches and data addresses verified against a disassembly, and with ARMv6-only relocations such as `MOVW`
rejected rather than silently emitted. That last one matters: clang will happily emit `MOVW`/`MOVT` pairs for a
large constant when the CPU is not pinned correctly, and an ARM7TDMI faults on them.

## Coordinates for anything read out of the firmware

Image offset 0 is partition file offset `0x4600`; runtime address is `0x10000000 + image offset`; published
offsets in `ipod-classic-firmware-research` need `-0x800` before use.
